//! Automatic & manual housekeeping, orphan file cleanup, and physical SQLite compaction.

use crate::db::DbPaths;
use crate::error::{AppError, AppResult};
use crate::services::retention_policy::{
    TECH_ERROR_LOG_RETENTION_DAYS, VACUUM_MIN_RECLAIMABLE_BYTES, VACUUM_MIN_RECLAIMABLE_PCT,
};
use crate::state::AppState;
use crate::storage::safe_resolve_within;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension, params, Connection, Transaction, TransactionBehavior};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HousekeepingSummary {
    pub expired_sessions_deleted: i64,
    pub expired_previews_deleted: i64,
    pub stale_staging_attachments_deleted: i64,
    pub pending_files_deleted: i64,
    pub orphan_files_deleted: i64,
    pub abandoned_temp_dirs_deleted: i64,
    pub bytes_reclaimed: u64,
    pub ran_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizeDbResult {
    pub before_db_bytes: u64,
    pub after_db_bytes: u64,
    pub wal_before_bytes: u64,
    pub wal_after_bytes: u64,
    pub reclaimed_bytes: u64,
    pub free_disk_bytes_before: Option<u64>,
    pub optimized_at: String,
}

fn validate_safe_rel_path(rel: &str) -> AppResult<&Path> {
    let p = Path::new(rel);
    if rel.trim().is_empty() || p.is_absolute() {
        return Err(AppError::Validation("Invalid relative path".into()));
    }
    for comp in p.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => return Err(AppError::Validation("Unsafe path traversal rejected".into())),
        }
    }
    Ok(p)
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if crate::db::is_symlink_or_reparse(&meta) {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        }
    }
    total
}

pub fn measure_temp_bytes(paths: &DbPaths) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(&paths.backups_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".staging_") || name.starts_with(".hisab-restore-preparing-") {
                total = total.saturating_add(dir_size_bytes(&entry.path()));
            }
        }
    }
    if let Ok(entries) = fs::read_dir(&paths.data_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".hisab-restore-preparing-") || name.starts_with(".staging_") {
                total = total.saturating_add(dir_size_bytes(&entry.path()));
            }
        }
    }
    total
}

fn is_older_than_hours(path: &Path, hours: i64) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(elapsed) = modified.elapsed() else {
        return false;
    };
    elapsed.as_secs() >= (hours.max(0) as u64) * 3600
}

fn remove_empty_parent_dirs(start: &Path, stop_at: &Path) {
    let mut cur = start.parent();
    while let Some(dir) = cur {
        if dir == stop_at || !dir.starts_with(stop_at) {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}

/// Runs bounded, non-financial automatic housekeeping:
/// - Expired auth sessions & expired cleanup previews
/// - Stale STAGING attachments (> 24h)
/// - Pending crash-safe attachment file deletions
/// - Abandoned staging/temp directories (> 1h)
pub fn run_automatic_housekeeping(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<HousekeepingSummary> {
    run_automatic_housekeeping_at(conn, paths, Utc::now())
}

fn run_automatic_housekeeping_at(
    conn: &Connection,
    paths: &DbPaths,
    now: DateTime<Utc>,
) -> AppResult<HousekeepingSummary> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let conn = &tx;
    let now_str = now.to_rfc3339();
    let staging_cutoff = (now - Duration::hours(24)).to_rfc3339();

    let expired_sessions_deleted = conn
        .execute("DELETE FROM auth_sessions WHERE expires_at < ?1", [&now_str])
        .unwrap_or(0) as i64;

    let expired_previews_deleted = conn
        .execute(
            "DELETE FROM data_cleanup_previews WHERE expires_at < ?1",
            [&now_str],
        )
        .unwrap_or(0) as i64;

    conn.execute(
        "DELETE FROM historical_payment_fingerprints WHERE expires_at < ?1",
        [&now_str],
    )?;

    let tech_cutoff = (now - Duration::days(TECH_ERROR_LOG_RETENTION_DAYS)).to_rfc3339();
    let _ = conn.execute(
        "DELETE FROM audit_log WHERE log_category = 'TECHNICAL' AND created_at < ?1",
        [&tech_cutoff],
    );

    // Scrub orphaned TX_EDITED snapshots after transactions and statutory archives are gone,
    // and keep auth/operational audit logs bounded without losing active edit history.
    let _ = conn.execute(
        "DELETE FROM audit_log
         WHERE entity_type = 'transaction'
           AND log_category = 'OPERATIONAL'
           AND action = 'TX_EDITED'
           AND entity_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.id = audit_log.entity_id)
           AND NOT EXISTS (SELECT 1 FROM statutory_archived_transactions s WHERE s.id = audit_log.entity_id)",
        [],
    );
    let auth_cutoff = (now - Duration::days(90)).to_rfc3339();
    let _ = conn.execute(
        "DELETE FROM audit_log
         WHERE log_category = 'OPERATIONAL'
           AND action IN ('LOGIN_SUCCESS', 'LOGIN_FAILED')
           AND created_at < ?1
           AND id NOT IN (
               SELECT id FROM audit_log
               WHERE log_category = 'OPERATIONAL' AND action IN ('LOGIN_SUCCESS', 'LOGIN_FAILED')
               ORDER BY created_at DESC, id DESC
               LIMIT 200
           )",
        [&auth_cutoff],
    );

    // Statutory archive dates are estimates. Automatic housekeeping cannot
    // establish actual filing deadlines, extensions or case-specific holds.

    // Queue stale STAGING attachments older than 24h for deletion and delete DB rows
    let mut stale_paths: Vec<(String, String, Option<String>)> = Vec::new();
    {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, relative_path, thumbnail_path
             FROM attachments
             WHERE status = 'STAGING' AND created_at < ?1
             LIMIT 500",
        ) {
            if let Ok(rows) = stmt.query_map([&staging_cutoff], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            }) {
                for r in rows.flatten() {
                    stale_paths.push(r);
                }
            }
        }
    }

    let mut stale_staging_attachments_deleted = 0i64;
    for (att_id, rel_path, thumb_path) in stale_paths {
        let deleted = conn
            .execute(
                "DELETE FROM attachments WHERE id = ?1 AND status = 'STAGING'",
                [&att_id],
            )
            .unwrap_or(0);
        if deleted > 0 {
            stale_staging_attachments_deleted += deleted as i64;
            let _ = conn.execute(
                "INSERT INTO pending_file_deletions (id, relative_path, reason, created_at)
                 VALUES (?1, ?2, 'STALE_STAGING', ?3)",
                params![uuid::Uuid::new_v4().to_string(), rel_path, now_str],
            );
            if let Some(tp) = thumb_path {
                if !tp.trim().is_empty() {
                    let _ = conn.execute(
                        "INSERT INTO pending_file_deletions (id, relative_path, reason, created_at)
                         VALUES (?1, ?2, 'STALE_STAGING_THUMB', ?3)",
                        params![uuid::Uuid::new_v4().to_string(), tp, now_str],
                    );
                }
            }
        }
    }

    // Drain pending_file_deletions safely (only delete on disk if zero rows still reference path)
    let mut pending_rows: Vec<(String, String)> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, relative_path FROM pending_file_deletions ORDER BY created_at ASC LIMIT 500",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))) {
            for r in rows.flatten() {
                pending_rows.push(r);
            }
        }
    }

    let mut pending_files_deleted = 0i64;
    let mut bytes_reclaimed = 0u64;
    for (pend_id, rel_path) in pending_rows {
        let still_referenced: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM attachments WHERE relative_path = ?1 OR thumbnail_path = ?1",
                [&rel_path],
                |r| r.get(0),
            )
            .unwrap_or(1);
        if still_referenced == 0 {
            if let Ok(abs) = safe_resolve_within(&paths.attachments_dir, &rel_path) {
                if let Ok(meta) = fs::symlink_metadata(&abs) {
                    if meta.is_file() && !meta.file_type().is_symlink() {
                        let sz = meta.len();
                        if fs::remove_file(&abs).is_ok() {
                            pending_files_deleted += 1;
                            bytes_reclaimed = bytes_reclaimed.saturating_add(sz);
                            remove_empty_parent_dirs(&abs, &paths.attachments_dir);
                        }
                    }
                }
            }
        }
        let _ = conn.execute("DELETE FROM pending_file_deletions WHERE id = ?1", [&pend_id]);
    }

    // Clean abandoned staging directories older than 1 hour
    let mut abandoned_temp_dirs_deleted = 0i64;
    for parent in [&paths.backups_dir, &paths.data_dir] {
        if let Ok(entries) = fs::read_dir(parent) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if (name.starts_with(".staging_") || name.starts_with(".hisab-restore-preparing-"))
                    && is_older_than_hours(&entry.path(), 1)
                {
                    let sz = dir_size_bytes(&entry.path());
                    if fs::symlink_metadata(&entry.path()).is_ok_and(|m| m.is_dir() && !crate::db::is_symlink_or_reparse(&m)) && fs::remove_dir_all(entry.path()).is_ok() {
                        abandoned_temp_dirs_deleted += 1;
                        bytes_reclaimed = bytes_reclaimed.saturating_add(sz);
                    }
                }
            }
        }
    }

    let _ = conn.execute(
        "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_housekeeping_at', ?1)",
        [&now_str],
    );

    tx.commit()?;
    Ok(HousekeepingSummary {
        expired_sessions_deleted,
        expired_previews_deleted,
        stale_staging_attachments_deleted,
        pending_files_deleted,
        orphan_files_deleted: 0,
        abandoned_temp_dirs_deleted,
        bytes_reclaimed,
        ran_at: now_str,
    })
}

/// Manual deep clean of unnecessary temporary/orphan files (does NOT delete financial records).
pub fn clean_unnecessary_files(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<HousekeepingSummary> {
    let mut summary = run_automatic_housekeeping(conn, paths)?;
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;

    // Also find orphan files under objects_dir / thumbs_dir not referenced by any attachment row
    let mut referenced = HashSet::<PathBuf>::new();
    let mut stmt = tx.prepare("SELECT relative_path, thumbnail_path FROM attachments")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?;
    for r in rows.flatten() {
        if let Ok(rel) = validate_safe_rel_path(&r.0) {
            referenced.insert(paths.attachments_dir.join(rel));
        }
        if let Some(t) = r.1 {
            if let Ok(rel_t) = validate_safe_rel_path(&t) {
                referenced.insert(paths.attachments_dir.join(rel_t));
            }
        }
    }

    drop(stmt);
    let mut stack: Vec<_> = ["objects", "thumbs"].into_iter()
        .filter_map(|dir| safe_resolve_within(&paths.attachments_dir, dir).ok())
        .collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            let relative = p.strip_prefix(&paths.attachments_dir).ok().and_then(Path::to_str);
            if relative.is_none_or(|rel| safe_resolve_within(&paths.attachments_dir, rel).is_err()) {
                continue;
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() && !referenced.contains(&p) && is_older_than_hours(&p, 1) {
                let sz = meta.len();
                if fs::remove_file(&p).is_ok() {
                    summary.orphan_files_deleted += 1;
                    summary.bytes_reclaimed = summary.bytes_reclaimed.saturating_add(sz);
                    remove_empty_parent_dirs(&p, &paths.attachments_dir);
                }
            }
        }
    }

    tx.commit()?;
    Ok(summary)
}

fn resolve_existing_dir_ancestor(dir: &Path) -> PathBuf {
    let mut current = dir.to_path_buf();
    while !current.exists() {
        if !current.pop() {
            return dir.to_path_buf();
        }
    }
    current
}

#[cfg(windows)]
pub fn available_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let target = resolve_existing_dir_ancestor(dir);
    let wide: Vec<u16> = target
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_bytes_available: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_bytes_available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Some(free_bytes_available)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn available_disk_bytes(dir: &Path) -> Option<u64> {
    let target = resolve_existing_dir_ancestor(dir);
    let out = std::process::Command::new("df")
        .arg("-k")
        .arg(&target)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().nth(1)?;
    let cols: Vec<&str> = line.split_whitespace().collect();
    let avail_kb: u64 = cols.get(3)?.parse().ok()?;
    Some(avail_kb.saturating_mul(1024))
}

pub fn check_disk_space_bytes(
    available_bytes: Option<u64>,
    required_bytes: u64,
    operation: &str,
) -> AppResult<()> {
    if let Some(avail) = available_bytes {
        if avail < required_bytes {
            let need_mb = (required_bytes as f64) / (1024.0 * 1024.0);
            let avail_mb = (avail as f64) / (1024.0 * 1024.0);
            return Err(AppError::PreconditionFailed(format!(
                "Insufficient free disk space (no space left on disk) for {operation}: need about {need_mb:.1} MB, only {avail_mb:.1} MB available."
            )));
        }
    }
    Ok(())
}

pub fn ensure_disk_space(target_dir: &Path, required_bytes: u64, operation: &str) -> AppResult<()> {
    check_disk_space_bytes(available_disk_bytes(target_dir), required_bytes, operation)
}

pub fn estimate_db_with_wal_bytes(db_path: &Path) -> u64 {
    let db_bytes = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let wal_bytes = fs::metadata(wal_file_path(db_path))
        .map(|m| m.len())
        .unwrap_or(0);
    db_bytes.saturating_add(wal_bytes)
}

fn wal_file_path(db_path: &Path) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push("-wal");
    PathBuf::from(os)
}

fn truncate_wal(conn: &Connection) -> AppResult<()> {
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy != 0 {
        return Err(AppError::Conflict(
            "A database reader prevented WAL truncation. Close other sessions and retry optimization.".into(),
        ));
    }
    Ok(())
}

/// Runs `PRAGMA wal_checkpoint(TRUNCATE)` + `VACUUM` + `PRAGMA optimize` with disk free-space check.
pub fn optimize_database(state: &AppState) -> AppResult<OptimizeDbResult> {
    let _bkp_guard = state
        .backup_lock
        .lock()
        .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;

    let db_path = &state.paths.db_path;
    let wal_path = wal_file_path(db_path);
    let before_db_bytes = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let wal_before_bytes = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);

    let free_disk_bytes_before = available_disk_bytes(&state.paths.db_dir);
    if let Some(free) = free_disk_bytes_before {
        let required = before_db_bytes.saturating_mul(22) / 10;
        if free < required {
            return Err(AppError::Storage(format!(
                "Insufficient free disk space to safely run VACUUM (need at least {} bytes, only {} bytes available).",
                required, free
            )));
        }
    }

    let now_str = Utc::now().to_rfc3339();
    state.with_conn(|conn| {
        truncate_wal(conn)?;
        conn.execute_batch("VACUUM; PRAGMA optimize;")?;
        conn.execute(
            "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_optimized_at', ?1)",
            [&now_str],
        )?;
        // VACUUM itself writes a new image into the WAL. Measure disk usage after
        // applying it to the database and releasing the now-unneeded WAL pages.
        truncate_wal(conn)?;
        Ok(())
    })?;

    let after_db_bytes = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let wal_after_bytes = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    let total_before = before_db_bytes.saturating_add(wal_before_bytes);
    let total_after = after_db_bytes.saturating_add(wal_after_bytes);
    let reclaimed_bytes = total_before.saturating_sub(total_after);

    Ok(OptimizeDbResult {
        before_db_bytes,
        after_db_bytes,
        wal_before_bytes,
        wal_after_bytes,
        reclaimed_bytes,
        free_disk_bytes_before,
        optimized_at: now_str,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceSchedulerReport {
    pub ran_tasks: Vec<String>,
    pub vacuum_recommended: bool,
    pub reclaimable_bytes: u64,
    pub reclaimable_pct: u64,
    pub eligible_cleanup_recommendation: Option<String>,
    pub ran_at: String,
}

/// Runs due periodic maintenance tasks (daily housekeeping, weekly SQLite optimize,
/// monthly storage analysis, 6-monthly cleanup eligibility review, annual FY closing prompt)
/// without overlapping or auto-deleting protected financial data.
pub fn run_due_maintenance_tasks(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<MaintenanceSchedulerReport> {
    run_due_maintenance_tasks_at(conn, paths, Utc::now())
}

fn run_due_maintenance_tasks_at(
    conn: &Connection,
    paths: &DbPaths,
    now: DateTime<Utc>,
) -> AppResult<MaintenanceSchedulerReport> {
    let now_str = now.to_rfc3339();
    let mut ran_tasks = Vec::new();

    let is_due = |task_key: &str| -> AppResult<bool> {
        let next_due: Option<String> = conn
            .query_row(
                "SELECT next_due_at FROM maintenance_scheduler_state WHERE task_key = ?1",
                [task_key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(next_due.is_none_or(|date| date <= now_str))
    };

    let record_run = |task_key: &str, days_ahead: i64, summary: &str| -> AppResult<()> {
        let next = (now + Duration::days(days_ahead)).to_rfc3339();
        conn.execute(
            "INSERT OR REPLACE INTO maintenance_scheduler_state (task_key, last_run_at, next_due_at, last_status, summary_json)
             VALUES (?1, ?2, ?3, 'OK', ?4)",
            params![task_key, now_str, next, summary],
        )?;
        Ok(())
    };

    if is_due("daily_housekeeping")? {
        if let Err(error) = run_automatic_housekeeping_at(conn, paths, now) {
            // Leave the job due on the next scheduler tick. Even if recording
            // the failure is unavailable, the previous due date is preserved.
            if let Err(record_error) = conn.execute(
                "INSERT OR REPLACE INTO maintenance_scheduler_state
                 (task_key, last_run_at, next_due_at, last_status, summary_json)
                 VALUES ('daily_housekeeping', ?1, ?1, 'FAILED', '{}')",
                [&now_str],
            ) {
                tracing::warn!("Could not record housekeeping failure: {record_error}");
            }
            return Err(error);
        }
        record_run("daily_housekeeping", 1, "{}")?;
        ran_tasks.push("daily_housekeeping".into());
    }

    if is_due("weekly_sqlite_maintenance")? {
        conn.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(PASSIVE);")?;
        record_run("weekly_sqlite_maintenance", 7, "{}")?;
        ran_tasks.push("weekly_sqlite_maintenance".into());
    }

    let page_count: u64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(1) as u64;
    let freelist_count: u64 = conn
        .query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(0) as u64;
    let page_size: u64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))
        .unwrap_or(4096)
        .max(0) as u64;
    let reclaimable_bytes = freelist_count.saturating_mul(page_size);
    let reclaimable_pct = (freelist_count.saturating_mul(100)) / page_count;
    let vacuum_recommended = reclaimable_bytes >= VACUUM_MIN_RECLAIMABLE_BYTES
        || (page_count > 256 && reclaimable_pct >= VACUUM_MIN_RECLAIMABLE_PCT);

    if is_due("monthly_storage_review")? {
        record_run(
            "monthly_storage_review",
            30,
            &format!("{{\"reclaimableBytes\":{},\"vacuumRecommended\":{}}}", reclaimable_bytes, vacuum_recommended),
        )?;
        ran_tasks.push("monthly_storage_review".into());
    }

    let mut eligible_rec = None;
    if is_due("semiannual_cleanup_review")? {
        let one_year_ago_ist = (Utc::now().with_timezone(&chrono_tz::Asia::Kolkata).date_naive()
            - Duration::days(365))
        .format("%Y-%m-%d")
        .to_string();
        let review_cutoff = match crate::services::retention_policy::get_retention_policy_snapshot(conn)
            .ok()
            .and_then(|p| p.effective_statutory_cutoff_date)
        {
            Some(stat_cutoff) if stat_cutoff < one_year_ago_ist => stat_cutoff,
            _ => one_year_ago_ist,
        };
        let old_tx: i64 = conn
            .query_row(
                "SELECT COUNT(*)
                 FROM transactions t
                 JOIN customers c ON c.id = t.customer_id
                 WHERE t.tx_date < ?1
                   AND t.category != 'OPENING'
                   AND c.legal_hold = 0
                   AND NOT EXISTS (SELECT 1 FROM invoices i WHERE i.linked_sale_tx_id = t.id)",
                [&review_cutoff],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if old_tx > 0 {
            eligible_rec = Some(format!(
                "{} historical transaction(s) older than 1 year are eligible for review in Settings → Data Management.",
                old_tx
            ));
        }
        record_run("semiannual_cleanup_review", 180, "{}")?;
        ran_tasks.push("semiannual_cleanup_review".into());
    }

    if is_due("annual_period_review")? {
        record_run("annual_period_review", 365, "{}")?;
        ran_tasks.push("annual_period_review".into());
    }

    Ok(MaintenanceSchedulerReport {
        ran_tasks,
        vacuum_recommended,
        reclaimable_bytes,
        reclaimable_pct,
        eligible_cleanup_recommendation: eligible_rec,
        ran_at: now_str,
    })
}

#[cfg(test)]
mod fingerprint_expiry_tests {
    use super::*;
    use crate::{
        backup,
        cloud::secrets::MemorySecretStore,
        state::AppState,
        storage::{has_historical_payment_fingerprint, store_historical_payment_fingerprint},
    };
    use std::sync::Arc;

    #[test]
    fn fingerprint_expiry_survives_restart_restore_and_failed_purge_retries() {
        let fixture = tempfile::tempdir().unwrap();
        let open = || AppState::initialize_with_secrets(
            fixture.path().to_path_buf(), Arc::new(MemorySecretStore::new()),
        ).unwrap();
        // Wall-clock startup remains before expiry, while the scheduler clock
        // advances explicitly across the 730-day boundary.
        let created = Utc::now();
        let expires = created + Duration::days(730);
        let state = open();
        let archive = state.with_conn(|conn| {
            store_historical_payment_fingerprint(conn, "qa-digest", "2019-07-01", 12500,
                &created.to_rfc3339(), &expires.to_rfc3339())?;
            backup::create_backup(conn, &state.paths, None, "fingerprint")
        }).unwrap();
        drop(state);
        let state = open();
        state.with_conn(|conn| {
            for offset in [-1, 0] {
                let now = expires + Duration::seconds(offset);
                assert!(has_historical_payment_fingerprint(conn, "qa-digest", &now.to_rfc3339())?);
            }

            let after = expires + Duration::seconds(1);
            assert!(!has_historical_payment_fingerprint(conn, "qa-digest", &after.to_rfc3339())?);
            conn.execute_batch("CREATE TEMP TRIGGER injected_purge_error BEFORE DELETE
                ON historical_payment_fingerprints BEGIN SELECT RAISE(ABORT, 'QA purge failed'); END")?;
            assert!(run_due_maintenance_tasks_at(conn, &state.paths, after).is_err());
            let status: (String, String) = conn.query_row(
                "SELECT last_status, next_due_at FROM maintenance_scheduler_state WHERE task_key='daily_housekeeping'",
                [], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_eq!(status, ("FAILED".into(), after.to_rfc3339()));
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM historical_payment_fingerprints", [], |r| r.get::<_, i64>(0))?, 1);

            conn.execute_batch("DROP TRIGGER injected_purge_error")?;
            let run = run_due_maintenance_tasks_at(conn, &state.paths, after + Duration::hours(1))?;
            assert!(run.ran_tasks.iter().any(|task| task == "daily_housekeeping"));
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM historical_payment_fingerprints", [], |r| r.get::<_, i64>(0))?, 0);
            let status: String = conn.query_row("SELECT last_status FROM maintenance_scheduler_state
                 WHERE task_key='daily_housekeeping'", [], |r| r.get(0))?;
            assert_eq!(status, "OK");
            Ok(())
        }).unwrap();

        state.restore_from_backup_folder(Path::new(&archive.path)).unwrap();
        state.with_conn(|conn| {
            assert!(has_historical_payment_fingerprint(conn, "qa-digest", &expires.to_rfc3339())?);
            let after = expires + Duration::seconds(1);
            assert!(!has_historical_payment_fingerprint(conn, "qa-digest", &after.to_rfc3339())?);
            run_due_maintenance_tasks_at(conn, &state.paths, after)?;
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM historical_payment_fingerprints", [], |r| r.get::<_, i64>(0))?, 0);
            Ok(())
        }).unwrap();
    }
}
