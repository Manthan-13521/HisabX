use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};

pub const INITIAL_MIGRATION_SQL: &str = include_str!("../migrations/001_initial.sql");
pub const PERF_INDEXES_MIGRATION_SQL: &str = include_str!("../migrations/002_perf_indexes.sql");
pub const ANALYTICS_COV_MIGRATION_SQL: &str = include_str!("../migrations/003_analytics_cov.sql");
pub const V1_1_AI_MIGRATION_SQL: &str = include_str!("../migrations/004_v1_1_ai_automation.sql");
pub const V1_2_BUSINESS_LOGIC_SQL: &str = include_str!("../migrations/005_v1_2_business_logic.sql");
pub const V1_3_ERP_CORE_SQL: &str = include_str!("../migrations/006_v1_3_erp_core.sql");
pub const V1_3_1_HARDENING_SQL: &str = include_str!("../migrations/007_v1_3_1_hardening.sql");
pub const V1_4_COST_PLANNING_SQL: &str = include_str!("../migrations/008_v1_4_cost_planning.sql");
const SALES_RETURN_SOURCE_SQL: &str = include_str!("../migrations/009_sales_return_source.sql");
pub const SCHEMA_VERSION: i64 = 9;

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
        let db_path = db_dir.join("aquasync.db");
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
            fs::create_dir_all(dir)?;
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
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = FULL;
        PRAGMA busy_timeout = 15000;
        PRAGMA wal_autocheckpoint = 1000;
        PRAGMA temp_store = MEMORY;
        PRAGMA cache_size = -65536;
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

/// O(1) startup header & schema page validation (<2ms even on multi-GB DBs).
/// Full B-tree verification (`verify_db_integrity`) runs on Restore & Settings Diagnostics.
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
    apply_pragmas(&conn)?;
    if !create {
        verify_db_quick(&conn)?;
    }
    Ok(conn)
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

    if current_version < SCHEMA_VERSION {
        // Pre-migration safety backup if existing database has prior schema
        if current_version > 0 && db_path.exists() {
            let pre_mig = backups_dir.join(format!(
                "pre_migration_v{}_{}.db",
                current_version,
                Utc::now().format("%Y%m%dT%H%M%SZ")
            ));
            let mut dst = Connection::open(&pre_mig)?;
            {
                let backup = rusqlite::backup::Backup::new(conn, &mut dst)?;
                backup.run_to_completion(100, std::time::Duration::from_millis(5), None)?;
            }
        }

        // Disable FK enforcement outside transaction so table rebuilds can proceed safely;
        // always restored on exit (success or error).
        conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
        let mig_res = (|| -> AppResult<()> {
            let tx = conn.transaction()?;
            if current_version < 1 {
                tx.execute_batch(INITIAL_MIGRATION_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![1, "001_initial", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 2 {
                tx.execute_batch(PERF_INDEXES_MIGRATION_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![2, "002_perf_indexes", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 3 {
                tx.execute_batch(ANALYTICS_COV_MIGRATION_SQL)?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![3, "003_analytics_cov", Utc::now().to_rfc3339()],
                )?;
            }
            if current_version < 4 {
                tx.execute_batch(V1_1_AI_MIGRATION_SQL)?;
                let inst_id = uuid::Uuid::new_v4().to_string();
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('db_instance_id', ?1)",
                    rusqlite::params![inst_id],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('app_version', '1.1.0')",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('initialized_at', ?1)",
                    rusqlite::params![now_str],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![4, "004_v1_1_ai_automation", now_str],
                )?;
            }
            if current_version < 5 {
                tx.execute_batch(V1_2_BUSINESS_LOGIC_SQL)?;
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "UPDATE app_metadata SET value = '1.2.0' WHERE key = 'app_version'",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![5, "005_v1_2_business_logic", now_str],
                )?;
            }
            if current_version < 6 {
                tx.execute_batch(V1_3_ERP_CORE_SQL)?;
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "UPDATE app_metadata SET value = '1.3.0' WHERE key = 'app_version'",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![6, "006_v1_3_erp_core", now_str],
                )?;
                crate::services::accounting::ensure_gl_backfilled_in_tx(&tx)?;
            }
            if current_version < 7 {
                tx.execute_batch(V1_3_1_HARDENING_SQL)?;
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![7, "007_v1_3_1_hardening", now_str],
                )?;
            }
            if current_version < 8 {
                tx.execute_batch(V1_4_COST_PLANNING_SQL)?;
                let now_str = Utc::now().to_rfc3339();
                tx.execute(
                    "UPDATE app_metadata SET value = '1.4.0' WHERE key = 'app_version'",
                    [],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![8, "008_v1_4_cost_planning", now_str],
                )?;
            }
            if current_version < 9 {
                tx.execute_batch(SALES_RETURN_SOURCE_SQL)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
                    rusqlite::params![9, "009_sales_return_source", Utc::now().to_rfc3339()],
                )?;
            }
            tx.commit()?;
            Ok(())
        })();
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        mig_res?;
        if !verify_foreign_keys(conn)? {
            return Err(AppError::DatabaseCorrupted(
                "Foreign key integrity verification failed after schema migration".into(),
            ));
        }
    }

    // Ensure idempotent V1.4 covering indexes exist on already-upgraded v8 databases
    let _ = conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tx_items_item_v14_cov
             ON transaction_items(item_id, transaction_id, qty_milli, price_paise, discount_paise, cogs_paise)
             WHERE item_id IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_tx_v14_cost_cov
             ON transactions(id, is_reversed, category, transaction_type, doc_kind, tx_date_epoch_ms);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_invoices_sale_tx_unique
             ON invoices(sale_transaction_id)
             WHERE sale_transaction_id IS NOT NULL;",
    );

    // Defensive check in case v4 table exists without instance id
    let has_instance: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM app_metadata WHERE key = 'db_instance_id'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if has_instance == 0 {
        let inst_id = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('db_instance_id', ?1)",
            rusqlite::params![inst_id],
        )?;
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
                invoice_description, cgst_bps, sgst_bps, igst_bps,
                bank_name, bank_branch, bank_account, bank_ifsc,
                theme, auto_backup_enabled, backup_dir, backup_retention_days, updated_at
            ) VALUES (
                1, 'biz_primary', 'AquaSync Business', 'aquasync-business', '', '', '',
                '', 0, 0, 0,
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

    let has_accounts_table: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'accounts'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if has_accounts_table {
        crate::services::accounting::ensure_gl_backfilled_in_tx(conn)?;
    }

    Ok(())
}
