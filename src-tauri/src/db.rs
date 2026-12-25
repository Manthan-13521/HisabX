use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};

pub const HISAB_INITIAL_SQL: &str = include_str!("../migrations/001_hisab_initial.sql");
pub const HISAB_MIGRATION_002_SQL: &str = include_str!("../migrations/002_hisab_cloud_backup.sql");
pub const HISAB_MIGRATION_003_SQL: &str =
    include_str!("../migrations/003_hisab_payroll_attendance_upgrade.sql");
pub const HISAB_MIGRATION_004_SQL: &str =
    include_str!("../migrations/004_hisab_payroll_advance_idempotency.sql");
pub const HISAB_MIGRATION_005_SQL: &str =
    include_str!("../migrations/005_hisab_smart_data_management.sql");
pub const HISAB_MIGRATION_006_SQL: &str =
    include_str!("../migrations/006_hisab_unified_data_management.sql");
const HISAB_MIGRATION_007_SQL: &str =
    include_str!("../migrations/007_hisab_payment_lookup_indexes.sql");
const HISAB_MIGRATION_008_SQL: &str =
    include_str!("../migrations/008_hisab_attachment_fingerprints.sql");
const HISAB_MIGRATION_009_SQL: &str =
    include_str!("../migrations/009_hisab_cloud_attachment_toggle.sql");
const HISAB_MIGRATION_010_SQL: &str =
    include_str!("../migrations/010_hisab_simplified_ledger_maintenance.sql");
const HISAB_MIGRATION_011_SQL: &str =
    include_str!("../migrations/011_hisab_statutory_archive_and_carry_forward.sql");
const HISAB_MIGRATION_012_SQL: &str =
    include_str!("../migrations/012_hisab_accounting_audit_fixes.sql");
const HISAB_MIGRATION_013_SQL: &str =
    include_str!("../migrations/013_hisab_sales_daily_summaries.sql");
const HISAB_MIGRATION_014_SQL: &str =
    include_str!("../migrations/014_hisab_entry_activity_log.sql");
const HISAB_MIGRATION_015_SQL: &str =
    include_str!("../migrations/015_hisab_perf_indexes_and_revisions.sql");
const HISAB_MIGRATION_016_SQL: &str =
    include_str!("../migrations/016_hisab_compact_party_and_payments.sql");
const HISAB_MIGRATION_017_SQL: &str =
    include_str!("../migrations/017_hisab_dashboard_daily_totals.sql");
const HISAB_MIGRATION_018_SQL: &str =
    include_str!("../migrations/018_hisab_register_performance.sql");
const HISAB_MIGRATION_019_SQL: &str =
    include_str!("../migrations/019_hisab_cleanup_revision.sql");
pub const SCHEMA_VERSION: i64 = 24;

#[derive(Debug, Clone)]
pub struct DbPaths {
    pub data_dir: PathBuf,
    pub db_dir: PathBuf,
    pub db_path: PathBuf,
    pub attachments_dir: PathBuf,
    pub objects_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub quarantine_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub logs_dir: PathBuf,
}

impl DbPaths {
    pub fn from_data_dir(data_dir: PathBuf) -> AppResult<Self> {
        let db_dir = data_dir.join("data");
        let db_path = db_dir.join("hisab.db");
        let attachments_dir = data_dir.join("attachments");
        let objects_dir = attachments_dir.join("objects");
        let thumbs_dir = attachments_dir.join("thumbs");
        let staging_dir = attachments_dir.join("staging");
        let quarantine_dir = attachments_dir.join("quarantine");
        let backups_dir = data_dir.join("backups");
        let logs_dir = data_dir.join("logs");

        for dir in [
            &data_dir,
            &db_dir,
            &attachments_dir,
            &objects_dir,
            &thumbs_dir,
            &staging_dir,
            &quarantine_dir,
            &backups_dir,
            &logs_dir,
        ] {
            ensure_real_dir(dir)?;
        }

        Ok(Self {
            data_dir,
            db_dir,
            db_path,
            attachments_dir,
            objects_dir,
            thumbs_dir,
            staging_dir,
            quarantine_dir,
            backups_dir,
            logs_dir,
        })
    }
}

pub fn apply_pragmas(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        PRAGMA recursive_triggers = ON;
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = FULL;
        PRAGMA secure_delete = ON;
        PRAGMA busy_timeout = 15000;
        PRAGMA wal_autocheckpoint = 1000;
        PRAGMA temp_store = MEMORY;
        PRAGMA cache_size = -262144;
        ",
    )?;
    Ok(())
}

pub fn verify_db_integrity(conn: &Connection) -> AppResult<()> {
    let result: String = conn.query_row("PRAGMA integrity_check;", [], |row| row.get(0))?;
    if result.trim().eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(AppError::DatabaseCorrupted(result))
    }
}

pub fn verify_db_quick(conn: &Connection) -> AppResult<()> {
    let _: i64 = conn.query_row("PRAGMA schema_version;", [], |row| row.get(0))?;
    let _: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master;", [], |row| row.get(0))?;
    Ok(())
}

pub fn verify_foreign_keys(conn: &Connection) -> AppResult<bool> {
    let mut stmt = conn.prepare("PRAGMA foreign_key_check;")?;
    let mut rows = stmt.query([])?;
    Ok(rows.next()?.is_none())
}

pub fn open_connection(db_path: &Path) -> AppResult<Connection> {
    open_connection_with_mode(db_path, !db_path.try_exists()?)
}

pub fn open_existing_connection(db_path: &Path) -> AppResult<Connection> {
    open_connection_with_mode(db_path, false)
}

fn open_connection_with_mode(db_path: &Path, create: bool) -> AppResult<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(db_path, flags)?;
    #[cfg(feature = "qa-instrumentation")]
    let mut conn = conn;
    #[cfg(feature = "qa-instrumentation")]
    crate::qa_trace::attach(&mut conn)?;
    apply_pragmas(&conn)?;
    if !create {
        verify_db_quick(&conn)?;
    }
    Ok(conn)
}

// Evaluate the same one-row-per-invoice view on both sides of a mutation.
// Removing an item can turn a split invoice back into a single-line one.
fn install_product_analysis(tx: &Connection) -> rusqlite::Result<()> {
    tx.execute_batch(include_str!("../migrations/023_product_analysis.sql"))?;
    for (table, key, fields) in [
        ("transactions", "id", "id,category,is_reversed,doc_kind,transaction_type,received_kind,subtotal_paise"),
        ("transaction_items", "transaction_id", "id,transaction_id,name,qty_milli,price_paise,discount_paise,line_order"),
    ] {
        for (event, action, ids) in [
            ("ins", "INSERT".to_string(), format!("NEW.{key}")),
            ("del", "DELETE".to_string(), format!("OLD.{key}")),
            ("upd", format!("UPDATE OF {fields}"), format!("OLD.{key},NEW.{key}")),
        ] {
            // A moved item affects two invoices. Handle each distinct source
            // separately, including when both products have the same name.
            let mut subtract = String::new();
            for (idx, id) in ids.split(',').enumerate() {
                let predicate = if idx == 0 { format!("tx={id}") }
                    else { format!("tx={id} AND NEW.{key}<>OLD.{key}") };
                subtract.push_str(&format!(
                    "DELETE FROM product_analysis_multi WHERE {predicate};
                     UPDATE product_analysis_single
                     SET n=n-1, rev_hi=rev_hi-s.revenue/1000000000, rev_lo=rev_lo-s.revenue%1000000000,
                         qty_hi=qty_hi-s.units/1000000000, qty_lo=qty_lo-s.units%1000000000
                     FROM product_analysis_source s
                     WHERE {predicate} AND NOT s.multiple AND product_analysis_single.product=s.product;
                     DELETE FROM product_analysis_single WHERE product IN
                        (SELECT product FROM product_analysis_source WHERE {predicate}) AND n=0;"
                ));
            }
            tx.execute_batch(&format!(
                "CREATE TRIGGER product_{table}_{event}_before BEFORE {action} ON {table}
                 BEGIN {subtract} END;
                 CREATE TRIGGER product_{table}_{event}_after AFTER {action} ON {table}
                 BEGIN
                    INSERT INTO product_analysis_multi SELECT tx FROM product_analysis_source
                    WHERE tx IN ({ids}) AND multiple;
                    INSERT INTO product_analysis_single
                    SELECT product,1,revenue/1000000000,revenue%1000000000,units/1000000000,units%1000000000
                    FROM product_analysis_source WHERE tx IN ({ids}) AND NOT multiple
                    ON CONFLICT(product) DO UPDATE SET n=n+1,
                        rev_hi=rev_hi+excluded.rev_hi, rev_lo=rev_lo+excluded.rev_lo,
                        qty_hi=qty_hi+excluded.qty_hi, qty_lo=qty_lo+excluded.qty_lo;
                 END;"
            ))?;
        }
    }
    Ok(())
}

pub fn run_migrations(conn: &mut Connection, db_path: &Path, backups_dir: &Path) -> AppResult<i64> {
    let has_migrations_table: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='schema_migrations'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);

    let current_version: i64 = if has_migrations_table {
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    } else {
        0
    };

    if current_version > SCHEMA_VERSION {
        return Err(AppError::DatabaseCorrupted(format!(
            "This database uses schema {current_version}. Open it with a compatible version of Hisab."
        )));
    }

    if current_version < SCHEMA_VERSION {
        if current_version > 0 && db_path.exists() {
            let db_copy_bytes = crate::services::housekeeping::estimate_db_with_wal_bytes(db_path);
            let required_bytes = db_copy_bytes.saturating_add(16 * 1024 * 1024);
            crate::services::housekeeping::ensure_disk_space(
                backups_dir,
                required_bytes,
                "schema migration safety snapshot",
            )?;
            let pre_mig = backups_dir.join(format!(
                "pre_migration_v{}_{}_{}.db",
                current_version,
                Utc::now().format("%Y%m%dT%H%M%SZ"),
                uuid::Uuid::new_v4().simple()
            ));
            let copy_res = (|| -> AppResult<()> {
                let mut dst = Connection::open(&pre_mig)?;
                let backup = rusqlite::backup::Backup::new(conn, &mut dst)?;
                backup.run_to_completion(100, std::time::Duration::from_millis(5), None)?;
                Ok(())
            })();
            if let Err(err) = copy_res {
                let _ = fs::remove_file(&pre_mig);
                return Err(err);
            }
        }

        conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
        let mig_res = (|| -> AppResult<()> {
            let tx = conn.transaction()?;
            if current_version < 1 {
                tx.execute_batch(HISAB_INITIAL_SQL)?;
                let inst_id = uuid::Uuid::new_v4().to_string();
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('db_instance_id', ?1)",
                    rusqlite::params![inst_id],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('app_id', 'hisab')",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('app_version', '1.0.0')",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('source_baseline', 'aquasync-350367573691f29294153e1e901bac2cdbf72ec9')",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('initialized_at', ?1)",
                    rusqlite::params![now_str],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![1, "001_hisab_initial", now_str],
                )?;
            }
            if current_version < 2 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_002_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO cloud_backup_settings (id, updated_at) VALUES (1, ?1)",
                    rusqlite::params![now_str],
                )?;
                for prov in ["google_drive", "cloudflare_r2"] {
                    tx.execute(
                        "INSERT OR IGNORE INTO cloud_provider_state (provider, status, updated_at)
                         VALUES (?1, 'DISABLED', ?2)",
                        rusqlite::params![prov, now_str],
                    )?;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![2, "002_hisab_cloud_backup", now_str],
                )?;
            }
            if current_version < 3 {
                let now_str = Utc::now().to_rfc3339();
                let ist_today = chrono::Utc::now()
                    .with_timezone(&chrono_tz::Asia::Kolkata)
                    .format("%Y-%m-%d")
                    .to_string();
                tx.execute_batch(HISAB_MIGRATION_003_SQL)?;

                // Backfill effective wage history for existing workers (use earliest attendance date
                // if present so historical edits continue using the worker's rate).
                let mut st = tx.prepare(
                    "SELECT ls.id, ls.wage_type, ls.salary_paise, ls.created_at,
                            (SELECT MIN(la.att_date) FROM labour_attendance la WHERE la.labour_id = ls.id)
                     FROM labour_staff ls
                     WHERE NOT EXISTS (
                        SELECT 1 FROM labour_wage_history lwh WHERE lwh.labour_id = ls.id
                     )",
                )?;
                let existing_staff = st
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, Option<String>>(4)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                drop(st);

                for (lid, wt, sal, created_at, min_att) in existing_staff {
                    let created_day = created_at
                        .get(..10)
                        .filter(|s| s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-')
                        .unwrap_or(&ist_today);
                    let eff = match min_att {
                        Some(ref ad) if ad.as_str() < created_day => ad.as_str(),
                        _ => created_day,
                    };
                    tx.execute(
                        "INSERT OR IGNORE INTO labour_wage_history (id, labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, 'Initial wage rate', ?6)",
                        rusqlite::params![
                            uuid::Uuid::new_v4().to_string(),
                            lid,
                            eff,
                            wt,
                            sal,
                            now_str
                        ],
                    )?;
                }

                // Initialize baseline settled amount on legacy non-reversed payouts
                tx.execute(
                    "UPDATE labour_payments
                     SET settled_wages_paise = net_paid_paise
                     WHERE is_reversed = 0 AND settled_wages_paise = 0 AND excess_to_advance_paise = 0 AND net_paid_paise > 0",
                    [],
                )?;

                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![3, "003_hisab_payroll_attendance_upgrade", now_str],
                )?;
            }
            if current_version < 4 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_004_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![4, "004_hisab_payroll_advance_idempotency", now_str],
                )?;
            }
            if current_version < 5 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_005_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![5, "005_hisab_smart_data_management", now_str],
                )?;
            }
            if current_version < 6 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_006_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![6, "006_hisab_unified_data_lifecycle", now_str],
                )?;
            }
            if current_version < 7 {
                tx.execute_batch(HISAB_MIGRATION_007_SQL)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![7, "007_hisab_payment_lookup_indexes", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 8 {
                tx.execute_batch(HISAB_MIGRATION_008_SQL)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![8, "008_hisab_attachment_fingerprints", Utc::now().to_rfc3339()],
                )?;
            }
            let ensure_col = |table: &str, col: &str, alter_sql: &str| -> AppResult<()> {
                let mut st = tx.prepare(&format!("PRAGMA table_info({table})"))?;
                let exists = st
                    .query_map([], |r| r.get::<_, String>(1))?
                    .flatten()
                    .any(|c| c == col);
                drop(st);
                if !exists {
                    tx.execute_batch(alter_sql)?;
                }
                Ok(())
            };
            if current_version < 9 {
                ensure_col(
                    "cloud_backup_settings",
                    "include_attachments",
                    "ALTER TABLE cloud_backup_settings ADD COLUMN include_attachments INTEGER NOT NULL DEFAULT 1 CHECK (include_attachments IN (0, 1));",
                )?;
                ensure_col(
                    "cloud_backup_settings",
                    "latest_cloud_archive_size_bytes",
                    "ALTER TABLE cloud_backup_settings ADD COLUMN latest_cloud_archive_size_bytes INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "cloud_backup_settings",
                    "latest_cloud_archive_attachments_included",
                    "ALTER TABLE cloud_backup_settings ADD COLUMN latest_cloud_archive_attachments_included INTEGER NOT NULL DEFAULT 1 CHECK (latest_cloud_archive_attachments_included IN (0, 1));",
                )?;
                ensure_col(
                    "cloud_backup_settings",
                    "last_cloud_backup_at",
                    "ALTER TABLE cloud_backup_settings ADD COLUMN last_cloud_backup_at TEXT;",
                )?;
                ensure_col(
                    "cloud_backup_records",
                    "attachments_included",
                    "ALTER TABLE cloud_backup_records ADD COLUMN attachments_included INTEGER NOT NULL DEFAULT 1 CHECK (attachments_included IN (0, 1));",
                )?;
                tx.execute(
                    "UPDATE cloud_backup_settings SET interval_hours = 24 WHERE id = 1",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![9, "009_hisab_cloud_attachment_toggle", Utc::now().to_rfc3339()],
                )?;
                let _ = HISAB_MIGRATION_009_SQL;
            }
            if current_version < 10 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_010_SQL)?;
                ensure_col(
                    "customers",
                    "retained_product_sent_paise",
                    "ALTER TABLE customers ADD COLUMN retained_product_sent_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "customers",
                    "retained_product_received_paise",
                    "ALTER TABLE customers ADD COLUMN retained_product_received_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "customers",
                    "retained_payment_received_paise",
                    "ALTER TABLE customers ADD COLUMN retained_payment_received_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "customers",
                    "retained_payment_given_paise",
                    "ALTER TABLE customers ADD COLUMN retained_payment_given_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "cloud_provider_state",
                    "sanitized_cleanup_pending",
                    "ALTER TABLE cloud_provider_state ADD COLUMN sanitized_cleanup_pending INTEGER NOT NULL DEFAULT 0 CHECK (sanitized_cleanup_pending IN (0, 1));",
                )?;
                ensure_col(
                    "cloud_provider_state",
                    "sanitized_target_generation",
                    "ALTER TABLE cloud_provider_state ADD COLUMN sanitized_target_generation INTEGER NOT NULL DEFAULT 0;",
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO maintenance_job_state (id, phase, status_label, updated_at)
                     VALUES (1, 'IDLE', 'Maintenance completed', ?1)",
                    rusqlite::params![now_str],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![10, "010_hisab_simplified_ledger_maintenance", now_str],
                )?;
            }
            if current_version < 11 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_011_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![11, "011_hisab_statutory_archive_and_carry_forward", now_str],
                )?;
            }
            if current_version < 12 {
                let now_str = Utc::now().to_rfc3339();
                ensure_col(
                    "transactions",
                    "received_kind",
                    "ALTER TABLE transactions ADD COLUMN received_kind TEXT CHECK (received_kind IS NULL OR received_kind IN ('PURCHASE', 'SALES_RETURN', 'OTHER'));",
                )?;
                ensure_col(
                    "statutory_archived_transactions",
                    "received_kind",
                    "ALTER TABLE statutory_archived_transactions ADD COLUMN received_kind TEXT CHECK (received_kind IS NULL OR received_kind IN ('PURCHASE', 'SALES_RETURN', 'OTHER'));",
                )?;
                ensure_col(
                    "historical_tx_daily_summaries",
                    "sales_returns_subtotal_paise",
                    "ALTER TABLE historical_tx_daily_summaries ADD COLUMN sales_returns_subtotal_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "historical_tx_daily_summaries",
                    "sales_returns_freight_paise",
                    "ALTER TABLE historical_tx_daily_summaries ADD COLUMN sales_returns_freight_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "historical_tx_daily_summaries",
                    "sales_returns_direct_cost_paise",
                    "ALTER TABLE historical_tx_daily_summaries ADD COLUMN sales_returns_direct_cost_paise INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "historical_tx_daily_summaries",
                    "sales_returns_costed_count",
                    "ALTER TABLE historical_tx_daily_summaries ADD COLUMN sales_returns_costed_count INTEGER NOT NULL DEFAULT 0;",
                )?;
                ensure_col(
                    "historical_tx_daily_summaries",
                    "sales_returns_uncosted_count",
                    "ALTER TABLE historical_tx_daily_summaries ADD COLUMN sales_returns_uncosted_count INTEGER NOT NULL DEFAULT 0;",
                )?;
                tx.execute_batch(HISAB_MIGRATION_012_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![12, "012_hisab_accounting_audit_fixes", now_str],
                )?;
            }
            if current_version < 13 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_013_SQL)?;
                tx.execute("DELETE FROM sales_daily_summaries", [])?;
                tx.execute(
                    "INSERT INTO sales_daily_summaries (
                        summary_date, gross_sales_paise, sales_returns_paise,
                        net_sales_paise, sales_count, returns_count, updated_at
                    )
                    SELECT
                        d,
                        SUM(g),
                        SUM(r),
                        SUM(g) - SUM(r),
                        SUM(sc),
                        SUM(rc),
                        ?1
                    FROM (
                        SELECT
                            tx_date AS d,
                            CASE WHEN transaction_type = 'sent' THEN subtotal_paise ELSE 0 END AS g,
                            CASE WHEN transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN subtotal_paise ELSE 0 END AS r,
                            CASE WHEN transaction_type = 'sent' THEN 1 ELSE 0 END AS sc,
                            CASE WHEN transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN 1 ELSE 0 END AS rc
                        FROM transactions
                        WHERE is_reversed = 0
                          AND doc_kind != 'REVERSAL'
                          AND category = 'SALE'
                          AND (transaction_type = 'sent'
                               OR (transaction_type = 'received' AND received_kind = 'SALES_RETURN'))
                        UNION ALL
                        SELECT
                            summary_date AS d,
                            sales_sent_subtotal_paise AS g,
                            sales_returns_subtotal_paise AS r,
                            sales_sent_count AS sc,
                            0 AS rc
                        FROM historical_tx_daily_summaries
                        WHERE sales_sent_subtotal_paise <> 0
                           OR sales_returns_subtotal_paise <> 0
                           OR sales_sent_count <> 0
                    )
                    GROUP BY d
                    HAVING SUM(g) <> 0 OR SUM(r) <> 0 OR SUM(sc) <> 0 OR SUM(rc) <> 0",
                    rusqlite::params![now_str],
                )?;

                let (exp_gross, exp_returns): (i64, i64) = tx.query_row(
                    "SELECT
                        COALESCE((SELECT SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN subtotal_paise ELSE 0 END)
                                  FROM transactions WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'), 0)
                        + COALESCE((SELECT SUM(sales_sent_subtotal_paise) FROM historical_tx_daily_summaries), 0),
                        COALESCE((SELECT SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN subtotal_paise ELSE 0 END)
                                  FROM transactions WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'), 0)
                        + COALESCE((SELECT SUM(sales_returns_subtotal_paise) FROM historical_tx_daily_summaries), 0)",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let (act_gross, act_returns, act_net): (i64, i64, i64) = tx.query_row(
                    "SELECT COALESCE(SUM(gross_sales_paise), 0),
                            COALESCE(SUM(sales_returns_paise), 0),
                            COALESCE(SUM(net_sales_paise), 0)
                     FROM sales_daily_summaries",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                if act_gross != exp_gross
                    || act_returns != exp_returns
                    || act_net != exp_gross - exp_returns
                {
                    return Err(AppError::DatabaseCorrupted(format!(
                        "Sales daily summary backfill parity failed (expected gross={exp_gross}, returns={exp_returns}; actual gross={act_gross}, returns={act_returns}, net={act_net})"
                    )));
                }

                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![13, "013_hisab_sales_daily_summaries", now_str],
                )?;
            }
            if current_version < 14 {
                let now_str = Utc::now().to_rfc3339();
                tx.execute_batch(HISAB_MIGRATION_014_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![14, "014_hisab_entry_activity_log", now_str],
                )?;
            }
            if current_version < 15 {
                let now_str = Utc::now().to_rfc3339();
                ensure_col(
                    "transactions",
                    "revision",
                    "ALTER TABLE transactions ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;",
                )?;
                ensure_col(
                    "customers",
                    "revision",
                    "ALTER TABLE customers ADD COLUMN revision INTEGER NOT NULL DEFAULT 1;",
                )?;
                tx.execute_batch(HISAB_MIGRATION_015_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![15, "015_hisab_perf_indexes_and_revisions", now_str],
                )?;
            }
            if current_version < 16 {
                tx.execute_batch(HISAB_MIGRATION_016_SQL)?;
                let count_differs: bool = tx.query_row(
                    "SELECT (SELECT COUNT(*) FROM historical_party_daily_summaries) <>
                            (SELECT COUNT(*) FROM historical_party_daily_compact)",
                    [], |row| row.get(0),
                )?;
                let content_differs: bool = tx.query_row(
                    "SELECT EXISTS(
                        SELECT 1 FROM historical_party_daily_summaries old
                        LEFT JOIN historical_party_daily_compact new USING (customer_id, summary_date)
                        WHERE new.customer_id IS NULL OR
                         old.customer_name IS NOT new.customer_name OR
                         old.summary_date_epoch_ms IS NOT new.summary_date_epoch_ms OR
                         old.sales_sent_amount_paise IS NOT new.sales_sent_amount_paise OR
                         old.products_received_amount_paise IS NOT new.products_received_amount_paise OR
                         old.payments_received_paise IS NOT new.payments_received_paise OR
                         old.payments_given_paise IS NOT new.payments_given_paise OR
                         old.adj_receivable_paise IS NOT new.adj_receivable_paise OR
                         old.adj_payable_paise IS NOT new.adj_payable_paise OR
                         old.created_at IS NOT new.created_at OR
                         old.updated_at IS NOT new.updated_at)",
                    [], |row| row.get(0),
                )?;
                if count_differs || content_differs {
                    return Err(AppError::DatabaseCorrupted("Historical party migration parity failed".into()));
                }
                tx.execute_batch(
                    "DROP TABLE historical_party_daily_summaries;
                     ALTER TABLE historical_party_daily_compact RENAME TO historical_party_daily_summaries;",
                )?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (16, ?1, ?2)",
                    rusqlite::params!["016_hisab_compact_party_and_payments", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 17 {
                tx.execute_batch(HISAB_MIGRATION_017_SQL)?;
                let count_matches: bool = tx.query_row(
                    "SELECT (SELECT COUNT(*) FROM transactions) =
                            (SELECT COALESCE(SUM(transaction_count), 0) FROM dashboard_daily_totals)",
                    [], |row| row.get(0),
                )?;
                if !count_matches {
                    return Err(AppError::DatabaseCorrupted("Dashboard daily backfill count mismatch".into()));
                }
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (17, ?1, ?2)",
                    rusqlite::params!["017_hisab_dashboard_daily_totals", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 18 {
                tx.execute_batch(HISAB_MIGRATION_018_SQL)?;
                let matches: bool = tx.query_row(
                    "SELECT (SELECT COUNT(*) FROM active_sales_register_posting) =
                            (SELECT COALESCE(SUM(sale_count), 0) FROM sales_register_daily_totals)",
                    [], |row| row.get(0),
                )?;
                if !matches {
                    return Err(AppError::DatabaseCorrupted("Sales register backfill count mismatch".into()));
                }
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (18, ?1, ?2)",
                    rusqlite::params!["018_hisab_register_performance", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 19 {
                tx.execute_batch(HISAB_MIGRATION_019_SQL)?;
                // Track base inputs and the durable summaries used to authorize
                // cleanup. Session, preview, backup and maintenance bookkeeping
                // must not invalidate approvals.
                for table in [
                    "accounts", "attachments", "attachment_upload_fingerprints",
                    "closed_financial_periods", "customers", "expenses", "expense_categories",
                    "historical_expense_daily_summaries", "historical_party_daily_summaries",
                    "historical_payment_fingerprints", "historical_payroll_daily_summaries",
                    "historical_tx_daily_summaries", "invoice_items", "invoices", "journal_entries",
                    "journal_lines", "labour_advance_entries", "labour_attendance",
                    "labour_monthly_summaries", "labour_payments", "labour_staff", "labour_wage_history",
                    "pending_file_deletions", "statutory_archived_transactions",
                    "statutory_archived_transaction_items", "transaction_items", "transactions",
                ] {
                    for (suffix, event) in [("ins", "INSERT"), ("upd", "UPDATE"), ("del", "DELETE")] {
                        tx.execute_batch(&format!(
                            "CREATE TRIGGER IF NOT EXISTS cleanup_revision_{table}_{suffix} AFTER {event} ON {table}
                             BEGIN UPDATE cleanup_data_revision SET revision = revision + 1 WHERE id = 1; END;"
                        ))?;
                    }
                }
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (19, ?1, ?2)",
                    rusqlite::params!["019_hisab_cleanup_revision", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 20 {
                crate::search_projection::install(&tx)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (20, ?1, ?2)",
                    rusqlite::params!["020_hisab_customer_and_search_projections", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 21 {
                tx.execute_batch(include_str!("../migrations/021_hisab_sales_amount_order.sql"))?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (21, ?1, ?2)",
                    rusqlite::params!["021_hisab_sales_amount_order", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 22 {
                crate::financial_projection::install(&tx)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (22, ?1, ?2)",
                    rusqlite::params!["022_hisab_financial_daily_totals", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 23 {
                install_product_analysis(&tx)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (23, ?1, ?2)",
                    rusqlite::params!["023_product_analysis", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 24 {
                crate::services::customer_codes::install(&tx)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (24, '024_customer_codes', ?1)",
                    [Utc::now().to_rfc3339()],
                )?;
            }
            if !verify_foreign_keys(&tx)? {
                return Err(AppError::DatabaseCorrupted(
                    "Foreign key integrity verification failed during schema migration".into(),
                ));
            }
            #[cfg(test)]
            crate::crash_recovery_tests::before_commit("migration-before-commit", &tx)?;
            tx.commit()?;
            Ok(())
        })();
        let restore_fk_enforcement = conn.execute_batch("PRAGMA foreign_keys = ON;");
        mig_res?;
        restore_fk_enforcement?;
    }

    let final_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;
    Ok(final_version)
}

pub fn get_db_instance_id(conn: &Connection) -> AppResult<String> {
    conn.query_row(
        "SELECT value FROM app_metadata WHERE key = 'db_instance_id'",
        [],
        |r| r.get(0),
    )
    .map_err(|e| AppError::Database(format!("Failed to read db_instance_id: {e}")))
}

pub fn seed_defaults(conn: &Connection, initial_password_hash: &str) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let profile_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM business_profile WHERE id = 1",
        [],
        |r| r.get(0),
    )?;

    if !profile_exists {
        conn.execute(
            "INSERT INTO business_profile (
                id, business_id, name, slug, phone, address, gst_number,
                invoice_description, invoice_terms, cgst_bps, sgst_bps, igst_bps,
                bank_name, bank_branch, bank_account, bank_ifsc,
                theme, auto_backup_enabled, backup_dir, backup_retention_days, updated_at
            ) VALUES (
                1, 'biz_hisab', 'Hisab Business', 'hisab-business', '', '', '',
                '', '', 0, 0, 0,
                '', '', '', '',
                'dark', 1, '', 30, ?1
            )",
            [&now],
        )?;
    }

    let account_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM auth_account WHERE username = 'business'",
        [],
        |r| r.get(0),
    )?;

    if !account_exists {
        let id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO auth_account (
                id, username, password_hash, must_change_password,
                failed_attempts, locked_until, last_login_at, created_at, updated_at
            ) VALUES (?1, 'business', ?2, 1, 0, NULL, NULL, ?3, ?3)",
            rusqlite::params![id, initial_password_hash, now],
        )?;
    }

    crate::services::expenses::seed_default_expense_categories_in_tx(conn)?;
    crate::services::accounting::ensure_system_accounts_in_tx(conn)?;

    conn.execute(
        "INSERT OR IGNORE INTO cloud_backup_settings (id, updated_at) VALUES (1, ?1)",
        [&now],
    )?;
    for prov in ["google_drive", "cloudflare_r2"] {
        conn.execute(
            "INSERT OR IGNORE INTO cloud_provider_state (provider, status, updated_at)
             VALUES (?1, 'DISABLED', ?2)",
            rusqlite::params![prov, now],
        )?;
    }

    conn.execute(
        "INSERT OR IGNORE INTO maintenance_job_state (id, phase, status_label, updated_at)
         VALUES (1, 'IDLE', 'Maintenance completed', ?1)",
        [&now],
    )?;

    Ok(())
}


/// Returns true if `meta` is a symlink or a Windows NTFS reparse point (e.g. junction).
pub fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    let is_link = meta.file_type().is_symlink();
    #[cfg(windows)]
    let is_link = {
        use std::os::windows::fs::MetadataExt;
        is_link || (meta.file_attributes() & 0x400) != 0
    };
    is_link
}

/// Rejects an existing symlink or Windows NTFS reparse point (junction) at `path`.
pub fn reject_reparse_point(path: &Path) -> AppResult<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if is_symlink_or_reparse(&meta) {
                return Err(AppError::Forbidden(format!(
                    "Symlinks and junctions are not permitted in managed storage: {}",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Ensures `path` exists as a real directory without following symlinks or NTFS junctions.
pub fn ensure_real_dir(path: &Path) -> AppResult<()> {
    reject_reparse_point(path)?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.is_dir() {
            return Err(AppError::Storage(format!(
                "Expected directory, found non-directory: {}",
                path.display()
            )));
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            if parent.exists() {
                reject_reparse_point(parent)?;
            } else {
                ensure_real_dir(parent)?;
            }
        }
    }
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            reject_reparse_point(path)?;
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_dir() {
                return Err(AppError::Storage(format!(
                    "Expected directory, found non-directory: {}",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}
