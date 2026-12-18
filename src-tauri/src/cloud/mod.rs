//! Automatic Dual Cloud Backup & Disaster Recovery (Google Drive + Cloudflare R2).
//!
//! Architecture:
//!   - Strict independent 2-backup retention per provider (Google Drive: 2, Cloudflare R2: 2).
//!   - Portable AES-256-GCM + Argon2id `.hisab.enc` encrypted archives.
//!   - OS Credential Storage via `keyring` (`secrets.rs`).
//!   - Independent upload state & retry persistence (`sync.rs`).

pub mod crypto;
mod download;
pub mod google_drive;
pub mod r2;
pub mod secrets;
pub mod sync;

use crate::error::{AppError, AppResult};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CLOUD_RETENTION_KEEP_COUNT: usize = 2;

#[cfg(test)]
mod transport_tests {
    use super::*;

    #[test]
    fn cloud_transport_requires_https_outside_loopback() {
        for url in ["http://backup.example.invalid", "ftp://127.0.0.1", "https://user@127.0.0.1"] {
            assert!(
                matches!(ensure_isolated_cloud_url_allowed(url, "QA"), Err(AppError::Validation(_))),
                "expected transport validation to reject {url}"
            );
        }
        for url in ["http://127.0.0.1:9000", "http://[::1]:9000", "https://localhost"] {
            assert!(ensure_isolated_cloud_url_allowed(url, "QA").is_ok());
        }
    }
}

pub(crate) fn ensure_isolated_cloud_url_allowed(
    url_str: &str,
    provider_label: &str,
) -> AppResult<()> {
    let parsed = url::Url::parse(url_str).map_err(|e| {
        AppError::Validation(format!("Invalid {provider_label} endpoint URL: {e}"))
    })?;
    ensure_cloud_url_allowed(&parsed, provider_label)
}

fn ensure_cloud_url_allowed(parsed: &url::Url, provider_label: &str) -> AppResult<()> {
    let is_loopback = match parsed.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(host)) => host == std::net::Ipv4Addr::LOCALHOST,
        Some(url::Host::Ipv6(host)) => host.is_loopback(),
        None => false,
    };
    if parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !(parsed.scheme() == "https" || (parsed.scheme() == "http" && is_loopback))
    {
        return Err(AppError::Validation(format!(
            "{provider_label} requires HTTPS outside loopback and disallows credentials in URLs"
        )));
    }
    if crate::state::is_fail_closed_isolation_enabled()
        && !crate::state::env_truthy("HISAB_ALLOW_LIVE_CLOUD")
        && !is_loopback
    {
        return Err(AppError::PreconditionFailed(format!(
            "Fail-closed isolation blocked outbound {provider_label} endpoint; set HISAB_ALLOW_LIVE_CLOUD=1 or use a loopback mock endpoint"
        )));
    }
    Ok(())
}

pub(crate) fn cloud_redirect_policy(provider_label: &'static str) -> reqwest::redirect::Policy {
    let default_policy = reqwest::redirect::Policy::default();
    reqwest::redirect::Policy::custom(move |attempt| {
        if let Err(err) = ensure_cloud_url_allowed(attempt.url(), provider_label) {
            return attempt.error(err);
        }
        if attempt.url().scheme() == "http"
            && attempt.previous().iter().any(|previous| previous.scheme() == "https")
        {
            return attempt.error("Cloud redirect cannot downgrade HTTPS to HTTP");
        }
        default_policy.redirect(attempt)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudProviderKind {
    GoogleDrive,
    CloudflareR2,
}

impl CloudProviderKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            CloudProviderKind::GoogleDrive => "google_drive",
            CloudProviderKind::CloudflareR2 => "cloudflare_r2",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            CloudProviderKind::GoogleDrive => "Google Drive",
            CloudProviderKind::CloudflareR2 => "Cloudflare R2",
        }
    }

    pub fn from_str(s: &str) -> AppResult<Self> {
        match s.trim() {
            "google_drive" => Ok(CloudProviderKind::GoogleDrive),
            "cloudflare_r2" => Ok(CloudProviderKind::CloudflareR2),
            other => Err(AppError::Validation(format!(
                "Unsupported cloud provider: {other}"
            ))),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudRemoteBackup {
    pub provider: String,
    pub remote_id: String,
    pub remote_name: String,
    pub business_id: String,
    pub business_name: String,
    pub backup_id: String,
    pub created_at: String,
    pub ciphertext_size_bytes: u64,
    pub plaintext_size_bytes: u64,
    pub ciphertext_sha256: String,
    pub manifest_sha256: String,
    pub dataset_fingerprint: String,
    pub verified: bool,
    #[serde(default = "default_true")]
    pub attachments_included: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudProviderStatusView {
    pub provider: String,
    pub enabled: bool,
    pub connected: bool,
    pub account_label: String,
    pub status: String,
    pub last_sync_at: Option<String>,
    pub last_success_at: Option<String>,
    pub next_scheduled_at: Option<String>,
    pub active_backup_count: usize,
    pub retention_limit: usize,
    pub total_bytes_used: u64,
    pub quota_total_bytes: Option<u64>,
    pub quota_used_bytes: Option<u64>,
    pub estimated_rotation_peak_bytes: u64,
    pub quota_warning: Option<String>,
    pub pending_upload: bool,
    pub pending_reason: String,
    pub last_error: Option<String>,
    pub consecutive_failures: i64,
    pub backups: Vec<CloudRemoteBackup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudBackupOverview {
    pub auto_cloud_enabled: bool,
    pub include_attachments: bool,
    pub interval_hours: i64,
    pub schedule_cadence_label: String,
    pub recovery_key_configured: bool,
    pub current_data_fingerprint: String,
    pub data_changed_since_last_cloud: bool,
    pub outdated_warning: Option<String>,
    pub google_client_id: String,
    pub google_endpoint_override: String,
    pub r2_account_id: String,
    pub r2_bucket_name: String,
    pub r2_endpoint_override: String,
    pub latest_cloud_archive_size_bytes: Option<u64>,
    pub latest_cloud_archive_attachments_included: Option<bool>,
    pub last_successful_backup_at: Option<String>,
    pub google_drive: CloudProviderStatusView,
    pub cloudflare_r2: CloudProviderStatusView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStorageUsageView {
    pub database_bytes: u64,
    pub attachments_bytes: u64,
    pub thumbnails_bytes: u64,
    pub total_with_attachments_bytes: u64,
    pub total_without_attachments_bytes: u64,
    pub latest_compressed_backup_bytes: Option<u64>,
    pub latest_backup_attachments_included: Option<bool>,
    pub google_drive_usage_bytes: u64,
    pub google_drive_backup_count: usize,
    pub google_drive_connected: bool,
    pub cloudflare_r2_usage_bytes: u64,
    pub cloudflare_r2_backup_count: usize,
    pub cloudflare_r2_connected: bool,
    pub last_successful_backup_at: Option<String>,
    pub refreshed_from_remote: bool,
    pub measured_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCloudSettingsInput {
    pub auto_cloud_enabled: Option<bool>,
    pub include_attachments: Option<bool>,
    pub interval_hours: Option<i64>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_endpoint_override: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveR2ConfigInput {
    pub account_id: String,
    pub bucket_name: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub endpoint_override: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudSyncRunResult {
    pub skipped_unchanged: bool,
    pub backup_id: Option<String>,
    pub google_result: Option<ProviderSyncOutcome>,
    pub r2_result: Option<ProviderSyncOutcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSyncOutcome {
    pub provider: String,
    pub success: bool,
    pub rotated_deleted_count: usize,
    pub active_count: usize,
    pub total_bytes_used: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleOAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: String,
}

/// Computes a deterministic SHA-256 fingerprint across all business accounting tables
/// so the scheduler knows when data actually changed since the previous cloud upload.
pub fn compute_dataset_fingerprint(conn: &Connection) -> AppResult<String> {
    if conn.is_autocommit() {
        let snapshot = conn.unchecked_transaction()?;
        let fingerprint = fingerprint_in_snapshot(&snapshot)?;
        snapshot.commit()?;
        return Ok(fingerprint);
    }
    fingerprint_in_snapshot(conn)
}

fn fingerprint_in_snapshot(conn: &Connection) -> AppResult<String> {
    let queries = [
        ("biz", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM business_profile"),
        ("cust", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM customers"),
        ("prod", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM product_catalog"),
        ("tx", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM transactions"),
        ("inv", "SELECT COUNT(*), COALESCE(MAX(created_at), '') FROM invoices"),
        ("exp", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM expenses"),
        ("lab", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM labour_staff"),
        ("lwh", "SELECT COUNT(*), COALESCE(MAX(created_at), '') FROM labour_wage_history"),
        ("lms", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM labour_monthly_summaries"),
        ("att", "SELECT COUNT(*), COALESCE(MAX(CASE WHEN updated_at != '' THEN updated_at ELSE created_at END), '') FROM labour_attendance"),
        ("adv", "SELECT COUNT(*), COALESCE(MAX(updated_at), '') FROM labour_advance_entries"),
        ("pay", "SELECT COUNT(*), COALESCE(MAX(COALESCE(reversed_at, created_at)), '') FROM labour_payments"),
        ("doc", "SELECT COUNT(*), COALESCE(MAX(created_at), '') FROM attachments WHERE status='COMMITTED'"),
        ("cloud_cfg", "SELECT COALESCE(include_attachments, 1), '' FROM cloud_backup_settings WHERE id = 1"),
    ];
    let mut h = Sha256::new();
    for (tag, sql) in queries {
        let (cnt, max_ts): (i64, String) = conn
            .query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((0, String::new()));
        h.update(tag.as_bytes());
        h.update(b":");
        h.update(cnt.to_string().as_bytes());
        h.update(b":");
        h.update(max_ts.as_bytes());
        h.update(b";");
    }
    Ok(hex::encode(h.finalize()))
}

/// Deterministic sorting of managed cloud backups (newest verified backup first).
pub fn sort_remote_backups_desc(list: &mut [CloudRemoteBackup]) {
    list.sort_by(|a, b| {
        let dt_a = DateTime::parse_from_rfc3339(&a.created_at)
            .ok()
            .map(|d| d.with_timezone(&Utc));
        let dt_b = DateTime::parse_from_rfc3339(&b.created_at)
            .ok()
            .map(|d| d.with_timezone(&Utc));
        dt_b.cmp(&dt_a)
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| b.backup_id.cmp(&a.backup_id))
            .then_with(|| b.remote_id.cmp(&a.remote_id))
    });
}
