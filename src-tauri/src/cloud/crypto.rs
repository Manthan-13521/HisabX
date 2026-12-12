//! AES-256-GCM + Argon2id portable encrypted archive format for Hisab Cloud Backups.
//!
//! Archive wire layout:
//!   - 8 bytes:  magic `"HISABENC"`
//!   - 4 bytes:  u32 little-endian header JSON byte length
//!   - N bytes:  UTF-8 header JSON (`EncryptedArchiveHeader`)
//!   - v1: AES-256-GCM single message (read-only compatibility).
//!   - v2: 4 MiB STREAM-BE32 records with a possible short final data record,
//!         followed by the authenticated terminal record (size LE64 + SHA-256).
//!         Every record uses the exact header JSON as associated data.
//!
//! Completely portable across machines: zero dependency on local OS keychains or machine IDs.

use crate::error::{AppError, AppResult};
use crate::storage::sha256_file;
use aes_gcm::{
    aead::{stream::{DecryptorBE32, EncryptorBE32}, AeadInPlace, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use flate2::{bufread::GzDecoder, write::GzEncoder, Compression};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Component, Path};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"HISABENC";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const LEGACY_LIMIT: u64 = 1024 * 1024 * 1024;
// At the existing 5 MiB R2 part size, this remains below 10,000 parts.
const MAX_V2_COMPRESSED: u64 = 32 * LEGACY_LIMIT;
const MAX_V2_EXTRACTED: u64 = 128 * LEGACY_LIMIT;
const FRAME_BYTES: usize = 4 * 1024 * 1024;
const TAG_BYTES: usize = 16;
const FOOTER_BYTES: usize = 8 + 32;
const V2_CIPHER: &str = "aes-256-gcm-stream-be32";

fn crypto_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Incorrect recovery password or corrupted encrypted backup")
}

struct FrameWriter<'a, W> {
    output: W,
    stream: EncryptorBE32<Aes256Gcm>,
    header: &'a [u8],
    buffer: Vec<u8>,
    bytes: u64,
    hash: Sha256,
}

impl<W: Write> FrameWriter<'_, W> {
    fn frame(&mut self) -> io::Result<()> {
        if !self.buffer.is_empty() {
            let ciphertext = self.stream.encrypt_next(Payload {
                msg: &self.buffer, aad: self.header,
            }).map_err(|_| crypto_error())?;
            self.output.write_all(&ciphertext)?;
            self.buffer.clear();
        }
        Ok(())
    }

    fn finish(mut self) -> io::Result<(u64, String)> {
        self.frame()?;
        let digest = self.hash.finalize();
        let mut footer = [0; FOOTER_BYTES];
        footer[..8].copy_from_slice(&self.bytes.to_le_bytes());
        footer[8..].copy_from_slice(&digest);
        let ciphertext = self.stream.encrypt_last(Payload {
            msg: &footer, aad: self.header,
        }).map_err(|_| crypto_error())?;
        self.output.write_all(&ciphertext)?;
        self.output.flush()?;
        Ok((self.bytes, hex::encode(digest)))
    }
}

impl<W: Write> Write for FrameWriter<'_, W> {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        let take = input.len().min(FRAME_BYTES - self.buffer.len());
        if self.bytes + take as u64 > MAX_V2_COMPRESSED {
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, "Encrypted archive exceeds the 32 GiB compressed limit"));
        }
        self.buffer.extend_from_slice(&input[..take]);
        self.hash.update(&input[..take]);
        self.bytes += take as u64;
        if self.buffer.len() == FRAME_BYTES {
            self.frame()?;
        }
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

struct FrameReader<'a, R> {
    input: R,
    stream: Option<DecryptorBE32<Aes256Gcm>>,
    header: &'a [u8],
    data_left: u64,
    buffer: io::Cursor<Vec<u8>>,
    bytes: u64,
    hash: Sha256,
    verified_digest: Option<String>,
}

impl<R: Read> Read for FrameReader<'_, R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        let ready = self.buffer.read(output)?;
        if ready != 0 {
            return Ok(ready);
        }
        if self.data_left > 0 {
            let size = self.data_left.min((FRAME_BYTES + TAG_BYTES) as u64) as usize;
            let mut ciphertext = vec![0; size];
            self.input.read_exact(&mut ciphertext)?;
            let stream = self.stream.as_mut().ok_or_else(crypto_error)?;
            let plain = stream.decrypt_next(Payload { msg: &ciphertext, aad: self.header })
                .map_err(|_| crypto_error())?;
            self.data_left -= size as u64;
            self.bytes += plain.len() as u64;
            self.hash.update(&plain);
            self.buffer = io::Cursor::new(plain);
            return self.buffer.read(output);
        }
        if let Some(stream) = self.stream.take() {
            let mut footer = [0; FOOTER_BYTES + TAG_BYTES];
            self.input.read_exact(&mut footer)?;
            let plain = stream.decrypt_last(Payload { msg: &footer, aad: self.header })
                .map_err(|_| crypto_error())?;
            let digest = self.hash.clone().finalize();
            if plain[..8] != self.bytes.to_le_bytes() || plain[8..] != digest[..]
                || self.input.read(&mut [0])? != 0
            {
                return Err(crypto_error());
            }
            self.verified_digest = Some(hex::encode(digest));
        }
        Ok(0)
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncryptedArchiveHeader {
    pub format_version: u32,
    pub app_id: String,
    pub business_id: String,
    pub business_name: String,
    pub backup_id: String,
    pub created_at: String,
    pub dataset_fingerprint: String,
    pub kdf: String,
    pub argon2_m: u32,
    pub argon2_t: u32,
    pub argon2_p: u32,
    pub salt_b64: String,
    pub cipher: String,
    pub nonce_b64: String,
    pub plaintext_size_bytes: u64,
    pub plaintext_sha256: String,
    pub manifest_sha256: String,
    #[serde(default = "default_true")]
    pub attachments_included: bool,
}

#[derive(Debug, Clone)]
pub struct EncryptedArchiveSummary {
    pub header: EncryptedArchiveHeader,
    pub ciphertext_size_bytes: u64,
    pub ciphertext_sha256: String,
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

fn derive_aes256_key(
    password: &str,
    salt: &[u8],
    m_cost: u32,
    t_cost: u32,
    p_cost: u32,
) -> AppResult<[u8; 32]> {
    if password.len() < 8 {
        return Err(AppError::Validation(
            "Recovery password must be at least 8 characters".into(),
        ));
    }
    if salt.len() < 16 {
        return Err(AppError::Validation("Invalid KDF salt length".into()));
    }
    if !(4096..=262_144).contains(&m_cost) || !(1..=16).contains(&t_cost) || !(1..=8).contains(&p_cost) {
        return Err(AppError::Validation("Unsupported Argon2id parameters in archive header".into()));
    }
    let params = Params::new(m_cost, t_cost, p_cost, Some(32))
        .map_err(|e| AppError::Internal(format!("Invalid Argon2id params: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Internal(format!("Key derivation failed: {e}")))?;
    Ok(key)
}

fn validate_member_path(path: &Path) -> AppResult<()> {
    let normal = |name: &std::ffi::OsStr| {
        let Some(name) = name.to_str() else { return false };
        let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| matches!(
                    suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                ))
            });
        !device && !name.contains([':', '\\']) && !name.ends_with([' ', '.'])
    };
    if path.as_os_str().is_empty()
        || !path.components().all(|component| matches!(component, Component::Normal(name) if normal(name)))
    {
        return Err(AppError::Validation("Unsafe path inside encrypted backup".into()));
    }
    Ok(())
}

fn append_dir_to_tar_safe<W: Write>(
    builder: &mut tar::Builder<W>,
    root: &Path,
    rel_prefix: &Path,
    total: &mut u64,
) -> AppResult<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let src = entry.path();
        let meta = fs::symlink_metadata(&src)?;
        if crate::db::is_symlink_or_reparse(&meta) || (!meta.is_file() && !meta.is_dir()) {
            return Err(AppError::Validation("Non-regular file in cloud backup source".into()));
        }
        let rel = rel_prefix.join(entry.file_name());
        validate_member_path(&rel)?;
        let mut header = tar::Header::new_ustar();
        header.set_metadata(&meta);
        if meta.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_size(0);
            header.set_path(&rel)?;
            header.set_cksum();
            builder.append(&header, io::empty())?;
            append_dir_to_tar_safe(builder, &src, &rel, total)?;
        } else {
            *total = total.checked_add(meta.len()).ok_or_else(crypto_error)?;
            if *total > MAX_V2_EXTRACTED {
                return Err(AppError::Validation("Backup source exceeds 128 GiB".into()));
            }
            header.set_entry_type(tar::EntryType::Regular);
            header.set_path(&rel)?;
            header.set_cksum();
            builder.append(&header, File::open(&src)?)?;
        }
    }
    Ok(())
}

/// Validates and packs a verified local backup directory (`hisab.db`, `manifest.json`, and
/// optionally `attachments/`) into a portable `.hisab.enc` file encrypted with AES-256-GCM + Argon2id.
pub fn encrypt_backup_folder_to_file(
    backup_dir: &Path,
    out_enc_path: &Path,
    recovery_password: &str,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    dataset_fingerprint: &str,
) -> AppResult<EncryptedArchiveSummary> {
    encrypt_backup_folder_to_file_with_options(
        backup_dir,
        out_enc_path,
        recovery_password,
        business_id,
        business_name,
        backup_id,
        created_at,
        dataset_fingerprint,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn encrypt_backup_folder_to_file_with_options(
    backup_dir: &Path,
    out_enc_path: &Path,
    recovery_password: &str,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    dataset_fingerprint: &str,
    attachments_included: bool,
) -> AppResult<EncryptedArchiveSummary> {
    if recovery_password.trim().len() < 8 {
        return Err(AppError::Validation(
            "Cloud recovery password must be at least 8 characters".into(),
        ));
    }
    let manifest_path = backup_dir.join("manifest.json");
    let db_path = backup_dir.join("hisab.db");
    if !manifest_path.is_file() || !db_path.is_file() {
        return Err(AppError::Validation(
            "Local backup directory is incomplete (missing hisab.db or manifest.json)".into(),
        ));
    }
    crate::db::reject_reparse_point(backup_dir)?;
    crate::db::reject_reparse_point(&manifest_path)?;
    crate::db::reject_reparse_point(&db_path)?;
    let manifest_sha256 = sha256_file(&manifest_path)?;

    let parent = out_enc_path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    crate::db::ensure_real_dir(parent)?;
    if parent.canonicalize()?.starts_with(backup_dir.canonicalize()?) {
        return Err(AppError::Validation("Archive output must be outside the source backup".into()));
    }

    let mut salt = [0u8; 16];
    // STREAM-BE32 reserves five bytes of the GCM nonce for position and final flag.
    let mut nonce_bytes = [0u8; 7];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);
    let key = Zeroizing::new(derive_aes256_key(recovery_password, &salt, 19_456, 2, 1)?);
    let cipher = Aes256Gcm::new((&*key).into());
    let stream = EncryptorBE32::from_aead(cipher, (&nonce_bytes).into());

    let mut header = EncryptedArchiveHeader {
        format_version: 2,
        app_id: "hisab".into(),
        business_id: business_id.into(),
        business_name: business_name.into(),
        backup_id: backup_id.into(),
        created_at: created_at.into(),
        dataset_fingerprint: dataset_fingerprint.into(),
        kdf: "argon2id".into(),
        argon2_m: 19_456,
        argon2_t: 2,
        argon2_p: 1,
        salt_b64: B64.encode(salt),
        cipher: V2_CIPHER.into(),
        nonce_b64: B64.encode(nonce_bytes),
        // In v2 these values live in the authenticated terminal record.
        plaintext_size_bytes: 0,
        plaintext_sha256: String::new(),
        manifest_sha256,
        attachments_included,
    };
    let header_json = serde_json::to_vec(&header).map_err(|e| AppError::Internal(e.to_string()))?;
    if header_json.len() > MAX_HEADER_BYTES {
        return Err(AppError::Internal("Encrypted archive header exceeds limit".into()));
    }

    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let output = temp.as_file_mut();
    output.write_all(MAGIC)?;
    output.write_all(&(header_json.len() as u32).to_le_bytes())?;
    output.write_all(&header_json)?;
    let stream = FrameWriter {
        output, stream, header: &header_json, buffer: Vec::with_capacity(FRAME_BYTES),
        bytes: 0, hash: Sha256::new(),
    };
    let mut tar = tar::Builder::new(GzEncoder::new(stream, Compression::default()));
    append_dir_to_tar_safe(&mut tar, backup_dir, Path::new(""), &mut 0)?;
    let (size, digest) = tar.into_inner()?.finish()?.finish()?;
    header.plaintext_size_bytes = size;
    header.plaintext_sha256 = digest;
    temp.as_file().sync_all()?;
    let ciphertext_size_bytes = temp.as_file().metadata()?.len();
    let ciphertext_sha256 = sha256_file(temp.path())?;
    temp.persist_noclobber(out_enc_path).map_err(|err| err.error)?;

    Ok(EncryptedArchiveSummary { header, ciphertext_size_bytes, ciphertext_sha256 })
}

struct ArchiveInput {
    header: EncryptedArchiveHeader,
    header_bytes: Vec<u8>,
    file: File,
    payload_bytes: u64,
}

impl ArchiveInput {
    fn open(path: &Path) -> AppResult<Self> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut prefix = [0; 12];
        file.read_exact(&mut prefix)?;
        let header_len = u32::from_le_bytes(prefix[8..].try_into().unwrap()) as usize;
        if &prefix[..8] != MAGIC || !(1..=MAX_HEADER_BYTES).contains(&header_len) {
            return Err(AppError::Validation("Invalid Hisab encrypted backup header".into()));
        }
        let mut header_bytes = vec![0; header_len];
        file.read_exact(&mut header_bytes)?;
        let mut header: EncryptedArchiveHeader = serde_json::from_slice(&header_bytes)
            .map_err(|err| AppError::Validation(format!("Invalid encrypted backup header: {err}")))?;
        if header.app_id != "hisab" || header.kdf != "argon2id" {
            return Err(AppError::Validation("Unsupported Hisab backup parameters".into()));
        }
        let payload_bytes = len.checked_sub((12 + header_len) as u64).ok_or_else(crypto_error)?;

        let invalid_size = || AppError::Validation("Invalid or oversized encrypted backup payload".into());
        match (header.format_version, header.cipher.as_str()) {
            (1, "aes-256-gcm") => {
                if header.plaintext_size_bytes > LEGACY_LIMIT
                    || header.plaintext_size_bytes.checked_add(TAG_BYTES as u64) != Some(payload_bytes)
                {
                    return Err(invalid_size());
                }
            }
            (2, V2_CIPHER) => {
                if (header.argon2_m, header.argon2_t, header.argon2_p) != (19_456, 2, 1)
                    || header.plaintext_size_bytes != 0
                    || !header.plaintext_sha256.is_empty()
                {
                    return Err(invalid_size());
                }
                let data = payload_bytes.checked_sub((FOOTER_BYTES + TAG_BYTES) as u64)
                    .ok_or_else(invalid_size)?;
                let frame = (FRAME_BYTES + TAG_BYTES) as u64;
                let remainder = data % frame;
                if (1..=TAG_BYTES as u64).contains(&remainder) {
                    return Err(invalid_size());
                }
                let size = data - data.div_ceil(frame) * TAG_BYTES as u64;
                if size == 0 || size > MAX_V2_COMPRESSED {
                    return Err(invalid_size());
                }
                header.plaintext_size_bytes = size;
            }
            _ => return Err(AppError::Validation("Unsupported Hisab archive version or cipher".into())),
        }
        Ok(Self { header, header_bytes, file, payload_bytes })
    }
}

/// Reads metadata only. Verify the encrypted payload before trusting archive identity.
pub fn read_encrypted_archive_header(enc_path: &Path) -> AppResult<EncryptedArchiveHeader> {
    Ok(ArchiveInput::open(enc_path)?.header)
}

fn unpack_tar<R: BufRead>(
    gz: &mut GzDecoder<R>,
    dest: &Path,
    streaming: bool,
) -> AppResult<()> {
    let mut archive = tar::Archive::new(&mut *gz);
    let mut total = 0u64;
    // New writers use ustar paths. Raw entries avoid unbounded GNU/PAX
    // metadata allocation when inspecting an externally supplied v2 archive.
    for entry in archive.entries()?.raw(streaming) {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        let rel = entry.path()?.into_owned();
        validate_member_path(&rel)?;
        let target = dest.join(&rel);
        if kind.is_dir() {
            fs::create_dir_all(target)?;
        } else if kind.is_file() {
            total = total.checked_add(entry.size()).ok_or_else(crypto_error)?;
            if total > MAX_V2_EXTRACTED {
                return Err(AppError::Validation("Extracted backup exceeds 128 GiB".into()));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = fs::OpenOptions::new().write(true).create_new(true).open(target)?;
            if io::copy(&mut entry, &mut out)? != entry.size() {
                return Err(crypto_error().into());
            }
            out.sync_all()?;
        } else {
            return Err(AppError::Validation("Non-regular entry inside encrypted backup".into()));
        }
    }
    // Tar iteration can stop before the gzip trailer and final STREAM tag.
    let mut padding = [0; 1024];
    let mut padding_bytes = 0;
    loop {
        let n = gz.read(&mut padding)?;
        if n == 0 {
            break;
        }
        padding_bytes += n;
        if padding_bytes > 1024 || padding[..n].iter().any(|&byte| byte != 0) {
            return Err(crypto_error().into());
        }
    }
    if !gz.get_mut().fill_buf()?.is_empty() {
        return Err(crypto_error().into());
    }
    Ok(())
}

/// Authenticate and stage a backup before publishing the extracted directory.
pub fn decrypt_backup_file_to_folder(
    enc_path: &Path,
    recovery_password: &str,
    dest: &Path,
) -> AppResult<EncryptedArchiveHeader> {
    let ArchiveInput { mut header, header_bytes, file, payload_bytes } = ArchiveInput::open(enc_path)?;
    let salt = B64.decode(&header.salt_b64).map_err(|_| crypto_error())?;
    let nonce = B64.decode(&header.nonce_b64).map_err(|_| crypto_error())?;
    let key = Zeroizing::new(derive_aes256_key(
        recovery_password, &salt, header.argon2_m, header.argon2_t, header.argon2_p,
    )?);
    let cipher = Aes256Gcm::new((&*key).into());
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    crate::db::ensure_real_dir(parent)?;
    let staging = tempfile::tempdir_in(parent)?;
    if header.format_version == 1 {
        let nonce: [u8; 12] = nonce.try_into().map_err(|_| crypto_error())?;
        let mut buffer = Vec::new();
        file.take(payload_bytes + 1).read_to_end(&mut buffer)?;
        if buffer.len() as u64 != payload_bytes {
            return Err(crypto_error().into());
        }
        cipher.decrypt_in_place(Nonce::from_slice(&nonce), &header_bytes, &mut buffer)
            .map_err(|_| crypto_error())?;
        if sha256_bytes(&buffer) != header.plaintext_sha256 {
            return Err(crypto_error().into());
        }
        unpack_tar(&mut GzDecoder::new(&buffer[..]), staging.path(), false)?;
    } else {
        let nonce: [u8; 7] = nonce.try_into().map_err(|_| crypto_error())?;
        let reader = FrameReader {
            input: file,
            stream: Some(DecryptorBE32::from_aead(cipher, (&nonce).into())),
            header: &header_bytes,
            data_left: payload_bytes - (FOOTER_BYTES + TAG_BYTES) as u64,
            buffer: io::Cursor::new(Vec::new()),
            bytes: 0, hash: Sha256::new(), verified_digest: None,
        };
        let mut gz = GzDecoder::new(BufReader::new(reader));
        unpack_tar(&mut gz, staging.path(), true)?;
        let reader = gz.into_inner().into_inner();
        if reader.bytes != header.plaintext_size_bytes {
            return Err(crypto_error().into());
        }
        header.plaintext_sha256 = reader.verified_digest.ok_or_else(crypto_error)?;
    }
    if !staging.path().join("hisab.db").is_file()
        || sha256_file(&staging.path().join("manifest.json"))? != header.manifest_sha256
    {
        return Err(AppError::Validation("Cloud backup is incomplete or its manifest checksum is invalid".into()));
    }
    crate::db::reject_reparse_point(dest)?;
    if dest.exists() {
        // Only an empty staging destination may be replaced.
        fs::remove_dir(dest)?;
    }
    fs::rename(staging.path(), dest)?;
    Ok(header)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, Rng, SeedableRng};

    #[test]
    fn stream_frames_roundtrip_across_sizes_and_reject_corruption() {
        let mut rng = StdRng::seed_from_u64(0x7154);
        let mut sizes = vec![1, FRAME_BYTES - 1, FRAME_BYTES, FRAME_BYTES + 1, 2 * FRAME_BYTES];
        sizes.extend((0..9).map(|_| rng.gen_range(1..=2 * FRAME_BYTES)));
        for size in sizes {
            let mut plaintext = vec![0; size];
            rng.fill_bytes(&mut plaintext);
            let mut key = [0; 32];
            rng.fill_bytes(&mut key);
            let nonce = [0x27; 7];
            let aad = b"test archive header";
            let mut ciphertext = Vec::new();
            let mut writer = FrameWriter {
                output: &mut ciphertext,
                stream: EncryptorBE32::from_aead(Aes256Gcm::new((&key).into()), (&nonce).into()),
                header: aad, buffer: Vec::new(), bytes: 0, hash: Sha256::new(),
            };
            for slice in plaintext.chunks(rng.gen_range(1..=1 << 18)) {
                writer.write_all(slice).unwrap();
            }
            let (len, hash) = writer.finish().unwrap();
            assert_eq!(len, size as u64);
            assert_eq!(hash, sha256_bytes(&plaintext));

            let read = |bytes: &[u8], header: &[u8]| {
                let mut reader = FrameReader {
                    input: bytes, stream: Some(DecryptorBE32::from_aead(Aes256Gcm::new((&key).into()), (&nonce).into())),
                    header, data_left: (ciphertext.len() - FOOTER_BYTES - TAG_BYTES) as u64,
                    buffer: io::Cursor::new(Vec::new()), bytes: 0, hash: Sha256::new(), verified_digest: None,
                };
                let mut restored = Vec::new();
                reader.read_to_end(&mut restored)?;
                assert_eq!(reader.verified_digest.as_deref(), Some(hash.as_str()));
                Ok::<_, io::Error>(restored)
            };
            assert_eq!(read(&ciphertext, aad).unwrap(), plaintext);
            assert!(read(&ciphertext, b"modified header").is_err());
            assert!(read(&ciphertext[..ciphertext.len()-1], aad).is_err());
            let mut corrupt = ciphertext.clone();
            let offset = rng.gen_range(0..corrupt.len());
            corrupt[offset] ^= 1;
            assert!(read(&corrupt, aad).is_err(), "corruption at {offset}, input size {size}");
        }
    }

    #[test]
    fn legacy_v1_archive_restores_and_wrong_password_leaves_destination_untouched() {
        let root = tempfile::tempdir().unwrap();
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        for (name, content) in [("hisab.db", &b"synthetic legacy data"[..]), ("manifest.json", &b"{}"[..])] {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o600);
            header.set_size(content.len() as u64);
            tar.append_data(&mut header, name, content).unwrap();
        }
        let mut packed = tar.into_inner().unwrap().finish().unwrap();
        let salt = [17; 16];
        let nonce = [31; 12];
        let password = "synthetic-legacy-v1";
        let header = EncryptedArchiveHeader {
            format_version: 1, app_id: "hisab".into(), business_id: "isolated".into(),
            business_name: "QA".into(), backup_id: "legacy".into(),
            created_at: "2026-02-10T04:00:00Z".into(), dataset_fingerprint: "synthetic".into(),
            kdf: "argon2id".into(), argon2_m: 4096, argon2_t: 1, argon2_p: 1,
            salt_b64: B64.encode(salt), cipher: "aes-256-gcm".into(), nonce_b64: B64.encode(nonce),
            plaintext_size_bytes: packed.len() as u64, plaintext_sha256: sha256_bytes(&packed),
            manifest_sha256: sha256_bytes(b"{}"), attachments_included: true,
        };
        let aad = serde_json::to_vec(&header).unwrap();
        let key = Zeroizing::new(derive_aes256_key(password, &salt, 4096, 1, 1).unwrap());
        let tag = Aes256Gcm::new((&*key).into()).encrypt_in_place_detached(
            Nonce::from_slice(&nonce), &aad, &mut packed,
        ).unwrap();
        let archive = root.path().join("legacy.hisab.enc");
        let file = [MAGIC.as_slice(), &(aad.len() as u32).to_le_bytes(), &aad, &packed, &tag].concat();
        fs::write(&archive, file).unwrap();
        let existing = root.path().join("existing");
        fs::create_dir(&existing).unwrap();
        fs::write(existing.join("sentinel"), b"keep").unwrap();
        assert!(decrypt_backup_file_to_folder(&archive, "wrong-password", &existing).is_err());
        assert!(decrypt_backup_file_to_folder(&archive, password, &existing).is_err());
        assert_eq!(fs::read(existing.join("sentinel")).unwrap(), b"keep");
        let restored = root.path().join("restored");
        let read = decrypt_backup_file_to_folder(&archive, password, &restored).unwrap();
        assert_eq!(read.plaintext_sha256, header.plaintext_sha256);
        assert_eq!(fs::read(restored.join("hisab.db")).unwrap(), b"synthetic legacy data");
    }
}
