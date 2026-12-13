use crate::auth::DEFAULT_BOOTSTRAP_ARGON2_HASH;
use crate::backup;
use crate::cloud::secrets::{MemorySecretStore, OsKeyringStore, SecretStore};
use crate::dataset_lock::DatasetLock;
use crate::db::{open_connection, open_existing_connection, run_migrations, seed_defaults, DbPaths};
use crate::error::{AppError, AppResult};
use crate::storage::reconcile_attachments;
use chrono::{DateTime, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::Connection;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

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

pub struct AppState {
    pub paths: DbPaths,
    pub conn: Mutex<Option<Connection>>,
    pub backup_lock: Mutex<()>,
    pub cloud_sync_lock: Mutex<()>,
    pub maintenance_lock: Mutex<()>,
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

impl AppState {
    pub fn initialize(data_dir: PathBuf) -> AppResult<Self> {
        ensure_isolated_data_dir(&data_dir, None)?;
        let secrets = build_isolated_secret_store(&data_dir)?;
        Self::initialize_with_secrets(data_dir, secrets)
    }

    pub fn initialize_with_secrets(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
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
                seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH)?;
                mark_initialized(&initialized_marker)?;

                match reconcile_attachments(&conn, &paths) {
                    Ok(mut warns) => startup_warnings.append(&mut warns),
                    Err(e) => startup_warnings.push(format!("Attachment reconciliation warning: {e}")),
                }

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

                if let Err(err) = backup::cleanup_finished_restores(&paths.data_dir) {
                    startup_warnings.push(format!("Restore staging cleanup could not finish: {err}"));
                } else if let Err(err) = backup::enforce_managed_retention(&paths) {
                    startup_warnings.push(format!("Backup retention cleanup warning: {err}"));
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

        let cleanup_exclusive = match dataset_lock.release() {
            Ok(()) => match DatasetLock::exclusive(&paths.data_dir) {
                Ok(ex) => {
                    if let Ok(cleaned) = backup::cleanup_orphaned_staging_dirs(&paths) {
                        if cleaned > 0 {
                            tracing::info!(
                                "Removed {cleaned} orphaned backup staging directory(ies) at startup"
                            );
                        }
                    }
                    if let Ok(entries) = fs::read_dir(&paths.data_dir) {
                        for e in entries.flatten() {
                            let p = e.path();
                            let Ok(meta) = fs::symlink_metadata(&p) else {
                                continue;
                            };
                            if meta.file_type().is_symlink() || !meta.is_dir() {
                                continue;
                            }
                            let n = e.file_name().to_string_lossy().to_string();
                            if n.starts_with(".cloud-staging-") || n.starts_with(".cloud-restore-stage-")
                            {
                                let _ = fs::remove_dir_all(&p);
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
        dataset_lock = cleanup_exclusive;

        Ok(Self {
            paths,
            conn: Mutex::new(active_conn),
            backup_lock: Mutex::new(()),
            cloud_sync_lock: Mutex::new(()),
            maintenance_lock: Mutex::new(()),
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

    /// Runs automatic daily backup off the UI startup path so multi-GB databases launch instantaneously.
    pub fn run_auto_backup_if_due(&self) {
        self.run_auto_backup_if_due_with_clock(Utc::now);
    }

    fn run_auto_backup_if_due_with_clock(&self, clock: impl Fn() -> DateTime<Utc>) {
        let Ok(_maint_guard) = self.maintenance_lock.try_lock() else {
            return;
        };
        let Ok(_bkp_guard) = self.backup_lock.lock() else {
            return;
        };
        if !self.db_integrity_ok.lock().map(|g| *g).unwrap_or(false) {
            return;
        }
        let cfg = self.with_conn(|conn| {
            let row: Option<(i64, String, Option<String>)> = conn
                .query_row(
                    "SELECT auto_backup_enabled, backup_dir, last_auto_backup_at
                     FROM business_profile WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();
            let last_fp: Option<String> = conn
                .query_row(
                    "SELECT value FROM app_metadata WHERE key = 'last_local_auto_backup_fingerprint'",
                    [],
                    |r| r.get(0),
                )
                .ok();
            let cur_fp = crate::cloud::compute_dataset_fingerprint(conn).ok();
            Ok((row, last_fp, cur_fp))
        });
        let Ok((Some((enabled, dir_str, last_at)), last_fp, cur_fp)) = cfg else {
            return;
        };
        if enabled == 0 {
            return;
        }
        let due = match last_at {
            None => true,
            Some(ref s) => DateTime::parse_from_rfc3339(s)
                .map(|dt| {
                    dt.with_timezone(&Kolkata).date_naive() < clock().with_timezone(&Kolkata).date_naive()
                })
                .unwrap_or(true),
        };
        if !due {
            return;
        }
        let custom = if dir_str.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(dir_str.trim()))
        };
        if let (Some(ref prev), Some(ref cur)) = (&last_fp, &cur_fp) {
            if prev == cur {
                let has_valid_backup = backup::list_backups(&self.paths, custom.as_deref())
                    .map(|list| list.iter().any(|b| b.manifest_valid))
                    .unwrap_or(false);
                if has_valid_backup {
                    return;
                }
            }
        }
        let src_conn = match rusqlite::Connection::open_with_flags(
            &self.paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            Ok(c) => {
                let _ = c.busy_timeout(std::time::Duration::from_millis(5000));
                c
            }
            Err(_) => return,
        };
        let bkp_res = backup::create_backup(&src_conn, &self.paths, custom.as_deref(), "daily");
        drop(src_conn);
        match bkp_res {
            Ok(_) => {
                let _ = self.with_conn(|conn| {
                    conn.execute(
                        "UPDATE business_profile SET last_auto_backup_at = ?1 WHERE id = 1",
                        [clock().to_rfc3339()],
                    )?;
                    if let Some(ref cur) = cur_fp {
                        conn.execute(
                            "INSERT OR REPLACE INTO app_metadata (key, value)
                             VALUES ('last_local_auto_backup_fingerprint', ?1)",
                            [cur],
                        )?;
                    }
                    Ok(())
                });
                let is_managed_dir = custom
                    .as_deref()
                    .map(|p| {
                        std::fs::canonicalize(p).ok()
                            == std::fs::canonicalize(&self.paths.backups_dir).ok()
                    })
                    .unwrap_or(true);
                if is_managed_dir {
                    let _ = backup::enforce_managed_retention(&self.paths);
                }
            }
            Err(e) => {
                if let Ok(mut warns) = self.startup_warnings.lock() {
                    warns.push(format!("Auto daily backup failed: {e}"));
                }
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
            crate::services::housekeeping::run_due_maintenance_tasks(conn, &self.paths)
        }) {
            tracing::warn!("Scheduled maintenance failed and remains due: {err}");
        }
    }

    pub fn with_conn<F, T>(&self, f: F) -> AppResult<T>
    where
        F: FnOnce(&mut Connection) -> AppResult<T>,
    {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| AppError::Internal("Database lock poisoned".into()))?;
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
        self.restore_backup_folder(backup_folder, None)
    }

    pub(crate) fn restore_from_cloud_backup_folder(
        &self,
        backup_folder: &Path,
        business_id: &str,
    ) -> AppResult<PathBuf> {
        self.restore_backup_folder(backup_folder, Some(business_id))
    }

    fn restore_backup_folder(
        &self,
        backup_folder: &Path,
        cloud_business_id: Option<&str>,
    ) -> AppResult<PathBuf> {
        let _maint_guard = self
            .maintenance_lock
            .lock()
            .map_err(|_| AppError::Internal("Maintenance lock poisoned".into()))?;
        let _bkp_guard = self
            .backup_lock
            .lock()
            .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;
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

        let restored = match cloud_business_id {
            Some(business_id) => {
                let check_local_generation = *self.db_integrity_ok.lock().unwrap_or_else(|e| e.into_inner());
                backup::validate_and_restore_cloud_backup(
                    &self.paths, backup_folder, business_id, check_local_generation,
                )
            }
            None => backup::validate_and_restore_backup(&self.paths, backup_folder),
        };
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
    use crate::models::CreateCustomerInput;
    use crate::services::customers::create_customer;

    #[test]
    fn scheduled_local_backup_follows_ist_midnight_and_skips_idle_days() {
        let workspace = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            workspace.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        ).unwrap();
        state.with_conn(|conn| {
            conn.execute("UPDATE business_profile SET auto_backup_enabled = 1 WHERE id = 1", [])?;
            Ok(())
        }).unwrap();
        let run = |timestamp: &str| state.run_auto_backup_if_due_with_clock(|| {
            timestamp.parse::<DateTime<Utc>>().unwrap()
        });
        let successful_at = || state.with_conn(|conn| {
            Ok(conn.query_row("SELECT last_auto_backup_at FROM business_profile WHERE id=1", [], |row| row.get::<_, String>(0))?)
        }).unwrap();
        let backups = || backup::list_backups(&state.paths, None).unwrap().len();

        run("2026-12-11T18:20:00Z");
        let first = successful_at();
        assert_eq!(first, "2026-12-11T18:20:00+00:00");
        state.with_conn(|conn| {
            create_customer(conn, CreateCustomerInput {
                name: "IST Backup QA Party".into(),
                phone: None,
                business_name: None,
                gst_number: None,
                address: None,
                notes: None,
                opening_balance_paise: None,
                opening_date: None,
            })?;
            Ok(())
        }).unwrap();
        run("2026-12-11T18:29:59Z");
        assert_eq!(successful_at(), first);
        assert_eq!(backups(), 1);
        run("2026-12-11T18:30:00Z");
        let second = successful_at();
        assert_eq!(second, "2026-12-11T18:30:00+00:00");
        assert_eq!(backups(), 2);

        run("2026-12-11T18:15:00Z");
        for day in 12..=21 {
            run(&format!("2026-12-{day}T18:30:01Z"));
        }
        assert_eq!(successful_at(), second);
        assert_eq!(backups(), 2);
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

        state.run_auto_backup_if_due_with_clock(|| "2026-12-12T18:35:00Z".parse().unwrap());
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
