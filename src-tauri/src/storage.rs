use crate::attachment_compression::{decode_image, optimize};
use crate::db::DbPaths;
use crate::error::{AppError, AppResult};
use crate::models::{AttachmentInfo, AttachmentPreviewResponse};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use image::{imageops::FilterType, DynamicImage, ImageFormat};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024; // 10 MB

const BLOCKED_EXTENSIONS: &[&str] = &[
    ".exe", ".sh", ".bat", ".cmd", ".ps1", ".dll", ".so", ".msi", ".js", ".ts", ".py", ".rb",
    ".php", ".vbs", ".scr",
];

pub fn sanitize_filename(name: &str) -> AppResult<String> {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let lower = cleaned.to_lowercase();
    if BLOCKED_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return Err(AppError::Validation(
            "Executable or script files are not allowed".into(),
        ));
    }
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        Ok("attachment.bin".into())
    } else {
        Ok(cleaned.chars().take(120).collect())
    }
}

/// Detects canonical MIME type & extension strictly from magic bytes (never trusts client extension alone).
pub fn detect_allowed_magic(bytes: &[u8]) -> AppResult<(&'static str, &'static str)> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(("image/png", "png"));
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Ok(("image/gif", "gif"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(("image/webp", "webp"));
    }
    if bytes.len() >= 5 && bytes.starts_with(b"%PDF-") {
        return Ok(("application/pdf", "pdf"));
    }
    Err(AppError::Validation(
        "Unsupported file type. Only PNG, JPEG, WebP, GIF images and PDF documents are accepted."
            .into(),
    ))
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn sha256_file(path: &Path) -> AppResult<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn write_object_atomically(paths: &DbPaths, dest: &Path, bytes: &[u8]) -> AppResult<()> {
    let stage = safe_resolve_within(
        &paths.attachments_dir, &format!("staging/{}.tmp", uuid::Uuid::new_v4()),
    )?;
    let result = (|| {
        if let Some(parent) = dest.parent() {
            crate::db::ensure_real_dir(parent)?;
        }
        {
            let mut file = File::options().write(true).create_new(true).open(&stage)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        fs::rename(&stage, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&stage);
    }
    result
}

fn write_thumbnail(paths: &DbPaths, dest: &Path, image: &DynamicImage) -> AppResult<()> {
    let thumb = image.resize(360, 360, FilterType::Triangle);
    let mut encoded = std::io::Cursor::new(Vec::new());
    thumb.write_to(&mut encoded, ImageFormat::Png)
        .map_err(|err| AppError::Storage(format!("Cannot encode attachment thumbnail: {err}")))?;
    write_object_atomically(paths, dest, encoded.get_ref())
}

pub fn store_attachment_bytes(
    conn: &Connection,
    paths: &DbPaths,
    original_filename: &str,
    bytes: &[u8],
) -> AppResult<AttachmentInfo> {
    store_upload(conn, paths, original_filename, bytes, false, false)
}

fn remember_upload(conn: &Connection, id: &str, original_sha: &str) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO attachment_upload_fingerprints (original_sha256, attachment_id) VALUES (?1, ?2)",
        params![original_sha, id],
    )?;
    Ok(())
}

fn find_verified_upload(
    conn: &Connection,
    paths: &DbPaths,
    sha: &str,
    match_original: bool,
) -> AppResult<Option<AttachmentInfo>> {
    let mut query = conn.prepare(
        "SELECT a.id,a.sha256,a.original_filename,a.mime_type,a.size_bytes,a.thumbnail_path,
                a.status,a.created_at,a.relative_path
         FROM attachments a
         WHERE a.status IN ('COMMITTED','STAGING')
           AND (a.sha256 = ?1 OR (?2 AND a.id IN (
               SELECT attachment_id FROM attachment_upload_fingerprints WHERE original_sha256 = ?1
           )))
         ORDER BY a.size_bytes, a.status, a.id",
    )?;
    let mut rows = query.query(params![sha, match_original])?;
    while let Some(row) = rows.next()? {
        let object_sha: String = row.get(1)?;
        let relative_path: String = row.get(8)?;
        let path = safe_resolve_within(&paths.attachments_dir, &relative_path)?;
        if !path.is_file() || sha256_file(&path).ok().as_deref() != Some(&object_sha) {
            continue;
        }
        let thumbnail: Option<String> = row.get(5)?;
        return Ok(Some(AttachmentInfo {
            id: row.get(0)?, sha256: object_sha, original_filename: row.get(2)?,
            mime_type: row.get(3)?, size_bytes: row.get(4)?,
            has_thumbnail: thumbnail.as_deref()
                .and_then(|t| safe_resolve_within(&paths.attachments_dir, t).ok())
                .is_some_and(|p| p.is_file()),
            status: row.get(6)?, created_at: row.get(7)?, file_exists: true,
        }));
    }
    Ok(None)
}

fn store_upload(
    conn: &Connection,
    paths: &DbPaths,
    original_filename: &str,
    bytes: &[u8],
    keep_original: bool,
    stage_until_linked: bool,
) -> AppResult<AttachmentInfo> {
    if bytes.is_empty() || bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(AppError::Validation("Attachment must contain between 1 byte and 10 MB".into()));
    }
    let safe_name = sanitize_filename(original_filename)?;
    let (_, original_ext) = detect_allowed_magic(bytes)?;
    let format = ImageFormat::from_extension(original_ext);
    let image = format.map(|fmt| decode_image(bytes, fmt)).transpose()?;
    let original_sha = sha256_bytes(bytes);
    let now = Utc::now().to_rfc3339();

    // Serialize file publication and DB registration with other uploads and
    // orphan collection. Stored SHA remains the identity of the actual bytes.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let reused = find_verified_upload(&tx, paths, &original_sha, !keep_original)?;
    let optimized = if !keep_original && reused.is_none() {
        image.as_ref().zip(format).and_then(|(img, fmt)| optimize(bytes, fmt, img))
    } else {
        None
    };
    let stored = optimized.as_deref().unwrap_or(bytes);
    let stored_sha = if optimized.is_some() { sha256_bytes(stored) } else { original_sha.clone() };
    let reused = match reused {
        Some(info) => Some(info),
        None if stored_sha != original_sha => find_verified_upload(&tx, paths, &stored_sha, false)?,
        None => None,
    };
    if let Some(mut info) = reused {
        remember_upload(&tx, &info.id, &original_sha)?;
        if info.status == "STAGING" {
            info.status = if stage_until_linked { "STAGING" } else { "COMMITTED" }.into();
            info.created_at = now;
            tx.execute("UPDATE attachments SET status=?1, created_at=?2 WHERE id=?3",
                params![info.status, info.created_at, info.id])?;
        }
        tx.commit()?;
        return Ok(info);
    }

    let (mime_type, ext) = detect_allowed_magic(stored)?;
    let prefix = &stored_sha[..2];
    let relative_path = format!("objects/{prefix}/{stored_sha}.{ext}");
    let object = safe_resolve_within(&paths.attachments_dir, &relative_path)?;
    if !object.is_file() || sha256_file(&object).ok().as_deref() != Some(&stored_sha) {
        write_object_atomically(paths, &object, stored)?;
    }
    let mut thumbnail_path = None;
    let mut dhash = String::new();
    if let Some(image) = &image {
        let relative_thumb = format!("thumbs/{prefix}/{stored_sha}.png");
        let thumb = safe_resolve_within(&paths.attachments_dir, &relative_thumb)?;
        if thumb.is_file() || write_thumbnail(paths, &thumb, image).is_ok() {
            thumbnail_path = Some(relative_thumb);
        }
        dhash = image_dhash(image);
    }

    let id = uuid::Uuid::new_v4().to_string();
    let status = if stage_until_linked { "STAGING" } else { "COMMITTED" };
    tx.execute(
        "INSERT INTO attachments (
            id, sha256, original_filename, mime_type, size_bytes,
            relative_path, thumbnail_path, status, dhash, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![id, stored_sha, safe_name, mime_type, stored.len() as i64,
                relative_path, thumbnail_path, status, dhash, now],
    )?;
    remember_upload(&tx, &id, &original_sha)?;
    tx.commit()?;
    Ok(AttachmentInfo {
        id, sha256: stored_sha, original_filename: safe_name, mime_type: mime_type.into(),
        size_bytes: stored.len() as i64, has_thumbnail: thumbnail_path.is_some(),
        status: status.into(), file_exists: true, created_at: now,
    })
}

pub fn store_attachment_from_path(
    conn: &Connection,
    paths: &DbPaths,
    source_path: &Path,
) -> AppResult<AttachmentInfo> {
    let meta = fs::symlink_metadata(source_path)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(AppError::Validation(
            "Attachment path must be a regular non-symlink file.".into(),
        ));
    }
    if meta.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Err(AppError::Validation(
            "File too large. Maximum allowed size is 10 MB.".into(),
        ));
    }
    let bytes = fs::read(source_path)?;
    let filename = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment");
    store_attachment_bytes(conn, paths, filename, &bytes)
}

pub fn store_attachment_from_base64(
    conn: &Connection,
    paths: &DbPaths,
    filename: &str,
    data_or_data_url: &str,
    keep_original: bool,
) -> AppResult<AttachmentInfo> {
    let raw_b64 = if let Some((_, rhs)) = data_or_data_url.split_once(";base64,") {
        rhs
    } else {
        data_or_data_url
    };
    let trimmed = raw_b64.trim();
    if trimmed.len() > ((MAX_ATTACHMENT_BYTES / 3 + 2) * 4 + 4096) {
        return Err(AppError::Validation(
            "File too large. Maximum allowed size is 10 MB.".into(),
        ));
    }
    let bytes = BASE64
        .decode(trimmed)
        .map_err(|_| AppError::Validation("Invalid base64 attachment data".into()))?;
    store_upload(conn, paths, filename, &bytes, keep_original, true)
}

pub fn get_attachment_preview(
    conn: &Connection,
    paths: &DbPaths,
    attachment_id: &str,
    prefer_thumbnail: bool,
) -> AppResult<AttachmentPreviewResponse> {
    let row: Option<(String, String, String, String, i64, String, Option<String>, String, String)> =
        conn.query_row(
            "SELECT id, sha256, original_filename, mime_type, size_bytes, relative_path, thumbnail_path, status, created_at
             FROM attachments WHERE id = ?1",
            [attachment_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            },
        )
        .optional()?;

    let Some((id, sha256, original_filename, mime_type, size_bytes, rel_path, thumb_rel, status, created_at)) =
        row
    else {
        return Err(AppError::NotFound("Attachment not found".into()));
    };

    let obj_abs = safe_resolve_within(&paths.attachments_dir, &rel_path)?;
    let file_exists = obj_abs.exists();

    let (read_path, used_thumb, out_mime) = if prefer_thumbnail {
        if let Some(ref tr) = thumb_rel {
            let t_abs = safe_resolve_within(&paths.attachments_dir, tr)?;
            if t_abs.exists() {
                (t_abs, true, "image/png".to_string())
            } else {
                (obj_abs.clone(), false, mime_type.clone())
            }
        } else {
            (obj_abs.clone(), false, mime_type.clone())
        }
    } else {
        (obj_abs.clone(), false, mime_type.clone())
    };

    if !read_path.exists() {
        return Ok(AttachmentPreviewResponse {
            info: AttachmentInfo {
                id,
                sha256,
                original_filename,
                mime_type,
                size_bytes,
                has_thumbnail: thumb_rel.is_some(),
                status,
                file_exists: false,
                created_at,
            },
            data_url: String::new(),
            is_thumbnail: false,
        });
    }

    let bytes = fs::read(&read_path)?;
    let encoded = BASE64.encode(&bytes);
    let data_url = format!("data:{};base64,{}", out_mime, encoded);

    Ok(AttachmentPreviewResponse {
        info: AttachmentInfo {
            id,
            sha256,
            original_filename,
            mime_type,
            size_bytes,
            has_thumbnail: thumb_rel.is_some(),
            status,
            file_exists,
            created_at,
        },
        data_url,
        is_thumbnail: used_thumb,
    })
}

pub fn resolve_attachment_path(
    conn: &Connection,
    paths: &DbPaths,
    attachment_id: &str,
) -> AppResult<PathBuf> {
    let rel_path: Option<String> = conn
        .query_row(
            "SELECT relative_path FROM attachments WHERE id = ?1",
            [attachment_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(rel) = rel_path else {
        return Err(AppError::NotFound("Attachment not found".into()));
    };
    let abs = safe_resolve_within(&paths.attachments_dir, &rel)?;
    if !abs.exists() {
        return Err(AppError::NotFound(
            "Attachment file missing from managed storage".into(),
        ));
    }
    Ok(abs)
}

pub fn safe_resolve_within(base_dir: &Path, relative: &str) -> AppResult<PathBuf> {
    let trimmed = relative.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (trimmed.len() >= 2
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':')
    {
        return Err(AppError::Validation("Invalid attachment path".into()));
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::Prefix(_)
                    | std::path::Component::RootDir
                    | std::path::Component::ParentDir
            )
        })
    {
        return Err(AppError::Validation("Invalid attachment path".into()));
    }
    let mut current = base_dir.to_path_buf();
    reject_attachment_link(&current)?;
    for component in rel.components() {
        current.push(component);
        reject_attachment_link(&current)?;
    }
    Ok(current)
}

fn reject_attachment_link(path: &Path) -> AppResult<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let is_link = metadata.file_type().is_symlink();
    #[cfg(windows)]
    let is_link = {
        use std::os::windows::fs::MetadataExt;
        is_link || metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    };
    if is_link {
        return Err(AppError::Validation("Linked attachment paths are not supported".into()));
    }
    Ok(())
}

/// Reconciles staging leftovers, missing blobs, and unreferenced files at startup.
pub fn reconcile_attachments(conn: &Connection, paths: &DbPaths) -> AppResult<Vec<String>> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let mut warnings = Vec::new();

    // 1. Quarantine any abandoned files in staging/
    if let Ok(entries) = fs::read_dir(&paths.staging_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let fname = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("staged.tmp");
                let q_path = paths
                    .quarantine_dir
                    .join(format!("staged_{}_{}", Utc::now().timestamp(), fname));
                if fs::rename(&p, &q_path).is_ok() {
                    warnings.push(format!("Recovered interrupted upload to quarantine: {}", fname));
                }
            }
        }
    }

    // 2. Verify committed attachment rows exist & match SHA-256
    let mut stmt = tx.prepare(
        "SELECT id, sha256, original_filename, relative_path FROM attachments",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    drop(stmt);
    let mut tracked_paths = std::collections::HashSet::new();
    for (_id, sha, orig, rel) in rows {
        tracked_paths.insert(rel.clone());
        if let Ok(abs) = safe_resolve_within(&paths.attachments_dir, &rel) {
            if !abs.exists() {
                warnings.push(format!("Missing attachment file on disk: {} ({})", orig, rel));
            } else if let Ok(actual_sha) = sha256_file(&abs) {
                if actual_sha != sha {
                    warnings.push(format!(
                        "Attachment checksum mismatch detected: {} ({})",
                        orig, rel
                    ));
                }
            }
        }
    }

    // 3. Detect orphaned files under objects/ not tracked by any DB row
    if let Ok(prefixes) = fs::read_dir(&paths.objects_dir) {
        for pref_entry in prefixes.flatten() {
            let pref_path = pref_entry.path();
            if pref_path.is_dir() {
                if let Ok(files) = fs::read_dir(&pref_path) {
                    for f_entry in files.flatten() {
                        let f_path = f_entry.path();
                        if f_path.is_file() {
                            if let Ok(rel) = f_path.strip_prefix(&paths.attachments_dir) {
                                let rel_str = rel.to_string_lossy().replace('\\', "/");
                                if !tracked_paths.contains(&rel_str) {
                                    let fname = f_path
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("orphan");
                                    let q_path = paths.quarantine_dir.join(format!(
                                        "orphan_{}_{}",
                                        Utc::now().timestamp(),
                                        fname
                                    ));
                                    if fs::rename(&f_path, &q_path).is_ok() {
                                        warnings.push(format!(
                                            "Quarantined unreferenced attachment object: {}",
                                            fname
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    tx.commit()?;
    Ok(warnings)
}

/// Computes a 64-bit difference hash (dHash) over a 9x8 grayscale thumbnail for lightweight
/// similarity detection on resized/recompressed/cropped payment screenshots.
pub fn compute_image_dhash(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_ATTACHMENT_BYTES { return None; }
    let (_, ext) = detect_allowed_magic(bytes).ok()?;
    let img = decode_image(bytes, ImageFormat::from_extension(ext)?).ok()?;
    Some(image_dhash(&img))
}

fn image_dhash(img: &DynamicImage) -> String {
    let small = img.grayscale().resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut bits: u64 = 0;
    let mut idx = 0u32;
    for y in 0..8 {
        for x in 0..8 {
            let left = small.get_pixel(x, y)[0];
            let right = small.get_pixel(x + 1, y)[0];
            if left > right {
                bits |= 1u64 << idx;
            }
            idx += 1;
        }
    }
    format!("{:016x}", bits)
}

pub fn dhash_hamming_distance(a: &str, b: &str) -> Option<u32> {
    if a.len() != 16 || b.len() != 16 {
        return None;
    }
    let va = u64::from_str_radix(a, 16).ok()?;
    let vb = u64::from_str_radix(b, 16).ok()?;
    Some((va ^ vb).count_ones())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentDuplicateHit {
    pub attachment_id: String,
    pub original_filename: String,
    pub match_kind: String, // "EXACT_SHA256" | "SIMILAR_IMAGE"
    pub hamming_distance: u32,
    pub created_at: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePaymentCandidate {
    pub tx_id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub tx_date: String,
    pub amount_paise: i64,
    pub payment_method: Option<String>,
    pub reference_no: String,
    pub match_reason: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePaymentCheckResult {
    pub has_potential_duplicate: bool,
    pub has_exact_utr_match: bool,
    pub historical_fingerprint_match: bool,
    pub candidates: Vec<DuplicatePaymentCandidate>,
}

pub fn check_attachment_duplicates(
    conn: &Connection,
    bytes: &[u8],
) -> AppResult<Vec<AttachmentDuplicateHit>> {
    let sha = sha256_bytes(bytes);
    let mut hits = Vec::new();
    let mut st = conn.prepare(
        "SELECT id, original_filename, created_at FROM attachments
         WHERE status = 'COMMITTED' AND (sha256 = ?1 OR id IN (
            SELECT attachment_id FROM attachment_upload_fingerprints WHERE original_sha256 = ?1
         ))",
    )?;
    for r in st
        .query_map([&sha], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .flatten()
    {
        hits.push(AttachmentDuplicateHit {
            attachment_id: r.0,
            original_filename: r.1,
            match_kind: "EXACT_SHA256".into(),
            hamming_distance: 0,
            created_at: r.2,
        });
    }
    if hits.is_empty() {
        if let Some(dhash) = compute_image_dhash(bytes) {
            let mut sim_st = conn.prepare(
                "SELECT id, original_filename, dhash, created_at FROM attachments WHERE dhash != '' AND status = 'COMMITTED'",
            )?;
            for r in sim_st
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })?
                .flatten()
            {
                if let Some(dist) = dhash_hamming_distance(&dhash, &r.2) {
                    if dist <= 8 {
                        hits.push(AttachmentDuplicateHit {
                            attachment_id: r.0,
                            original_filename: r.1,
                            match_kind: "SIMILAR_IMAGE".into(),
                            hamming_distance: dist,
                            created_at: r.3,
                        });
                    }
                }
            }
        }
    }
    Ok(hits)
}

pub fn compute_payment_fingerprint(
    customer_id: &str,
    amount_paise: i64,
    tx_date: &str,
    reference_no: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{}|{}|{}|{}",
            customer_id.trim(),
            amount_paise,
            tx_date.trim(),
            reference_no.trim().to_uppercase()
        )
        .as_bytes(),
    );
    hex::encode(hasher.finalize())
}

pub fn find_duplicate_payment_candidates(
    conn: &Connection,
    customer_id: &str,
    amount_paise: i64,
    tx_date: &str,
    reference_no: &str,
    attachment_id: Option<&str>,
) -> AppResult<DuplicatePaymentCheckResult> {
    find_duplicate_payment_candidates_excluding(
        conn,
        customer_id,
        amount_paise,
        tx_date,
        reference_no,
        attachment_id,
        None,
    )
}

pub fn find_duplicate_payment_candidates_excluding(
    conn: &Connection,
    customer_id: &str,
    amount_paise: i64,
    tx_date: &str,
    reference_no: &str,
    attachment_id: Option<&str>,
    exclude_tx_id: Option<&str>,
) -> AppResult<DuplicatePaymentCheckResult> {
    let excl = exclude_tx_id.map(str::trim).filter(|s| !s.is_empty());
    let ref_trimmed = reference_no.trim();
    let mut candidates = Vec::new();
    let mut has_exact_utr_match = false;

    if !ref_trimmed.is_empty() {
        let mut st = conn.prepare(
            "SELECT t.id, t.customer_id, c.name, t.tx_date, t.amount_paise, t.payment_method, t.reference_no
             FROM transactions t INDEXED BY idx_tx_duplicate_reference
             CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
             WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
               AND t.reference_no != '' AND LOWER(t.reference_no) = LOWER(?1)
             LIMIT 6",
        )?;
        for r in st
            .query_map([ref_trimmed], |r| {
                Ok(DuplicatePaymentCandidate {
                    tx_id: r.get(0)?,
                    customer_id: r.get(1)?,
                    customer_name: r.get(2)?,
                    tx_date: r.get(3)?,
                    amount_paise: r.get(4)?,
                    payment_method: r.get(5)?,
                    reference_no: r.get(6)?,
                    match_reason: "Exact UTR / Reference No. match".into(),
                })
            })?
            .flatten()
        {
            if excl == Some(r.tx_id.as_str()) {
                continue;
            }
            has_exact_utr_match = true;
            candidates.push(r);
        }
    }

    let mut st2 = conn.prepare(
        "SELECT t.id, t.customer_id, c.name, t.tx_date, t.amount_paise, t.payment_method, t.reference_no
         FROM transactions t INDEXED BY idx_tx_duplicate_party_date_amount
         CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
         WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
           AND t.customer_id = ?1 AND t.amount_paise = ?2 AND t.tx_date = ?3
         LIMIT 6",
    )?;
    for r in st2
        .query_map(params![customer_id, amount_paise, tx_date], |r| {
            Ok(DuplicatePaymentCandidate {
                tx_id: r.get(0)?,
                customer_id: r.get(1)?,
                customer_name: r.get(2)?,
                tx_date: r.get(3)?,
                amount_paise: r.get(4)?,
                payment_method: r.get(5)?,
                reference_no: r.get(6)?,
                match_reason: "Same party, amount & date".into(),
            })
        })?
        .flatten()
    {
        if excl == Some(r.tx_id.as_str()) {
            continue;
        }
        if !candidates.iter().any(|c| c.tx_id == r.tx_id) {
            candidates.push(r);
        }
    }

    if let Some(aid) = attachment_id.filter(|s| !s.trim().is_empty()) {
        let mut st3 = conn.prepare(
            "WITH receipts(attachment_id) AS MATERIALIZED (
                 SELECT ?1
                 UNION
                 SELECT b.attachment_id
                 FROM attachment_upload_fingerprints a
                 JOIN attachment_upload_fingerprints b USING (original_sha256)
                 WHERE a.attachment_id = ?1
             )
             SELECT t.id, t.customer_id, c.name, t.tx_date, t.amount_paise, t.payment_method, t.reference_no
             FROM receipts r
             CROSS JOIN transactions t INDEXED BY idx_tx_receipt_attachment
                 ON t.receipt_attachment_id = r.attachment_id
             CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
             WHERE t.is_reversed = 0 AND t.receipt_attachment_id IS NOT NULL
             LIMIT 6",
        )?;
        for r in st3
            .query_map([aid], |r| {
                Ok(DuplicatePaymentCandidate {
                    tx_id: r.get(0)?,
                    customer_id: r.get(1)?,
                    customer_name: r.get(2)?,
                    tx_date: r.get(3)?,
                    amount_paise: r.get(4)?,
                    payment_method: r.get(5)?,
                    reference_no: r.get(6)?,
                    match_reason: "Same attachment receipt".into(),
                })
            })?
            .flatten()
        {
            if excl == Some(r.tx_id.as_str()) {
                continue;
            }
            if !candidates.iter().any(|c| c.tx_id == r.tx_id) {
                candidates.push(r);
            }
        }
    }

    let fp = compute_payment_fingerprint(customer_id, amount_paise, tx_date, ref_trimmed);
    let now_str = Utc::now().to_rfc3339();
    let historical_fingerprint_match = has_historical_payment_fingerprint(conn, &fp, &now_str)?;

    Ok(DuplicatePaymentCheckResult {
        has_potential_duplicate: !candidates.is_empty() || historical_fingerprint_match,
        has_exact_utr_match,
        historical_fingerprint_match,
        candidates,
    })
}


pub(crate) fn store_historical_payment_fingerprint(
    conn: &Connection,
    fingerprint: &str,
    tx_date: &str,
    amount_paise: i64,
    created_at: &str,
    expires_at: &str,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO historical_payment_fingerprints
         (id, fingerprint_hash, tx_date, amount_paise, expires_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![uuid::Uuid::new_v4().to_string(), fingerprint, tx_date, amount_paise, expires_at, created_at],
    )?;
    Ok(())
}

pub(crate) fn has_historical_payment_fingerprint(
    conn: &Connection,
    fingerprint: &str,
    now: &str,
) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM historical_payment_fingerprints
         WHERE fingerprint_hash = ?1 AND expires_at >= ?2)",
        params![fingerprint, now],
        |row| row.get(0),
    )?)
}
