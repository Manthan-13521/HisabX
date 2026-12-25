use crate::auth::DEFAULT_BOOTSTRAP_ARGON2_HASH;
use crate::backup;
use crate::cloud::secrets::{MemorySecretStore, OsKeyringStore, SecretStore};
use crate::dataset_lock::DatasetLock;
use crate::db::{open_connection, open_existing_connection, run_migrations, seed_defaults, DbPaths};
use crate::error::{AppError, AppResult};
use crate::storage::reconcile_attachments;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex};

pub(crate) fn env_truthy(name: &str) -> bool {
    std::env::var(name)
        .map(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("yes")
        })
        .unwrap_or(false)
}

pub fn is_fail_closed_isolation_enabled() -> bool {
    env_truthy("HISAB_FORBID_DEFAULT_DATA_DIR") || env_truthy("HISAB_FAIL_CLOSED_ISOLATION")
}

fn default_os_business_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for home_var in ["HOME", "USERPROFILE"] {
        if let Ok(home) = std::env::var(home_var) {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                let h = PathBuf::from(trimmed);
                dirs.push(h.join("Library").join("Application Support").join("com.hisab.business"));
                dirs.push(h.join("AppData").join("Local").join("com.hisab.business"));
                dirs.push(h.join("AppData").join("Roaming").join("com.hisab.business"));
                dirs.push(h.join(".local").join("share").join("com.hisab.business"));
            }
        }
    }
    for base_var in ["LOCALAPPDATA", "APPDATA", "XDG_DATA_HOME"] {
        if let Ok(base) = std::env::var(base_var) {
            let trimmed = base.trim();
            if !trimmed.is_empty() {
                dirs.push(PathBuf::from(trimmed).join("com.hisab.business"));
            }
        }
    }
    dirs
}

fn normalize_path_with_ancestors(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !current.exists() {
        let Some(name) = current.file_name() else {
            break;
        };
        suffix.push(name.to_os_string());
        if !current.pop() {
            break;
        }
    }
    let mut resolved = fs::canonicalize(&current).unwrap_or(current);
    for part in suffix.into_iter().rev() {
        resolved.push(part);
    }
    let mut cleaned = PathBuf::new();
    for comp in resolved.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                cleaned.pop();
            }
            _ => cleaned.push(comp.as_os_str()),
        }
    }
    cleaned
}

fn path_matches_or_inside(candidate: &Path, forbidden: &Path) -> bool {
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        let c = candidate.to_string_lossy().to_ascii_lowercase();
        let f = forbidden.to_string_lossy().to_ascii_lowercase();
        let f_trim = f.trim_end_matches(['/', '\\']);
        let c_trim = c.trim_end_matches(['/', '\\']);
        if c_trim == f_trim {
            return true;
        }
        c_trim.starts_with(&format!("{f_trim}/")) || c_trim.starts_with(&format!("{f_trim}\\"))
    } else {
        candidate == forbidden || candidate.starts_with(forbidden)
    }
}

pub fn ensure_isolated_data_dir(
    data_dir: &Path,
    runtime_default_dir: Option<&Path>,
) -> AppResult<()> {
    if !is_fail_closed_isolation_enabled() {
        return Ok(());
    }
    if data_dir.as_os_str().is_empty() {
        return Err(AppError::PreconditionFailed(
            "Fail-closed isolation active: resolved data directory is empty".into(),
        ));
    }
    let normalized_target = normalize_path_with_ancestors(data_dir);
    let mut forbidden_roots = default_os_business_dirs();
    if let Some(def) = runtime_default_dir {
        forbidden_roots.push(def.to_path_buf());
    }
    for root in forbidden_roots {
        let norm_root = normalize_path_with_ancestors(&root);
        if path_matches_or_inside(&normalized_target, &norm_root)
            || path_matches_or_inside(data_dir, &root)
        {
            return Err(AppError::PreconditionFailed(format!(
                "Fail-closed isolation blocked access to default OS business data directory: {}",
                data_dir.display()
            )));
        }
    }
    Ok(())
}

fn build_isolated_secret_store(data_dir: &Path) -> AppResult<Arc<dyn SecretStore>> {
    let backend = std::env::var("HISAB_SECRET_BACKEND").unwrap_or_default();
    if backend.trim().eq_ignore_ascii_case("memory") {
        return Ok(Arc::new(MemorySecretStore::new()));
    }
    let explicit_ns = std::env::var("HISAB_KEYRING_NAMESPACE").unwrap_or_default();
    let trimmed_ns = explicit_ns.trim();
    if is_fail_closed_isolation_enabled() && !env_truthy("HISAB_ALLOW_DEFAULT_KEYRING") {
        if trimmed_ns.is_empty()
            || trimmed_ns.eq_ignore_ascii_case("default")
            || trimmed_ns.eq_ignore_ascii_case("com.hisab.business")
        {
            return Err(AppError::PreconditionFailed(
                "Fail-closed isolation active: specify HISAB_SECRET_BACKEND=memory or a non-default HISAB_KEYRING_NAMESPACE".into(),
            ));
        }
    }
    let ns = if !trimmed_ns.is_empty() {
        trimmed_ns.to_string()
    } else {
        data_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "default".into())
    };
    Ok(Arc::new(OsKeyringStore::new(ns)))
}

fn has_recovery_artifacts(paths: &DbPaths, initialized_marker: &Path) -> AppResult<bool> {
    if initialized_marker.try_exists()?
        || paths.db_dir.join("hisab.db-wal").try_exists()?
        || paths.db_dir.join("hisab.db-shm").try_exists()?
        || paths.db_dir.join(".hisab.db.restoring").try_exists()?
        || fs::read_dir(&paths.objects_dir)?.next().transpose()?.is_some()
    {
        return Ok(true);
    }
    for entry in fs::read_dir(&paths.backups_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("hisab_backup_") || name.starts_with("backup_") || name.starts_with("pre_migration_") || name.starts_with("pre_restore_") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn mark_initialized(path: &Path) -> AppResult<()> {
    match fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(marker) => marker.sync_all()?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// One entry per dataset and query family. Both counters are connection-scoped.
#[derive(Default)]
struct SnapshotCache<T> {
    revision: Option<(u64, i64)>,
    data: T,
}

impl<T: Default> SnapshotCache<T> {
    fn read<R>(
        &mut self,
        conn: &Connection,
        changes_before_auth: u64,
        mut query: impl FnMut(&Connection, &mut T) -> AppResult<R>,
    ) -> AppResult<R> {
        let data_version = || conn.pragma_query_value(None, "data_version", |row| row.get::<_, i64>(0));
        let before = data_version()?;
        if self.revision != Some((changes_before_auth, before)) {
            *self = Self::default();
        }

        let snapshot = conn.unchecked_transaction()?;
        let result = query(&snapshot, &mut self.data)?;
        snapshot.commit()?;
        if data_version()? == before {
            self.revision = Some((conn.total_changes(), before));
            return Ok(result);
        }

        // A different connection committed during this read. Take a fresh,
        // uncached snapshot instead of pairing earlier totals with newer rows.
        *self = Self::default();
        let snapshot = conn.unchecked_transaction()?;
        let result = query(&snapshot, &mut T::default())?;
        snapshot.commit()?;
        Ok(result)
    }
}

struct PendingWriter<'a>(&'a AtomicUsize);

impl Drop for PendingWriter<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct AppState {
    pub paths: DbPaths,
    pub conn: Mutex<Option<Connection>>,
    pending_writers: Arc<AtomicUsize>,
    read_conn: Mutex<Option<Connection>>,
    register_conn: Mutex<Option<Connection>>,
    sales_conn: Mutex<Option<Connection>>,
    ledger_conn: Mutex<Option<Connection>>,
    report_conn: Mutex<Option<Connection>>,
    pub backup_lock: Mutex<()>,
    pub(crate) cloud_progress: Option<Box<dyn Fn(&str, &str) + Send + Sync>>,
    pub cloud_sync_lock: Mutex<()>,
    pub maintenance_lock: Mutex<()>,
    pub(crate) pending_maintenance_worker: Mutex<()>,
    pub export_lock: Mutex<()>,
    pub secrets: Arc<dyn SecretStore>,
    pub db_integrity_ok: Mutex<bool>,
    pub db_integrity_error: Mutex<Option<String>>,
    pub startup_warnings: Mutex<Vec<String>>,
    dataset_lock: Mutex<Option<DatasetLock>>,
    payment_totals: Mutex<SnapshotCache<crate::services::ledger::PaymentTotalsCache>>,
    dashboard: Mutex<SnapshotCache<DashboardCache>>,
    health_counts: Mutex<SnapshotCache<Option<crate::services::system_health::HealthRecordCounts>>>,
}

type DashboardCache = Option<(crate::models::DateRangeFilter, crate::models::DashboardStatsResponse)>;

pub(crate) fn daily_backup_time(conn: &rusqlite::Connection) -> AppResult<chrono::NaiveTime> {
    let text: Option<String> = conn.query_row(
        "SELECT value FROM app_metadata WHERE key='daily_backup_time'", [], |r| r.get(0)
    ).optional()?;
    chrono::NaiveTime::parse_from_str(text.as_deref().unwrap_or("10:00"), "%H:%M")
        .map_err(|_| AppError::Validation("Invalid saved daily backup time".into()))
}

impl AppState {
    pub fn initialize(data_dir: PathBuf) -> AppResult<Self> {
        ensure_isolated_data_dir(&data_dir, None)?;
        let secrets = build_isolated_secret_store(&data_dir)?;
        Self::initialize_with_secrets(data_dir, secrets)
    }

    pub(crate) fn initialize_for_desktop(data_dir: PathBuf) -> AppResult<Self> {
        ensure_isolated_data_dir(&data_dir, None)?;
        let secrets = build_isolated_secret_store(&data_dir)?;
        Self::initialize_core(data_dir, secrets, true)
    }

    pub fn initialize_with_secrets(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
    ) -> AppResult<Self> {
        let state = Self::initialize_core(data_dir, secrets, false)?;
        if state.db_integrity_ok.lock().is_ok_and(|valid| *valid) {
            if let Err(error) = state.run_startup_backup_maintenance() {
                if let Ok(mut warnings) = state.startup_warnings.lock() {
                    warnings.push(format!("Startup backup maintenance could not finish: {error}"));
                }
            }
        }
        Ok(state)
    }

    fn initialize_core(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
        defer_scheduled_work: bool,
    ) -> AppResult<Self> {
        ensure_isolated_data_dir(&data_dir, None)?;
        let mut dataset_lock = DatasetLock::shared(&data_dir)?;
        if backup::restore_pending(&data_dir)? {
            dataset_lock.release()?;
            let recovery_lock = DatasetLock::exclusive(&data_dir)?;
            let paths = DbPaths::from_data_dir(data_dir.clone())?;
            backup::recover_pending_restore(&paths)?;
            recovery_lock.release()?;
            dataset_lock = DatasetLock::shared(&data_dir)?;
        }
        backup::require_no_pending_restore(&data_dir)?;
        let paths = DbPaths::from_data_dir(data_dir)?;
        let mut db_integrity_ok = true;
        let mut db_integrity_error = None;
        let mut startup_warnings = Vec::new();
        let mut active_conn = None;

        let initialized_marker = paths.data_dir.join(".hisab-initialized");
        // An interrupted backup can occupy the space required by migration or
        // SQLite startup writes. Reclaim staging only with exclusive dataset access.
        {
            dataset_lock = match dataset_lock.release() {
                Ok(()) => match DatasetLock::exclusive(&paths.data_dir) {
                    Ok(ex) => {
                        // Finished install markers must be retired before deciding
                        // whether old backup staging is still owned by a restore.
                        backup::require_no_pending_restore(&paths.data_dir)?;
                        {
                            backup::cleanup_finished_restores(&paths.data_dir)?;
                            for entry in fs::read_dir(&paths.backups_dir)? {
                                let entry = entry?;
                                if entry.file_name().to_string_lossy().strip_prefix(".hisab-pre-restore-stage-")
                                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                                    && entry.file_type()?.is_dir()
                                    && !crate::db::is_symlink_or_reparse(&fs::symlink_metadata(entry.path())?) {
                                    if let Err(error) = fs::remove_dir_all(entry.path()) {
                                        startup_warnings.push(format!("Restore staging cleanup failed: {error}"));
                                    }
                                }
                            }
                        }
                        match backup::cleanup_orphaned_staging_dirs(&paths) {
                            Ok(cleaned) if cleaned > 0 => {
                                tracing::info!(
                                    "Removed {cleaned} orphaned backup staging directory(ies) at startup"
                                );
                            }
                            Ok(_) => {}
                            Err(error) => startup_warnings.push(format!("Backup staging cleanup could not finish: {error}")),
                        }
                        if let Ok(entries) = fs::read_dir(&paths.data_dir) {
                            for e in entries.flatten() {
                                let p = e.path();
                                let Ok(meta) = fs::symlink_metadata(&p) else {
                                    continue;
                                };
                                if crate::db::is_symlink_or_reparse(&meta) || !meta.is_dir() {
                                    continue;
                                }
                                let n = e.file_name().to_string_lossy().to_string();
                                if n.starts_with(".cloud-staging-") || n.starts_with(".cloud-restore-stage-")
                                {
                                    if let Err(error) = fs::remove_dir_all(&p) {
                                        startup_warnings.push(format!("Temporary recovery cleanup could not finish: {error}"));
                                    }
                                }
                            }
                        }
                        let _ = ex.release();
                        DatasetLock::shared(&paths.data_dir)?
                    }
                    Err(_) => DatasetLock::shared(&paths.data_dir)?,
                },
                Err(e) => return Err(e),
            };
        }
        backup::require_no_pending_restore(&paths.data_dir)?;
        let opened = if paths.db_path.try_exists()? {
            open_existing_connection(&paths.db_path)
        } else {
            if has_recovery_artifacts(&paths, &initialized_marker)? {
                return Err(AppError::Storage(format!(
                    "Existing Hisab database is missing at {}. Restore the database file or choose the original data directory before restarting. No replacement database was created.",
                    paths.db_path.display()
                )));
            }
            open_connection(&paths.db_path)
        };
        match opened {
            Ok(mut conn) => {
                run_migrations(&mut conn, &paths.db_path, &paths.backups_dir)?;
                let seed = conn.transaction()?;
                seed_defaults(&seed, DEFAULT_BOOTSTRAP_ARGON2_HASH)?;
                seed.commit()?;
                mark_initialized(&initialized_marker)?;

                match reconcile_attachments(&conn, &paths) {
                    Ok(mut warns) => startup_warnings.append(&mut warns),
                    Err(e) => startup_warnings.push(format!("Attachment reconciliation warning: {e}")),
                }

                // The desktop scheduler already runs these jobs after opening
                // the window. Attachment and interrupted-restore recovery stay
                // synchronous because they establish a usable dataset.
                if !defer_scheduled_work {
                    if let Err(err) = crate::services::labour::reconcile_and_prune_attendance_retention(&mut conn) {
                        let warn = format!("Attendance retention cleanup could not complete: {err}");
                        let _ = crate::services::labour::set_retention_warning(&conn, Some(&warn));
                        startup_warnings.push(warn);
                    }
                    if let Err(err) = crate::services::housekeeping::run_automatic_housekeeping(&conn, &paths) {
                        startup_warnings.push(format!("Automatic housekeeping warning: {err}"));
                    }
                    if let Err(err) = crate::services::ledger::purge_expired_entry_activity_if_needed(&conn) {
                        startup_warnings.push(format!("Entry metadata cleanup warning: {err}"));
                    }
                }

                active_conn = Some(conn);
            }
            Err(AppError::DatabaseCorrupted(msg)) => {
                // Never delete or recreate a damaged database automatically!
                db_integrity_ok = false;
                db_integrity_error = Some(msg.clone());
                startup_warnings.push(format!(
                    "CRITICAL: Database integrity check failed ({}). Use Backup Restore to recover safely.",
                    msg
                ));
            }
            Err(e) => return Err(e),
        }

        Ok(Self {
            paths,
            conn: Mutex::new(active_conn),
            pending_writers: Arc::default(),
            read_conn: Mutex::new(None),
            register_conn: Mutex::new(None),
            sales_conn: Mutex::new(None),
            ledger_conn: Mutex::new(None),
            report_conn: Mutex::new(None),
            backup_lock: Mutex::new(()),
            cloud_progress: None,
            cloud_sync_lock: Mutex::new(()),
            maintenance_lock: Mutex::new(()),
            pending_maintenance_worker: Mutex::new(()),
            export_lock: Mutex::new(()),
            secrets,
            db_integrity_ok: Mutex::new(db_integrity_ok),
            db_integrity_error: Mutex::new(db_integrity_error),
            startup_warnings: Mutex::new(startup_warnings),
            dataset_lock: Mutex::new(Some(dataset_lock)),
            payment_totals: Mutex::default(),
            dashboard: Mutex::default(),
            health_counts: Mutex::default(),
        })
    }

    /// Verifies recovery points after the desktop has started.
    pub fn run_startup_backup_maintenance(&self) -> AppResult<()> {
        let _backup = self.backup_lock.lock()
            .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;
        backup::enforce_managed_retention(&self.paths)?;
        Ok(())
    }

    pub(crate) fn optimize_query_planner(&self) -> bool {
        let Ok(_maintenance) = self.maintenance_lock.try_lock() else { return false };
        if self.pending_writers.load(Ordering::Relaxed) != 0
            || !self.db_integrity_ok.lock().is_ok_and(|ok| *ok)
        {
            return false;
        }
        let optimize = || -> AppResult<()> {
            let mut conn = Connection::open_with_flags(
                &self.paths.db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            conn.busy_timeout(std::time::Duration::ZERO)?;
            let pending_writers = self.pending_writers.clone();
            conn.progress_handler(1_000, Some(move || pending_writers.load(Ordering::Relaxed) != 0))?;
            // SQLite chooses which indexes merit bounded analysis. A foreground
            // command can interrupt that analysis before waiting on SQLite.
            conn.execute_batch("PRAGMA analysis_limit = 800; PRAGMA optimize = 0x10002;")?;
            Ok(())
        };
        match optimize() {
            Ok(()) => true,
            Err(error) => {
                tracing::debug!(%error, "Query statistics maintenance deferred");
                false
            }
        }
    }

    pub(crate) fn open_snapshot_source(&self) -> AppResult<Connection> {
        let conn = Connection::open_with_flags(
            &self.paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))?;
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA cache_size = -32768;")?;
        #[cfg(feature = "qa-instrumentation")]
        {
            let mut conn = conn;
            crate::qa_trace::attach(&mut conn)?;
            Ok(conn)
        }
        #[cfg(not(feature = "qa-instrumentation"))]
        Ok(conn)
    }

    pub(crate) fn compute_cloud_backup_fingerprint(&self) -> AppResult<String> {
        // The restore path holds this same gate while replacing the files.
        let _reader = self.report_conn.lock()
            .map_err(|_| AppError::Internal("Report connection lock poisoned".into()))?;
        let source = self.open_snapshot_source()?;
        crate::cloud::compute_dataset_fingerprint(&source)
    }

    /// A bounded, reusable WAL reader. Restore drains and closes it before replacing the file.
    pub(crate) fn with_authorized_reader<T>(
        &self,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        self.with_reader(&self.read_conn, token, query)
    }

    pub(crate) fn with_register_reader<T>(
        &self,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        self.with_reader(&self.register_conn, token, query)
    }

    pub(crate) fn with_sales_reader<T>(
        &self,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        self.with_reader(&self.sales_conn, token, query)
    }

    pub(crate) fn with_ledger_reader<T>(
        &self,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        self.with_reader(&self.ledger_conn, token, query)
    }

    pub(crate) fn with_report_reader<T>(
        &self,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        self.with_reader(&self.report_conn, token, query)
    }

    fn with_reader<T>(
        &self,
        slot: &Mutex<Option<Connection>>,
        token: &str,
        query: impl FnOnce(&Connection) -> AppResult<T>,
    ) -> AppResult<T> {
        #[cfg(feature = "qa-instrumentation")]
        let wait_started = std::time::Instant::now();
        let mut reader = slot.lock()
            .map_err(|_| AppError::Internal("Read connection lock poisoned".into()))?;
        #[cfg(feature = "qa-instrumentation")]
        crate::qa_trace::event(serde_json::json!({
            "kind": "reader_lock_acquired", "wait_us": wait_started.elapsed().as_micros(),
        }));
        if !*self.db_integrity_ok.lock()
            .map_err(|_| AppError::Internal("Integrity lock poisoned".into()))? {
            return Err(AppError::DatabaseCorrupted("The active workspace is unavailable".into()));
        }
        if reader.is_none() {
            *reader = Some(self.open_snapshot_source()?);
        }
        let reader = reader.as_mut().expect("reader opened while holding the read lock");
        let authorized_query = |conn: &Connection| {
            let snapshot = conn.unchecked_transaction()?;
            crate::auth::require_read_session(&snapshot, token)?;
            let result = query(&snapshot)?;
            snapshot.commit()?;
            Ok(result)
        };
        if let Some(canceled) = crate::command_dispatch::read_cancellation() {
            use std::sync::atomic::Ordering;
            if canceled.load(Ordering::Relaxed) {
                return Err(AppError::Conflict("Search replaced by a newer request.".into()));
            }
            let flag = canceled.clone();
            reader.progress_handler(1_000, Some(move || flag.load(Ordering::Relaxed)))?;
            struct ResetProgress<'a>(&'a mut Connection);
            impl Drop for ResetProgress<'_> {
                fn drop(&mut self) {
                    let _ = self.0.progress_handler(0, None::<fn() -> bool>);
                }
            }
            let read = ResetProgress(reader);
            let result = authorized_query(read.0);
            if canceled.load(Ordering::Relaxed) {
                return Err(AppError::Conflict("Search replaced by a newer request.".into()));
            }
            return result;
        }
        authorized_query(reader)
    }

    pub fn run_auto_backup_if_due(&self) {
        self.run_auto_backup_if_due_with_clock(Utc::now);
    }

    fn run_auto_backup_if_due_with_clock(&self, clock: impl Fn() -> DateTime<Utc>) {
        let Ok(_maint_guard) = self.maintenance_lock.try_lock() else {
            return;
        };
        let Ok(_bkp_guard) = self.backup_lock.try_lock() else {
            return;
        };
        if !self.db_integrity_ok.lock().map(|g| *g).unwrap_or(false) {
            return;
        }
        let now = clock().with_timezone(&chrono::Local);
        let result = (|| -> AppResult<()> {
            let (enabled, dir, last, scheduled, job) = self.with_conn(|conn| {
                let (enabled, dir, last) = conn.query_row(
                    "SELECT auto_backup_enabled, backup_dir, last_auto_backup_at FROM business_profile WHERE id=1",
                    [], |r| Ok((r.get::<_,bool>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?)))?;
                Ok((enabled, dir, last, daily_backup_time(conn)?,
                    crate::services::maintenance::get_maintenance_status(conn)?))
            })?;
            let cleanup = job.pending_local_backup;
            if (!enabled && !cleanup) || now.time() < scheduled
                || last.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .is_some_and(|dt| dt.with_timezone(&chrono::Local).date_naive() >= now.date_naive())
                || (cleanup && job.phase != "BACKUP_CLEANUP_PENDING")
                || backup::has_active_restore_work(&self.paths)? {
                return Ok(());
            }
            let source = self.open_snapshot_source()?;
            let custom = (!dir.trim().is_empty()).then(|| Path::new(dir.trim()));
            if cleanup {
                backup::resume_sanitized_local_backup(&source, &self.paths, job.target_cleanup_generation)?;
            } else {
                let label = format!("daily_{}", now.format("%Y%m%d"));
                if !backup::published_daily(&source, custom.unwrap_or(&self.paths.backups_dir), &label)? {
                    backup::create_backup(&source, &self.paths, custom, &label)?;
                }
            }
            drop(source);
            self.with_conn(|conn| {
                let tx = conn.unchecked_transaction()?;
                let stamp = now.with_timezone(&Utc).to_rfc3339();
                if cleanup {
                    let cloud: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM cloud_provider_state WHERE sanitized_cleanup_pending=1)", [], |r| r.get(0))?;
                    let changed = tx.execute("UPDATE maintenance_job_state SET pending_local_backup=0,
                        pending_cloud_backup=?1, cloud_cleanup_pending=?1, updated_at=?2,
                        phase=CASE WHEN ?1 THEN 'BACKUP_CLEANUP_PENDING' ELSE 'COMPLETED' END,
                        status_label=CASE WHEN ?1 THEN 'Old cloud backups may contain deleted records. Reconnect to finish cleanup.' ELSE 'Maintenance completed' END,
                        completed_at=CASE WHEN ?1 THEN NULL ELSE ?2 END, last_error=NULL
                        WHERE id=1 AND target_cleanup_generation=?3 AND pending_attachments=0 AND pending_optimize=0
                        AND phase='BACKUP_CLEANUP_PENDING'", rusqlite::params![cloud, stamp, job.target_cleanup_generation])?;
                    if changed != 1 { return Err(AppError::Conflict("Cleanup changed during backup".into())); }
                }
                tx.execute("UPDATE business_profile SET last_auto_backup_at=?1 WHERE id=1", [&stamp])?;
                tx.commit()?;
                Ok(())
            })?;
            if !cleanup && custom.is_none_or(|p| p.canonicalize().ok() == self.paths.backups_dir.canonicalize().ok()) {
                backup::enforce_managed_retention(&self.paths)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let message = format!("Auto daily backup failed: {error}");
            if let Err(write_error) = self.with_conn(|c| {
                c.execute("UPDATE maintenance_job_state SET last_error=?1 WHERE id=1
                    AND pending_local_backup=1 AND phase='BACKUP_CLEANUP_PENDING'", [&message])?;
                Ok(())
            }) { tracing::warn!("Could not record backup failure: {write_error}"); }
            tracing::warn!("{message}");
            if let Ok(mut warnings) = self.startup_warnings.lock() {
                if !warnings.contains(&message) { warnings.push(message); }
            }
        }
    }

    /// Safely finalizes & prunes attendance older than 3 calendar months if a calendar month rollover
    /// occurred while Hisab remained continuously open.
    pub fn run_payroll_retention_if_due(&self) {
        if !self.db_integrity_ok.lock().map(|g| *g).unwrap_or(false) {
            return;
        }
        let res = self.with_conn(crate::services::labour::reconcile_retention_if_month_changed);
        if let Err(err) = res {
            let warn = format!("Attendance retention cleanup could not complete: {err}");
            let _ = self.with_conn(|conn| crate::services::labour::set_retention_warning(conn, Some(&warn)));
            if let Ok(mut warns) = self.startup_warnings.lock() {
                if !warns.iter().any(|w| w == &warn) {
                    warns.push(warn);
                }
            }
        }
        if let Err(err) = self.with_conn(|conn| {
            crate::services::ledger::purge_expired_entry_activity_if_needed(conn)?;
            crate::services::housekeeping::run_due_maintenance_tasks(conn, &self.paths)
        }) {
            tracing::warn!("Scheduled maintenance failed and remains due: {err}");
        }
    }

    pub fn with_conn<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T>,
    {
        self.pending_writers.fetch_add(1, Ordering::Relaxed);
        let _pending = PendingWriter(&self.pending_writers);
        #[cfg(feature = "qa-instrumentation")]
        let wait_started = std::time::Instant::now();
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
        #[cfg(feature = "qa-instrumentation")]
        crate::qa_trace::event(serde_json::json!({
            "kind":"writer_lock_acquired", "wait_us":wait_started.elapsed().as_micros()
        }));
        let Some(ref mut conn) = *guard else {
            let err_msg = self
                .db_integrity_error
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| "Database unavailable or corrupted".into());
            return Err(AppError::DatabaseCorrupted(err_msg));
        };
        f(conn)
    }

    pub fn read_payments(
        &self,
        token: &str,
        filter: &crate::models::TransactionFilter,
    ) -> AppResult<crate::models::PaymentsPageResponse> {
        self.with_authorized_cached_read(token, &self.payment_totals, |conn, cache| {
            crate::services::ledger::list_payments_cached(conn, filter, cache)
        })
    }

    pub fn read_system_health(&self, token: &str) -> AppResult<crate::models::SystemHealthSummary> {
        self.with_authorized_cached_read(token, &self.health_counts, |conn, cache| {
            crate::services::system_health::get_system_health_cached(conn, &self.paths, cache)
        })
    }

    pub fn read_dashboard(
        &self,
        token: &str,
        filter: &crate::models::DateRangeFilter,
    ) -> AppResult<crate::models::DashboardStatsResponse> {
        self.with_authorized_cached_read(token, &self.dashboard, |conn, cache| {
            if let Some((previous, stats)) = cache {
                if previous == filter {
                    return Ok(stats.clone());
                }
            }
            let stats = crate::services::analytics::get_dashboard_stats(conn, filter)?;
            *cache = Some((filter.clone(), stats.clone()));
            Ok(stats)
        })
    }

    fn with_authorized_cached_read<T: Default, R>(
        &self,
        token: &str,
        cache: &Mutex<SnapshotCache<T>>,
        query: impl FnMut(&Connection, &mut T) -> AppResult<R>,
    ) -> AppResult<R> {
        self.with_conn(|conn| {
            // Session validation only updates last_seen_at for a valid session.
            // Compare with the preceding change count so paging does not evict itself.
            let changes_before_auth = conn.total_changes();
            crate::auth::require_session(conn, token)?;
            cache.lock().map_err(|_| AppError::Internal("Read cache lock poisoned".into()))?
                .read(conn, changes_before_auth, query)
        })
    }

    pub fn restore_from_backup_folder(&self, backup_folder: &std::path::Path) -> AppResult<PathBuf> {
        self.restore_local_backup_with_progress(backup_folder, &|_| {})
    }

    pub(crate) fn restore_local_backup_with_progress(
        &self,
        backup_folder: &Path,
        phase: &dyn Fn(&'static str),
    ) -> AppResult<PathBuf> {
        self.restore_backup_folder(backup_folder, None, phase)
    }

    pub(crate) fn restore_from_cloud_backup_folder(
        &self,
        backup_folder: &Path,
        business_id: &str,
        phase: &dyn Fn(&'static str),
    ) -> AppResult<PathBuf> {
        self.restore_backup_folder(backup_folder, Some(business_id), phase)
    }

    fn restore_backup_folder(
        &self,
        backup_folder: &Path,
        cloud_business_id: Option<&str>,
        phase: &dyn Fn(&'static str),
    ) -> AppResult<PathBuf> {
        // Cloud restore already owns the sync gate. Never wait in reverse lock order.
        let _maint_guard = self.maintenance_lock.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => AppError::Conflict(
                "Maintenance is running. Retry restoration after it completes.".into(),
            ),
            std::sync::TryLockError::Poisoned(_) => AppError::Internal("Maintenance lock poisoned".into()),
        })?;
        let _bkp_guard = self
            .backup_lock
            .lock()
            .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;
        // Stage and verify the selected snapshot while ordinary reads and writes
        // remain available. The cleanup and backup gates serialize its lineage.
        let staged = backup::prepare_restore(&self.paths, backup_folder, cloud_business_id, phase)?;
        let mut readers = [&self.read_conn, &self.register_conn, &self.report_conn, &self.sales_conn, &self.ledger_conn]
            .into_iter()
            .map(|slot| slot.lock().map_err(|_| AppError::Internal("Read connection lock poisoned".into())))
            .collect::<AppResult<Vec<_>>>()?;
        for reader in &mut readers {
            **reader = None;
        }
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
        let mut lease = self.dataset_lock.lock()
            .map_err(|_| AppError::Internal("Dataset lock poisoned".into()))?;
        // SQLite counters restart when the connection is reopened.
        *self.payment_totals.lock().unwrap_or_else(|err| err.into_inner()) = SnapshotCache::default();
        *self.dashboard.lock().unwrap_or_else(|err| err.into_inner()) = SnapshotCache::default();
        *self.health_counts.lock().unwrap_or_else(|err| err.into_inner()) = SnapshotCache::default();
        if let Some(conn) = guard.take() {
            conn.close().map_err(|(conn, err)| {
                *guard = Some(conn);
                AppError::from(err)
            })?;
        }
        if let Some(shared) = lease.take() {
            shared.release()?;
        }

        let cloud_source = cloud_business_id.map(|business_id| {
            let check_local_generation = *self.db_integrity_ok.lock().unwrap_or_else(|e| e.into_inner());
            (business_id, check_local_generation)
        });
        let restored = backup::publish_restore(&self.paths, staged, cloud_source, phase);
        // A published snapshot must be replayed before any connection can see the dataset.
        match DatasetLock::for_cli(&self.paths.data_dir) {
            Ok(shared) => {
                let reopened = open_existing_connection(&self.paths.db_path);
                *lease = Some(shared);
                match reopened {
                    Ok(mut conn) => {
                        let post_restore = if restored.is_ok() {
                            run_migrations(&mut conn, &self.paths.db_path, &self.paths.backups_dir)
                                .and_then(|_| {
                                    crate::services::ledger::purge_expired_entry_activity_if_needed(&conn)?;
                                    Ok(())
                                })
                        } else {
                            Ok(())
                        };
                        *guard = Some(conn);
                        if let Err(err) = post_restore {
                            return Err(err);
                        }
                    }
                    Err(error) if restored.is_ok() => return Err(error),
                    Err(_) => (),
                }
            }
            Err(error) if restored.is_ok() => return Err(error),
            Err(_) => (),
        }
        let pre_dir = restored?;
        if let Ok(mut ok) = self.db_integrity_ok.lock() {
            *ok = true;
        }
        if let Ok(mut err) = self.db_integrity_error.lock() {
            *err = None;
        }
        // Drop DB/lease borrows before retention (still serialized under _bkp_guard).
        drop(guard);
        drop(lease);
        drop(readers);
        let _ = backup::enforce_managed_retention(&self.paths);
        Ok(pre_dir)
    }

    /// Checkpoints and truncates the SQLite WAL file cleanly when idle or shutting down.
    pub fn checkpoint_wal_truncate(&self) {
        if let Ok(guard) = self.conn.lock() {
            if let Some(ref conn) = *guard {
                let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.checkpoint_wal_truncate();
    }
}

#[cfg(test)]
mod daily_backup_tests {
    use super::*;


    #[test]
    fn disconnect_preserves_cloud_cleanup_and_refresh_reports_missing_credentials() {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(root.path().to_owned(), Arc::new(MemorySecretStore::new())).unwrap();
        state.with_conn(|c| {
            c.execute("UPDATE cloud_backup_settings SET google_drive_enabled=1",[])?;
            c.execute("UPDATE cloud_provider_state SET sanitized_cleanup_pending=1, sanitized_target_generation=7 WHERE provider='google_drive'",[])?;
            Ok(())
        }).unwrap();
        assert!(crate::cloud::sync::get_cloud_storage_usage(&state, true).is_err());
        crate::cloud::sync::disconnect_google_drive(&state).unwrap();
        state.with_conn(|c| {
            let flags:(bool,i64) = c.query_row("SELECT sanitized_cleanup_pending,sanitized_target_generation FROM cloud_provider_state WHERE provider='google_drive'",[],|r| Ok((r.get(0)?,r.get(1)?)))?;
            assert_eq!(flags,(true,7));
            Ok(())
        }).unwrap();
    }

    #[test]
    fn startup_reclaims_interrupted_restore_and_backup_stages() {
        let root = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(root.path().to_owned()).unwrap();
        let stages = [
            root.path().join(".hisab-restore-preparing-aB3456"),
            paths.backups_dir.join(format!(".hisab-pre-restore-stage-{}", uuid::Uuid::new_v4())),
            paths.backups_dir.join(".staging_hisab_backup_demo"),
        ];
        for dir in &stages { fs::create_dir_all(dir).unwrap(); }
        let _state = AppState::initialize_with_secrets(root.path().to_owned(), Arc::new(MemorySecretStore::new())).unwrap();
        for dir in stages { assert!(!dir.exists(), "{}", dir.display()); }
    }

    #[test]
    fn damaged_backup_is_visible() {
        let root = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(root.path().to_owned()).unwrap();
        let dir = paths.backups_dir.join("hisab_backup_broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"), b"{").unwrap();
        let list = backup::list_backups(&paths,None).unwrap();
        assert_eq!(list.len(),1);
        assert!(!list[0].manifest_valid);
    }

    #[test]
    fn startup_defers_retention_until_window_maintenance() {
        let workspace = tempfile::tempdir().unwrap();
        let initialize = || AppState::initialize_core(
            workspace.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
            true,
        ).unwrap();
        let state = initialize();
        state.with_conn(|conn| {
            for index in 0..4 {
                backup::create_backup(conn, &state.paths, None, &format!("startup-{index}"))?;
            }
            Ok(())
        }).unwrap();
        drop(state);

        let reopened = initialize();
        assert_eq!(backup::list_backups(&reopened.paths, None).unwrap().len(), 4);
        reopened.run_startup_backup_maintenance().unwrap();
        assert_eq!(backup::list_backups(&reopened.paths, None).unwrap().len(), 3);
    }

    #[test]
    fn scheduled_backup_local_cutoff_restart_and_catchup() {
        use chrono::{Local,TimeZone};
        let root = tempfile::tempdir().unwrap();
        let open = || AppState::initialize_with_secrets(root.path().to_owned(), Arc::new(MemorySecretStore::new())).unwrap();
        let run = |state: &AppState,d,h,m| state.run_auto_backup_if_due_with_clock(||
            Local.with_ymd_and_hms(2026,12,d,h,m,0).unwrap().with_timezone(&Utc));
        let state = open();
        state.with_conn(|c| {c.execute("UPDATE business_profile SET auto_backup_enabled=1",[])?;Ok(())}).unwrap();
        run(&state,11,9,59);
        assert!(backup::list_backups(&state.paths,None).unwrap().is_empty());
        run(&state,11,10,0);
        assert_eq!(backup::list_backups(&state.paths,None).unwrap().len(),1);
        drop(state);
        let state = open();
        // Simulate process loss after publication, before the success timestamp.
        state.with_conn(|c| { c.execute("UPDATE business_profile SET last_auto_backup_at=NULL",[])?; Ok(()) }).unwrap();
        run(&state,11,15,0);
        run(&state,12,9,59);
        assert_eq!(backup::list_backups(&state.paths,None).unwrap().len(),1);
        run(&state,12,15,0);
        run(&state,12,16,0);
        assert_eq!(backup::list_backups(&state.paths,None).unwrap().len(),2);
    }

    #[test]
    fn scheduled_local_backup_caps_regular_and_pre_restore_recovery_points() {
        let workspace = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            workspace.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        ).unwrap();
        let latest = state.with_conn(|conn| {
            conn.execute("UPDATE business_profile SET auto_backup_enabled = 1 WHERE id = 1", [])?;
            backup::create_backup(conn, &state.paths, None, "first")?;
            backup::create_backup(conn, &state.paths, None, "second")
        }).unwrap();
        let pre_restore = state.restore_from_backup_folder(Path::new(&latest.path)).unwrap();
        assert!(pre_restore.is_dir());
        let managed_count = || fs::read_dir(&state.paths.backups_dir).unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("hisab_backup_") || name.starts_with("pre_restore_"))
            .count();
        assert_eq!(managed_count(), 3);

        state.run_auto_backup_if_due_with_clock(|| chrono::NaiveDate::from_ymd_opt(2026,12,12).unwrap().and_hms_opt(12,0,0).unwrap().and_local_timezone(chrono::Local).unwrap().with_timezone(&Utc));
        assert_eq!(backup::list_backups(&state.paths, None).unwrap().iter().filter(|backup| backup.manifest_valid).count(), 2);
        assert!(pre_restore.is_dir());
        assert_eq!(managed_count(), 3, "A scheduled backup must cap managed recovery points after a restore");
    }

}

#[cfg(test)]
mod read_cache_tests {
    use super::*;

    #[test]
    fn report_cache_retries_when_another_connection_commits_during_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache-fixture.db");
        let reader = crate::db::open_connection(&path).unwrap();
        let writer = crate::db::open_existing_connection(&path).unwrap();
        reader.execute_batch("CREATE TABLE totals (paise INTEGER); INSERT INTO totals VALUES (700);").unwrap();
        let mut cache = SnapshotCache::<Option<i64>>::default();
        let mut reads = 0;
        let current = cache.read(&reader, reader.total_changes(), |snapshot, cached| {
            let value = snapshot.query_row("SELECT paise FROM totals", [], |row| row.get::<_, i64>(0))?;
            reads += 1;
            if reads == 1 {
                assert_eq!(value, 700);
                writer.execute("UPDATE totals SET paise = 925", [])?;
                let same_snapshot: i64 = snapshot.query_row("SELECT paise FROM totals", [], |row| row.get(0))?;
                assert_eq!(same_snapshot, 700);
            }
            *cached = Some(value);
            Ok(value)
        }).unwrap();
        assert_eq!(reads, 2);
        assert_eq!(current, 925);
        assert!(cache.revision.is_none());
        assert!(cache.data.is_none());
    }

    #[test]
    fn cached_payment_totals_and_health_counts_follow_writes_and_restore() {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            root.path().to_path_buf(), Arc::new(MemorySecretStore::new()),
        ).unwrap();
        let token = "isolated-read-cache-qa";
        let customer_id = state.with_conn(|conn| {
            conn.execute("UPDATE auth_account SET must_change_password=0", [])?;
            conn.execute(
                "INSERT INTO auth_sessions (token_hash,account_id,created_at,expires_at,last_seen_at)
                 SELECT ?1,id,'2026-01-01T00:00:00+00:00','2099-01-01T00:00:00+00:00','2026-01-01T00:00:00+00:00'
                 FROM auth_account", [crate::auth::hash_session_token(token)],
            )?;
            let customer = crate::services::customers::create_customer(conn, crate::models::CreateCustomerInput {
                name: "QA cache customer".into(), phone: None, business_name: None,
                gst_number: None, address: None, notes: None, opening_balance_paise: None,
                opening_date: None,
            })?;
            Ok(customer.id)
        }).unwrap();

        let filter = crate::models::TransactionFilter {
            include_reversed: Some(false), limit: Some(1), ..Default::default()
        };
        let payment = |id: &str, amount: i64| crate::models::CreatePaymentInput {
            customer_id: customer_id.clone(), date: Some("2026-12-10".into()),
            payment_type: "received".into(), amount_paise: amount,
            payment_method: "cash".into(), reference_no: id.into(),
            notes: None, receipt_attachment_id: None, allow_duplicate: false,
            idempotency_key: format!("cache-test-{id}"),
        };
        state.with_conn(|conn| crate::services::ledger::create_payment(conn, payment("qa-first", 199))).unwrap();
        let archived = state.with_conn(|conn| backup::create_backup(conn, &state.paths, None, "read-cache")).unwrap();

        assert_eq!(state.read_payments(token, &filter).unwrap().summary.total_receipts_paise, 199);
        let mut next = filter.clone();
        next.page = Some(2);
        let page = state.read_payments(token, &next).unwrap();
        assert_eq!(page.total, 1);
        assert!(page.data.is_empty());
        let count = state.with_conn(|conn| Ok(conn.total_changes())).unwrap();
        assert_eq!(state.payment_totals.lock().unwrap().revision.unwrap().0, count);

        assert_eq!(state.read_system_health(token).unwrap().transaction_count, 1);
        let period = crate::models::DateRangeFilter::default();
        assert_eq!(state.read_dashboard(token, &period).unwrap().payments_received_paise, 199);
        assert_eq!(state.read_dashboard(token, &period).unwrap().recent_transactions.len(), 1);
        let excluded = crate::models::DateRangeFilter {
            start_date: Some("2026-12-11".into()),
            ..Default::default()
        };
        assert_eq!(state.read_dashboard(token, &excluded).unwrap().payments_received_paise, 0);
        assert_eq!(state.read_dashboard(token, &period).unwrap().payments_received_paise, 199);
        let (second, _) = state.with_conn(|conn| {
            crate::services::ledger::create_payment(conn, payment("qa-second", 301))
        }).unwrap();
        assert_eq!(state.read_payments(token, &filter).unwrap().summary.total_receipts_paise, 500);
        assert_eq!(state.read_system_health(token).unwrap().transaction_count, 2);
        assert_eq!(state.read_dashboard(token, &period).unwrap().payments_received_paise, 500);

        let mut writer = crate::db::open_existing_connection(&state.paths.db_path).unwrap();
        crate::services::engine::reverse_transaction(&mut writer, crate::models::ReverseTransactionInput {
            original_tx_id: second.id, reason: "QA cached totals reversal".into(),
            date: Some("2026-12-10".into()), idempotency_key: "cache-test-reversal".into(),
        }).unwrap();
        assert_eq!(state.read_payments(token, &filter).unwrap().summary.total_receipts_paise, 199);
        assert_eq!(state.read_dashboard(token, &period).unwrap().payments_received_paise, 199);
        drop(writer);

        state.restore_from_backup_folder(Path::new(&archived.path)).unwrap();
        assert!(state.payment_totals.lock().unwrap().revision.is_none());
        assert!(state.health_counts.lock().unwrap().revision.is_none());
        assert!(state.dashboard.lock().unwrap().revision.is_none());
        assert!(state.read_payments(token, &filter).is_err(), "restore clears sessions");
        assert!(state.read_dashboard(token, &period).is_err());
        assert_eq!(state.with_conn(|conn| {
            Ok(crate::services::ledger::list_payments_with_summary(conn, &filter)?.summary.total_receipts_paise)
        }).unwrap(), 199);
    }
}
