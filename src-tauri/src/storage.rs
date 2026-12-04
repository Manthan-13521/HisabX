use crate::db::DbPaths;
use crate::error::{AppError, AppResult};
use crate::models::{AttachmentInfo, AttachmentPreviewResponse};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use image::imageops::FilterType;
use rusqlite::{params, Connection, OptionalExtension};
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

fn generate_thumbnail(bytes: &[u8], thumb_path: &Path) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else {
        return false;
    };
    let thumb = img.resize(360, 360, FilterType::Triangle);
    if let Some(parent) = thumb_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    thumb.save_with_format(thumb_path, image::ImageFormat::Png).is_ok()
}

pub fn store_attachment_bytes(
    conn: &Connection,
    paths: &DbPaths,
    original_filename: &str,
    bytes: &[u8],
) -> AppResult<AttachmentInfo> {
    if bytes.is_empty() {
        return Err(AppError::Validation("Attachment file is empty".into()));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(AppError::Validation(
            "File too large. Maximum allowed size is 10 MB.".into(),
        ));
    }

    let safe_name = sanitize_filename(original_filename)?;
    let (mime_type, ext) = detect_allowed_magic(bytes)?;
    let sha256 = sha256_bytes(bytes);

    // Duplicate detection: reuse existing verified object if present
    let existing: Option<(String, String, String, i64, String, Option<String>, String, String)> = conn
        .query_row(
            "SELECT id, original_filename, mime_type, size_bytes, relative_path, thumbnail_path, status, created_at
             FROM attachments WHERE sha256 = ?1 AND status = 'COMMITTED' LIMIT 1",
            [&sha256],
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
                ))
            },
        )
        .optional()?;

    if let Some((id, orig, mime, size, rel_path, thumb_rel, status, created_at)) = existing {
        let obj_abs = paths.attachments_dir.join(&rel_path);
        if obj_abs.exists() && sha256_file(&obj_abs).ok().as_deref() == Some(sha256.as_str()) {
            let has_thumb = thumb_rel
                .as_ref()
                .map(|t| paths.attachments_dir.join(t).exists())
                .unwrap_or(false);
            return Ok(AttachmentInfo {
                id,
                sha256,
                original_filename: orig,
                mime_type: mime,
                size_bytes: size,
                has_thumbnail: has_thumb,
                status,
                file_exists: true,
                created_at,
            });
        }
    }

    // Two-phase crash-safe staging -> atomic rename
    let stage_name = format!("{}.tmp", uuid::Uuid::new_v4());
    let stage_path = paths.staging_dir.join(&stage_name);
    {
        let mut f = File::create(&stage_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    let prefix = &sha256[..2];
    let rel_path = format!("objects/{}/{}.{}", prefix, sha256, ext);
    let obj_abs = paths.attachments_dir.join(&rel_path);
    if let Some(parent) = obj_abs.parent() {
        fs::create_dir_all(parent)?;
    }

    if !obj_abs.exists() {
        fs::rename(&stage_path, &obj_abs)?;
    } else {
        let _ = fs::remove_file(&stage_path);
    }

    let mut thumb_rel: Option<String> = None;
    if mime_type.starts_with("image/") {
        let t_rel = format!("thumbs/{}/{}.png", prefix, sha256);
        let t_abs = paths.attachments_dir.join(&t_rel);
        if t_abs.exists() || generate_thumbnail(bytes, &t_abs) {
            thumb_rel = Some(t_rel);
        }
    }

    let id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO attachments (
            id, sha256, original_filename, mime_type, size_bytes,
            relative_path, thumbnail_path, status, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'COMMITTED', ?8)",
        params![
            id,
            sha256,
            safe_name,
            mime_type,
            bytes.len() as i64,
            rel_path,
            thumb_rel,
            now
        ],
    )?;

    Ok(AttachmentInfo {
        id,
        sha256,
        original_filename: safe_name,
        mime_type: mime_type.to_string(),
        size_bytes: bytes.len() as i64,
        has_thumbnail: thumb_rel.is_some(),
        status: "COMMITTED".to_string(),
        file_exists: true,
        created_at: now,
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
    store_attachment_bytes(conn, paths, filename, &bytes)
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
        return Err(AppError::NotFound(
            "Attachment file is missing from managed storage".into(),
        ));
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
    Ok(base_dir.join(rel))
}

/// Reconciles staging leftovers, missing blobs, and unreferenced files at startup.
pub fn reconcile_attachments(conn: &Connection, paths: &DbPaths) -> AppResult<Vec<String>> {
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
    let mut stmt = conn.prepare(
        "SELECT id, sha256, original_filename, relative_path FROM attachments WHERE status = 'COMMITTED'",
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

    Ok(warnings)
}
