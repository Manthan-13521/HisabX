//! AES-256-GCM + Argon2id portable encrypted archive format for Hisab Cloud Backups.
//!
//! Archive wire layout:
//!   - 8 bytes:  magic `"HISABENC"`
//!   - 4 bytes:  u32 little-endian header JSON byte length
//!   - N bytes:  UTF-8 header JSON (`EncryptedArchiveHeader`)
//!   - M bytes:  AES-256-GCM(key = Argon2id(passphrase, salt), nonce, plaintext = tar.gz, aad = header_json_bytes)
//!
//! Completely portable across machines: zero dependency on local OS keychains or machine IDs.

use crate::error::{AppError, AppResult};
use crate::storage::sha256_file;
use aes_gcm::{
    aead::{AeadInPlace, KeyInit},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path};
use zeroize::Zeroize;

const MAGIC: &[u8; 8] = b"HISABENC";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_ARCHIVE_PLAINTEXT_BYTES: usize = 1024 * 1024 * 1024; // 1 GiB compressed ceiling

const ARCHIVE_LIMIT_MESSAGE: &str = "Compressed backup exceeds 1 GiB cloud archive limit";

struct ArchiveBuffer<'a> {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: &'a Cell<bool>,
}

impl Write for ArchiveBuffer<'_> {
    fn write(&mut self, chunk: &[u8]) -> io::Result<usize> {
        let len = self.bytes.len();
        let required = len.saturating_add(chunk.len());
        if required > self.limit {
            self.exceeded.set(true);
            return Err(io::Error::new(io::ErrorKind::FileTooLarge, ARCHIVE_LIMIT_MESSAGE));
        }
        if required > self.bytes.capacity() {
            let next_capacity = (self.bytes.capacity().saturating_mul(2)).min(self.limit).max(required);
            self.bytes.try_reserve_exact(next_capacity - len).map_err(io::Error::other)?;
        }
        self.bytes.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn compress_backup(backup_dir: &Path, limit: usize) -> AppResult<Vec<u8>> {
    let exceeded = Cell::new(false);
    let packed = (|| -> AppResult<Vec<u8>> {
        let output = ArchiveBuffer { bytes: Vec::new(), limit, exceeded: &exceeded };
        let gz = GzEncoder::new(output, Compression::default());
        let mut tar = tar::Builder::new(gz);
        tar.follow_symlinks(false);
        append_dir_to_tar_safe(&mut tar, backup_dir, Path::new(""))?;
        Ok(tar.into_inner()?.finish()?.bytes)
    })();
    if exceeded.get() {
        Err(AppError::Validation(ARCHIVE_LIMIT_MESSAGE.into()))
    } else {
        packed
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

fn append_dir_to_tar_safe(
    builder: &mut tar::Builder<GzEncoder<ArchiveBuffer<'_>>>,
    root: &Path,
    rel_prefix: &Path,
) -> AppResult<()> {
    let mut entries: Vec<_> = fs::read_dir(root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let src_path = entry.path();
        let meta = fs::symlink_metadata(&src_path)?;
        if meta.file_type().is_symlink() {
            return Err(AppError::Validation(format!(
                "Refusing to pack symlink into encrypted cloud archive: {}",
                src_path.display()
            )));
        }
        let name = entry.file_name();
        let archive_rel = if rel_prefix.as_os_str().is_empty() {
            Path::new(&name).to_path_buf()
        } else {
            rel_prefix.join(&name)
        };
        if meta.is_dir() {
            builder.append_dir(&archive_rel, &src_path)?;
            append_dir_to_tar_safe(builder, &src_path, &archive_rel)?;
        } else if meta.is_file() {
            builder.append_path_with_name(&src_path, &archive_rel)?;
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
    let manifest_sha256 = sha256_file(&manifest_path)?;

    let mut buffer = compress_backup(backup_dir, MAX_ARCHIVE_PLAINTEXT_BYTES)?;

    let plaintext_sha256 = sha256_bytes(&buffer);
    let plaintext_size_bytes = buffer.len() as u64;

    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);

    let mut key = derive_aes256_key(recovery_password, &salt, 19_456, 2, 1)?;

    let header = EncryptedArchiveHeader {
        format_version: 1,
        app_id: "hisab".to_string(),
        business_id: business_id.to_string(),
        business_name: business_name.to_string(),
        backup_id: backup_id.to_string(),
        created_at: created_at.to_string(),
        dataset_fingerprint: dataset_fingerprint.to_string(),
        kdf: "argon2id".to_string(),
        argon2_m: 19_456,
        argon2_t: 2,
        argon2_p: 1,
        salt_b64: B64.encode(salt),
        cipher: "aes-256-gcm".to_string(),
        nonce_b64: B64.encode(nonce_bytes),
        plaintext_size_bytes,
        plaintext_sha256,
        manifest_sha256,
        attachments_included,
    };

    let header_json =
        serde_json::to_vec(&header).map_err(|e| AppError::Internal(e.to_string()))?;
    if header_json.len() > MAX_HEADER_BYTES {
        key.zeroize();
        return Err(AppError::Internal("Encrypted archive header exceeds limit".into()));
    }

    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Internal(format!("Cipher init failed: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let enc_res = cipher.encrypt_in_place_detached(nonce, &header_json, &mut buffer);
    key.zeroize();
    let tag = enc_res.map_err(|e| AppError::Internal(format!("Encryption failed: {e}")))?;

    if let Some(parent) = out_enc_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = out_enc_path.with_extension("enc.tmp");
    {
        let mut f = File::create(&tmp_path)?;
        f.write_all(MAGIC)?;
        let header_len = u32::try_from(header_json.len())
            .map_err(|_| AppError::Internal("Header too large".into()))?;
        f.write_all(&header_len.to_le_bytes())?;
        f.write_all(&header_json)?;
        f.write_all(&buffer)?;
        f.write_all(&tag)?;
        f.sync_all()?;
    }
    drop(buffer);
    fs::rename(&tmp_path, out_enc_path)?;

    let ciphertext_size_bytes = fs::metadata(out_enc_path)?.len();
    let ciphertext_sha256 = sha256_file(out_enc_path)?;

    Ok(EncryptedArchiveSummary {
        header,
        ciphertext_size_bytes,
        ciphertext_sha256,
    })
}

/// Reads the unencrypted metadata header cleanly without decrypting (for verifying ownership/header).
pub fn read_encrypted_archive_header(enc_path: &Path) -> AppResult<(EncryptedArchiveHeader, Vec<u8>, Vec<u8>)> {
    const TAG_BYTES: usize = 16;
    let max_ciphertext = MAX_ARCHIVE_PLAINTEXT_BYTES + TAG_BYTES;
    let mut input = File::open(enc_path)?;
    let file_len = input.metadata()?.len();
    if file_len > (12 + MAX_HEADER_BYTES + max_ciphertext) as u64 {
        return Err(AppError::Validation("Encrypted backup exceeds the 1 GiB archive limit".into()));
    }
    let mut prefix = [0; 12];
    if file_len < 12 {
        return Err(AppError::Validation(
            "Selected file is not a valid Hisab encrypted cloud backup".into(),
        ));
    }
    input.read_exact(&mut prefix)?;
    if &prefix[..8] != MAGIC {
        return Err(AppError::Validation(
            "Selected file is not a valid Hisab encrypted cloud backup".into(),
        ));
    }
    let header_len = u32::from_le_bytes(prefix[8..12].try_into().unwrap()) as usize;
    if header_len == 0 || header_len > MAX_HEADER_BYTES || file_len < (12 + header_len + TAG_BYTES) as u64 {
        return Err(AppError::Validation(
            "Corrupted encrypted backup header or truncated ciphertext".into(),
        ));
    }
    let mut header_bytes = vec![0; header_len];
    input.read_exact(&mut header_bytes)?;
    let header: EncryptedArchiveHeader = serde_json::from_slice(&header_bytes)
        .map_err(|e| AppError::Validation(format!("Invalid encrypted backup header JSON: {e}")))?;
    if header.format_version != 1 || header.app_id != "hisab" {
        return Err(AppError::Validation(
            "Encrypted backup does not belong to Hisab Desktop".into(),
        ));
    }
    if header.kdf != "argon2id" || header.cipher != "aes-256-gcm" {
        return Err(AppError::Validation(
            "Unsupported cryptographic parameters in encrypted backup".into(),
        ));
    }
    let remaining = file_len - (12 + header_len) as u64;
    if remaining > max_ciphertext as u64 ||
        header.plaintext_size_bytes.checked_add(TAG_BYTES as u64) != Some(remaining)
    {
        return Err(AppError::Validation(
            "Encrypted backup payload length is invalid or exceeds the archive limit".into(),
        ));
    }
    let mut ciphertext = Vec::new();
    input.take(remaining + 1).read_to_end(&mut ciphertext)?;
    if ciphertext.len() as u64 != remaining {
        return Err(AppError::Validation("Encrypted backup changed while reading".into()));
    }
    Ok((header, header_bytes, ciphertext))
}

/// Verifies integrity, derives key from recovery password, decrypts, and safely unpacks a `.hisab.enc`
/// file into `dest_backup_dir`.
pub fn decrypt_backup_file_to_folder(
    enc_path: &Path,
    recovery_password: &str,
    dest_backup_dir: &Path,
) -> AppResult<EncryptedArchiveHeader> {
    let (header, header_bytes, mut buffer) = read_encrypted_archive_header(enc_path)?;
    let salt = B64
        .decode(&header.salt_b64)
        .map_err(|_| AppError::Validation("Corrupted salt in encrypted backup".into()))?;
    let nonce_bytes = B64
        .decode(&header.nonce_b64)
        .map_err(|_| AppError::Validation("Corrupted nonce in encrypted backup".into()))?;
    if nonce_bytes.len() != 12 {
        return Err(AppError::Validation("Invalid AES-GCM nonce length".into()));
    }

    let mut key = derive_aes256_key(
        recovery_password,
        &salt,
        header.argon2_m,
        header.argon2_t,
        header.argon2_p,
    )?;

    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| AppError::Internal(format!("Cipher init failed: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let dec_res = cipher.decrypt_in_place(nonce, &header_bytes, &mut buffer);
    key.zeroize();
    dec_res.map_err(|_| {
        AppError::Validation(
            "Decryption failed — incorrect recovery password or corrupted backup file".into(),
        )
    })?;

    if buffer.len() as u64 != header.plaintext_size_bytes
        || sha256_bytes(&buffer) != header.plaintext_sha256
    {
        return Err(AppError::Validation(
            "Decrypted backup integrity checksum mismatch".into(),
        ));
    }

    if dest_backup_dir.exists() {
        fs::remove_dir_all(dest_backup_dir)?;
    }
    fs::create_dir_all(dest_backup_dir)?;

    let unpack_res: AppResult<()> = (|| {
        let gz = GzDecoder::new(&buffer[..]);
        let mut archive = tar::Archive::new(gz);
        for entry_res in archive.entries()? {
            let mut entry = entry_res?;
            let entry_type = entry.header().entry_type();
            if entry_type.is_symlink() || entry_type.is_hard_link() {
                return Err(AppError::Validation(
                    "Symlinks are rejected inside encrypted backup archives".into(),
                ));
            }
            let rel = entry.path()?.into_owned();
            if rel.is_absolute()
                || rel.components().any(|c| {
                    matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_))
                })
            {
                return Err(AppError::Validation(format!(
                    "Unsafe path inside cloud backup archive: {}",
                    rel.display()
                )));
            }
            let target_path = dest_backup_dir.join(&rel);
            if entry_type.is_dir() {
                fs::create_dir_all(&target_path)?;
            } else if entry_type.is_file() {
                if let Some(parent) = target_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out = File::create(&target_path)?;
                std::io::copy(&mut entry, &mut out)?;
                out.sync_all()?;
            }
        }
        Ok(())
    })();
    drop(buffer);
    if let Err(err) = unpack_res {
        let _ = fs::remove_dir_all(dest_backup_dir);
        return Err(err);
    }

    let extracted_manifest = dest_backup_dir.join("manifest.json");
    if !extracted_manifest.is_file() || !dest_backup_dir.join("hisab.db").is_file() {
        let _ = fs::remove_dir_all(dest_backup_dir);
        return Err(AppError::Validation(
            "Extracted cloud backup is missing manifest.json or hisab.db".into(),
        ));
    }
    if sha256_file(&extracted_manifest)? != header.manifest_sha256 {
        let _ = fs::remove_dir_all(dest_backup_dir);
        return Err(AppError::Validation(
            "Extracted manifest checksum mismatch".into(),
        ));
    }

    Ok(header)
}

#[cfg(test)]
mod archive_limit_tests {
    use super::*;

    #[test]
    fn compressed_backup_accepts_exact_limit_and_rejects_one_less() {
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("hisab.db"), [42u8; 4096]).unwrap();
        let expected = compress_backup(source.path(), MAX_ARCHIVE_PLAINTEXT_BYTES).unwrap();
        assert_eq!(compress_backup(source.path(), expected.len()).unwrap(), expected);
        assert!(matches!(compress_backup(source.path(), expected.len() - 1), Err(AppError::Validation(message)) if message == ARCHIVE_LIMIT_MESSAGE));
    }
}
