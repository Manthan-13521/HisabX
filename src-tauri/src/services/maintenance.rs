//! Automatic, serialized, crash-resumable post-deletion maintenance workflow.
//!
//! Executes automatically after every permanent deletion and resumes safely
//! on startup if interrupted before completion:
//! 1. Unreferenced attachment & thumbnail deletion + orphan/temp cleanup
//! 2. SQLite WAL checkpoint & conditional VACUUM (when meaningful space can be reclaimed)
//! 3. Reconcile the cleanup snapshot.
//! 4. Leave replacement to the daily scheduler and cloud retry worker.

use crate::backup;
use crate::error::{AppError, AppResult};
use crate::services::system_health::count_balance_mismatches_single_pass;
use crate::services::housekeeping::{clean_unnecessary_files, optimize_database};
use crate::services::retention_policy::{VACUUM_MIN_RECLAIMABLE_BYTES, VACUUM_MIN_RECLAIMABLE_PCT};
use crate::state::AppState;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceStatusView {
    pub phase: String,
    pub status_label: String,
    pub target_cleanup_generation: i64,
    pub pending_attachments: bool,
    pub pending_optimize: bool,
    pub pending_local_backup: bool,
    pub pending_cloud_backup: bool,
    pub cloud_cleanup_pending: bool,
    pub last_error: Option<String>,
    pub started_at: Option<String>,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

pub fn get_maintenance_status(conn: &Connection) -> AppResult<MaintenanceStatusView> {
    let row = conn
        .query_row(
            "SELECT phase, status_label, target_cleanup_generation,
                    pending_attachments, pending_optimize, pending_local_backup,
                    pending_cloud_backup, cloud_cleanup_pending,
                    last_error, started_at, updated_at, completed_at
             FROM maintenance_job_state WHERE id = 1",
            [],
            |r| {
                Ok(MaintenanceStatusView {
                    phase: r.get(0)?,
                    status_label: r.get(1)?,
                    target_cleanup_generation: r.get(2)?,
                    pending_attachments: r.get::<_, i64>(3)? != 0,
                    pending_optimize: r.get::<_, i64>(4)? != 0,
                    pending_local_backup: r.get::<_, i64>(5)? != 0,
                    pending_cloud_backup: r.get::<_, i64>(6)? != 0,
                    cloud_cleanup_pending: r.get::<_, i64>(7)? != 0,
                    last_error: r.get(8)?,
                    started_at: r.get(9)?,
                    updated_at: r.get(10)?,
                    completed_at: r.get(11)?,
                })
            },
        )
        .optional()?;

    Ok(row.unwrap_or_else(|| MaintenanceStatusView {
        phase: "IDLE".to_string(),
        status_label: "Maintenance completed".to_string(),
        target_cleanup_generation: 0,
        pending_attachments: false,
        pending_optimize: false,
        pending_local_backup: false,
        pending_cloud_backup: false,
        cloud_cleanup_pending: false,
        last_error: None,
        started_at: None,
        updated_at: Utc::now().to_rfc3339(),
        completed_at: None,
    }))
}

fn update_phase(state: &AppState, phase: &str, label: &str) -> AppResult<()> {
    state.with_conn(|conn| {
        conn.execute(
            "UPDATE maintenance_job_state
             SET phase = ?1, status_label = ?2, updated_at = ?3
             WHERE id = 1",
            params![phase, label, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    })
}

fn has_meaningful_reclaimable_space(conn: &Connection) -> AppResult<(bool, u64, u64)> {
    let page_count: u64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))?
        .max(1) as u64;
    let freelist_count: u64 = conn
        .query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0))?
        .max(0) as u64;
    let page_size: u64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))?
        .max(0) as u64;
    let reclaimable_bytes = freelist_count.saturating_mul(page_size);
    let reclaimable_pct = (freelist_count.saturating_mul(100)) / page_count;
    let should_vacuum = reclaimable_bytes >= VACUUM_MIN_RECLAIMABLE_BYTES
        || (page_count > 256 && reclaimable_pct >= VACUUM_MIN_RECLAIMABLE_PCT);
    Ok((should_vacuum, reclaimable_bytes, reclaimable_pct))
}

/// Runs any persisted pending maintenance steps under `maintenance_lock` in strict
/// lock order (`maintenance_lock` -> `cloud_sync_lock` -> `backup_lock` -> `conn`).
/// Safe to invoke after every deletion, on startup recovery, or on user retry.
pub fn run_pending_maintenance(state: &AppState) -> AppResult<MaintenanceStatusView> {
    let _worker = state.pending_maintenance_worker.lock()
        .map_err(|_| AppError::Internal("Pending maintenance worker lock poisoned".into()))?;
    let generation = state.with_conn(|conn| Ok(get_maintenance_status(conn)?.target_cleanup_generation))?;
    let result = perform_maintenance(state, generation);
    if let Err(err) = &result {
        state.with_conn(|conn| {
            conn.execute(
                "UPDATE maintenance_job_state SET phase='RETRY_PENDING',
                 status_label='Financial cleanup committed. Maintenance pending retry.',
                 last_error=?1, updated_at=?2 WHERE id=1 AND target_cleanup_generation=?3 AND phase IN
                 ('CLEANING_ATTACHMENTS','OPTIMIZING_DATA','UPDATING_BACKUPS','VERIFYING')",
                params![err.to_string(), Utc::now().to_rfc3339(), generation])?;
            Ok(())
        })?;
    }
    result
}

fn perform_maintenance(state: &AppState, generation: i64) -> AppResult<MaintenanceStatusView> {
    let maint_guard = state
        .maintenance_lock
        .lock()
        .map_err(|_| AppError::Internal("Maintenance lock poisoned".into()))?;

    if !state.db_integrity_ok.lock().map(|g| *g).unwrap_or(false) {
        return state.with_conn(|conn| get_maintenance_status(conn));
    }
    if backup::has_active_restore_work(&state.paths)? {
        return state.with_conn(|conn| get_maintenance_status(conn));
    }

    let initial = state.with_conn(|conn| get_maintenance_status(conn))?;
    let nothing_pending = !initial.pending_attachments
        && !initial.pending_optimize
        && !initial.pending_local_backup
        && !initial.pending_cloud_backup
        && !initial.cloud_cleanup_pending;
    if nothing_pending || initial.target_cleanup_generation != generation || initial.phase == "BACKUP_CLEANUP_PENDING" {
        return Ok(initial);
    }

    // 1. Clean unreferenced attachments, thumbnails, orphaned files & temp dirs
    if initial.pending_attachments {
        update_phase(state, "CLEANING_ATTACHMENTS", "Cleaning unused attachments")?;
        let _guard = state.backup_lock.try_lock()
            .map_err(|_| AppError::Conflict("Backup busy. Receipt cleanup pending retry.".into()))?;
        state.with_conn(|conn| {
            clean_unnecessary_files(conn, &state.paths)?;
            // The routine startup pass handles 500 at a time. Finish the queue
            // before declaring attachment work complete after a bulk deletion.
            while conn.query_row("SELECT EXISTS(SELECT 1 FROM pending_file_deletions)", [], |r| r.get::<_,bool>(0))? {
                crate::services::housekeeping::run_automatic_housekeeping(conn, &state.paths)?;
            }
            Ok(())
        })?;
        state.with_conn(|conn| {
            conn.execute(
                "UPDATE maintenance_job_state SET pending_attachments = 0, updated_at = ?1 WHERE id = 1",
                [Utc::now().to_rfc3339()],
            )?;
            Ok(())
        })?;
    }

    // 2. Checkpoint SQLite WAL and conditionally VACUUM when meaningful space is reclaimable
    if initial.pending_optimize {
        update_phase(state, "OPTIMIZING_DATA", "Optimizing data")?;
        let (should_vacuum, _reclaim_bytes, _reclaim_pct) = state.with_conn(|conn| {
            // A report or backup may pin the WAL. Do not wait for it while
            // holding the command writer. SQLite can checkpoint the rest later.
            conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA optimize;")?;
            has_meaningful_reclaimable_space(conn)
        })?;

        if should_vacuum {
            optimize_database(state)?;
        }
        state.with_conn(|conn| {
            conn.execute(
                "UPDATE maintenance_job_state SET pending_optimize = 0, updated_at = ?1 WHERE id = 1",
                [Utc::now().to_rfc3339()],
            )?;
            Ok(())
        })?;
    }

    update_phase(state, "VERIFYING", "Checking balances and references")?;
    // The read-only audit can run alongside a different cleanup. The backup
    // lock protects the active SQLite file from replacement while the read
    // snapshot is open. Release it before taking the maintenance lock again.
    {
        let backup_guard = state.backup_lock.lock()
            .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;
        drop(maint_guard);
        let source = state.open_snapshot_source()?;
        let snapshot = source.unchecked_transaction()?;
        let mismatches = count_balance_mismatches_single_pass(&snapshot)?;
        if mismatches > 0 {
            return Err(AppError::Internal(format!(
                "Post-maintenance reconciliation detected {mismatches} balance mismatch(es)"
            )));
        }
        let balanced = snapshot.query_row(
            "SELECT COALESCE(SUM(debit_paise), 0) = COALESCE(SUM(credit_paise), 0)
             FROM journal_lines NOT INDEXED",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        if !balanced {
            return Err(AppError::Internal(
                "Post-maintenance reconciliation failed: Trial Balance is unbalanced".into(),
            ));
        }
        if !crate::db::verify_foreign_keys(&snapshot)? {
            return Err(AppError::Internal(
                "Post-maintenance reconciliation detected a foreign key violation".into(),
            ));
        }
        snapshot.commit()?;
        drop(source);
        drop(backup_guard);
    }
    let _maint_guard = state.maintenance_lock.lock()
        .map_err(|_| AppError::Internal("Maintenance lock poisoned".into()))?;
    let current = state.with_conn(|conn| get_maintenance_status(conn))?;
    if current.target_cleanup_generation != initial.target_cleanup_generation
        || backup::has_active_restore_work(&state.paths)?
    {
        // The next worker verifies and publishes the newer cleanup generation.
        return Ok(current);
    }

    // Only the scheduler publishes replacements. A retry of remote removal
    // does not certify new postings or re-run this completed cleanup audit.
    state.with_conn(|conn| {
        conn.execute(
            "UPDATE maintenance_job_state
             SET phase='BACKUP_CLEANUP_PENDING',
                 status_label='Old backups may contain deleted records until scheduled replacement',
                 last_error=NULL, updated_at=?1, completed_at=NULL
             WHERE id=1 AND target_cleanup_generation=?2 AND phase='VERIFYING'",
            params![Utc::now().to_rfc3339(), generation],
        )?;
        get_maintenance_status(conn)
    })
}
