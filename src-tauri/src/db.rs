use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::{Path, PathBuf};

pub const HISAB_INITIAL_SQL: &str = include_str!("../migrations/001_hisab_initial.sql");
pub const HISAB_MIGRATION_002_SQL: &str = include_str!("../migrations/002_hisab_cloud_backup.sql");
pub const SCHEMA_VERSION: i64 = 2;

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

    Ok(())
}
