//! Hisab Diagnostics & Integrity Health Checks.

use crate::db::{verify_db_integrity, verify_foreign_keys, DbPaths, SCHEMA_VERSION};
use crate::error::AppResult;
use crate::models::DiagnosticsResponse;
use crate::services::customers::compute_customer_financials;
use rusqlite::Connection;
use std::fs;

pub fn count_balance_mismatches(conn: &Connection) -> AppResult<i64> {
    let mut stmt = conn.prepare("SELECT id, current_due_paise FROM customers")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut mismatches = 0i64;
    for (cid, stored_due) in rows {
        let fin = compute_customer_financials(conn, &cid)?;
        if fin.current_balance_paise != stored_due {
            mismatches += 1;
        }
    }
    Ok(mismatches)
}

pub fn get_diagnostics(conn: &Connection, paths: &DbPaths) -> AppResult<DiagnosticsResponse> {
    let db_size_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0);
    let wal_size_bytes = fs::metadata(paths.db_dir.join("hisab.db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);

    let (attachment_count, attachment_bytes_i64): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM attachments WHERE status = 'COMMITTED'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    let mut stmt = conn.prepare(
        "SELECT id, relative_path FROM attachments WHERE status = 'COMMITTED'",
    )?;
    let att_rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut missing_attachments = Vec::new();
    for (aid, rel) in att_rows {
        if !paths.attachments_dir.join(&rel).exists() {
            missing_attachments.push(format!("{aid} ({rel})"));
        }
    }

    let quarantined_files = fs::read_dir(&paths.quarantine_dir)
        .map(|d| d.filter_map(Result::ok).count())
        .unwrap_or(0);

    let db_integrity_ok = verify_db_integrity(conn).is_ok();
    let foreign_key_ok = verify_foreign_keys(conn).unwrap_or(false);
    let customer_balance_mismatches = count_balance_mismatches(conn)?;
    let schema_version: i64 = conn
        .query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))
        .unwrap_or(SCHEMA_VERSION);
    let app_version: String = conn
        .query_row("SELECT value FROM app_metadata WHERE key = 'app_version'", [], |r| r.get(0))
        .unwrap_or_else(|_| "1.0.0".to_string());
    let source_baseline: String = conn
        .query_row("SELECT value FROM app_metadata WHERE key = 'source_baseline'", [], |r| r.get(0))
        .unwrap_or_else(|_| "aquasync-350367573691f29294153e1e901bac2cdbf72ec9".to_string());

    Ok(DiagnosticsResponse {
        data_dir: paths.data_dir.to_string_lossy().to_string(),
        backups_dir: paths.backups_dir.to_string_lossy().to_string(),
        db_path: paths.db_path.to_string_lossy().to_string(),
        db_size_bytes,
        wal_size_bytes,
        attachment_count,
        attachment_bytes: attachment_bytes_i64.max(0) as u64,
        missing_attachments,
        quarantined_files,
        db_integrity_ok,
        foreign_key_ok,
        customer_balance_mismatches,
        schema_version,
        app_version,
        source_baseline,
    })
}
