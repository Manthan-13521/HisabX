use crate::db::{is_symlink_or_reparse, verify_foreign_keys, DbPaths};
use crate::error::AppResult;
use crate::models::{CloudProviderCachedStatus, SystemHealthSummary, SystemIntegrityReport};
use crate::services::housekeeping::available_disk_bytes;
use crate::storage::reconcile_attachments;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::Path;
use std::time::Instant;

fn file_size_or_zero(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn wal_size_or_zero(db_path: &Path) -> u64 {
    let mut os = db_path.as_os_str().to_os_string();
    os.push("-wal");
    file_size_or_zero(Path::new(&os))
}

fn folder_size_non_symlink(root: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if is_symlink_or_reparse(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn count_and_size_local_backups(backups_dir: &Path) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(backups_dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) {
            continue;
        }
        if meta.is_dir() && (name.starts_with("hisab_backup_") || name.starts_with("pre_restore_"))
        {
            count += 1;
            bytes = bytes.saturating_add(folder_size_non_symlink(&p));
        } else if meta.is_file() && name.starts_with("pre_migration_") {
            count += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (count, bytes)
}

fn count_quarantined_files(quarantine_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(quarantine_dir) else {
        return 0;
    };
    entries.flatten().count()
}

fn read_metadata_value(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row(
        "SELECT value FROM app_metadata WHERE key = ?1",
        [key],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// On-demand storage, exact record counts, and cached cloud provider status.
pub fn get_system_health_summary(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<SystemHealthSummary> {
    get_system_health_cached(conn, paths, &mut None)
}

pub(crate) type HealthRecordCounts = (i64, i64, i64, i64, i64);

pub(crate) fn get_system_health_cached(
    conn: &Connection,
    paths: &DbPaths,
    counts: &mut Option<HealthRecordCounts>,
) -> AppResult<SystemHealthSummary> {
    let t0 = Instant::now();
    let db_size_bytes = file_size_or_zero(&paths.db_path);
    let wal_size_bytes = wal_size_or_zero(&paths.db_path);
    let (attachment_count, attachment_bytes): (i64, u64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(MAX(size_bytes, 0)), 0)
         FROM attachments WHERE status = 'COMMITTED'",
        [],
        |r| Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u64)),
    )?;
    let fs_started = Instant::now();
    let quarantined_files = count_quarantined_files(&paths.quarantine_dir);
    let (local_backup_count, local_backup_bytes) =
        count_and_size_local_backups(&paths.backups_dir);
    let avail_disk = available_disk_bytes(&paths.data_dir);
    let count_started = Instant::now();
    let reused_counts = counts.is_some();
    let (customer_count, transaction_count, invoice_count, expense_count, schema_version) =
        if let Some(record_counts) = *counts {
            record_counts
        } else {
            let record_counts = conn.query_row(
                "SELECT
                    (SELECT COUNT(*) FROM customers),
                    (SELECT COALESCE(SUM(transaction_count), 0) FROM dashboard_daily_totals),
                    (SELECT COUNT(*) FROM invoices),
                    (SELECT COUNT(*) FROM expenses WHERE is_reversed = 0),
                    (SELECT COALESCE(MAX(version), 0) FROM schema_migrations)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            *counts = Some(record_counts);
            record_counts
        };
    tracing::debug!(
        filesystem_us = count_started.duration_since(fs_started).as_micros() as u64,
        attachment_and_stat_us = fs_started.duration_since(t0).as_micros() as u64,
        record_counts_us = count_started.elapsed().as_micros() as u64,
        reused_counts,
        "System Health operation timings"
    );

    let mut cp_stmt = conn.prepare(
        "SELECT provider, status, last_success_at, last_error
         FROM cloud_provider_state
         ORDER BY provider ASC",
    )?;
    let cloud_providers = cp_stmt
        .query_map([], |r| {
            Ok(CloudProviderCachedStatus {
                provider: r.get(0)?,
                status: r.get(1)?,
                last_backup_at: r.get(2)?,
                last_error: r.get(3)?,
                is_cached: true,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let last_integrity_check_at = read_metadata_value(conn, "last_integrity_check_at");
    let last_integrity_ok = read_metadata_value(conn, "last_integrity_ok").map(|v| v == "1");
    let last_integrity_mismatches =
        read_metadata_value(conn, "last_integrity_mismatches").and_then(|v| v.parse::<i64>().ok());

    Ok(SystemHealthSummary {
        data_dir: paths.data_dir.to_string_lossy().to_string(),
        backups_dir: paths.backups_dir.to_string_lossy().to_string(),
        db_path: paths.db_path.to_string_lossy().to_string(),
        db_size_bytes,
        wal_size_bytes,
        attachment_count,
        attachment_bytes,
        quarantined_files,
        local_backup_count,
        local_backup_bytes,
        available_disk_bytes: avail_disk,
        customer_count,
        transaction_count,
        invoice_count,
        expense_count,
        schema_version,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        cloud_providers,
        last_integrity_check_at,
        last_integrity_ok,
        last_integrity_mismatches,
        collected_ms: t0.elapsed().as_millis() as i64,
    })
}

/// Counts customer balance mismatches against `transactions` using one grouped SQL pass.
pub fn count_balance_mismatches_single_pass(conn: &Connection) -> AppResult<i64> {
    let mismatches: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM customers c
         LEFT JOIN (
             SELECT customer_id,
                    COALESCE(SUM(CASE
                        WHEN category = 'SALE' AND transaction_type = 'sent' THEN amount_paise - paid_amount_paise
                        WHEN category = 'SALE' AND transaction_type = 'received' THEN -(amount_paise - paid_amount_paise)
                        WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN -amount_paise
                        WHEN category = 'PAYMENT' AND transaction_type IN ('paid', 'sent') THEN amount_paise
                        WHEN category IN ('OPENING', 'ADJUSTMENT') AND doc_kind IN ('OPENING_RECEIVABLE', 'ADJ_RECEIVABLE') THEN amount_paise
                        WHEN category IN ('OPENING', 'ADJUSTMENT') AND doc_kind IN ('OPENING_PAYABLE', 'ADJ_PAYABLE') THEN -amount_paise
                        ELSE 0
                    END), 0) AS computed_due
             FROM transactions
             WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'
             GROUP BY customer_id
         ) tx_bal ON tx_bal.customer_id = c.id
         WHERE c.current_due_paise != COALESCE(tx_bal.computed_due, 0)",
        [],
        |r| r.get(0),
    )?;
    Ok(mismatches)
}

/// Heavy user-triggered integrity verification (PRAGMA integrity_check, FK check,
/// single-pass customer balance reconciliation, attachment consistency).
pub fn run_system_integrity_check(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<SystemIntegrityReport> {
    let t0 = Instant::now();
    let integrity_rows: Vec<String> = conn
        .prepare("PRAGMA integrity_check")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let db_integrity_ok = integrity_rows.len() == 1 && integrity_rows[0] == "ok";
    let foreign_key_ok = verify_foreign_keys(conn)?;
    let customer_balance_mismatches = count_balance_mismatches_single_pass(conn)?;
    let missing_attachments = reconcile_attachments(conn, paths)?;
    let quarantined_files = count_quarantined_files(&paths.quarantine_dir);
    let healthy = db_integrity_ok
        && foreign_key_ok
        && customer_balance_mismatches == 0
        && missing_attachments.is_empty();
    let checked_at = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_integrity_check_at', ?1)",
        params![checked_at],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_integrity_ok', ?1)",
        params![if healthy { "1" } else { "0" }],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_integrity_mismatches', ?1)",
        params![customer_balance_mismatches.to_string()],
    )?;

    Ok(SystemIntegrityReport {
        checked_at,
        db_integrity_ok,
        foreign_key_ok,
        customer_balance_mismatches,
        missing_attachments,
        quarantined_files,
        healthy,
        elapsed_ms: t0.elapsed().as_millis() as i64,
    })
}
