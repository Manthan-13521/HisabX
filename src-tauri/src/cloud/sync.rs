//! Cloud backup coordinator, background once-daily change-aware scheduler,
//! independent dual-provider rotation (strictly keeping latest 2 verified backups
//! per provider), and disaster recovery orchestration.

use crate::backup;
use crate::cloud::crypto::encrypt_backup_folder_to_file_with_options;
use crate::cloud::crypto::decrypt_backup_file_to_folder;
use crate::cloud::google_drive;
use crate::cloud::r2::{self, R2Config, R2_FREE_TIER_STORAGE_BYTES};
use crate::cloud::secrets::{
    SECRET_GOOGLE_CLIENT_SECRET, SECRET_GOOGLE_TOKENS, SECRET_R2_ACCESS_KEY_ID,
    SECRET_R2_SECRET_ACCESS_KEY, SECRET_RECOVERY_PASSWORD,
};
use crate::cloud::{
    compute_dataset_fingerprint, sort_remote_backups_desc, CloudBackupOverview, CloudProviderKind,
    CloudProviderStatusView, CloudRemoteBackup, CloudStorageUsageView, CloudSyncRunResult,
    ProviderSyncOutcome, SaveR2ConfigInput, UpdateCloudSettingsInput, CLOUD_RETENTION_KEEP_COUNT,
};
use crate::db::DbPaths;
use crate::error::{AppError, AppResult};
use crate::services::housekeeping::dir_size_bytes;
use crate::state::AppState;
use argon2::password_hash::SaltString;
use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use chrono::{DateTime, Duration, Local, Utc};
use rand::rngs::OsRng;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

pub const DAILY_SCHEDULE_INTERVAL_HOURS: i64 = 24;

#[derive(Debug, Clone)]
pub struct CloudSettingsRow {
    pub auto_cloud_enabled: bool,
    pub include_attachments: bool,
    pub interval_hours: i64,
    pub google_drive_enabled: bool,
    pub google_client_id: String,
    pub google_account_email: String,
    pub google_folder_id: String,
    pub r2_enabled: bool,
    pub r2_account_id: String,
    pub r2_bucket_name: String,
    pub r2_endpoint_override: String,
    pub google_endpoint_override: String,
    pub recovery_key_configured: bool,
    pub recovery_key_kdf_salt: String,
    pub recovery_key_check_hash: String,
    pub latest_cloud_archive_size_bytes: u64,
    pub latest_cloud_archive_attachments_included: bool,
    pub last_cloud_backup_at: Option<String>,
}

#[derive(Debug, Clone)]
struct ProviderStateRow {
    provider: String,
    status: String,
    last_sync_at: Option<String>,
    last_success_at: Option<String>,
    next_scheduled_at: Option<String>,
    last_uploaded_fingerprint: String,
    total_bytes_used: u64,
    quota_total_bytes: Option<u64>,
    quota_used_bytes: Option<u64>,
    pending_upload: bool,
    pending_reason: String,
    last_error: Option<String>,
    consecutive_failures: i64,
    sanitized_cleanup_pending: bool,
    #[allow(dead_code)]
    sanitized_target_generation: i64,
}

pub fn load_cloud_settings(conn: &Connection) -> AppResult<CloudSettingsRow> {
    let effective_env_google_cid = std::env::var("HISAB_GOOGLE_CLIENT_ID").unwrap_or_default();
    conn.query_row(
        "SELECT auto_cloud_enabled, include_attachments, interval_hours,
                google_drive_enabled, google_client_id, google_account_email, google_folder_id,
                r2_enabled, r2_account_id, r2_bucket_name,
                r2_endpoint_override, google_endpoint_override,
                recovery_key_configured, recovery_key_kdf_salt, recovery_key_check_hash,
                latest_cloud_archive_size_bytes, latest_cloud_archive_attachments_included,
                last_cloud_backup_at
         FROM cloud_backup_settings WHERE id = 1",
        [],
        |r| {
            let db_cid: String = r.get(4)?;
            let cid = if db_cid.trim().is_empty() {
                effective_env_google_cid.clone()
            } else {
                db_cid
            };
            Ok(CloudSettingsRow {
                auto_cloud_enabled: r.get::<_, i64>(0)? != 0,
                include_attachments: r.get::<_, i64>(1)? != 0,
                interval_hours: r.get(2)?,
                google_drive_enabled: r.get::<_, i64>(3)? != 0,
                google_client_id: cid,
                google_account_email: r.get(5)?,
                google_folder_id: r.get(6)?,
                r2_enabled: r.get::<_, i64>(7)? != 0,
                r2_account_id: r.get(8)?,
                r2_bucket_name: r.get(9)?,
                r2_endpoint_override: r.get(10)?,
                google_endpoint_override: r.get(11)?,
                recovery_key_configured: r.get::<_, i64>(12)? != 0,
                recovery_key_kdf_salt: r.get(13)?,
                recovery_key_check_hash: r.get(14)?,
                latest_cloud_archive_size_bytes: r.get::<_, i64>(15)?.max(0) as u64,
                latest_cloud_archive_attachments_included: r.get::<_, i64>(16)? != 0,
                last_cloud_backup_at: r.get(17)?,
            })
        },
    )
    .map_err(AppError::from)
}

fn load_provider_state(conn: &Connection, provider: &str) -> AppResult<ProviderStateRow> {
    conn.query_row(
        "SELECT provider, status, last_sync_at, last_success_at, next_scheduled_at,
                last_uploaded_fingerprint, total_bytes_used,
                quota_total_bytes, quota_used_bytes, pending_upload, pending_reason,
                last_error, consecutive_failures,
                sanitized_cleanup_pending, sanitized_target_generation
         FROM cloud_provider_state WHERE provider = ?1",
        [provider],
        |r| {
            Ok(ProviderStateRow {
                provider: r.get(0)?,
                status: r.get(1)?,
                last_sync_at: r.get(2)?,
                last_success_at: r.get(3)?,
                next_scheduled_at: r.get(4)?,
                last_uploaded_fingerprint: r.get(5)?,
                total_bytes_used: r.get::<_, i64>(6)?.max(0) as u64,
                quota_total_bytes: r.get::<_, Option<i64>>(7)?.map(|v| v.max(0) as u64),
                quota_used_bytes: r.get::<_, Option<i64>>(8)?.map(|v| v.max(0) as u64),
                pending_upload: r.get::<_, i64>(9)? != 0,
                pending_reason: r.get(10)?,
                last_error: r.get(11)?,
                consecutive_failures: r.get(12)?,
                sanitized_cleanup_pending: r.get::<_, i64>(13)? != 0,
                sanitized_target_generation: r.get::<_, i64>(14)?,
            })
        },
    )
    .map_err(AppError::from)
}

fn list_cached_provider_records(
    conn: &Connection,
    provider: &str,
) -> AppResult<Vec<CloudRemoteBackup>> {
    let mut stmt = conn.prepare(
        "SELECT provider, remote_id, remote_name, business_id, business_name,
                backup_id, created_at, ciphertext_size_bytes, plaintext_size_bytes,
                ciphertext_sha256, manifest_sha256, dataset_fingerprint, verified,
                attachments_included
         FROM cloud_backup_records
         WHERE provider = ?1
         ORDER BY created_at DESC, backup_id DESC",
    )?;
    let rows = stmt.query_map([provider], |r| {
        Ok(CloudRemoteBackup {
            provider: r.get(0)?,
            remote_id: r.get(1)?,
            remote_name: r.get(2)?,
            business_id: r.get(3)?,
            business_name: r.get(4)?,
            backup_id: r.get(5)?,
            created_at: r.get(6)?,
            ciphertext_size_bytes: r.get::<_, i64>(7)?.max(0) as u64,
            plaintext_size_bytes: r.get::<_, i64>(8)?.max(0) as u64,
            ciphertext_sha256: r.get(9)?,
            manifest_sha256: r.get(10)?,
            dataset_fingerprint: r.get(11)?,
            verified: r.get::<_, i64>(12)? != 0,
            attachments_included: r.get::<_, i64>(13)? != 0,
        })
    })?;
    let mut list: Vec<CloudRemoteBackup> = rows.collect::<Result<_, _>>()?;
    sort_remote_backups_desc(&mut list);
    Ok(list)
}

fn replace_cached_provider_records(
    conn: &mut Connection,
    provider: &str,
    records: &[CloudRemoteBackup],
) -> AppResult<()> {
    let tx = conn.transaction()?;
    write_cached_provider_records(&tx, provider, records)?;
    tx.commit()?;
    Ok(())
}

fn write_cached_provider_records(
    conn: &Connection,
    provider: &str,
    records: &[CloudRemoteBackup],
) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "DELETE FROM cloud_backup_records WHERE provider = ?1",
        [provider],
    )?;
    for rec in records {
        let id = format!("{}:{}", provider, rec.remote_id);
        conn.execute(
            "INSERT INTO cloud_backup_records (
                id, provider, business_id, business_name, backup_id, remote_id, remote_name,
                created_at, ciphertext_size_bytes, plaintext_size_bytes,
                ciphertext_sha256, manifest_sha256, dataset_fingerprint, verified,
                attachments_included, synced_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                id,
                provider,
                rec.business_id,
                rec.business_name,
                rec.backup_id,
                rec.remote_id,
                rec.remote_name,
                rec.created_at,
                rec.ciphertext_size_bytes as i64,
                rec.plaintext_size_bytes as i64,
                rec.ciphertext_sha256,
                rec.manifest_sha256,
                rec.dataset_fingerprint,
                i64::from(rec.verified),
                i64::from(rec.attachments_included),
                now,
            ],
        )?;
    }
    Ok(())
}

fn build_quota_metrics(
    provider: &str,
    row: &ProviderStateRow,
    backups: &[CloudRemoteBackup],
    db_file_size_estimate: u64,
) -> (u64, Option<String>) {
    let latest_backup_bytes = backups
        .first()
        .map(|b| b.ciphertext_size_bytes)
        .unwrap_or_else(|| (db_file_size_estimate / 2).max(1024));
    let peak = row.total_bytes_used.saturating_add(latest_backup_bytes);

    let warn = match provider {
        "google_drive" => {
            if let (Some(total), Some(used)) = (row.quota_total_bytes, row.quota_used_bytes) {
                if total > 0 && used.saturating_add(latest_backup_bytes) >= (total * 85) / 100 {
                    Some(format!(
                        "Google Drive storage is near capacity ({:.1}% used including 3rd-backup rotation buffer).",
                        ((used as f64) / (total as f64)) * 100.0
                    ))
                } else {
                    None
                }
            } else {
                None
            }
        }
        "cloudflare_r2" => {
            if peak >= (R2_FREE_TIER_STORAGE_BYTES * 80) / 100 {
                Some(
                    "Cloudflare R2 managed backup footprint is approaching the 10 GB/month free-tier allowance."
                        .into(),
                )
            } else {
                None
            }
        }
        _ => None,
    };
    (peak, warn)
}

pub fn get_cloud_overview(state: &AppState) -> AppResult<CloudBackupOverview> {
    let db_size = fs::metadata(&state.paths.db_path).map(|m| m.len()).unwrap_or(0);
    state.with_conn(|conn| {
        let settings = load_cloud_settings(conn)?;
        let gd_state = load_provider_state(conn, "google_drive")?;
        let r2_state = load_provider_state(conn, "cloudflare_r2")?;
        let gd_backups = list_cached_provider_records(conn, "google_drive")?;
        let r2_backups = list_cached_provider_records(conn, "cloudflare_r2")?;

        let gd_connected = settings.google_drive_enabled
            && state
                .secrets
                .get_secret(SECRET_GOOGLE_TOKENS)
                .ok()
                .flatten()
                .is_some();
        let r2_connected = settings.r2_enabled
            && !settings.r2_account_id.trim().is_empty()
            && !settings.r2_bucket_name.trim().is_empty()
            && state
                .secrets
                .get_secret(SECRET_R2_ACCESS_KEY_ID)
                .ok()
                .flatten()
                .is_some();

        let fingerprint = if gd_connected || r2_connected {
            compute_dataset_fingerprint(conn)?
        } else {
            String::new()
        };
        let recovery_key_available = state
            .secrets
            .get_secret(SECRET_RECOVERY_PASSWORD)
            .ok()
            .flatten()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        let recovery_key_configured = settings.recovery_key_configured && recovery_key_available;

        let (gd_peak, gd_warn) = build_quota_metrics("google_drive", &gd_state, &gd_backups, db_size);
        let (r2_peak, r2_warn) = build_quota_metrics("cloudflare_r2", &r2_state, &r2_backups, db_size);

        let data_changed = (gd_connected && gd_state.last_uploaded_fingerprint != fingerprint)
            || (r2_connected && r2_state.last_uploaded_fingerprint != fingerprint);

        let latest_size = if settings.latest_cloud_archive_size_bytes > 0 {
            Some(settings.latest_cloud_archive_size_bytes)
        } else {
            conn.query_row(
                "SELECT ciphertext_size_bytes FROM cloud_backup_records
                 WHERE verified = 1 ORDER BY created_at DESC, backup_id DESC LIMIT 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .ok()
            .map(|v| v.max(0) as u64)
        };
        let latest_att = if settings.latest_cloud_archive_size_bytes > 0 {
            Some(settings.latest_cloud_archive_attachments_included)
        } else {
            conn.query_row(
                "SELECT attachments_included FROM cloud_backup_records
                 WHERE verified = 1 ORDER BY created_at DESC, backup_id DESC LIMIT 1",
                [],
                |r| Ok(r.get::<_, i64>(0)? != 0),
            )
            .ok()
        };
        let last_ok = pick_latest_timestamp(&[
            settings.last_cloud_backup_at.as_deref(),
            gd_state.last_success_at.as_deref(),
            r2_state.last_success_at.as_deref(),
        ]);

        let mut warnings = Vec::new();
        for (label, enabled, connected, st) in [
            ("Google Drive", settings.google_drive_enabled, gd_connected, &gd_state),
            ("Cloudflare R2", settings.r2_enabled, r2_connected, &r2_state),
        ] {
            if st.sanitized_cleanup_pending {
                warnings.push(format!("{label} may still contain deleted records. Cleanup is pending."));
            }
            if !enabled {
                continue;
            }
            if !connected || st.status == "AUTH_EXPIRED" {
                warnings.push(format!("{label} needs reconnection."));
            } else if st.status == "ERROR" {
                warnings.push(format!("{label} backup failed and is queued to retry."));
            } else if st.last_success_at.is_none() {
                warnings.push(format!("{label} has no verified cloud backup yet."));
            } else if let Some(ref ts) = st.last_success_at {
                if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
                    if Utc::now() - dt.with_timezone(&Utc) >= Duration::hours(48) {
                        warnings.push(format!("{label} cloud backup is overdue."));
                    }
                }
            }
        }
        if settings.recovery_key_configured && !recovery_key_available {
            warnings.push(
                "Portable Cloud Recovery Password is not saved in this computer's credential vault. Re-enter and save your recovery password before automatic or manual cloud backups can run."
                    .into(),
            );
        } else if (gd_connected || r2_connected) && !recovery_key_configured {
            warnings.push(
                "Set a portable Cloud Recovery Password so backups can be encrypted and restored on another laptop."
                    .into(),
            );
        }

        let outdated_warning = if warnings.is_empty() {
            None
        } else {
            Some(warnings.join(" "))
        };

        Ok(CloudBackupOverview {
            auto_cloud_enabled: settings.auto_cloud_enabled,
            include_attachments: settings.include_attachments,
            interval_hours: DAILY_SCHEDULE_INTERVAL_HOURS,
            schedule_cadence_label: "Once daily".into(),
            recovery_key_configured,
            current_data_fingerprint: fingerprint,
            data_changed_since_last_cloud: data_changed,
            outdated_warning,
            google_client_id: settings.google_client_id.clone(),
            google_endpoint_override: settings.google_endpoint_override.clone(),
            r2_account_id: settings.r2_account_id.clone(),
            r2_bucket_name: settings.r2_bucket_name.clone(),
            r2_endpoint_override: settings.r2_endpoint_override.clone(),
            latest_cloud_archive_size_bytes: latest_size,
            latest_cloud_archive_attachments_included: latest_att,
            last_successful_backup_at: last_ok,
            google_drive: CloudProviderStatusView {
                provider: gd_state.provider,
                enabled: settings.google_drive_enabled,
                connected: gd_connected,
                account_label: settings.google_account_email,
                status: gd_state.status,
                last_sync_at: gd_state.last_sync_at,
                last_success_at: gd_state.last_success_at,
                next_scheduled_at: gd_state.next_scheduled_at,
                active_backup_count: gd_backups.len(),
                retention_limit: CLOUD_RETENTION_KEEP_COUNT,
                total_bytes_used: gd_state.total_bytes_used,
                quota_total_bytes: gd_state.quota_total_bytes,
                quota_used_bytes: gd_state.quota_used_bytes,
                estimated_rotation_peak_bytes: gd_peak,
                quota_warning: gd_warn,
                pending_upload: gd_state.pending_upload,
                pending_reason: gd_state.pending_reason,
                last_error: gd_state.last_error,
                consecutive_failures: gd_state.consecutive_failures,
                backups: gd_backups,
            },
            cloudflare_r2: CloudProviderStatusView {
                provider: r2_state.provider,
                enabled: settings.r2_enabled,
                connected: r2_connected,
                account_label: if settings.r2_bucket_name.trim().is_empty() {
                    String::new()
                } else {
                    format!("{}/{}", settings.r2_account_id, settings.r2_bucket_name)
                },
                status: r2_state.status,
                last_sync_at: r2_state.last_sync_at,
                last_success_at: r2_state.last_success_at,
                next_scheduled_at: r2_state.next_scheduled_at,
                active_backup_count: r2_backups.len(),
                retention_limit: CLOUD_RETENTION_KEEP_COUNT,
                total_bytes_used: r2_state.total_bytes_used,
                quota_total_bytes: Some(R2_FREE_TIER_STORAGE_BYTES),
                quota_used_bytes: Some(r2_state.total_bytes_used),
                estimated_rotation_peak_bytes: r2_peak,
                quota_warning: r2_warn,
                pending_upload: r2_state.pending_upload,
                pending_reason: r2_state.pending_reason,
                last_error: r2_state.last_error,
                consecutive_failures: r2_state.consecutive_failures,
                backups: r2_backups,
            },
        })
    })
}

pub fn update_cloud_settings(
    state: &AppState,
    input: UpdateCloudSettingsInput,
) -> AppResult<CloudBackupOverview> {
    if let Some(ref cs) = input.google_client_secret {
        if !cs.trim().is_empty() {
            state
                .secrets
                .set_secret(SECRET_GOOGLE_CLIENT_SECRET, cs.trim())?;
        }
    }
    state.with_conn(|conn| {
        let cur = load_cloud_settings(conn)?;
        let auto_enabled = input.auto_cloud_enabled.unwrap_or(cur.auto_cloud_enabled);
        let include_attachments = input.include_attachments.unwrap_or(cur.include_attachments);
        let _ = input.interval_hours;
        let interval = DAILY_SCHEDULE_INTERVAL_HOURS;
        let client_id = input
            .google_client_id
            .map(|s| s.trim().to_string())
            .unwrap_or(cur.google_client_id);
        let gd_override = input
            .google_endpoint_override
            .map(|s| s.trim().to_string())
            .unwrap_or(cur.google_endpoint_override);
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE cloud_backup_settings
             SET auto_cloud_enabled = ?1, include_attachments = ?2, interval_hours = ?3,
                 google_client_id = ?4, google_endpoint_override = ?5, updated_at = ?6
             WHERE id = 1",
            params![
                i64::from(auto_enabled),
                i64::from(include_attachments),
                interval,
                client_id,
                gd_override,
                now
            ],
        )?;
        Ok(())
    })?;
    get_cloud_overview(state)
}

fn pick_latest_timestamp(candidates: &[Option<&str>]) -> Option<String> {
    candidates
        .iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| {
            DateTime::parse_from_rfc3339(s)
                .ok()
                .map(|dt| (dt.with_timezone(&Utc), (*s).to_string()))
        })
        .max_by_key(|(dt, _)| *dt)
        .map(|(_, s)| s)
}

fn measure_wal_bytes(db_path: &Path) -> u64 {
    let mut wal_os = db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    fs::metadata(PathBuf::from(wal_os)).map(|m| m.len()).unwrap_or(0)
}

/// Computes actual local storage usage and optionally queries live Google Drive / Cloudflare R2
/// object totals asynchronously off the UI thread.
pub fn get_cloud_storage_usage(
    state: &AppState,
    refresh_remote: bool,
) -> AppResult<CloudStorageUsageView> {
    let db_main_bytes = fs::metadata(&state.paths.db_path).map(|m| m.len()).unwrap_or(0);
    let db_wal_bytes = measure_wal_bytes(&state.paths.db_path);
    let database_bytes = db_main_bytes.saturating_add(db_wal_bytes);
    let attachments_bytes = dir_size_bytes(&state.paths.objects_dir);
    let thumbnails_bytes = dir_size_bytes(&state.paths.thumbs_dir);
    let total_without_attachments_bytes = database_bytes;
    let total_with_attachments_bytes = database_bytes
        .saturating_add(attachments_bytes)
        .saturating_add(thumbnails_bytes);

    let (settings, business_id) = state.with_conn(|conn| {
        Ok((
            load_cloud_settings(conn)?,
            crate::db::get_db_instance_id(conn)?,
        ))
    })?;

    let gd_connected = settings.google_drive_enabled
        && state
            .secrets
            .get_secret(SECRET_GOOGLE_TOKENS)
            .ok()
            .flatten()
            .is_some();
    let r2_connected = settings.r2_enabled
        && !settings.r2_account_id.trim().is_empty()
        && !settings.r2_bucket_name.trim().is_empty()
        && state
            .secrets
            .get_secret(SECRET_R2_ACCESS_KEY_ID)
            .ok()
            .flatten()
            .is_some();

    if refresh_remote && ((settings.google_drive_enabled && !gd_connected)
        || (settings.r2_enabled && !r2_connected)) {
        return Err(AppError::Validation("Cloud credentials unavailable. Reconnect the enabled backup provider.".into()));
    }
    let mut refreshed_any = false;
    if refresh_remote && gd_connected {
        { let mut listed = google_drive::list_managed_backups(
            state.secrets.as_ref(),
            &settings.google_client_id,
            &settings.google_endpoint_override,
            if settings.google_folder_id.is_empty() {
                None
            } else {
                Some(settings.google_folder_id.as_str())
            },
            Some(&business_id),
        )?;
            sort_remote_backups_desc(&mut listed);
            let total_bytes: u64 = listed.iter().map(|b| b.ciphertext_size_bytes).sum();
            let quota = google_drive::get_quota_and_user(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
            )
            .ok();
            state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET active_backup_count = ?1, total_bytes_used = ?2,
                         quota_total_bytes = COALESCE(?3, quota_total_bytes),
                         quota_used_bytes = COALESCE(?4, quota_used_bytes),
                         updated_at = ?5
                     WHERE provider = 'google_drive'",
                    params![
                        listed.len() as i64,
                        total_bytes as i64,
                        quota.as_ref().and_then(|q| q.quota_limit_bytes.map(|v| v as i64)),
                        quota.as_ref().and_then(|q| q.quota_used_bytes.map(|v| v as i64)),
                        Utc::now().to_rfc3339(),
                    ],
                )?;
                replace_cached_provider_records(conn, "google_drive", &listed)?;
                Ok(())
            })?;
            refreshed_any = true;
        }
    }

    if refresh_remote && r2_connected {
        { let cfg = R2Config::load_from_secrets(
            state.secrets.as_ref(),
            &settings.r2_account_id,
            &settings.r2_bucket_name,
            &settings.r2_endpoint_override,
        )?;
            { let mut listed = r2::list_managed_backups(&cfg, Some(&business_id))?;
                sort_remote_backups_desc(&mut listed);
                let total_bytes: u64 = listed.iter().map(|b| b.ciphertext_size_bytes).sum();
                state.with_conn(|conn| {
                    conn.execute(
                        "UPDATE cloud_provider_state
                         SET active_backup_count = ?1, total_bytes_used = ?2,
                             quota_used_bytes = ?2, updated_at = ?3
                         WHERE provider = 'cloudflare_r2'",
                        params![
                            listed.len() as i64,
                            total_bytes as i64,
                            Utc::now().to_rfc3339(),
                        ],
                    )?;
                    replace_cached_provider_records(conn, "cloudflare_r2", &listed)?;
                    Ok(())
                })?;
                refreshed_any = true;
            }
        }
    }

    state.with_conn(|conn| {
        let fresh_settings = load_cloud_settings(conn)?;
        let gd_state = load_provider_state(conn, "google_drive")?;
        let r2_state = load_provider_state(conn, "cloudflare_r2")?;
        let gd_records = list_cached_provider_records(conn, "google_drive")?;
        let r2_records = list_cached_provider_records(conn, "cloudflare_r2")?;

        let latest_remote = gd_records
            .first()
            .into_iter()
            .chain(r2_records.first())
            .max_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.backup_id.cmp(&b.backup_id)));

        let (latest_compressed_backup_bytes, latest_backup_attachments_included) =
            match (fresh_settings.latest_cloud_archive_size_bytes > 0, latest_remote) {
                (true, Some(rec)) => {
                    let prefer_remote = fresh_settings
                        .last_cloud_backup_at
                        .as_deref()
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .zip(DateTime::parse_from_rfc3339(&rec.created_at).ok())
                        .map(|(stored_dt, remote_dt)| remote_dt > stored_dt)
                        .unwrap_or(false);
                    if prefer_remote {
                        (Some(rec.ciphertext_size_bytes), Some(rec.attachments_included))
                    } else {
                        (
                            Some(fresh_settings.latest_cloud_archive_size_bytes),
                            Some(fresh_settings.latest_cloud_archive_attachments_included),
                        )
                    }
                }
                (true, None) => (
                    Some(fresh_settings.latest_cloud_archive_size_bytes),
                    Some(fresh_settings.latest_cloud_archive_attachments_included),
                ),
                (false, Some(rec)) => (Some(rec.ciphertext_size_bytes), Some(rec.attachments_included)),
                (false, None) => (None, None),
            };

        let last_successful_backup_at = pick_latest_timestamp(&[
            fresh_settings.last_cloud_backup_at.as_deref(),
            gd_state.last_success_at.as_deref(),
            r2_state.last_success_at.as_deref(),
        ]);

        Ok(CloudStorageUsageView {
            database_bytes,
            attachments_bytes,
            thumbnails_bytes,
            total_with_attachments_bytes,
            total_without_attachments_bytes,
            latest_compressed_backup_bytes,
            latest_backup_attachments_included,
            google_drive_usage_bytes: if gd_connected { gd_state.total_bytes_used } else { 0 },
            google_drive_backup_count: if gd_connected { gd_records.len() } else { 0 },
            google_drive_connected: gd_connected,
            cloudflare_r2_usage_bytes: if r2_connected { r2_state.total_bytes_used } else { 0 },
            cloudflare_r2_backup_count: if r2_connected { r2_records.len() } else { 0 },
            cloudflare_r2_connected: r2_connected,
            last_successful_backup_at,
            refreshed_from_remote: refreshed_any,
            measured_at: Utc::now().to_rfc3339(),
        })
    })
}

pub fn set_recovery_password(state: &AppState, mut password: String) -> AppResult<CloudBackupOverview> {
    if password.trim().len() < 8 {
        password.zeroize();
        return Err(AppError::Validation(
            "Cloud recovery password must be at least 8 characters".into(),
        ));
    }
    let clean = password.trim().to_string();
    password.zeroize();

    let salt = SaltString::generate(&mut OsRng);
    let params_a2 = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AppError::Internal(format!("Invalid Argon2 params: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params_a2);
    let check_hash = argon2
        .hash_password(clean.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Recovery password hash failed: {e}")))?
        .to_string();

    state
        .secrets
        .set_secret(SECRET_RECOVERY_PASSWORD, &clean)?;

    state.with_conn(|conn| {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE cloud_backup_settings
             SET recovery_key_configured = 1,
                 recovery_key_kdf_salt = ?1,
                 recovery_key_check_hash = ?2,
                 updated_at = ?3
             WHERE id = 1",
            params![salt.to_string(), check_hash, now],
        )?;
        Ok(())
    })?;
    get_cloud_overview(state)
}

pub fn verify_stored_recovery_password(conn: &Connection, candidate: &str) -> AppResult<bool> {
    let hash_opt: Option<String> = conn
        .query_row(
            "SELECT recovery_key_check_hash FROM cloud_backup_settings WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(hash) = hash_opt.filter(|h| !h.trim().is_empty()) else {
        return Err(AppError::Validation(
            "No recovery password is configured yet".into(),
        ));
    };
    let parsed = PasswordHash::new(&hash)
        .map_err(|e| AppError::Internal(format!("Invalid recovery check hash: {e}")))?;
    let params_a2 = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AppError::Internal(format!("Invalid Argon2 params: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params_a2);
    Ok(argon2.verify_password(candidate.trim().as_bytes(), &parsed).is_ok())
}

pub fn connect_google_drive_oauth(
    state: &AppState,
    client_id: String,
    client_secret: Option<String>,
    endpoint_override: Option<String>,
) -> AppResult<CloudBackupOverview> {
    let cid = client_id.trim().to_string();
    let ep_ov = endpoint_override.unwrap_or_default().trim().to_string();
    let quota = google_drive::run_oauth_pkce_flow(
        state.secrets.as_ref(),
        &cid,
        client_secret.as_deref(),
        &ep_ov,
    )?;
    let folder_id =
        google_drive::ensure_hisab_folder(state.secrets.as_ref(), &cid, &ep_ov, None)?;
    let business_id = state.with_conn(|conn| crate::db::get_db_instance_id(conn))?;
    let existing = google_drive::list_managed_backups(
        state.secrets.as_ref(),
        &cid,
        &ep_ov,
        Some(&folder_id),
        Some(&business_id),
    )?;

    let now = Utc::now().to_rfc3339();
    state.with_conn(|conn| {
        conn.execute(
            "UPDATE cloud_backup_settings
             SET google_drive_enabled = 1, google_client_id = ?1,
                 google_account_email = ?2, google_folder_id = ?3,
                 google_endpoint_override = ?4, updated_at = ?5
             WHERE id = 1",
            params![cid, quota.email, folder_id, ep_ov, now],
        )?;
        let total_bytes: u64 = existing.iter().map(|b| b.ciphertext_size_bytes).sum();
        conn.execute(
            "UPDATE cloud_provider_state
             SET status = 'IDLE', quota_total_bytes = ?1, quota_used_bytes = ?2,
                 active_backup_count = ?3, total_bytes_used = ?4,
                 last_error = NULL, consecutive_failures = 0, updated_at = ?5
             WHERE provider = 'google_drive'",
            params![
                quota.quota_limit_bytes.map(|v| v as i64),
                quota.quota_used_bytes.map(|v| v as i64),
                existing.len() as i64,
                total_bytes as i64,
                now
            ],
        )?;
        replace_cached_provider_records(conn, "google_drive", &existing)?;
        Ok(())
    })?;
    get_cloud_overview(state)
}

pub fn disconnect_google_drive(state: &AppState) -> AppResult<CloudBackupOverview> {
    let _ = state.secrets.delete_secret(SECRET_GOOGLE_TOKENS);
    state.with_conn(|conn| {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE cloud_backup_settings
             SET google_drive_enabled = 0, google_account_email = '', google_folder_id = '', updated_at = ?1
             WHERE id = 1",
            [&now],
        )?;
        conn.execute(
            "UPDATE cloud_provider_state
             SET status = 'DISABLED', pending_upload = 0, pending_reason = '',
                 last_error = NULL, active_backup_count = 0, total_bytes_used = 0, updated_at = ?1
             WHERE provider = 'google_drive'",
            [&now],
        )?;
        conn.execute("DELETE FROM cloud_backup_records WHERE provider = 'google_drive'", [])?;
        Ok(())
    })?;
    let _ = refresh_maintenance_after_cloud_cleanup(state, &[]);
    get_cloud_overview(state)
}

pub fn save_and_test_r2_config(
    state: &AppState,
    input: SaveR2ConfigInput,
) -> AppResult<CloudBackupOverview> {
    let cfg = R2Config {
        account_id: input.account_id.trim().to_string(),
        bucket_name: input.bucket_name.trim().to_string(),
        access_key_id: input.access_key_id.trim().to_string(),
        secret_access_key: input.secret_access_key.trim().to_string(),
        endpoint_override: input.endpoint_override.unwrap_or_default().trim().to_string(),
    };
    if cfg.account_id.is_empty()
        || cfg.bucket_name.is_empty()
        || cfg.access_key_id.is_empty()
        || cfg.secret_access_key.is_empty()
    {
        return Err(AppError::Validation(
            "Cloudflare Account ID, Bucket Name, Access Key ID, and Secret Access Key are required"
                .into(),
        ));
    }
    r2::test_connection(&cfg)?;

    state
        .secrets
        .set_secret(SECRET_R2_ACCESS_KEY_ID, &cfg.access_key_id)?;
    state
        .secrets
        .set_secret(SECRET_R2_SECRET_ACCESS_KEY, &cfg.secret_access_key)?;

    let business_id = state.with_conn(|conn| crate::db::get_db_instance_id(conn))?;
    let existing = r2::list_managed_backups(&cfg, Some(&business_id))?;
    let total_bytes: u64 = existing.iter().map(|b| b.ciphertext_size_bytes).sum();
    let enabled = input.enabled.unwrap_or(true);
    let now = Utc::now().to_rfc3339();

    state.with_conn(|conn| {
        conn.execute(
            "UPDATE cloud_backup_settings
             SET r2_enabled = ?1, r2_account_id = ?2, r2_bucket_name = ?3,
                 r2_endpoint_override = ?4, updated_at = ?5
             WHERE id = 1",
            params![
                i64::from(enabled),
                cfg.account_id,
                cfg.bucket_name,
                cfg.endpoint_override,
                now
            ],
        )?;
        conn.execute(
            "UPDATE cloud_provider_state
             SET status = ?1, active_backup_count = ?2, total_bytes_used = ?3,
                 quota_total_bytes = ?4, quota_used_bytes = ?5,
                 last_error = NULL, consecutive_failures = 0, updated_at = ?6
             WHERE provider = 'cloudflare_r2'",
            params![
                if enabled { "IDLE" } else { "DISABLED" },
                existing.len() as i64,
                total_bytes as i64,
                R2_FREE_TIER_STORAGE_BYTES as i64,
                total_bytes as i64,
                now
            ],
        )?;
        replace_cached_provider_records(conn, "cloudflare_r2", &existing)?;
        Ok(())
    })?;
    get_cloud_overview(state)
}

pub fn disconnect_r2(state: &AppState) -> AppResult<CloudBackupOverview> {
    let _ = state.secrets.delete_secret(SECRET_R2_ACCESS_KEY_ID);
    let _ = state.secrets.delete_secret(SECRET_R2_SECRET_ACCESS_KEY);
    state.with_conn(|conn| {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE cloud_backup_settings
             SET r2_enabled = 0, r2_account_id = '', r2_bucket_name = '', updated_at = ?1
             WHERE id = 1",
            [&now],
        )?;
        conn.execute(
            "UPDATE cloud_provider_state
             SET status = 'DISABLED', pending_upload = 0, pending_reason = '',
                 last_error = NULL, active_backup_count = 0, total_bytes_used = 0, updated_at = ?1
             WHERE provider = 'cloudflare_r2'",
            [&now],
        )?;
        conn.execute("DELETE FROM cloud_backup_records WHERE provider = 'cloudflare_r2'", [])?;
        Ok(())
    })?;
    let _ = refresh_maintenance_after_cloud_cleanup(state, &[]);
    get_cloud_overview(state)
}

fn provider_needs_sync(
    row: &ProviderStateRow,
    current_fingerprint: &str,
    _interval_hours: i64,
    force_manual: bool,
) -> bool {
    if force_manual { return true; }
    let today = Local::now().date_naive();
    if row.last_success_at.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|last| last.with_timezone(&Local).date_naive() >= today) {
        return false;
    }
    row.pending_upload || row.sanitized_cleanup_pending || row.last_success_at.is_none()
        || row.last_uploaded_fingerprint != current_fingerprint
}

/// Core independent dual-cloud backup + verification + 2-count rotation coordinator.
struct CloudProgress<'a> {
    state: &'a AppState,
    operation: &'static str,
}

impl CloudProgress<'_> {
    fn report(&self, phase: &'static str) {
        if let Some(emit) = &self.state.cloud_progress {
            emit(self.operation, phase);
        }
    }
}

impl Drop for CloudProgress<'_> {
    fn drop(&mut self) {
        self.report("");
    }
}

fn begin_cloud_operation(state: &AppState) -> AppResult<std::sync::MutexGuard<'_, ()>> {
    state.cloud_sync_lock.try_lock().map_err(|error| match error {
        std::sync::TryLockError::WouldBlock => AppError::Conflict(
            "A cloud backup or restore is already running. Wait for it to finish.".into(),
        ),
        std::sync::TryLockError::Poisoned(_) => AppError::Internal("Cloud sync lock poisoned".into()),
    })
}

pub fn run_cloud_sync(
    state: &AppState,
    force_manual: bool,
    providers_filter: Option<Vec<CloudProviderKind>>,
    trigger_reason: &str,
) -> AppResult<CloudSyncRunResult> {
    let _sync_guard = begin_cloud_operation(state)?;

    let (gd_san_pending, r2_san_pending, generation) = state
        .with_conn(|conn| {
            let s = load_cloud_settings(conn)?;
            let gd = load_provider_state(conn, "google_drive")?;
            let r2 = load_provider_state(conn, "cloudflare_r2")?;
            Ok((
                s.google_drive_enabled && gd.sanitized_cleanup_pending,
                s.r2_enabled && r2.sanitized_cleanup_pending,
                crate::services::data_management::get_cleanup_generation(conn)?,
            ))
        })?;

    let res = run_cloud_sync_locked(state, force_manual, providers_filter.clone(), trigger_reason)?;

    if !res.skipped_unchanged && (gd_san_pending || r2_san_pending) {
        if let Some(ref bid) = res.backup_id {
            let mut warnings = Vec::new();
            let _gate = state.maintenance_lock.lock()
                .map_err(|_| AppError::Internal("Maintenance lock poisoned".into()))?;
            if generation != state.with_conn(|c| crate::services::data_management::get_cleanup_generation(c))? {
                return Ok(res);
            }
            complete_sanitized_cleanup_after_sync(
                state,
                bid,
                gd_san_pending && res.google_result.as_ref().is_some_and(|r| r.success),
                r2_san_pending && res.r2_result.as_ref().is_some_and(|r| r.success),
                &mut warnings,
            )?;
            refresh_maintenance_after_cloud_cleanup(state, &warnings)?;
        }
    }

    Ok(res)
}

fn run_cloud_sync_locked(
    state: &AppState,
    force_manual: bool,
    providers_filter: Option<Vec<CloudProviderKind>>,
    trigger_reason: &str,
) -> AppResult<CloudSyncRunResult> {
    if !state.db_integrity_ok.lock().map(|g| *g).unwrap_or(false) {
        return Err(AppError::PreconditionFailed(
            "Cannot run cloud backup while database integrity check is failing".into(),
        ));
    }
    if backup::has_active_restore_work(&state.paths)? {
        return Err(AppError::PreconditionFailed(
            "Cannot run cloud backup while restore recovery is active or pending".into(),
        ));
    }

    let (settings, gd_state, r2_state, business_id, business_name) =
        state.with_conn(|conn| {
            let s = load_cloud_settings(conn)?;
            let gd = load_provider_state(conn, "google_drive")?;
            let r2 = load_provider_state(conn, "cloudflare_r2")?;
            let bid = crate::db::get_db_instance_id(conn)?;
            let bname: String = conn
                .query_row("SELECT name FROM business_profile WHERE id = 1", [], |r| r.get(0))
                .unwrap_or_else(|_| "Hisab Business".into());
            Ok((s, gd, r2, bid, bname))
        })?;

    if !force_manual && !settings.auto_cloud_enabled {
        let any_san_pending = (settings.google_drive_enabled && gd_state.sanitized_cleanup_pending)
            || (settings.r2_enabled && r2_state.sanitized_cleanup_pending);
        if !any_san_pending {
            return Ok(CloudSyncRunResult {
                skipped_unchanged: true,
                backup_id: None,
                google_result: None,
                r2_result: None,
            });
        }
    }

    let wants_gd = settings.google_drive_enabled
        && providers_filter
            .as_ref()
            .map(|v| v.contains(&CloudProviderKind::GoogleDrive))
            .unwrap_or(true)
        && state
            .secrets
            .get_secret(SECRET_GOOGLE_TOKENS)
            .ok()
            .flatten()
            .is_some();

    let wants_r2 = settings.r2_enabled
        && providers_filter
            .as_ref()
            .map(|v| v.contains(&CloudProviderKind::CloudflareR2))
            .unwrap_or(true)
        && !settings.r2_account_id.trim().is_empty()
        && !settings.r2_bucket_name.trim().is_empty();

    if !wants_gd && !wants_r2 {
        if force_manual {
            return Err(AppError::Validation(
                "Connect Google Drive or Cloudflare R2 first before running a cloud backup".into(),
            ));
        }
        return Ok(CloudSyncRunResult {
            skipped_unchanged: true,
            backup_id: None,
            google_result: None,
            r2_result: None,
        });
    }

    let fingerprint = state.compute_cloud_backup_fingerprint()?;

    let run_gd = wants_gd
        && provider_needs_sync(&gd_state, &fingerprint, settings.interval_hours, force_manual);
    let run_r2 = wants_r2
        && provider_needs_sync(&r2_state, &fingerprint, settings.interval_hours, force_manual);

    if !run_gd && !run_r2 {
        return Ok(CloudSyncRunResult {
            skipped_unchanged: true,
            backup_id: None,
            google_result: None,
            r2_result: None,
        });
    }

    let Some(recovery_password) = state.secrets.get_secret(SECRET_RECOVERY_PASSWORD)? else {
        return Err(AppError::Validation(
            "Set a Cloud Recovery Password before uploading encrypted backups".into(),
        ));
    };

    let mut recovery_password = zeroize::Zeroizing::new(recovery_password);

    let progress = CloudProgress { state, operation: "backup" };
    progress.report("Preparing cloud backup");
    // Keep the snapshot and existing local recovery generations stable during packaging.
    // Retries only stage an upload. They must not publish another managed
    // recovery point or evict the local daily snapshot.
    let staging = tempfile::Builder::new().prefix(".cloud-staging-")
        .tempdir_in(&state.paths.data_dir)?;
    let stage_dir = staging.path().to_owned();
    let (local_entry, remote_name, enc_path, enc_summary) = {
        let _bkp_guard = state.backup_lock.lock()
            .map_err(|_| AppError::Internal("Backup lock poisoned".into()))?;
        let ro_conn = rusqlite::Connection::open_with_flags(
            &state.paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let _ = ro_conn.busy_timeout(std::time::Duration::from_millis(5000));
        let (destination, label) = match (settings.include_attachments, force_manual) {
            (true, true) => (None, "cloud"),
            (true, false) => (Some(stage_dir.as_path()), "cloud_auto"),
            (false, true) => (Some(stage_dir.as_path()), "cloud_db"),
            (false, false) => (Some(stage_dir.as_path()), "cloud_auto_db"),
        };
        let local_entry = backup::create_backup_with_progress(
            &ro_conn, &state.paths, destination, label, settings.include_attachments,
            &|stage| progress.report(stage),
        )?;
        progress.report("Compressing and encrypting backup");
        let remote_name = format!("{}.hisab.enc", local_entry.backup_id);
        let enc_path = stage_dir.join(&remote_name);
        let enc_result = encrypt_backup_folder_to_file_with_options(
            Path::new(&local_entry.path),
            &enc_path,
            &recovery_password,
            &business_id,
            &business_name,
            &local_entry.backup_id,
            &local_entry.created_at,
            &fingerprint,
            settings.include_attachments,
        );
        recovery_password.zeroize();
        let enc_summary = match enc_result {
            Ok(summary) => summary,
            Err(error) => {
                if destination.is_none() {
                    if let Err(cleanup) = fs::remove_dir_all(&local_entry.path) {
                        tracing::warn!("Could not remove new cloud staging snapshot: {cleanup}");
                    }
                }
                return Err(error);
            }
        };
        if destination.is_none() {
            let _ = backup::enforce_managed_retention(&state.paths);
        }
        (local_entry, remote_name, enc_path, enc_summary)
    };

    let gd_outcome = if run_gd {
        progress.report("Uploading and verifying Google Drive backup");
        Some(sync_single_google_drive(
            state,
            &settings,
            &enc_path,
            &remote_name,
            &business_id,
            &business_name,
            &local_entry.backup_id,
            &local_entry.created_at,
            &enc_summary.ciphertext_sha256,
            &enc_summary.header.manifest_sha256,
            enc_summary.header.plaintext_size_bytes,
            enc_summary.ciphertext_size_bytes,
            &fingerprint,
            trigger_reason,
            settings.include_attachments,
        ))
    } else {
        None
    };

    let r2_outcome = if run_r2 {
        progress.report("Uploading and verifying R2 backup");
        Some(sync_single_r2(
            state,
            &settings,
            &enc_path,
            &business_id,
            &business_name,
            &local_entry.backup_id,
            &local_entry.created_at,
            &enc_summary.ciphertext_sha256,
            &enc_summary.header.manifest_sha256,
            enc_summary.header.plaintext_size_bytes,
            enc_summary.ciphertext_size_bytes,
            &fingerprint,
            trigger_reason,
            settings.include_attachments,
        ))
    } else {
        None
    };

    if let Err(error) = staging.close() {
        tracing::warn!("Cloud staging cleanup pending at next startup: {error}");
    }

    Ok(CloudSyncRunResult {
        skipped_unchanged: false,
        backup_id: Some(local_entry.backup_id),
        google_result: gd_outcome,
        r2_result: r2_outcome,
    })
}

#[allow(clippy::too_many_arguments)]
fn sync_single_google_drive(
    state: &AppState,
    settings: &CloudSettingsRow,
    enc_path: &PathBuf,
    remote_name: &str,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    ciphertext_sha256: &str,
    manifest_sha256: &str,
    plaintext_size_bytes: u64,
    ciphertext_size_bytes: u64,
    fingerprint: &str,
    trigger_reason: &str,
    attachments_included: bool,
) -> ProviderSyncOutcome {
    let now = Utc::now();
    let _ = state.with_conn(|conn| {
        conn.execute(
            "UPDATE cloud_provider_state SET status = 'UPLOADING', last_sync_at = ?1, updated_at = ?1
             WHERE provider = 'google_drive'",
            [now.to_rfc3339()],
        )?;
        Ok(())
    });

    let res: AppResult<(usize, Vec<CloudRemoteBackup>, google_drive::GoogleQuotaInfo, String)> =
        (|| {
            let folder_id = google_drive::ensure_hisab_folder(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
                Some(&settings.google_folder_id),
            )?;
            let uploaded = google_drive::upload_and_verify_backup_with_mode(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
                &folder_id,
                enc_path,
                remote_name,
                business_id,
                business_name,
                backup_id,
                created_at,
                ciphertext_sha256,
                manifest_sha256,
                plaintext_size_bytes,
                fingerprint,
                attachments_included,
            )?;

            // Verify our new backup is present and sorted before pruning old copies
            let mut listed = google_drive::list_managed_backups(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
                Some(&folder_id),
                Some(business_id),
            )?;
            sort_remote_backups_desc(&mut listed);
            if !listed
                .iter()
                .any(|b| b.remote_id == uploaded.remote_id && b.verified)
            {
                return Err(AppError::Validation(
                    "Uploaded Google Drive backup could not be confirmed in listing before rotation"
                        .into(),
                ));
            }
            if backup::has_active_restore_work(&state.paths)? {
                return Err(AppError::PreconditionFailed(
                    "Restore started during upload; skipping Drive deletion safely".into(),
                ));
            }

            let mut deleted = 0usize;
            for old in listed.iter().skip(CLOUD_RETENTION_KEEP_COUNT) {
                if let Err(err) = google_drive::delete_managed_backup_permanently(
                    state.secrets.as_ref(),
                    &settings.google_client_id,
                    &settings.google_endpoint_override,
                    &old.remote_id,
                    business_id,
                ) {
                    tracing::warn!(
                        "Google Drive retention delete retry needed for {}: {}",
                        old.remote_id,
                        err
                    );
                } else {
                    deleted += 1;
                }
            }

            let final_list = google_drive::list_managed_backups(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
                Some(&folder_id),
                Some(business_id),
            )
            .unwrap_or_else(|_| listed.into_iter().take(CLOUD_RETENTION_KEEP_COUNT).collect());
            let quota = google_drive::get_quota_and_user(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
            )
            .unwrap_or(google_drive::GoogleQuotaInfo {
                email: settings.google_account_email.clone(),
                quota_limit_bytes: None,
                quota_used_bytes: None,
            });
            Ok((deleted, final_list, quota, folder_id))
        })();

    match res {
        Ok((deleted, final_list, quota, folder_id)) => {
            let total_bytes: u64 = final_list.iter().map(|b| b.ciphertext_size_bytes).sum();
            let done_at = Utc::now();
            let done_iso = done_at.to_rfc3339();
            let next_at = (done_at + Duration::hours(DAILY_SCHEDULE_INTERVAL_HOURS)).to_rfc3339();
            let _ = state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_backup_settings
                     SET google_folder_id = ?1, google_account_email = ?2,
                         latest_cloud_archive_size_bytes = ?3,
                         latest_cloud_archive_attachments_included = ?4,
                         last_cloud_backup_at = ?5, updated_at = ?5
                     WHERE id = 1",
                    params![
                        folder_id,
                        quota.email,
                        ciphertext_size_bytes as i64,
                        i64::from(attachments_included),
                        done_iso
                    ],
                )?;
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET status = 'IDLE', last_sync_at = ?1, last_success_at = ?1, next_scheduled_at = ?2,
                         last_uploaded_fingerprint = ?3, last_uploaded_backup_id = ?4,
                         active_backup_count = ?5, total_bytes_used = ?6,
                         quota_total_bytes = ?7, quota_used_bytes = ?8,
                         pending_upload = 0, pending_reason = '', last_error = NULL,
                         consecutive_failures = 0, updated_at = ?1
                     WHERE provider = 'google_drive'",
                    params![
                        done_iso,
                        next_at,
                        fingerprint,
                        backup_id,
                        final_list.len() as i64,
                        total_bytes as i64,
                        quota.quota_limit_bytes.map(|v| v as i64),
                        quota.quota_used_bytes.map(|v| v as i64),
                    ],
                )?;
                replace_cached_provider_records(conn, "google_drive", &final_list)?;
                Ok(())
            });
            ProviderSyncOutcome {
                provider: "google_drive".into(),
                success: true,
                rotated_deleted_count: deleted,
                active_count: final_list.len(),
                total_bytes_used: total_bytes,
                error: None,
            }
        }
        Err(err) => {
            let err_str = err.to_string();
            let next_status = if matches!(err, AppError::Expired(_) | AppError::Unauthorized) {
                "AUTH_EXPIRED"
            } else {
                "ERROR"
            };
            let _ = state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET status = ?1, pending_upload = 1, pending_reason = ?2,
                         last_error = ?3, consecutive_failures = consecutive_failures + 1, updated_at = ?4
                     WHERE provider = 'google_drive'",
                    params![next_status, trigger_reason, err_str, Utc::now().to_rfc3339()],
                )?;
                Ok(())
            });
            ProviderSyncOutcome {
                provider: "google_drive".into(),
                success: false,
                rotated_deleted_count: 0,
                active_count: 0,
                total_bytes_used: 0,
                error: Some(err_str),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_single_r2(
    state: &AppState,
    settings: &CloudSettingsRow,
    enc_path: &PathBuf,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    ciphertext_sha256: &str,
    manifest_sha256: &str,
    plaintext_size_bytes: u64,
    ciphertext_size_bytes: u64,
    fingerprint: &str,
    trigger_reason: &str,
    attachments_included: bool,
) -> ProviderSyncOutcome {
    let now = Utc::now();
    let _ = state.with_conn(|conn| {
        conn.execute(
            "UPDATE cloud_provider_state SET status = 'UPLOADING', last_sync_at = ?1, updated_at = ?1
             WHERE provider = 'cloudflare_r2'",
            [now.to_rfc3339()],
        )?;
        Ok(())
    });

    let res: AppResult<(usize, Vec<CloudRemoteBackup>)> = (|| {
        let cfg = R2Config::load_from_secrets(
            state.secrets.as_ref(),
            &settings.r2_account_id,
            &settings.r2_bucket_name,
            &settings.r2_endpoint_override,
        )?;
        let uploaded = r2::upload_and_verify_backup_with_mode(
            &cfg,
            enc_path,
            business_id,
            business_name,
            backup_id,
            created_at,
            ciphertext_sha256,
            manifest_sha256,
            plaintext_size_bytes,
            fingerprint,
            attachments_included,
        )?;

        let mut listed = r2::list_managed_backups(&cfg, Some(business_id))?;
        sort_remote_backups_desc(&mut listed);
        if !listed
            .iter()
            .any(|b| b.remote_id == uploaded.remote_id && b.verified)
        {
            return Err(AppError::Validation(
                "Uploaded Cloudflare R2 object missing from verified ListObjectsV2 check".into(),
            ));
        }
        if backup::has_active_restore_work(&state.paths)? {
            return Err(AppError::PreconditionFailed(
                "Restore started during R2 upload; skipping R2 deletion safely".into(),
            ));
        }

        let mut deleted = 0usize;
        for old in listed.iter().skip(CLOUD_RETENTION_KEEP_COUNT) {
            if let Err(err) = r2::delete_managed_backup(&cfg, &old.remote_id, business_id) {
                tracing::warn!(
                    "Cloudflare R2 retention delete retry needed for {}: {}",
                    old.remote_id,
                    err
                );
            } else {
                deleted += 1;
            }
        }

        let final_list = r2::list_managed_backups(&cfg, Some(business_id))
            .unwrap_or_else(|_| listed.into_iter().take(CLOUD_RETENTION_KEEP_COUNT).collect());
        Ok((deleted, final_list))
    })();

    match res {
        Ok((deleted, final_list)) => {
            let total_bytes: u64 = final_list.iter().map(|b| b.ciphertext_size_bytes).sum();
            let done_at = Utc::now();
            let done_iso = done_at.to_rfc3339();
            let next_at = (done_at + Duration::hours(DAILY_SCHEDULE_INTERVAL_HOURS)).to_rfc3339();
            let _ = state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_backup_settings
                     SET latest_cloud_archive_size_bytes = ?1,
                         latest_cloud_archive_attachments_included = ?2,
                         last_cloud_backup_at = ?3, updated_at = ?3
                     WHERE id = 1",
                    params![
                        ciphertext_size_bytes as i64,
                        i64::from(attachments_included),
                        done_iso
                    ],
                )?;
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET status = 'IDLE', last_sync_at = ?1, last_success_at = ?1, next_scheduled_at = ?2,
                         last_uploaded_fingerprint = ?3, last_uploaded_backup_id = ?4,
                         active_backup_count = ?5, total_bytes_used = ?6,
                         quota_total_bytes = ?7, quota_used_bytes = ?8,
                         pending_upload = 0, pending_reason = '', last_error = NULL,
                         consecutive_failures = 0, updated_at = ?1
                     WHERE provider = 'cloudflare_r2'",
                    params![
                        done_iso,
                        next_at,
                        fingerprint,
                        backup_id,
                        final_list.len() as i64,
                        total_bytes as i64,
                        R2_FREE_TIER_STORAGE_BYTES as i64,
                        total_bytes as i64,
                    ],
                )?;
                replace_cached_provider_records(conn, "cloudflare_r2", &final_list)?;
                Ok(())
            });
            ProviderSyncOutcome {
                provider: "cloudflare_r2".into(),
                success: true,
                rotated_deleted_count: deleted,
                active_count: final_list.len(),
                total_bytes_used: total_bytes,
                error: None,
            }
        }
        Err(err) => {
            let err_str = err.to_string();
            let next_status = if matches!(err, AppError::Expired(_) | AppError::Unauthorized) {
                "AUTH_EXPIRED"
            } else {
                "ERROR"
            };
            let _ = state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET status = ?1, pending_upload = 1, pending_reason = ?2,
                         last_error = ?3, consecutive_failures = consecutive_failures + 1, updated_at = ?4
                     WHERE provider = 'cloudflare_r2'",
                    params![next_status, trigger_reason, err_str, Utc::now().to_rfc3339()],
                )?;
                Ok(())
            });
            ProviderSyncOutcome {
                provider: "cloudflare_r2".into(),
                success: false,
                rotated_deleted_count: 0,
                active_count: 0,
                total_bytes_used: 0,
                error: Some(err_str),
            }
        }
    }
}

/// Discovers ALL Hisab-managed cloud backups across ALL businesses for a connected provider
/// (enabling fresh-computer disaster recovery without any prior local state).
pub fn discover_cloud_backups(
    state: &AppState,
    provider: CloudProviderKind,
    r2_override: Option<SaveR2ConfigInput>,
    all_businesses: bool,
) -> AppResult<Vec<CloudRemoteBackup>> {
    let business_filter = if all_businesses {
        None
    } else {
        Some(state.with_conn(|conn| crate::db::get_db_instance_id(conn))?)
    };

    match provider {
        CloudProviderKind::GoogleDrive => {
            let (cid, ep_ov, folder_id) = state.with_conn(|conn| {
                let s = load_cloud_settings(conn)?;
                Ok((s.google_client_id, s.google_endpoint_override, s.google_folder_id))
            })?;
            google_drive::list_managed_backups(
                state.secrets.as_ref(),
                &cid,
                &ep_ov,
                if all_businesses || folder_id.is_empty() {
                    None
                } else {
                    Some(folder_id.as_str())
                },
                business_filter.as_deref(),
            )
        }
        CloudProviderKind::CloudflareR2 => {
            let cfg = if let Some(ov) = r2_override {
                R2Config {
                    account_id: ov.account_id.trim().to_string(),
                    bucket_name: ov.bucket_name.trim().to_string(),
                    access_key_id: ov.access_key_id.trim().to_string(),
                    secret_access_key: ov.secret_access_key.trim().to_string(),
                    endpoint_override: ov.endpoint_override.unwrap_or_default(),
                }
            } else {
                let (acc, bucket, ep_ov) = state.with_conn(|conn| {
                    let s = load_cloud_settings(conn)?;
                    Ok((s.r2_account_id, s.r2_bucket_name, s.r2_endpoint_override))
                })?;
                R2Config::load_from_secrets(state.secrets.as_ref(), &acc, &bucket, &ep_ov)?
            };
            r2::list_managed_backups(&cfg, business_filter.as_deref())
        }
    }
}

/// Checks if the current local installation is fresh/empty (or corrupted), permitting
/// first-time disaster recovery directly from the Sign-In screen safely.
pub fn is_fresh_or_damaged_for_login_recovery(state: &AppState) -> bool {
    let ok = *state.db_integrity_ok.lock().unwrap_or_else(|e| e.into_inner());
    if !ok {
        return true;
    }
    state
        .with_conn(|conn| {
            let can_recover = conn.query_row(
                "SELECT must_change_password = 1
                    AND NOT EXISTS (SELECT 1 FROM customers)
                    AND NOT EXISTS (SELECT 1 FROM transactions)
                    AND NOT EXISTS (SELECT 1 FROM expenses)
                    AND NOT EXISTS (SELECT 1 FROM invoices)
                    AND NOT EXISTS (SELECT 1 FROM labour_staff)
                    AND NOT EXISTS (SELECT 1 FROM product_catalog)
                    AND NOT EXISTS (SELECT 1 FROM attachments WHERE status = 'COMMITTED')
                    AND NOT EXISTS (SELECT 1 FROM journal_entries)
                 FROM auth_account WHERE username = 'business'",
                [],
                |r| r.get(0),
            )?;
            Ok(can_recover)
        })
        .unwrap_or(false)
}

/// Downloads, verifies SHA-256, decrypts with portable Recovery Password, and restores
/// using Hisab's atomic crash-safe restore engine (preserving any local data in `pre_restore_*`).
pub fn restore_from_cloud_backup(
    state: &AppState,
    provider: CloudProviderKind,
    backup: CloudRemoteBackup,
    recovery_password: &str,
    confirm_text: &str,
    r2_override: Option<SaveR2ConfigInput>,
) -> AppResult<String> {
    if confirm_text.trim() != "RESTORE" {
        return Err(AppError::Validation(
            "Type RESTORE in uppercase to confirm cloud backup restoration".into(),
        ));
    }
    if recovery_password.trim().len() < 8 {
        return Err(AppError::Validation(
            "Enter your Cloud Recovery Password (at least 8 characters)".into(),
        ));
    }

    let _sync_guard = begin_cloud_operation(state)?;
    // Use a fresh provider listing instead of trusting the UI's backup metadata.
    match provider {
        CloudProviderKind::GoogleDrive => {
            let (client_id, endpoint) = state.with_conn(|conn| {
                let settings = load_cloud_settings(conn)?;
                Ok((settings.google_client_id, settings.google_endpoint_override))
            })?;
            let listed = google_drive::list_restore_candidates(
                state.secrets.as_ref(), &client_id, &endpoint, &backup.business_id,
            )?;
            restore_listed_cloud_backup(state, &backup.remote_id, listed, recovery_password, |entry, path| {
                google_drive::download_verified_backup(
                    state.secrets.as_ref(), &client_id, &endpoint, entry, path,
                )
            })
        }
        CloudProviderKind::CloudflareR2 => {
            let config = if let Some(input) = r2_override {
                R2Config {
                    account_id: input.account_id.trim().to_string(),
                    bucket_name: input.bucket_name.trim().to_string(),
                    access_key_id: input.access_key_id.trim().to_string(),
                    secret_access_key: input.secret_access_key.trim().to_string(),
                    endpoint_override: input.endpoint_override.unwrap_or_default(),
                }
            } else {
                let settings = state.with_conn(|conn| load_cloud_settings(conn))?;
                R2Config::load_from_secrets(
                    state.secrets.as_ref(), &settings.r2_account_id, &settings.r2_bucket_name,
                    &settings.r2_endpoint_override,
                )?
            };
            let listed = r2::list_restore_candidates(&config, &backup.business_id)?;
            restore_listed_cloud_backup(state, &backup.remote_id, listed, recovery_password, |entry, path| {
                r2::download_verified_backup(&config, entry, path)
            })
        }
    }
}

fn restore_listed_cloud_backup(
    state: &AppState,
    remote_id: &str,
    mut listed: Vec<CloudRemoteBackup>,
    recovery_password: &str,
    download: impl Fn(&CloudRemoteBackup, &Path) -> AppResult<()>,
) -> AppResult<String> {
    if listed.iter().any(|entry| DateTime::parse_from_rfc3339(&entry.created_at).is_err()) {
        return Err(AppError::Conflict(
            "The provider did not supply a valid timestamp for every backup. Cannot establish the cleanup history.".into(),
        ));
    }
    sort_remote_backups_desc(&mut listed);
    let selected_index = listed.iter().position(|entry| entry.remote_id == remote_id)
        .ok_or_else(|| AppError::Conflict(
            "This cloud backup is no longer available as a verified backup. Refresh the backup list.".into(),
        ))?;
    let progress = CloudProgress { state, operation: "restore" };
    let stage = state.paths.data_dir.join(format!(".cloud-restore-stage-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage)?;
    let result = (|| {
        let read_generation = |entry: &CloudRemoteBackup, extracted: &Path| -> AppResult<i64> {
            if !entry.verified {
                return Err(AppError::Validation("Provider could not verify the cloud backup".into()));
            }
            let archive = stage.join("downloaded.hisab.enc");
            crate::services::housekeeping::ensure_disk_space(
                &stage, entry.ciphertext_size_bytes.saturating_add(entry.plaintext_size_bytes),
                "downloading and extracting cloud backup",
            )?;
            progress.report("Downloading and verifying encrypted backup");
            download(entry, &archive)?;
            progress.report("Decrypting and extracting backup");
            let header = decrypt_backup_file_to_folder(&archive, recovery_password.trim(), extracted)?;
            fs::remove_file(archive)?;
            if header.business_id != entry.business_id || header.backup_id != entry.backup_id {
                return Err(AppError::Validation(
                    "Cloud backup archive identity does not match the provider listing".into(),
                ));
            }
            backup::read_backup_cleanup_generation(extracted)
        };

        let selected = &listed[selected_index];
        let extracted = stage.join("selected");
        let generation = read_generation(selected, &extracted)?;

        // A fresh laptop has no local cleanup watermark. A newer verified backup
        // from the same business can establish one using its authenticated manifest.
        let comparison = stage.join("comparison");
        for newer in &listed[..selected_index] {
            let newer_generation = read_generation(newer, &comparison).map_err(|error|
                AppError::Conflict(format!(
                    "Could not confirm the cleanup generation of a newer cloud backup. Restore the newest verified backup or use another recovery source. {error}"
                ))
            )?;
            if newer_generation > generation {
                return Err(AppError::Conflict(
                    "This cloud backup predates a permanent cleanup recorded in a newer cloud backup. Select a newer backup.".into(),
                ));
            }
            fs::remove_dir_all(&comparison)?;
        }
        state.restore_from_cloud_backup_folder(&extracted, &selected.business_id, &|stage| progress.report(stage))
            .map(|pre_dir| pre_dir.to_string_lossy().into_owned())
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizedCloudBackupResult {
    pub backup_id: Option<String>,
    pub google_deleted: usize,
    pub r2_deleted: usize,
    pub warnings: Vec<String>,
}

/// Uploads a fresh sanitized encrypted backup first, then deletes older remote
/// Hisab-managed backups from configured Google Drive / Cloudflare R2 destinations.
pub fn replace_cloud_backups_with_sanitized(state: &AppState) -> AppResult<SanitizedCloudBackupResult> {
    replace_cloud_backups_with_sanitized_internal(state, None, true)
}

/// Maintenance variant: returns cleanly if no cloud providers are configured, and
/// tracks per-provider `sanitized_cleanup_pending` if any provider is offline or incomplete.
pub fn replace_cloud_backups_with_sanitized_for_maintenance(
    state: &AppState,
    only_pending_providers: bool,
) -> AppResult<SanitizedCloudBackupResult> {
    replace_cloud_backups_with_sanitized_internal(state, None, !only_pending_providers)
}

fn replace_cloud_backups_with_sanitized_internal(
    state: &AppState,
    providers_filter: Option<Vec<CloudProviderKind>>,
    require_configured: bool,
) -> AppResult<SanitizedCloudBackupResult> {
    let _guard = state
        .cloud_sync_lock
        .lock()
        .map_err(|_| AppError::Internal("Cloud sync lock poisoned".into()))?;

    let (settings, gd_state, r2_state) = state.with_conn(|conn| {
        Ok((
            load_cloud_settings(conn)?,
            load_provider_state(conn, "google_drive")?,
            load_provider_state(conn, "cloudflare_r2")?,
        ))
    })?;

    let effective_filter = if !require_configured && providers_filter.is_none() {
        let mut list = Vec::new();
        if settings.google_drive_enabled {
            list.push(CloudProviderKind::GoogleDrive);
        }
        if settings.r2_enabled {
            list.push(CloudProviderKind::CloudflareR2);
        }
        if list.is_empty() {
            return Ok(SanitizedCloudBackupResult {
                backup_id: None,
                google_deleted: 0,
                r2_deleted: 0,
                warnings: Vec::new(),
            });
        }
        Some(list)
    } else {
        providers_filter
    };

    let wants_gd_target = settings.google_drive_enabled
        && effective_filter
            .as_ref()
            .map(|v| v.contains(&CloudProviderKind::GoogleDrive))
            .unwrap_or(true);
    let wants_r2_target = settings.r2_enabled
        && effective_filter
            .as_ref()
            .map(|v| v.contains(&CloudProviderKind::CloudflareR2))
            .unwrap_or(true);

    let has_gd_tokens = state
        .secrets
        .get_secret(SECRET_GOOGLE_TOKENS)
        .ok()
        .flatten()
        .is_some();
    let has_r2_cfg = !settings.r2_account_id.trim().is_empty()
        && !settings.r2_bucket_name.trim().is_empty()
        && state
            .secrets
            .get_secret(SECRET_R2_ACCESS_KEY_ID)
            .ok()
            .flatten()
            .is_some();
    let has_recovery_pw = state
        .secrets
        .get_secret(SECRET_RECOVERY_PASSWORD)
        .ok()
        .flatten()
        .is_some();

    if !require_configured && (wants_gd_target || wants_r2_target) && !has_recovery_pw {
        let mut warnings = Vec::new();
        warnings.push("Cloud backup cleanup pending: configure a Cloud Recovery Password to upload sanitized backups.".into());
        let _ = state.with_conn(|conn| {
            let now = Utc::now().to_rfc3339();
            if wants_gd_target {
                conn.execute(
                    "UPDATE cloud_provider_state SET sanitized_cleanup_pending = 1, pending_upload = 1, pending_reason = 'sanitized_cleanup', updated_at = ?1 WHERE provider = 'google_drive'",
                    [&now],
                )?;
            }
            if wants_r2_target {
                conn.execute(
                    "UPDATE cloud_provider_state SET sanitized_cleanup_pending = 1, pending_upload = 1, pending_reason = 'sanitized_cleanup', updated_at = ?1 WHERE provider = 'cloudflare_r2'",
                    [&now],
                )?;
            }
            Ok(())
        });
        return Ok(SanitizedCloudBackupResult {
            backup_id: None,
            google_deleted: 0,
            r2_deleted: 0,
            warnings,
        });
    }

    let gd_ready_to_run = wants_gd_target && has_gd_tokens;
    let r2_ready_to_run = wants_r2_target && has_r2_cfg;
    if !require_configured && (wants_gd_target || wants_r2_target) && !gd_ready_to_run && !r2_ready_to_run {
        let mut msgs = Vec::new();
        if wants_gd_target && !has_gd_tokens {
            msgs.push("Google Drive: Reconnect Google Drive to replace older backups with sanitized backup.".to_string());
        }
        if wants_r2_target && !has_r2_cfg {
            msgs.push("Cloudflare R2: Reconnect Cloudflare R2 to replace older backups with sanitized backup.".to_string());
        }
        return Ok(SanitizedCloudBackupResult {
            backup_id: None,
            google_deleted: 0,
            r2_deleted: 0,
            warnings: msgs,
        });
    }

    let _ = (&gd_state, &r2_state);
    let sync_res = match run_cloud_sync_locked(state, true, effective_filter, "sanitized_replace") {
        Ok(res) => res,
        Err(err) if !require_configured => {
            return Ok(SanitizedCloudBackupResult {
                backup_id: None,
                google_deleted: 0,
                r2_deleted: 0,
                warnings: vec![format!("Cloud sanitized replacement deferred: {err}")],
            });
        }
        Err(err) => return Err(err),
    };
    let Some(new_backup_id) = sync_res.backup_id else {
        return Ok(SanitizedCloudBackupResult {
            backup_id: None,
            google_deleted: 0,
            r2_deleted: 0,
            warnings: vec!["No sanitized cloud backup was created.".into()],
        });
    };

    let mut warnings = Vec::new();
    let (google_deleted, r2_deleted) = complete_sanitized_cleanup_after_sync(
        state,
        &new_backup_id,
        settings.google_drive_enabled && sync_res.google_result.as_ref().is_some_and(|r| r.success),
        settings.r2_enabled && sync_res.r2_result.as_ref().is_some_and(|r| r.success),
        &mut warnings,
    )?;

    if settings.google_drive_enabled && !sync_res.google_result.as_ref().is_some_and(|r| r.success) {
        let err_note = sync_res
            .google_result
            .as_ref()
            .and_then(|r| r.error.as_deref())
            .unwrap_or("Provider offline or not authenticated");
        warnings.push(format!(
            "Google Drive: The sanitized upload was not verified ({err_note}). Backup cleanup remains pending."
        ));
    }
    if settings.r2_enabled && !sync_res.r2_result.as_ref().is_some_and(|r| r.success) {
        let err_note = sync_res
            .r2_result
            .as_ref()
            .and_then(|r| r.error.as_deref())
            .unwrap_or("Provider offline or not configured");
        warnings.push(format!(
            "Cloudflare R2: The sanitized upload was not verified ({err_note}). Backup cleanup remains pending."
        ));
    }

    Ok(SanitizedCloudBackupResult {
        backup_id: Some(new_backup_id),
        google_deleted,
        r2_deleted,
        warnings,
    })
}

fn complete_sanitized_cleanup_after_sync(
    state: &AppState,
    new_backup_id: &str,
    gd_ready: bool,
    r2_ready: bool,
    warnings: &mut Vec<String>,
) -> AppResult<(usize, usize)> {
    let (settings, business_id) = state.with_conn(|conn| {
        Ok((
            load_cloud_settings(conn)?,
            crate::db::get_db_instance_id(conn)?,
        ))
    })?;

    let mut google_deleted = 0;
    if settings.google_drive_enabled && gd_ready {
        let warn_before = warnings.len();
        google_deleted = finish_sanitized_replacement(
            state,
            "google_drive",
            "Google Drive",
            new_backup_id,
            google_drive::list_managed_backups(
                state.secrets.as_ref(),
                &settings.google_client_id,
                &settings.google_endpoint_override,
                None,
                Some(&business_id),
            ),
            |old| {
                google_drive::delete_managed_backup_permanently(
                    state.secrets.as_ref(),
                    &settings.google_client_id,
                    &settings.google_endpoint_override,
                    &old.remote_id,
                    &business_id,
                )
            },
            warnings,
        )?;
        let gd_clean = warnings.len() == warn_before;
        if gd_clean {
            let _ = state.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_provider_state
                     SET sanitized_cleanup_pending = 0, updated_at = ?1
                     WHERE provider = 'google_drive'",
                    [Utc::now().to_rfc3339()],
                )?;
                Ok(())
            });
        }
    }

    let mut r2_deleted = 0;
    if settings.r2_enabled && r2_ready {
        match R2Config::load_from_secrets(
            state.secrets.as_ref(),
            &settings.r2_account_id,
            &settings.r2_bucket_name,
            &settings.r2_endpoint_override,
        ) {
            Ok(cfg) => {
                let warn_before = warnings.len();
                r2_deleted = finish_sanitized_replacement(
                    state,
                    "cloudflare_r2",
                    "Cloudflare R2",
                    new_backup_id,
                    r2::list_managed_backups(&cfg, Some(&business_id)),
                    |old| r2::delete_managed_backup(&cfg, &old.remote_id, &business_id),
                    warnings,
                )?;
                let r2_clean = warnings.len() == warn_before;
                if r2_clean {
                    let _ = state.with_conn(|conn| {
                        conn.execute(
                            "UPDATE cloud_provider_state
                             SET sanitized_cleanup_pending = 0, updated_at = ?1
                             WHERE provider = 'cloudflare_r2'",
                            [Utc::now().to_rfc3339()],
                        )?;
                        Ok(())
                    });
                }
                if r2_deleted > 0 {
                    warnings.push("Cloudflare R2: If bucket versioning is enabled, noncurrent versions follow the bucket lifecycle policy.".into());
                }
            }
            Err(_) => warnings.push("Cloudflare R2: Credentials were unavailable for older backup removal.".into()),
        }
    }

    Ok((google_deleted, r2_deleted))
}

fn refresh_maintenance_after_cloud_cleanup(state: &AppState, warnings: &[String]) -> AppResult<()> {
    state.with_conn(|conn| {
        let still_pending: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM cloud_provider_state WHERE sanitized_cleanup_pending=1)",
            [], |r| r.get(0))?;
        let now = Utc::now().to_rfc3339();
        if !still_pending {
            conn.execute(
                "UPDATE maintenance_job_state
                 SET phase = CASE WHEN pending_local_backup = 0 AND pending_attachments = 0 AND pending_optimize = 0 THEN 'COMPLETED' ELSE phase END,
                     status_label = CASE WHEN pending_local_backup = 0 AND pending_attachments = 0 AND pending_optimize = 0 THEN 'Maintenance completed' ELSE status_label END,
                     pending_cloud_backup = 0,
                     cloud_cleanup_pending = 0,
                     last_error = NULL,
                     updated_at = ?1,
                     completed_at = CASE WHEN pending_local_backup = 0 AND pending_attachments = 0 AND pending_optimize = 0 THEN ?1 ELSE completed_at END
                 WHERE id = 1 AND phase IN ('BACKUP_CLEANUP_PENDING', 'UPDATING_BACKUPS')",
                [&now],
            )?;
        } else {
            let err_msg = if warnings.is_empty() {
                None
            } else {
                Some(warnings.join(" "))
            };
            conn.execute(
                "UPDATE maintenance_job_state
                 SET phase = 'BACKUP_CLEANUP_PENDING',
                     status_label = 'Backup cleanup pending',
                     pending_cloud_backup = 1,
                     cloud_cleanup_pending = 1,
                     last_error = COALESCE(?1, last_error),
                     updated_at = ?2
                 WHERE id = 1 AND phase IN ('BACKUP_CLEANUP_PENDING','UPDATING_BACKUPS')",
                params![err_msg, now],
            )?;
        }
        Ok(())
    })
}

fn finish_sanitized_replacement(
    state: &AppState,
    provider: &str,
    label: &str,
    replacement_id: &str,
    listing: AppResult<Vec<CloudRemoteBackup>>,
    mut delete: impl FnMut(&CloudRemoteBackup) -> AppResult<()>,
    warnings: &mut Vec<String>,
) -> AppResult<usize> {
    let Ok(mut records) = listing else {
        warnings.push(format!("{label}: Could not list older backups for removal."));
        return Ok(0);
    };
    let replacement_time = records
        .iter()
        .find(|entry| entry.backup_id == replacement_id && entry.verified)
        .and_then(|entry| DateTime::parse_from_rfc3339(&entry.created_at).ok());
    let Some(replacement_time) = replacement_time else {
        warnings.push(format!("{label}: Could not confirm the sanitized backup before removing older backups."));
        return Ok(0);
    };

    let mut deleted = 0;
    let mut retained_older = false;
    records.retain(|entry| {
        if entry.backup_id == replacement_id {
            return true;
        }
        match DateTime::parse_from_rfc3339(&entry.created_at) {
            Ok(created_at) if created_at < replacement_time && delete(entry).is_ok() => {
                deleted += 1;
                false
            }
            Ok(created_at) if created_at > replacement_time => true,
            _ => {
                retained_older = true;
                true
            }
        }
    });
    if retained_older {
        warnings.push(format!("{label}: Some older backups could not be confirmed removed. Check the provider and retry cleanup."));
    }

    let total_bytes: u64 = records.iter().map(|entry| entry.ciphertext_size_bytes).sum();
    state.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE cloud_provider_state
             SET active_backup_count = ?1, total_bytes_used = ?2,
                 quota_used_bytes = CASE WHEN provider = 'cloudflare_r2' THEN ?2 ELSE quota_used_bytes END,
                 updated_at = ?3 WHERE provider = ?4",
            params![records.len() as i64, total_bytes as i64, Utc::now().to_rfc3339(), provider],
        )?;
        write_cached_provider_records(&tx, provider, &records)?;
        tx.commit()?;
        Ok(())
    })?;
    Ok(deleted)
}

/// Checks if a backup is due (startup, 6h cadence when data changed, or pending retry)
/// and runs cloud sync safely off the UI thread.
pub fn run_scheduled_cloud_sync_if_due(paths: &DbPaths, state: &AppState, trigger: &str) {
    let _ = paths;
    let due = state.with_conn(|conn| {
        let job = crate::services::maintenance::get_maintenance_status(conn)?;
        Ok(!job.pending_local_backup && Local::now().time() >= crate::state::daily_backup_time(conn)?)
    });
    if !matches!(due, Ok(true)) { return; }
    match run_cloud_sync(state, false, None, trigger) {
        Ok(res) if !res.skipped_unchanged => {
            tracing::info!(
                "Scheduled cloud backup run ({}) completed for backup {:?}",
                trigger,
                res.backup_id
            );
        }
        Ok(_) => {}
        Err(err) => {
            tracing::warn!("Scheduled cloud backup ({}) skipped/deferred: {}", trigger, err);
            if let Ok(mut warnings) = state.startup_warnings.lock() {
                let message = format!("Cloud backup deferred: {err}");
                if !warnings.contains(&message) { warnings.push(message); }
            }
        }
    }
}
