use crate::db::{verify_db_integrity, verify_foreign_keys, DbPaths};
use crate::error::{AppError, AppResult};
use crate::models::{BackupEntry, PreRestoreEntry};
use crate::storage::sha256_file;
use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

pub const RETENTION_KEEP_COUNT: usize = 3;

// Only the private snapshot connection uses this budget. SQLite allocates
// pages on demand and releases them when the connection closes before hashing.
fn snapshot_cache_kib(bytes: u64, available: u64) -> i64 {
    const GIB: u64 = 1 << 30;
    if bytes >= 2 * GIB && available > 2 * GIB {
        // Leave at least 1.5 GiB for Windows and concurrent work, allowing
        // additional margin for SQLite page headers and allocator overhead.
        ((available - 2 * GIB) / 1024 + 256 * 1024).min(1024 * 1024) as i64
    } else {
        256 * 1024
    }
}

fn snapshot_memory_headroom() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: status is a writable structure with the required size field.
        if unsafe { GlobalMemoryStatusEx(&mut status) } != 0 {
            return status.ullAvailPhys.min(status.ullAvailPageFile);
        }
    }
    0
}

fn validate_safe_rel_path(rel: &str) -> AppResult<&Path> {
    let p = Path::new(rel);
    if rel.trim().is_empty() || p.is_absolute() {
        return Err(AppError::Validation(
            "Invalid attachment path in backup manifest (absolute or empty path)".into(),
        ));
    }
    for comp in p.components() {
        match comp {
            Component::Normal(_) => {}
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::Validation(format!(
                    "Path traversal rejected in backup manifest: {}",
                    rel
                )));
            }
        }
    }
    Ok(p)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupAttachmentEntry {
    pub id: String,
    pub sha256: String,
    pub relative_path: String,
    pub size_bytes: i64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub format_version: u32,
    #[serde(default)]
    pub app_id: String,
    pub backup_id: String,
    pub label: String,
    pub created_at: String,
    pub db_sha256: String,
    pub db_size_bytes: u64,
    #[serde(default)]
    pub cleanup_generation: i64,
    #[serde(deserialize_with = "read_inventory")]
    pub attachments: Vec<BackupAttachmentEntry>,
    #[serde(default = "default_true")]
    pub attachments_included: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizedLocalBackupResult {
    pub new_backup_id: String,
    pub removed_local_backups: usize,
    pub removed_pre_restores: usize,
    pub cleanup_generation: i64,
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> AppResult<()> {
    let meta = fs::symlink_metadata(src)?;
    if crate::db::is_symlink_or_reparse(&meta) {
        return Err(AppError::Validation(format!(
            "Symlinks are not permitted inside backups: {}",
            src.display()
        )));
    }
    crate::db::ensure_real_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let entry_meta = fs::symlink_metadata(&src_path)?;
        if crate::db::is_symlink_or_reparse(&entry_meta) {
            return Err(AppError::Validation(format!(
                "Symlinks are not permitted inside backups: {}",
                src_path.display()
            )));
        }
        let dst_path = dst.join(entry.file_name());
        if entry_meta.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            copy_flushed(&src_path, &dst_path)?;
        }
    }
    sync_directory(dst)
}

fn committed_backup_attachments(conn: &Connection) -> AppResult<Vec<BackupAttachmentEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, sha256, relative_path, size_bytes FROM attachments
         WHERE status = 'COMMITTED' ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(BackupAttachmentEntry {
            id: r.get(0)?,
            sha256: r.get(1)?,
            relative_path: r.get(2)?,
            size_bytes: r.get(3)?,
        })
    })?;
    let entries: Vec<_> = rows.take(MAX_RECEIPTS + 1).collect::<Result<_, _>>()?;
    if entries.len() > MAX_RECEIPTS {
        return Err(AppError::Validation("Backup receipt inventory capacity exceeded".into()));
    }
    Ok(entries)
}

pub fn create_backup(
    conn: &Connection,
    paths: &DbPaths,
    dest_dir_override: Option<&Path>,
    label: &str,
) -> AppResult<BackupEntry> {
    create_backup_with_options(conn, paths, dest_dir_override, label, true)
}

pub fn create_backup_with_options(
    conn: &Connection,
    paths: &DbPaths,
    dest_dir_override: Option<&Path>,
    label: &str,
    include_attachments: bool,
) -> AppResult<BackupEntry> {
    create_backup_with_progress(conn, paths, dest_dir_override, label, include_attachments, &|_| {})
}

pub(crate) fn create_backup_with_progress(
    conn: &Connection,
    paths: &DbPaths,
    dest_dir_override: Option<&Path>,
    label: &str,
    include_attachments: bool,
    phase: &dyn Fn(&'static str),
) -> AppResult<BackupEntry> {
    phase("Checking backup destination");
    let base_dir = dest_dir_override.unwrap_or(&paths.backups_dir);
    crate::db::ensure_real_dir(base_dir)?;

    let attachments_total: u64 = if include_attachments {
        conn.query_row(
            "SELECT COALESCE(SUM(MAX(size_bytes, 0)), 0) FROM attachments WHERE status = 'COMMITTED'",
            [],
            |r| r.get::<_, i64>(0),
        )?
        .max(0) as u64
    } else {
        0
    };
    let needed_bytes = crate::services::housekeeping::estimate_db_with_wal_bytes(&paths.db_path)
        .saturating_add(attachments_total)
        .saturating_add(8 * 1024 * 1024);
    crate::services::housekeeping::ensure_disk_space(base_dir, needed_bytes, "creating backup")?;

    let ts = Utc::now();
    let safe_label: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let base_backup_id = format!("hisab_backup_{}_{}", ts.format("%Y%m%dT%H%M%SZ"), safe_label);
    let mut backup_id = base_backup_id.clone();
    let mut seq = 2usize;
    while base_dir.join(&backup_id).exists() {
        backup_id = format!("{}_{}", base_backup_id, seq);
        seq += 1;
    }
    let temp_dir = base_dir.join(format!(".staging_{}_{}", backup_id, uuid::Uuid::new_v4()));
    let final_dir = base_dir.join(&backup_id);

    crate::db::ensure_real_dir(&temp_dir)?;

    let result = (|| -> AppResult<BackupEntry> {
        let db_dst_path = temp_dir.join("hisab.db");
        let (attachments, cleanup_generation) = {
            let mut dst_conn = Connection::open(&db_dst_path)?;
            {
                phase("Copying database snapshot");
                // Pin the read snapshot for the copy only. Otherwise commits on another
                // connection can restart the online backup before it reaches the last page.
                let snapshot = conn.is_autocommit().then(|| conn.unchecked_transaction()).transpose()?;
                {
                    let source = snapshot.as_deref().unwrap_or(conn);
                    // BEGIN DEFERRED alone does not pin a WAL read view.
                    let pinned = crate::services::data_management::get_cleanup_generation(source)?;
                    let started = std::time::Instant::now();
                    let page_size: u64 = source.pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))?.max(0) as u64;
                    let backup = rusqlite::backup::Backup::new(source, &mut dst_conn)?;
                    // Yield between bounded batches on the private destination. With 4 KiB
                    // pages this copies 4 MiB per step instead of sleeping every 800 KiB.
                    let mut copied = 0;
                    let mut retries = 0;
                    let initial = crate::services::housekeeping::estimate_db_with_wal_bytes(&paths.db_path);
                    loop {
                        use rusqlite::backup::StepResult;
                        let result = backup.step(1024)?;
                        let p = backup.progress();
                        let done = p.pagecount - p.remaining;
                        if done < copied {
                            return Err(AppError::Conflict("Snapshot restarted during backup".into()));
                        }
                        copied = done;
                        if matches!(result, StepResult::Done) { break; }
                        if matches!(result, StepResult::Busy | StepResult::Locked) {
                            retries += 1;
                            if retries > 8 { return Err(AppError::Conflict("Backup locked, retry later".into())); }
                        }
                        if copied % 8192 == 0 {
                            let bytes = crate::services::housekeeping::estimate_db_with_wal_bytes(&paths.db_path);
                            let growth = bytes.saturating_sub(initial);
                            if growth > 1024 * 1024 * 1024 {
                                return Err(AppError::Storage("Snapshot write pressure too high. Retry when idle.".into()));
                            }
                            crate::services::housekeeping::ensure_disk_space(base_dir, snapshot_remaining_bytes(p.remaining, page_size, attachments_total), "copying snapshot")?;
                            tracing::debug!(copied, growth, retries, "Backup progress");
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    tracing::info!(pinned, copied, retries, elapsed_ms = started.elapsed().as_millis() as u64, "Backup snapshot copied");
                }
                if let Some(snapshot) = snapshot {
                    snapshot.commit()?;
                }
            }
            // Publish a standalone snapshot in the journal mode used during recovery.
            // The live connection stays in WAL mode.
            dst_conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
            dst_conn.execute("DELETE FROM auth_sessions", [])?;
            if dst_conn.table_exists(None, "data_cleanup_previews")? {
                dst_conn.execute("DELETE FROM data_cleanup_previews", [])?;
            }
            dst_conn.execute("DELETE FROM attachments WHERE status = 'STAGING'", [])?;
            phase("Checking snapshot integrity");
            let cache_kib = snapshot_cache_kib(
                fs::metadata(&db_dst_path)?.len(),
                snapshot_memory_headroom(),
            );
            dst_conn.pragma_update(None, "cache_size", -cache_kib)?;
            verify_db_integrity(&dst_conn)?;
            phase("Checking snapshot foreign keys");
            if !verify_foreign_keys(&dst_conn)? {
                return Err(AppError::Validation("Snapshot contains broken references".into()));
            }
            let generation = crate::services::data_management::get_cleanup_generation(&dst_conn)?;
            (committed_backup_attachments(&dst_conn)?, generation)
        };

        phase("Computing snapshot checksum");
        let db_size_bytes = fs::metadata(&db_dst_path)?.len();
        let db_sha256 = sha256_file(&db_dst_path)?;

        if include_attachments {
            phase("Copying and verifying attachments");
            let mut copied_paths = std::collections::HashSet::new();
            for att in &attachments {
                let safe_rel = validate_safe_rel_path(&att.relative_path)?;
                let src_file = receipt_path(&paths.attachments_dir, &att.relative_path, false)?;
                let src_meta = fs::symlink_metadata(&src_file).map_err(|e| {
                    AppError::Storage(format!("Cannot back up attachment {}: {e}", att.id))
                })?;
                if src_meta.file_type().is_symlink() || !src_meta.is_file() {
                    return Err(AppError::Storage(format!(
                        "Refusing to back up symlink or non-regular attachment: {}",
                        att.relative_path
                    )));
                }
                let dst_file = temp_dir.join("attachments").join(safe_rel);
                if copied_paths.insert(&att.relative_path) {
                    if let Some(parent) = dst_file.parent() {
                        crate::db::ensure_real_dir(parent)?;
                    }
                    copy_flushed(&src_file, &dst_file)?;
                }
                if sha256_file(&dst_file)? != att.sha256 {
                    return Err(AppError::Storage(format!(
                        "Attachment checksum mismatch during backup copy: {}",
                        att.relative_path
                    )));
                }
            }
        }

        phase("Publishing verified backup");
        let manifest = BackupManifest {
            format_version: 1,
            app_id: "hisab".to_string(),
            backup_id: backup_id.clone(),
            label: safe_label.clone(),
            created_at: ts.to_rfc3339(),
            db_sha256,
            db_size_bytes,
            cleanup_generation,
            attachments,
            attachments_included: include_attachments,
        };
        write_verified_manifest(&temp_dir, &manifest)?;
        sync_directory(&temp_dir)?;

        #[cfg(test)]
        crate::crash_recovery_tests::pause_at("backup-before-publish")?;
        flushed_rename(&temp_dir, &final_dir)?;

        Ok(BackupEntry {
            backup_id,
            path: final_dir.to_string_lossy().to_string(),
            created_at: ts.to_rfc3339(),
            db_size_bytes,
            attachment_count: manifest.attachments.len(),
            manifest_valid: true,
        })
    })();

    if let Err(error) = &result {
        if let Err(cleanup_error) = fs::remove_dir_all(&temp_dir) {
            if cleanup_error.kind() != std::io::ErrorKind::NotFound {
                return Err(AppError::Storage(format!(
                    "{error}. Unpublished backup staging could not be removed: {cleanup_error}"
                )));
            }
        }
    }
    result
}

// Recover the publication-to-SQLite commit gap without writing a second copy.
pub(crate) fn published_daily(conn: &Connection, root: &Path, label: &str) -> AppResult<bool> {
    if !root.try_exists()? { return Ok(false); }
    for item in fs::read_dir(root)? {
        let item = item?;
        let name = item.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("hisab_backup_") || !name.contains(label) { continue; }
        let path = item.path();
        if let Ok(m) = read_manifest(&path) {
            if m.label == label && m.backup_id == name && m.attachments_included
                && verify_backup_candidate_for_retention(&path).is_some() {
                let sealed = Connection::open_with_flags(path.join("hisab.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                if crate::db::get_db_instance_id(&sealed)? == crate::db::get_db_instance_id(conn)? {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

pub fn list_backups(paths: &DbPaths, custom_dir: Option<&Path>) -> AppResult<Vec<BackupEntry>> {
    list_recent_backups(paths, custom_dir, usize::MAX)
}

pub fn list_recent_backups(paths: &DbPaths, custom_dir: Option<&Path>, limit: usize) -> AppResult<Vec<BackupEntry>> {
    let mut dirs_to_scan = vec![paths.backups_dir.clone()];
    if let Some(cd) = custom_dir {
        if !cd.as_os_str().is_empty() && cd != paths.backups_dir {
            dirs_to_scan.push(cd.to_path_buf());
        }
    }

    let mut sortable: Vec<(Option<DateTime<Utc>>, BackupEntry, Option<String>)> = Vec::new();
    for dir in dirs_to_scan {
        if !dir.exists() {
            continue;
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("hisab_backup_") {
                continue;
            }
            if let Ok(manifest) = read_manifest(&path) {
                    let parsed_dt = DateTime::parse_from_rfc3339(&manifest.created_at)
                        .ok()
                        .map(|dt| dt.with_timezone(&Utc));
                    sortable.push((
                        parsed_dt,
                        BackupEntry {
                            backup_id: manifest.backup_id,
                            path: path.to_string_lossy().to_string(),
                            created_at: manifest.created_at,
                            db_size_bytes: manifest.db_size_bytes,
                            attachment_count: manifest.attachments.len(),
                            manifest_valid: false,
                        },
                        Some(manifest.db_sha256),
                    ));
            } else {
                let modified = DateTime::<Utc>::from(meta.modified()?);
                sortable.push((Some(modified), BackupEntry {
                    backup_id: name, path: path.to_string_lossy().into_owned(),
                    created_at: modified.to_rfc3339(), db_size_bytes: 0,
                    attachment_count: 0, manifest_valid: false,
                }, None));
            }
        }
    }
    sortable.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.created_at.cmp(&a.1.created_at))
            .then_with(|| b.1.backup_id.cmp(&a.1.backup_id))
    });
    Ok(sortable.into_iter().take(limit).map(|(_, mut entry, expected)| {
        let db = Path::new(&entry.path).join("hisab.db");
        entry.manifest_valid = expected.is_some_and(|hash| regular_file(&db).is_ok()
            && sha256_file(&db).is_ok_and(|actual| actual == hash));
        entry
    }).collect())
}

fn parse_pre_restore_order_key(
    name: &str,
    meta: &fs::Metadata,
) -> (DateTime<Utc>, SystemTime, String) {
    let parsed_ts = name
        .strip_prefix("pre_restore_")
        .and_then(|rest| rest.split('_').next())
        .and_then(|ts_part| {
            NaiveDateTime::parse_from_str(ts_part, "%Y%m%dT%H%M%S%.fZ")
                .or_else(|_| NaiveDateTime::parse_from_str(ts_part, "%Y%m%dT%H%M%SZ"))
                .ok()
        })
        .map(|ndt| ndt.and_utc())
        .or_else(|| meta.modified().ok().map(DateTime::<Utc>::from))
        .unwrap_or_else(|| DateTime::<Utc>::UNIX_EPOCH);
    let mod_time = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    (parsed_ts, mod_time, name.to_string())
}

pub fn list_pre_restores(paths: &DbPaths) -> AppResult<Vec<PreRestoreEntry>> {
    if !paths.backups_dir.exists() {
        return Ok(Vec::new());
    }
    let mut sortable = Vec::new();
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("pre_restore_") {
            continue;
        }
        let order_key = parse_pre_restore_order_key(&name, &meta);
        let created_at = order_key.0.to_rfc3339();
        let db_file = path.join("hisab.db");
        let (valid, db_size_bytes) = match fs::symlink_metadata(&db_file) {
            Ok(m) if m.is_file() && !m.file_type().is_symlink() => (true, m.len()),
            _ => (false, 0),
        };
        let has_objects = fs::symlink_metadata(path.join("objects"))
            .map(|m| m.is_dir() && !m.file_type().is_symlink())
            .unwrap_or(false);
        sortable.push((
            order_key,
            PreRestoreEntry {
                snapshot_id: name,
                path: path.to_string_lossy().to_string(),
                created_at,
                db_size_bytes,
                has_objects,
                valid,
            },
        ));
    }
    sortable.sort_by(|a, b| {
        b.0 .0
            .cmp(&a.0 .0)
            .then_with(|| b.0 .1.cmp(&a.0 .1))
            .then_with(|| b.0 .2.cmp(&a.0 .2))
    });
    Ok(sortable.into_iter().map(|(_, entry)| entry).collect())
}

/// Converts an existing `pre_restore_*` snapshot inside `paths.backups_dir` into a
/// verified single-file backup directory inside `stage_dir` so it can go through
/// the exact atomic restore & recovery pipeline.
pub fn stage_pre_restore_backup(
    paths: &DbPaths,
    snapshot_dir: &Path,
    stage_dir: &Path,
) -> AppResult<PathBuf> {
    let canonical_backups = fs::canonicalize(&paths.backups_dir)?;
    let canonical_snap = fs::canonicalize(snapshot_dir)
        .map_err(|_| AppError::Validation("Selected pre-restore snapshot does not exist".into()))?;
    if !canonical_snap.starts_with(&canonical_backups) || canonical_snap == canonical_backups {
        return Err(AppError::Validation(
            "Pre-restore snapshot must reside inside Hisab backups directory".into(),
        ));
    }
    let snap_name = canonical_snap
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if !snap_name.starts_with("pre_restore_") {
        return Err(AppError::Validation("Selected folder is not a pre-restore snapshot".into()));
    }
    regular_directory(&canonical_snap)?;

    let raw_dir = stage_dir.join("raw");
    let verified_dir = stage_dir.join("verified");
    let attachments_dir = verified_dir.join("attachments");
    crate::db::ensure_real_dir(&raw_dir)?;
    crate::db::ensure_real_dir(&attachments_dir)?;

    let mut copied_any_db = false;
    for sidecar in ["hisab.db", "hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
        let src = canonical_snap.join(sidecar);
        if src.try_exists()? {
            copy_flushed(&src, &raw_dir.join(sidecar))?;
            if sidecar == "hisab.db" {
                copied_any_db = true;
            }
        }
    }
    if !copied_any_db {
        return Err(AppError::Validation("Pre-restore snapshot is missing hisab.db".into()));
    }

    let verified_db = verified_dir.join("hisab.db");
    let (attachments, cleanup_generation) = {
        let raw_conn = Connection::open(raw_dir.join("hisab.db"))?;
        raw_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA foreign_keys = ON;")?;
        let mut dst_conn = Connection::open(&verified_db)?;
        {
            let backup = rusqlite::backup::Backup::new(&raw_conn, &mut dst_conn)?;
            backup.run_to_completion(200, std::time::Duration::from_millis(2), None)?;
        }
        verify_db_integrity(&dst_conn)?;
        if !verify_foreign_keys(&dst_conn)? {
            return Err(AppError::Validation(
                "Pre-restore snapshot failed foreign-key integrity check".into(),
            ));
        }
        // Only snapshots predating migration 005 lack the generation by design.
        let version: i64 = dst_conn.query_row(
            "SELECT MAX(version) FROM schema_migrations", [], |row| row.get(0),
        )?;
        let generation = if (1..5).contains(&version) {
            0
        } else {
            crate::services::data_management::get_cleanup_generation(&dst_conn)?
        };
        (committed_backup_attachments(&dst_conn)?, generation)
    };

    let db_size_bytes = regular_file(&verified_db)?.len();
    let db_sha256 = sha256_file(&verified_db)?;

    for att in &attachments {
        let safe_rel = validate_safe_rel_path(&att.relative_path)?;
        let src_file = canonical_snap.join(safe_rel);
        let dst_file = verified_dir.join("attachments").join(safe_rel);
        if let Some(parent) = dst_file.parent() {
            crate::db::ensure_real_dir(parent)?;
        }
        if !dst_file.try_exists()? {
            copy_flushed(&src_file, &dst_file)?;
        }
        check_receipt(&dst_file, att)?;
    }

    let manifest = BackupManifest {
        format_version: 1,
        app_id: "hisab".to_string(),
        backup_id: snap_name,
        label: "pre_restore".to_string(),
        created_at: Utc::now().to_rfc3339(),
        db_sha256,
        db_size_bytes,
        cleanup_generation,
        attachments,
        attachments_included: true,
    };
    write_verified_manifest(&verified_dir, &manifest)?;
    Ok(verified_dir)
}

pub fn has_active_restore_work(paths: &DbPaths) -> AppResult<bool> {
    if restore_pending(&paths.data_dir)? {
        return Ok(true);
    }
    if paths.data_dir.join(INSTALL).try_exists()? {
        return Ok(true);
    }
    if paths.data_dir.exists() {
        for entry in fs::read_dir(&paths.data_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".hisab-restore-preparing-")
                || name.starts_with(".hisab-restore-complete-")
            {
                return Ok(true);
            }
        }
    }
    if paths.backups_dir.exists() {
        for entry in fs::read_dir(&paths.backups_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".hisab-pre-restore-stage-") {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn validate_managed_backups_root(paths: &DbPaths) -> AppResult<Option<PathBuf>> {
    match fs::symlink_metadata(&paths.backups_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(AppError::Validation(
                    "Refusing retention cleanup: managed backups directory is a symlink or not a directory".into(),
                ));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    }
    Ok(Some(fs::canonicalize(&paths.backups_dir)?))
}

fn safe_remove_managed_dir(
    canonical_backups_root: &Path,
    candidate_dir: &Path,
    required_prefix: &str,
) -> bool {
    let meta = match fs::symlink_metadata(candidate_dir) {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!(
                "Skipping retention cleanup for {}: {}",
                candidate_dir.display(),
                e
            );
            return false;
        }
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        tracing::warn!(
            "Refusing to delete symlink or non-directory during backup retention: {}",
            candidate_dir.display()
        );
        return false;
    }
    let Some(name) = candidate_dir.file_name().map(|n| n.to_string_lossy()) else {
        return false;
    };
    if !name.starts_with(required_prefix) {
        return false;
    }
    let canonical_target = match fs::canonicalize(candidate_dir) {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(
                "Failed to canonicalize backup folder {}: {}",
                candidate_dir.display(),
                e
            );
            return false;
        }
    };
    if canonical_target.parent() != Some(canonical_backups_root)
        || !canonical_target.starts_with(canonical_backups_root)
    {
        tracing::warn!(
            "Refusing to delete directory outside managed backups root: {}",
            canonical_target.display()
        );
        return false;
    }
    match fs::remove_dir_all(&canonical_target) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(
                "Failed to remove excess backup folder {}: {}",
                canonical_target.display(),
                e
            );
            false
        }
    }
}

fn verify_backup_candidate_for_retention(path: &Path) -> Option<(DateTime<Utc>, String, PathBuf)> {
    let manifest = read_manifest(path).ok()?;
    let created_at = DateTime::parse_from_rfc3339(&manifest.created_at).ok()?.with_timezone(&Utc);
    // Published regular backups are sealed after creation verifies SQLite.
    // Check the sealed bytes here without opening the snapshot in WAL mode.
    let db = path.join("hisab.db");
    if regular_file(&db).ok()?.len() != manifest.db_size_bytes || sha256_file(&db).ok()? != manifest.db_sha256 {
        return None;
    }
    for name in ["hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
        if path.join(name).try_exists().unwrap_or(true) {
            return None;
        }
    }
    let attachments = path.join("attachments");
    for entry in &manifest.attachments {
        let receipt = receipt_path(&attachments, &entry.relative_path, false).ok()?;
        check_receipt(&receipt, entry).ok()?;
    }
    Some((created_at, manifest.backup_id, path.to_path_buf()))
}

fn verify_pre_restore_candidate(path: &Path) -> AppResult<()> {
    regular_directory(path)?;
    let db = path.join("hisab.db");
    regular_file(&db)?;
    for sidecar in ["hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
        let sidecar = path.join(sidecar);
        match fs::symlink_metadata(&sidecar) {
            Ok(_) => { regular_file(&sidecar)?; }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    verify_db_integrity(&conn)?;
    if !verify_foreign_keys(&conn)? {
        return Err(AppError::Validation("Pre-restore snapshot failed foreign-key integrity check".into()));
    }
    for entry in committed_backup_attachments(&conn)? {
        let receipt = receipt_path(path, &entry.relative_path, false)?;
        check_receipt(&receipt, &entry)?;
    }
    Ok(())
}

/// Strictly retains the latest 3 integrity-verified regular backups (`hisab_backup_*`)
/// inside Hisab's managed `backups_dir`. Never deletes unrelated directories, external
/// exports, or anything while a restore is pending/active.
pub fn apply_backup_retention(paths: &DbPaths) -> AppResult<usize> {
    if has_active_restore_work(paths)? {
        return Ok(0);
    }
    let Some(canonical_root) = validate_managed_backups_root(paths)? else {
        return Ok(0);
    };

    let mut verified_candidates = Vec::new();
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let p = entry.path();
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("hisab_backup_") {
            continue;
        }
        if let Some(verified) = verify_backup_candidate_for_retention(&p) {
            verified_candidates.push(verified);
        }
    }

    verified_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut removed = 0;
    for (_, _, p) in verified_candidates.into_iter().skip(RETENTION_KEEP_COUNT) {
        if safe_remove_managed_dir(&canonical_root, &p, "hisab_backup_") {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Strictly retains the latest 3 valid pre-restore snapshots (`pre_restore_*`) inside
/// Hisab's managed `backups_dir`. Never runs while a restore is pending/active.
pub fn apply_pre_restore_retention(paths: &DbPaths) -> AppResult<usize> {
    if has_active_restore_work(paths)? {
        return Ok(0);
    }
    let Some(canonical_root) = validate_managed_backups_root(paths)? else {
        return Ok(0);
    };

    let mut candidates = Vec::new();
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let p = entry.path();
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("pre_restore_") {
            continue;
        }
        // A partially written snapshot must not evict a verified generation.
        if verify_pre_restore_candidate(&p).is_err() {
            continue;
        }
        let order_key = parse_pre_restore_order_key(&name, &meta);
        candidates.push((order_key, p));
    }

    candidates.sort_by(|a, b| {
        b.0 .0
            .cmp(&a.0 .0)
            .then_with(|| b.0 .1.cmp(&a.0 .1))
            .then_with(|| b.0 .2.cmp(&a.0 .2))
    });
    let mut removed = 0;
    for (_, p) in candidates.into_iter().skip(RETENTION_KEEP_COUNT) {
        if safe_remove_managed_dir(&canonical_root, &p, "pre_restore_") {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Enforces the final combined local retention policy: latest 3 completed local backup
/// generations (`hisab_backup_*` + `pre_restore_*` combined) in Hisab's managed backups folder.
/// Never runs while a restore is pending/active.
pub fn enforce_managed_retention(paths: &DbPaths) -> AppResult<(usize, usize)> {
    if has_active_restore_work(paths)? {
        return Ok((0, 0));
    }
    let Some(canonical_root) = validate_managed_backups_root(paths)? else {
        return Ok((0, 0));
    };

    #[derive(Clone)]
    struct CombinedEntry {
        ts: DateTime<Utc>,
        mod_time: SystemTime,
        name: String,
        path: PathBuf,
        is_pre_restore: bool,
    }

    let mut candidates = Vec::new();
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("hisab_backup_") && !name.starts_with("pre_restore_") {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if meta.is_dir() && !meta.file_type().is_symlink() {
                candidates.push((name, path, meta));
            }
        }
    }
    // Nothing can be pruned below the retention limit. Verification is mandatory
    // before eviction, without reading gigabytes when there is no eviction to do.
    if candidates.len() <= RETENTION_KEEP_COUNT {
        return Ok((0, 0));
    }

    let mut combined = Vec::new();
    for (name, p, meta) in candidates {
        if name.starts_with("hisab_backup_") {
            if let Some((dt, _, vp)) = verify_backup_candidate_for_retention(&p) {
                let mt = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                combined.push(CombinedEntry {
                    ts: dt,
                    mod_time: mt,
                    name,
                    path: vp,
                    is_pre_restore: false,
                });
            }
        } else if name.starts_with("pre_restore_") {
            if verify_pre_restore_candidate(&p).is_ok() {
                let (dt, mt, nm) = parse_pre_restore_order_key(&name, &meta);
                combined.push(CombinedEntry {
                    ts: dt,
                    mod_time: mt,
                    name: nm,
                    path: p,
                    is_pre_restore: true,
                });
            }
        }
    }

    combined.sort_by(|a, b| {
        b.ts.cmp(&a.ts)
            .then_with(|| b.mod_time.cmp(&a.mod_time))
            .then_with(|| b.name.cmp(&a.name))
    });

    let mut backups_removed = 0usize;
    let mut pre_restores_removed = 0usize;
    for item in combined.into_iter().skip(RETENTION_KEEP_COUNT) {
        let prefix = if item.is_pre_restore {
            "pre_restore_"
        } else {
            "hisab_backup_"
        };
        if safe_remove_managed_dir(&canonical_root, &item.path, prefix) {
            if item.is_pre_restore {
                pre_restores_removed += 1;
            } else {
                backups_removed += 1;
            }
        }
    }
    Ok((backups_removed, pre_restores_removed))
}

/// Safely removes orphaned `.staging_*` backup folders left inside Hisab's managed
/// `backups_dir` after a crash or forced termination. Must only be called when
/// no active backup or restore process holds the dataset.
pub fn cleanup_orphaned_staging_dirs(paths: &DbPaths) -> AppResult<usize> {
    if has_active_restore_work(paths)? {
        return Ok(0);
    }
    let Some(canonical_root) = validate_managed_backups_root(paths)? else {
        return Ok(0);
    };

    let mut removed = 0;
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let p = entry.path();
        let meta = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(".staging_") {
            continue;
        }
        if safe_remove_managed_dir(&canonical_root, &p, ".staging_") {
            removed += 1;
        } else {
            return Err(AppError::Storage("Could not remove abandoned backup staging".into()));
        }
    }
    Ok(removed)
}

const PENDING: &str = ".hisab-restore-pending";
const INSTALL: &str = ".hisab-restore-install";
const MANIFEST_LIMIT: u64 = 128 * 1024 * 1024;
const MAX_RECEIPTS: usize = 100_000;

fn read_inventory<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<BackupAttachmentEntry>, D::Error> {
    struct Inventory;
    impl<'de> serde::de::Visitor<'de> for Inventory {
        type Value = Vec<BackupAttachmentEntry>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("bounded receipt inventory") }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut entries = Vec::new();
            while let Some(entry) = seq.next_element::<BackupAttachmentEntry>()? {
                if entries.len() >= MAX_RECEIPTS || entry.size_bytes < 0 || entry.relative_path.len() > 4096 {
                    return Err(serde::de::Error::custom("Invalid or excessive receipt inventory"));
                }
                entries.push(entry);
            }
            Ok(entries)
        }
    }
    d.deserialize_seq(Inventory)
}

pub(crate) fn restore_pending(root: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(root.join(PENDING)) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

pub(crate) fn require_no_pending_restore(root: &Path) -> AppResult<()> {
    if restore_pending(root)? {
        return Err(AppError::PreconditionFailed(
            "Hisab restore recovery is pending. Start Hisab desktop to recover the dataset.".into(),
        ));
    }
    Ok(())
}

pub(crate) fn cleanup_finished_restores(root: &Path) -> AppResult<()> {
    require_no_pending_restore(root)?;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let scratch = [".hisab-restore-preparing-", ".hisab-restore-complete-"]
            .into_iter()
            .find_map(|prefix| name.strip_prefix(prefix))
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
        let preparing = name.strip_prefix(".hisab-restore-preparing-")
            .is_some_and(|id| id.len() == 6 && id.bytes().all(|b| b.is_ascii_alphanumeric()));
        if (name == INSTALL || scratch || preparing) && entry.file_type()?.is_dir()
            && !crate::db::is_symlink_or_reparse(&fs::symlink_metadata(entry.path())?) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

fn regular_file(path: &Path) -> AppResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(AppError::Validation(format!("Expected a regular file: {}", path.display())));
    }
    Ok(meta)
}

fn regular_directory(path: &Path) -> AppResult<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(AppError::Storage(format!("Expected a regular directory: {}", path.display())));
    }
    Ok(())
}

fn write_verified_manifest(root: &Path, manifest: &BackupManifest) -> AppResult<()> {
    let manifest_path = root.join("manifest.json");
    let manifest_file = File::create_new(&manifest_path)?;
    let mut buffered = std::io::BufWriter::new(&manifest_file);
    serde_json::to_writer(&mut buffered, manifest)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    std::io::Write::flush(&mut buffered)?;
    drop(buffered);
    manifest_file.sync_all()?;
    drop(manifest_file);
    if &read_manifest(root)? != manifest {
        return Err(AppError::Validation("Snapshot manifest did not round-trip".into()));
    }
    Ok(())
}

fn read_manifest(root: &Path) -> AppResult<BackupManifest> {
    regular_directory(root)?;
    let manifest = root.join("manifest.json");
    if regular_file(&manifest)?.len() > MANIFEST_LIMIT {
        return Err(AppError::Validation("Backup manifest.json exceeds maximum allowed size (128 MiB)".into()));
    }
    let mut data: BackupManifest = serde_json::from_reader(std::io::BufReader::new(File::open(&manifest)?))
        .map_err(|err| AppError::Validation(format!("Invalid backup manifest.json: {err}")))?;
    if data.format_version != 1 {
        return Err(AppError::Validation("Unsupported backup manifest format".into()));
    }
    if data.app_id != "hisab" {
        return Err(AppError::Validation(
            "Selected backup does not belong to Hisab (cross-application backups are rejected)".into(),
        ));
    }
    data.attachments.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    if data.cleanup_generation < 0 || data.attachments.windows(2).any(|p| p[0].id == p[1].id) {
        return Err(AppError::Validation("Invalid generation or duplicate attachment ID".into()));
    }
    Ok(data)
}

fn sync_directory(dir: &Path) -> AppResult<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn flushed_rename(from: &Path, to: &Path) -> AppResult<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
        let wide = |path: &Path| -> AppResult<Vec<u16>> {
            let base = fs::canonicalize(path.parent().ok_or_else(|| AppError::Storage("Restore path has no parent".into()))?)?;
            let name = path.file_name().ok_or_else(|| AppError::Storage("Restore path has no filename".into()))?;
            Ok(base.join(name).as_os_str().encode_wide().chain(Some(0)).collect())
        };
        let from_wide = wide(from)?;
        let to_wide = wide(to)?;
        // The buffers are NUL-terminated. Omitting COPY_ALLOWED requires a same-volume rename.
        if unsafe { MoveFileExW(from_wide.as_ptr(), to_wide.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(AppError::Storage(format!(
                "Could not move restore path {} to {}: {}",
                from.display(),
                to.display(),
                std::io::Error::last_os_error()
            )));
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)?;
        sync_directory(to.parent().expect("restore path has parent"))?;
        if from.parent() != to.parent() {
            sync_directory(from.parent().expect("restore path has parent"))?;
        }
    }
    Ok(())
}

fn copy_flushed(src: &Path, dest: &Path) -> AppResult<()> {
    regular_file(src)?;
    let mut source = File::open(src)?;
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(dest)?;
    std::io::copy(&mut source, &mut output)?;
    output.sync_all()?;
    sync_directory(dest.parent().expect("restore path has parent"))
}

fn receipt_path(root: &Path, relative: &str, create_parents: bool) -> AppResult<PathBuf> {
    let rel = validate_safe_rel_path(relative)?;
    if !rel.starts_with("objects") || rel.components().count() < 2 {
        return Err(AppError::Validation("Backup receipt is outside the object store".into()));
    }
    let resolved = crate::storage::safe_resolve_within(root, relative)?;
    regular_directory(root)?;
    let mut dir = root.to_path_buf();
    for comp in rel.parent().expect("receipt path has parent").components() {
        dir.push(comp);
        if create_parents {
            match fs::create_dir(&dir) {
                Ok(()) => sync_directory(dir.parent().expect("receipt path has parent"))?,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(err) => return Err(err.into()),
            }
        }
        regular_directory(&dir)?;
    }
    Ok(resolved)
}

fn check_receipt(path: &Path, attachment: &BackupAttachmentEntry) -> AppResult<()> {
    if regular_file(path)?.len() != u64::try_from(attachment.size_bytes).unwrap_or(u64::MAX)
        || sha256_file(path)? != attachment.sha256
    {
        return Err(AppError::Validation(format!("Backup attachment checksum or size mismatch: {}", attachment.relative_path)));
    }
    Ok(())
}

fn verify_snapshot_bytes(db: &Path, manifest: &BackupManifest) -> AppResult<()> {
    if regular_file(db)?.len() != manifest.db_size_bytes || sha256_file(db)? != manifest.db_sha256 {
        return Err(AppError::Validation("Backup database checksum verification failed".into()));
    }
    // The published snapshot has no SQLite sidecars. Refuse an unexpected sidecar instead
    // of allowing SQLite to apply it to the verified main file.
    for sidecar in ["hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
        if db.with_file_name(sidecar).try_exists()? {
            return Err(AppError::Validation("Unexpected sidecar in the restore snapshot".into()));
        }
    }
    Ok(())
}

fn verify_snapshot_rows(conn: &Connection, manifest: &BackupManifest, phase: &dyn Fn(&'static str)) -> AppResult<()> {
    phase("Checking SQLite integrity");
    let cache_kib = snapshot_cache_kib(manifest.db_size_bytes, snapshot_memory_headroom());
    conn.pragma_update(None, "cache_size", -cache_kib)?;
    verify_db_integrity(conn)?;
    phase("Checking foreign keys");
    if !verify_foreign_keys(conn)? {
        return Err(AppError::Validation("Backup failed foreign-key integrity check".into()));
    }
    if committed_backup_attachments(conn)? != manifest.attachments {
        return Err(AppError::Validation("Backup manifest does not match the database attachment records".into()));
    }
    Ok(())
}

fn preserve_original(paths: &DbPaths) -> AppResult<PathBuf> {
    match fs::symlink_metadata(&paths.objects_dir) {
        Ok(meta) if !meta.is_dir() => return Err(AppError::Storage("Active attachment storage is not a regular directory".into())),
        Ok(_) => (),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    let pre = paths.backups_dir.join(format!(
        "pre_restore_{}_{}",
        Utc::now().format("%Y%m%dT%H%M%S%.fZ"),
        uuid::Uuid::new_v4(),
    ));
    fs::create_dir(&pre)?;
    for name in ["hisab.db", "hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
        let file = paths.db_dir.join(name);
        if file.try_exists()? {
            copy_flushed(&file, &pre.join(name))?;
        }
    }
    if paths.objects_dir.try_exists()? {
        copy_dir_recursive(&paths.objects_dir, &pre.join("objects"))?;
    }
    sync_directory(&pre)?;
    sync_directory(&paths.backups_dir)?;
    Ok(pre)
}

pub fn validate_and_restore_backup(paths: &DbPaths, folder: &Path) -> AppResult<PathBuf> {
    let phase = &|_| {};
    let staged = prepare_restore(paths, folder, None, phase)?;
    publish_restore(paths, staged, None, phase)
}

pub(crate) struct StagedRestore {
    directory: tempfile::TempDir,
    manifest: BackupManifest,
    incoming_bytes: u64,
}

pub(crate) fn prepare_restore(
    paths: &DbPaths,
    folder: &Path,
    cloud_business_id: Option<&str>,
    phase: &dyn Fn(&'static str),
) -> AppResult<StagedRestore> {
    phase("Checking restore manifest and free space");
    require_no_pending_restore(&paths.data_dir)?;
    let folder_meta = fs::symlink_metadata(folder)
        .map_err(|_| AppError::Validation("Selected backup folder does not exist".into()))?;
    if !folder_meta.is_dir() {
        return Err(AppError::Validation(
            "Selected backup folder must be a regular directory (symlinks rejected)".into(),
        ));
    }
    let mut manifest = read_manifest(folder)?;
    let restore_att_bytes: u64 = if manifest.attachments_included {
        manifest.attachments.iter().try_fold(0u64, |n,a| n.checked_add(a.size_bytes as u64))
            .ok_or_else(|| AppError::Validation("Attachment sizes overflow".into()))?
    } else {
        0
    };
    let incoming_total = manifest.db_size_bytes.saturating_add(restore_att_bytes);
    let current_db_total = crate::services::housekeeping::estimate_db_with_wal_bytes(&paths.db_path);
    // Only the private cloud extraction is consumed. Local backup folders stay immutable.
    let move_extraction = cloud_business_id.is_some();
    let staging_bytes = if move_extraction { restore_att_bytes } else { incoming_total };
    let needed_restore_bytes = incoming_total
        .saturating_add(staging_bytes)
        .saturating_add(crate::services::housekeeping::dir_size_bytes(&paths.objects_dir))
        .saturating_add(current_db_total)
        .saturating_add(16 * 1024 * 1024);
    crate::services::housekeeping::ensure_disk_space(
        &paths.data_dir,
        needed_restore_bytes,
        "restoring backup",
    )?;
    let directory = tempfile::Builder::new()
        .prefix(".hisab-restore-preparing-")
        .tempdir_in(&paths.data_dir)?;
    let preparing = directory.path();
    {
        let db = preparing.join("hisab.db");
        phase("Staging the incoming database");
        let source = folder.join("hisab.db");
        if move_extraction {
            regular_file(&source)?;
            File::options().write(true).open(&source)?.sync_all()?;
            flushed_rename(&source, &db)?;
        } else {
            copy_flushed(&source, &db)?;
        }
        phase("Verifying incoming checksum");
        verify_snapshot_bytes(&db, &manifest)?;
        {
            let mut conn = Connection::open(&db)?;
            let journal: String = conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
            conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
            // Older backups carry a WAL header. Bind the upcoming full checks to
            // the normalized image, after authenticating the original above.
            if journal.eq_ignore_ascii_case("wal") {
                phase("Checksumming normalized recovery snapshot");
                manifest.db_sha256 = sha256_file(&db)?;
            }
            verify_snapshot_rows(&conn, &manifest, phase)?;
            if let Some(business_id) = cloud_business_id {
                use crate::services::data_management::get_cleanup_generation;
                if crate::db::get_db_instance_id(&conn)? != business_id
                    || get_cleanup_generation(&conn)? != manifest.cleanup_generation
                {
                    return Err(AppError::Validation(
                        "Cloud backup database does not match its business or cleanup generation".into(),
                    ));
                }
            }
            phase("Checking schema and applying migrations");
            let version = crate::db::run_migrations(&mut conn, &db, &paths.backups_dir)?;
            if version != crate::db::SCHEMA_VERSION {
                return Err(AppError::Validation("Backup schema is newer than this Hisab release".into()));
            }
            // Restoring a snapshot must require a fresh sign-in, including for legacy backups.
            // SQLite's unconditional DELETE can rewrite an empty table's header.
            conn.execute_batch("DELETE FROM auth_sessions WHERE 1; DELETE FROM data_cleanup_previews WHERE 1;")?;
        }
        File::options().write(true).open(&db)?.sync_all()?;
        phase("Sealing the recovery snapshot");
        manifest.db_size_bytes = regular_file(&db)?.len();
        let digest = sha256_file(&db)?;
        // Session cleanup and migrations may change pages. Revalidate any changed image.
        if digest != manifest.db_sha256 {
            manifest.db_sha256 = digest;
            let sealed = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            verify_snapshot_rows(&sealed, &manifest, phase)?;
        }
        if manifest.attachments_included {
            let attachments = preparing.join("attachments");
            fs::create_dir(&attachments)?;
            for att in &manifest.attachments {
                let src = receipt_path(&folder.join("attachments"), &att.relative_path, false)?;
                let dest = receipt_path(&attachments, &att.relative_path, true)?;
                if !dest.try_exists()? {
                    copy_flushed(&src, &dest)?;
                }
                check_receipt(&dest, att)?;
            }
        }
        let file = File::create_new(preparing.join("manifest.json"))?;
        serde_json::to_writer(&file, &manifest).map_err(|err| AppError::Storage(err.to_string()))?;
        if file.metadata()?.len() > MANIFEST_LIMIT {
            return Err(AppError::Storage("Restore manifest exceeds the supported size".into()));
        }
        file.sync_all()?;
        // Close the manifest handle before renaming its parent directory on Windows.
        drop(file);
        sync_directory(preparing)?;
    }
    Ok(StagedRestore { directory, manifest, incoming_bytes: incoming_total })
}

pub(crate) fn publish_restore(
    paths: &DbPaths,
    staged: StagedRestore,
    cloud_source: Option<(&str, bool)>,
    phase: &dyn Fn(&'static str),
) -> AppResult<PathBuf> {
    let _exclusive = crate::dataset_lock::DatasetLock::exclusive(&paths.data_dir)?;
    require_no_pending_restore(&paths.data_dir)?;
    if let Some((business_id, true)) = cloud_source {
        let active = Connection::open_with_flags(
            &paths.db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        if crate::db::get_db_instance_id(&active)? == business_id
            && crate::services::data_management::get_cleanup_generation(&active)? > staged.manifest.cleanup_generation
        {
            return Err(AppError::Conflict(
                "This cloud backup predates a permanent cleanup on this installation. Select a newer backup.".into(),
            ));
        }
    }
    let current_bytes = crate::services::housekeeping::estimate_db_with_wal_bytes(&paths.db_path);
    let needed = staged.incoming_bytes.max(staged.manifest.db_size_bytes)
        .saturating_add(current_bytes).saturating_add(16 * 1024 * 1024);
    crate::services::housekeeping::ensure_disk_space(&paths.data_dir, needed, "publishing restore")?;
    if read_manifest(staged.directory.path())? != staged.manifest {
        return Err(AppError::Validation("Restore manifest changed during preparation".into()));
    }
    verify_snapshot_bytes(&staged.directory.path().join("hisab.db"), &staged.manifest)?;
    phase("Preserving the current workspace");
    let pre = preserve_original(paths)?;
    restore_transition("before-publish");
    flushed_rename(staged.directory.path(), &paths.data_dir.join(PENDING))?;
    restore_transition("after-publish");
    recover_pending_restore_with_progress(paths, Some(&staged.manifest), phase)?;
    Ok(pre)
}

/// Replay never consumes the published snapshot. The desktop holds the exclusive dataset lock.
pub(crate) fn recover_pending_restore(paths: &DbPaths) -> AppResult<()> {
    recover_pending_restore_with_progress(paths, None, &|_| {})
}

fn recover_pending_restore_with_progress(
    paths: &DbPaths,
    verified: Option<&BackupManifest>,
    phase: &dyn Fn(&'static str),
) -> AppResult<()> {
    if !restore_pending(&paths.data_dir)? {
        return Ok(());
    }
    let pending = paths.data_dir.join(PENDING);
    let recovery = (|| {
        let manifest = read_manifest(&pending)?;
        let db = pending.join("hisab.db");
        phase("Verifying the published recovery snapshot");
        verify_snapshot_bytes(&db, &manifest)?;
        // Only the current process can attest to the previously checked bytes.
        // After a crash the durable manifest alone is never a verification token.
        if let Some(seal) = verified {
            if seal != &manifest {
                return Err(AppError::Validation("Published restore manifest changed".into()));
            }
        } else {
            let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            verify_snapshot_rows(&conn, &manifest, phase)?;
        }
        if manifest.attachments_included {
            let attachments = pending.join("attachments");
            for att in &manifest.attachments {
                check_receipt(&receipt_path(&attachments, &att.relative_path, false)?, att)?;
            }
        }
        restore_transition("after-recovery-validation");

        phase("Installing the restored database and attachments");
        let install = paths.data_dir.join(INSTALL);
        if install.try_exists()? {
            regular_directory(&install)?;
            fs::remove_dir_all(&install)?;
        }
        fs::create_dir(&install)?;
        let new_db = install.join("hisab.db");
        copy_flushed(&db, &new_db)?;
        phase("Checking installation copy before replacement");
        verify_snapshot_bytes(&new_db, &manifest)?;
        restore_transition("after-staging-database");
        if manifest.attachments_included {
            let attachments = pending.join("attachments");
            for (index, att) in manifest.attachments.iter().enumerate() {
                let destination = receipt_path(&paths.attachments_dir, &att.relative_path, true)?;
                if destination.try_exists()? && check_receipt(&destination, att).is_ok() {
                    continue;
                }
                if destination.try_exists()? {
                    regular_file(&destination)?;
                }
                let scratch = install.join(format!("receipt-{index}"));
                copy_flushed(&receipt_path(&attachments, &att.relative_path, false)?, &scratch)?;
                restore_transition("before-receipt-replacement");
                flushed_rename(&scratch, &destination)?;
                restore_transition("after-receipt-replacement");
            }
        }
        for sidecar in ["hisab.db-wal", "hisab.db-shm", "hisab.db-journal"] {
            let active = paths.db_dir.join(sidecar);
            if active.try_exists()? {
                restore_transition("before-sidecar-parking");
                flushed_rename(&active, &install.join(sidecar))?;
                restore_transition("after-sidecar-parking");
            }
        }
        restore_transition("before-database-replacement");
        flushed_rename(&new_db, &paths.db_path)?;
        restore_transition("after-database-replacement");
        phase("Verifying the installed database");
        verify_snapshot_bytes(&paths.db_path, &manifest)?;
        if manifest.attachments_included {
            for att in &manifest.attachments {
                check_receipt(&receipt_path(&paths.attachments_dir, &att.relative_path, false)?, att)?;
            }
        }
        restore_transition("before-commit");
        let completed = paths.data_dir.join(format!(".hisab-restore-complete-{}", uuid::Uuid::new_v4()));
        flushed_rename(&pending, &completed)?;
        restore_transition("after-commit");
        let _ = fs::remove_dir_all(&install);
        restore_transition("during-cleanup");
        let _ = fs::remove_dir_all(&completed);
        Ok(())
    })();
    recovery.map_err(|err: AppError| AppError::Storage(format!(
        "Restore recovery could not finish. No workspace access was enabled. Recovery files are preserved at {}: {err}", pending.display()
    )))
}

#[cfg(test)]
fn restore_transition(named: &str) {
    if std::env::var("HISAB_TEST_RESTORE_STOP").as_deref() == Ok(named) {
        std::process::exit(95);
    }
}

#[cfg(not(test))]
#[inline(always)]
fn restore_transition(_: &str) {}

pub fn read_backup_cleanup_generation(folder: &Path) -> AppResult<i64> {
    let manifest = read_manifest(folder)?;
    Ok(manifest.cleanup_generation)
}

/// Creates a fresh post-cleanup sanitized local backup and deletes all older local
/// backups and pre-restore directories so deleted records cannot linger locally.
pub fn replace_local_backups_with_sanitized(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<SanitizedLocalBackupResult> {
    replace_sanitized_local_backup(conn, paths, None)
}

pub(crate) fn resume_sanitized_local_backup(
    conn: &Connection,
    paths: &DbPaths,
    generation: i64,
) -> AppResult<SanitizedLocalBackupResult> {
    replace_sanitized_local_backup(conn, paths, Some(generation))
}

fn replace_sanitized_local_backup(
    conn: &Connection,
    paths: &DbPaths,
    expected_generation: Option<i64>,
) -> AppResult<SanitizedLocalBackupResult> {
    require_no_pending_restore(&paths.data_dir)?;
    let mut replacement = None;
    if let (Some(generation), true) = (expected_generation, paths.backups_dir.try_exists()?) {
        for directory in fs::read_dir(&paths.backups_dir)? {
            let directory = directory?;
            let path = directory.path();
            if !directory.file_name().to_string_lossy().starts_with("hisab_backup_")
                || regular_directory(&path).is_err()
            {
                continue;
            }
            if let Ok(manifest) = read_manifest(&path) {
                if manifest.label == "sanitized" && manifest.cleanup_generation == generation
                    && directory.file_name() == std::ffi::OsStr::new(&manifest.backup_id)
                    && verify_backup_candidate_for_retention(&path).is_some()
                    && manifest.attachments_included
                {
                    // A manifest label alone cannot certify a permanent cleanup.
                    let sealed = Connection::open_with_flags(
                        path.join("hisab.db"), OpenFlags::SQLITE_OPEN_READ_ONLY,
                    )?;
                    if crate::db::get_db_instance_id(&sealed)? != crate::db::get_db_instance_id(conn)?
                        || crate::services::data_management::get_cleanup_generation(&sealed)? != generation
                        || !verify_foreign_keys(&sealed)?
                    {
                        return Err(AppError::Conflict(
                            "Sanitized snapshot identity or integrity mismatch. Recovery points retained.".into(),
                        ));
                    }
                    replacement = Some(manifest);
                    break;
                }
            }
        }
    }
    let replacement = match replacement {
        Some(manifest) => manifest,
        None => {
            let entry = create_backup(conn, paths, None, "sanitized")?;
            read_manifest(Path::new(&entry.path))?
        }
    };
    if expected_generation.is_some_and(|expected| expected != replacement.cleanup_generation) {
        return Err(AppError::Conflict(
            "Cleanup generation changed before sanitized backup replacement".into(),
        ));
    }
    let canonical_root = validate_managed_backups_root(paths)?.ok_or_else(|| {
        AppError::Storage("Managed backup folder disappeared after snapshot publication".into())
    })?;

    let mut removed_local_backups = 0usize;
    let mut removed_pre_restores = 0usize;
    let mut pending = 0usize;
    for item in fs::read_dir(&paths.backups_dir)? {
        let item = item?;
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name == replacement.backup_id {
            continue;
        }
        let (prefix, removed) = if name.starts_with("hisab_backup_") {
            ("hisab_backup_", &mut removed_local_backups)
        } else if name.starts_with("pre_restore_") {
            ("pre_restore_", &mut removed_pre_restores)
        } else {
            continue;
        };
        let metadata = fs::symlink_metadata(item.path())?;
        if !crate::db::is_symlink_or_reparse(&metadata)
            && safe_remove_managed_dir(&canonical_root, &item.path(), prefix)
        {
            *removed += 1;
        } else {
            pending += 1;
        }
    }
    if pending > 0 {
        return Err(AppError::Storage(format!(
            "Sanitized backup was published, but {pending} older managed backup location(s) remain"
        )));
    }

    Ok(SanitizedLocalBackupResult {
        new_backup_id: replacement.backup_id,
        removed_local_backups,
        removed_pre_restores,
        cleanup_generation: replacement.cleanup_generation,
    })
}

#[cfg(test)]
mod sanitized_replacement_tests {
    use super::*;

    #[test]
    fn backup_cache_respects_size_and_memory_pressure() {
        let gib = 1 << 30;
        assert_eq!(snapshot_cache_kib(gib, 4 * gib), 262144);
        assert_eq!(snapshot_cache_kib(5 * gib, 0), 262144);
        assert_eq!(snapshot_cache_kib(5 * gib, 2 * gib), 262144);
        assert_eq!(snapshot_cache_kib(5 * gib, 5 * gib / 2), 786432);
        assert_eq!(snapshot_cache_kib(5 * gib, 3 * gib), 1048576);
        assert_eq!(snapshot_cache_kib(u64::MAX, u64::MAX), 1048576);
    }

    #[test]
    fn clean_wal_snapshot_needs_one_complete_restore_check() {
        let root = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(root.path().to_owned()).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        let entry = create_backup(&conn, &paths, None, "source").unwrap();
        drop(conn);
        let folder = Path::new(&entry.path);
        let db = folder.join("hisab.db");
        // Reproduce the journal header in previous Windows cloud archives.
        Connection::open(&db).unwrap().execute_batch("PRAGMA journal_mode=WAL;").unwrap();
        let mut manifest = read_manifest(folder).unwrap();
        manifest.db_sha256 = sha256_file(&db).unwrap();
        fs::write(folder.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let stages = std::cell::RefCell::new(Vec::new());
        let staged = prepare_restore(&paths, folder, None, &|s| stages.borrow_mut().push(s)).unwrap();
        verify_snapshot_bytes(&staged.directory.path().join("hisab.db"), &staged.manifest).unwrap();
        for phase in ["Checking SQLite integrity", "Checking foreign keys"] {
            assert_eq!(stages.borrow().iter().filter(|&&s| s == phase).count(), 1, "{phase}");
        }
        drop(staged);
        // A legacy image with transient state must still trigger the second pass.
        let old = Connection::open(&db).unwrap();
        old.execute_batch("INSERT INTO data_cleanup_previews
            (preview_id, operation, payload_json, snapshot_hash, expires_at, created_at)
            VALUES ('expired', 'test', '{}', 'test', '2000-01-01', '2000-01-01');").unwrap();
        drop(old);
        manifest.db_size_bytes = fs::metadata(&db).unwrap().len();
        manifest.db_sha256 = sha256_file(&db).unwrap();
        fs::write(folder.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        stages.borrow_mut().clear();
        let staged = prepare_restore(&paths, folder, None, &|s| stages.borrow_mut().push(s)).unwrap();
        for phase in ["Checking SQLite integrity", "Checking foreign keys"] {
            assert_eq!(stages.borrow().iter().filter(|&&s| s == phase).count(), 2, "{phase}");
        }
        let clean = Connection::open(staged.directory.path().join("hisab.db")).unwrap();
        assert_eq!(clean.query_row("SELECT COUNT(*) FROM data_cleanup_previews", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn restore_rejects_changed_seal_before_installation() {
        let root = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(root.path().to_owned()).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        let entry = create_backup(&conn, &paths, None, "source").unwrap();
        drop(conn);
        let staged = prepare_restore(&paths, Path::new(&entry.path), None, &|_| {}).unwrap();
        let mut changed = staged.manifest.clone();
        changed.cleanup_generation += 1;
        fs::write(staged.directory.path().join("manifest.json"), serde_json::to_vec(&changed).unwrap()).unwrap();
        assert!(publish_restore(&paths, staged, None, &|_| {}).is_err());
        assert!(!restore_pending(&paths.data_dir).unwrap());
    }

    #[test]
    fn relabelled_snapshot_cannot_authorize_pruning() {
        let root = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(root.path().to_owned()).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        let previous = create_backup(&conn, &paths, None, "previous").unwrap();
        let stale = create_backup(&conn, &paths, None, "sanitized").unwrap();
        let folder = Path::new(&stale.path);
        let mut manifest = read_manifest(folder).unwrap();
        manifest.cleanup_generation += 1;
        conn.execute("UPDATE app_metadata SET value=?1 WHERE key='cleanup_generation'",
            [manifest.cleanup_generation.to_string()]).unwrap();
        fs::write(folder.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(resume_sanitized_local_backup(&conn, &paths, manifest.cleanup_generation).is_err());
        assert!(Path::new(&previous.path).exists());
    }

    #[test]
    fn resumes_pruning_only_after_a_verified_replacement_exists() {
        let workspace = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(workspace.path().to_path_buf()).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        conn.execute(
            "INSERT INTO app_metadata (key, value) VALUES ('qa_deleted_record', 'synthetic')",
            [],
        ).unwrap();
        let previous = create_backup(&conn, &paths, None, "previous").unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('cleanup_generation', '2')",
            [],
        ).unwrap();
        conn.execute("DELETE FROM app_metadata WHERE key = 'qa_deleted_record'", []).unwrap();
        let replacement = create_backup(&conn, &paths, None, "sanitized").unwrap();
        let blocked = paths.backups_dir.join("pre_restore_unexpected_file");
        fs::write(&blocked, b"preserve this file").unwrap();

        let error = resume_sanitized_local_backup(&conn, &paths, 2).unwrap_err();
        assert!(error.to_string().contains("older managed backup location"));
        assert!(blocked.is_file());
        assert!(!Path::new(&previous.path).exists());
        assert!(Path::new(&replacement.path).is_dir());

        fs::rename(&blocked, paths.backups_dir.join("preserved-note")).unwrap();
        let retry = resume_sanitized_local_backup(&conn, &paths, 2).unwrap();
        assert_eq!(retry.new_backup_id, replacement.backup_id);
        assert_eq!(retry.cleanup_generation, 2);
        assert_eq!(list_backups(&paths, None).unwrap().len(), 1);

        let restore_root = tempfile::tempdir().unwrap();
        let restore_paths = DbPaths::from_data_dir(restore_root.path().to_path_buf()).unwrap();
        validate_and_restore_backup(&restore_paths, Path::new(&replacement.path)).unwrap();
        let restored = crate::db::open_existing_connection(&restore_paths.db_path).unwrap();
        let deleted: bool = restored.query_row(
            "SELECT EXISTS (SELECT 1 FROM app_metadata WHERE key = 'qa_deleted_record')",
            [],
            |row| row.get(0),
        ).unwrap();
        assert!(!deleted);
        assert_eq!(crate::services::data_management::get_cleanup_generation(&restored).unwrap(), 2);
        assert!(verify_foreign_keys(&restored).unwrap());
    }
}

#[cfg(test)]
mod inventory_limits {
    use super::*;

    #[test]
    fn legacy_and_large_inventories_are_bounded_and_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("manifest.json");
        let mut m = BackupManifest {
            format_version: 1, app_id: "hisab".into(), backup_id: "qa".into(),
            label: "qa".into(), created_at: String::new(), db_sha256: "a".repeat(64),
            db_size_bytes: 1, cleanup_generation: 0, attachments: vec![], attachments_included: true
        };
        for count in [18857,18858,25000,50000,MAX_RECEIPTS,MAX_RECEIPTS+1] {
            for i in m.attachments.len()..count {
                m.attachments.push(BackupAttachmentEntry {
                    id: format!("{i:08}"), sha256: "b".repeat(64), size_bytes: 1,
                    relative_path: format!("objects/{}-{i}-रसीद-తెలుగు.jpg","x".repeat(210))
                });
            }
            let mut writer = std::io::BufWriter::new(File::create(&path).unwrap());
            if count < 20000 { serde_json::to_writer_pretty(&mut writer,&m).unwrap(); }
            else { serde_json::to_writer(&mut writer,&m).unwrap(); }
            std::io::Write::flush(&mut writer).unwrap();
            drop(writer);
            assert!(path.metadata().unwrap().len() <= MANIFEST_LIMIT);
            if count <= MAX_RECEIPTS { assert_eq!(read_manifest(root.path()).unwrap().attachments.len(),count); }
            else { assert!(read_manifest(root.path()).is_err()); }
        }
        fs::write(&path, b"{").unwrap();
        assert!(read_manifest(root.path()).is_err());
        File::create(&path).unwrap().set_len(MANIFEST_LIMIT+1).unwrap();
        assert!(read_manifest(root.path()).is_err());
    }
}


fn snapshot_remaining_bytes(remaining_pages: i32, page_size: u64, attachments: u64) -> u64 {
    (remaining_pages.max(0) as u64)
        .saturating_mul(page_size)
        .saturating_add(attachments)
        .saturating_add(8 * 1024 * 1024)
}

#[cfg(test)]
mod snapshot_headroom_tests {
    use super::snapshot_remaining_bytes;
    #[test]
    fn reserves_unwritten_pages_receipts_and_margin_without_overflow() {
        assert_eq!(snapshot_remaining_bytes(1000, 4096, 2000), 4096000 + 2000 + 8388608);
        assert_eq!(snapshot_remaining_bytes(0, 4096, 2000), 2000 + 8388608);
        assert_eq!(snapshot_remaining_bytes(i32::MAX, u64::MAX, 2000), u64::MAX);
    }
}
