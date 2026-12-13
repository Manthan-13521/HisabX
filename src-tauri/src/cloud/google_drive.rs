//! Google Drive v3 API & Desktop OAuth 2.0 + PKCE client (`drive.file` scope).
//!
//! Security & Safety:
//!   - Uses minimum `https://www.googleapis.com/auth/drive.file` scope.
//!   - All files stored inside dedicated "Hisab Business Backups" folder with `appProperties`.
//!   - Verifies uploaded size & SHA-256 checksum via Drive API metadata before rotation.
//!   - Permanent deletion (`DELETE /drive/v3/files/{id}`) applies strictly to verified Hisab-owned
//!     backups for the active business.

use crate::cloud::secrets::{SecretStore, SECRET_GOOGLE_CLIENT_SECRET, SECRET_GOOGLE_TOKENS};
use crate::cloud::{sort_remote_backups_desc, CloudRemoteBackup, GoogleOAuthTokens};
use crate::error::{AppError, AppResult};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, Utc};
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::blocking::Client;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use url::Url;

const DEFAULT_OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const DEFAULT_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DEFAULT_DRIVE_API_BASE: &str = "https://www.googleapis.com";
const DRIVE_FILE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const HISAB_FOLDER_NAME: &str = "Hisab Business Backups";

#[derive(Debug, Clone)]
pub struct GoogleDriveEndpoints {
    pub auth_url: String,
    pub token_url: String,
    pub api_base: String,
}

impl GoogleDriveEndpoints {
    pub fn resolve(override_base: &str) -> Self {
        let trimmed = override_base.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            Self {
                auth_url: DEFAULT_OAUTH_AUTH_URL.to_string(),
                token_url: DEFAULT_OAUTH_TOKEN_URL.to_string(),
                api_base: DEFAULT_DRIVE_API_BASE.to_string(),
            }
        } else {
            Self {
                auth_url: format!("{trimmed}/oauth2/v2/auth"),
                token_url: format!("{trimmed}/oauth2/token"),
                api_base: trimmed.to_string(),
            }
        }
    }

    pub fn resolve_checked(override_base: &str) -> AppResult<Self> {
        let ep = Self::resolve(override_base);
        crate::cloud::ensure_isolated_cloud_url_allowed(&ep.api_base, "Google Drive API")?;
        crate::cloud::ensure_isolated_cloud_url_allowed(&ep.token_url, "Google Drive OAuth")?;
        Ok(ep)
    }
}

#[derive(Debug, Clone)]
pub struct GoogleQuotaInfo {
    pub email: String,
    pub quota_limit_bytes: Option<u64>,
    pub quota_used_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleQuotaInfoSer {
    pub email: String,
}

#[derive(Debug, Deserialize)]
struct TokenExchangeResp {
    access_token: String,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFileItem {
    id: String,
    name: Option<String>,
    size: Option<String>,
    sha256_checksum: Option<String>,
    trashed: Option<bool>,
    app_properties: Option<HashMap<String, String>>,
    created_time: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFileListResp {
    #[serde(default)]
    files: Vec<DriveFileItem>,
    next_page_token: Option<String>,
    #[serde(default)]
    incomplete_search: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveAboutResp {
    user: Option<DriveUser>,
    storage_quota: Option<DriveStorageQuota>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveUser {
    email_address: Option<String>,
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveStorageQuota {
    limit: Option<String>,
    usage: Option<String>,
}

fn http_client() -> AppResult<Client> {
    Client::builder()
        .redirect(crate::cloud::cloud_redirect_policy("Google Drive"))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::Storage(format!("HTTP client initialization failed: {e}")))
}

fn transfer_http_client() -> AppResult<Client> {
    Client::builder()
        .redirect(crate::cloud::cloud_redirect_policy("Google Drive"))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(1800))
        .build()
        .map_err(|e| AppError::Storage(format!("HTTP transfer client initialization failed: {e}")))
}

const DRIVE_RESUMABLE_CHUNK_BYTES: usize = 8 * 1024 * 1024; // 8 MiB (multiple of 256 KiB)

fn read_chunk_exact_or_eof(file: &mut File, buf: &mut [u8]) -> AppResult<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn open_system_browser(target_url: &str) -> AppResult<()> {
    let parsed = Url::parse(target_url)
        .map_err(|e| AppError::Validation(format!("Invalid OAuth URL: {e}")))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(AppError::Validation("Unsupported OAuth URL scheme".into()));
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target_url)
            .spawn()
            .map_err(|e| AppError::Storage(format!("Failed to launch browser for OAuth: {e}")))?;
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;

        let url: Vec<u16> = std::ffi::OsStr::new(target_url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // ShellExecuteW passes the complete URL directly to the registered browser.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if (result as isize) <= 32 {
            return Err(AppError::Storage(format!(
                "Failed to launch browser for OAuth (Windows error {})",
                result as isize
            )));
        }
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(target_url)
            .spawn()
            .map_err(|e| AppError::Storage(format!("Failed to launch browser for OAuth: {e}")))?;
    }
    Ok(())
}

/// Executes Desktop OAuth 2.0 + PKCE with an ephemeral 127.0.0.1 loopback HTTP server,
/// persists tokens in OS credential storage, and returns connected account info.
pub fn run_oauth_pkce_flow(
    secrets: &dyn SecretStore,
    client_id: &str,
    client_secret: Option<&str>,
    endpoint_override: &str,
) -> AppResult<GoogleQuotaInfo> {
    let cid = client_id.trim();
    if cid.is_empty() {
        return Err(AppError::Validation(
            "Google Desktop OAuth Client ID is required before connecting".into(),
        ));
    }
    if let Some(cs) = client_secret {
        if !cs.trim().is_empty() {
            secrets.set_secret(SECRET_GOOGLE_CLIENT_SECRET, cs.trim())?;
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| AppError::Storage(format!("Could not bind local OAuth callback port: {e}")))?;
    listener
        .set_nonblocking(false)
        .map_err(|e| AppError::Storage(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| AppError::Storage(e.to_string()))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth2callback");

    let mut verifier_raw = [0u8; 32];
    let mut state_raw = [0u8; 16];
    OsRng.fill_bytes(&mut verifier_raw);
    OsRng.fill_bytes(&mut state_raw);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_raw);
    let state_token = URL_SAFE_NO_PAD.encode(state_raw);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));

    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let mut auth_url = Url::parse(&endpoints.auth_url)
        .map_err(|e| AppError::Validation(format!("Invalid Google auth URL: {e}")))?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", cid)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", DRIVE_FILE_SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state_token);

    open_system_browser(auth_url.as_str())?;

    // Accept the loopback callback (timeout 180 seconds via polling accept)
    let deadline = Utc::now() + Duration::seconds(180);
    listener.set_nonblocking(true)?;
    let stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Utc::now() >= deadline {
                    return Err(AppError::Expired(
                        "Google Drive sign-in timed out before callback completed".into(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            Err(e) => return Err(AppError::Storage(format!("OAuth callback failed: {e}"))),
        }
    };
    let _ = stream.set_nonblocking(false);

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let path_part = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let parsed_cb = Url::parse(&format!("http://127.0.0.1{path_part}"))
        .map_err(|_| AppError::Validation("Malformed OAuth loopback callback".into()))?;
    let params: HashMap<String, String> = parsed_cb.query_pairs().into_owned().collect();

    let mut resp_stream = stream;
    if let Some(err) = params.get("error") {
        let html = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\n\r\n<html><body><h2>Google Drive connection cancelled.</h2><p>You may close this tab and return to Hisab Desktop.</p></body></html>";
        let _ = resp_stream.write_all(html.as_bytes());
        return Err(AppError::Unauthorized_msg(format!(
            "Google OAuth rejected or cancelled: {err}"
        )));
    }
    if params.get("state").map(String::as_str) != Some(&state_token) {
        let html = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\n\r\n<html><body><h2>Security state mismatch.</h2></body></html>";
        let _ = resp_stream.write_all(html.as_bytes());
        return Err(AppError::Validation("OAuth state validation failed".into()));
    }
    let Some(code) = params.get("code") else {
        return Err(AppError::Validation("Missing OAuth authorization code".into()));
    };

    let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html><body style='font-family:sans-serif;padding:32px'><h2>Google Drive connected to Hisab Desktop</h2><p>You can close this browser tab and return to Hisab.</p></body></html>";
    let _ = resp_stream.write_all(html.as_bytes());
    let _ = resp_stream.flush();

    let stored_secret = secrets.get_secret(SECRET_GOOGLE_CLIENT_SECRET)?;
    let mut form = vec![
        ("client_id", cid.to_string()),
        ("code", code.clone()),
        ("code_verifier", code_verifier),
        ("grant_type", "authorization_code".to_string()),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(sec) = stored_secret.as_deref().filter(|s| !s.is_empty()) {
        form.push(("client_secret", sec.to_string()));
    }

    let client = http_client()?;
    let resp = client
        .post(&endpoints.token_url)
        .form(&form)
        .send()
        .map_err(|e| AppError::Storage(format!("OAuth token exchange failed: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(AppError::Storage(format!(
            "Google token exchange returned {status}: {body}"
        )));
    }
    let parsed: TokenExchangeResp = resp
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid OAuth token JSON: {e}")))?;

    let expires_at = (Utc::now() + Duration::seconds(parsed.expires_in.unwrap_or(3600).max(60))).to_rfc3339();
    let tokens = GoogleOAuthTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at,
    };
    save_tokens(secrets, &tokens)?;

    get_quota_and_user(secrets, cid, endpoint_override)
}

pub fn save_tokens(secrets: &dyn SecretStore, tokens: &GoogleOAuthTokens) -> AppResult<()> {
    let raw = serde_json::to_string(tokens).map_err(|e| AppError::Internal(e.to_string()))?;
    secrets.set_secret(SECRET_GOOGLE_TOKENS, &raw)
}

pub fn load_tokens(secrets: &dyn SecretStore) -> AppResult<Option<GoogleOAuthTokens>> {
    match secrets.get_secret(SECRET_GOOGLE_TOKENS)? {
        None => Ok(None),
        Some(raw) => serde_json::from_str(&raw)
            .map(Some)
            .map_err(|e| AppError::Storage(format!("Corrupted Google OAuth token cache: {e}"))),
    }
}

pub fn ensure_valid_access_token(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    force_refresh: bool,
) -> AppResult<String> {
    let Some(mut tokens) = load_tokens(secrets)? else {
        return Err(AppError::Unauthorized);
    };
    let still_valid = DateTime::parse_from_rfc3339(&tokens.expires_at)
        .map(|dt| dt.with_timezone(&Utc) > Utc::now() + Duration::seconds(90))
        .unwrap_or(false);
    if still_valid && !force_refresh {
        return Ok(tokens.access_token);
    }
    let Some(refresh_tok) = tokens.refresh_token.clone().filter(|s| !s.trim().is_empty()) else {
        return Err(AppError::Expired(
            "Google Drive session expired — please reconnect your Google account".into(),
        ));
    };
    if client_id.trim().is_empty() {
        return Err(AppError::Validation(
            "Google Client ID is required to refresh access token".into(),
        ));
    }

    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client_secret = secrets.get_secret(SECRET_GOOGLE_CLIENT_SECRET)?;
    let mut form = vec![
        ("client_id", client_id.trim().to_string()),
        ("refresh_token", refresh_tok.clone()),
        ("grant_type", "refresh_token".to_string()),
    ];
    if let Some(sec) = client_secret.as_deref().filter(|s| !s.is_empty()) {
        form.push(("client_secret", sec.to_string()));
    }
    let client = http_client()?;
    let resp = client
        .post(&endpoints.token_url)
        .form(&form)
        .send()
        .map_err(|e| AppError::Storage(format!("Google token refresh failed: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        if status == StatusCode::BAD_REQUEST || status == StatusCode::UNAUTHORIZED {
            return Err(AppError::Expired(format!(
                "Google Drive authorization expired or revoked ({status}). Please reconnect Google Drive."
            )));
        }
        return Err(AppError::Storage(format!(
            "Google token refresh error {status}: {body}"
        )));
    }
    let parsed: TokenExchangeResp = resp
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid token refresh JSON: {e}")))?;
    tokens.access_token = parsed.access_token.clone();
    if let Some(new_rt) = parsed.refresh_token {
        if !new_rt.trim().is_empty() {
            tokens.refresh_token = Some(new_rt);
        }
    }
    tokens.expires_at =
        (Utc::now() + Duration::seconds(parsed.expires_in.unwrap_or(3600).max(60))).to_rfc3339();
    save_tokens(secrets, &tokens)?;
    Ok(tokens.access_token)
}

fn map_drive_http_error(status: StatusCode, body: &str) -> AppError {
    if status == StatusCode::UNAUTHORIZED {
        return AppError::Expired(
            "Google Drive authorization expired — please reconnect Google Drive".into(),
        );
    }
    let lower = body.to_lowercase();
    if status == StatusCode::FORBIDDEN
        && (lower.contains("storagequotaexceeded") || lower.contains("quota"))
    {
        return AppError::Storage(
            "Google Drive storage quota exceeded — existing backups were preserved".into(),
        );
    }
    if status.as_u16() == 507 {
        return AppError::Storage(
            "Google Drive storage quota exceeded — existing backups were preserved".into(),
        );
    }
    AppError::Storage(format!("Google Drive API error {status}: {body}"))
}

pub fn get_quota_and_user(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
) -> AppResult<GoogleQuotaInfo> {
    let token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = http_client()?;
    let url = format!(
        "{}/drive/v3/about?fields=user(emailAddress,displayName),storageQuota(limit,usage)",
        endpoints.api_base
    );
    let mut resp = client
        .get(&url)
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Google Drive connection check failed: {e}")))?;
    if resp.status() == StatusCode::UNAUTHORIZED {
        let refreshed = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        resp = client
            .get(&url)
            .bearer_auth(&refreshed)
            .send()
            .map_err(|e| AppError::Storage(format!("Google Drive request failed: {e}")))?;
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(map_drive_http_error(status, &body));
    }
    let parsed: DriveAboutResp = resp
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid Drive about response: {e}")))?;
    let email = parsed
        .user
        .and_then(|u| u.email_address.or(u.display_name))
        .unwrap_or_else(|| "Google Account".into());
    let limit = parsed
        .storage_quota
        .as_ref()
        .and_then(|q| q.limit.as_deref())
        .and_then(|s| s.parse::<u64>().ok());
    let usage = parsed
        .storage_quota
        .as_ref()
        .and_then(|q| q.usage.as_deref())
        .and_then(|s| s.parse::<u64>().ok());
    Ok(GoogleQuotaInfo {
        email,
        quota_limit_bytes: limit,
        quota_used_bytes: usage,
    })
}

pub fn ensure_hisab_folder(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    existing_folder_id: Option<&str>,
) -> AppResult<String> {
    let mut token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = http_client()?;

    if let Some(fid) = existing_folder_id.map(str::trim).filter(|s| !s.is_empty()) {
        let check_url = format!(
            "{}/drive/v3/files/{}?fields=id,mimeType,trashed,appProperties",
            endpoints.api_base, fid
        );
        if let Ok(mut r) = client.get(&check_url).bearer_auth(&token).send() {
            if r.status() == StatusCode::UNAUTHORIZED {
                if let Ok(refreshed) = ensure_valid_access_token(secrets, client_id, endpoint_override, true) {
                    token = refreshed;
                    if let Ok(r2) = client.get(&check_url).bearer_auth(&token).send() {
                        r = r2;
                    }
                }
            }
            if r.status().is_success() {
                if let Ok(item) = r.json::<DriveFileItem>() {
                    if !item.trashed.unwrap_or(false)
                        && item
                            .app_properties
                            .as_ref()
                            .and_then(|m| m.get("hisabAppId"))
                            .map(String::as_str)
                            == Some("hisab")
                    {
                        return Ok(item.id);
                    }
                }
            }
        }
    }

    let mut search_url = Url::parse(&format!("{}/drive/v3/files", endpoints.api_base))
        .map_err(|e| AppError::Internal(e.to_string()))?;
    search_url
        .query_pairs_mut()
        .append_pair(
            "q",
            "mimeType = 'application/vnd.google-apps.folder' and appProperties has { key='hisabManagedFolder' and value='true' } and trashed = false",
        )
        .append_pair("fields", "files(id,name,appProperties)")
        .append_pair("pageSize", "10");

    let mut list_resp = client
        .get(search_url.clone())
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Failed querying Drive backup folder: {e}")))?;
    if list_resp.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        list_resp = client
            .get(search_url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| AppError::Storage(format!("Failed querying Drive backup folder: {e}")))?;
    }
    if !list_resp.status().is_success() {
        let s = list_resp.status();
        let b = list_resp.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    let found: DriveFileListResp = list_resp
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid Drive folder list response: {e}")))?;
    if let Some(first) = found.files.into_iter().next() {
        return Ok(first.id);
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct CreateFolderBody<'a> {
        name: &'a str,
        mime_type: &'a str,
        app_properties: HashMap<&'a str, &'a str>,
    }
    let mut props = HashMap::new();
    props.insert("hisabAppId", "hisab");
    props.insert("hisabManagedFolder", "true");
    let body = CreateFolderBody {
        name: HISAB_FOLDER_NAME,
        mime_type: "application/vnd.google-apps.folder",
        app_properties: props,
    };
    let create_url = format!("{}/drive/v3/files?fields=id", endpoints.api_base);
    let mut cr = client
        .post(&create_url)
        .bearer_auth(&token)
        .json(&body)
        .send()
        .map_err(|e| AppError::Storage(format!("Failed creating Drive backup folder: {e}")))?;
    if cr.status() == StatusCode::UNAUTHORIZED {
        let refreshed = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        cr = client
            .post(&create_url)
            .bearer_auth(&refreshed)
            .json(&body)
            .send()
            .map_err(|e| AppError::Storage(format!("Failed creating Drive backup folder: {e}")))?;
    }
    if !cr.status().is_success() {
        let s = cr.status();
        let b = cr.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    #[derive(Deserialize)]
    struct CreatedId {
        id: String,
    }
    let created: CreatedId = cr
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid Drive create folder JSON: {e}")))?;
    Ok(created.id)
}

#[allow(clippy::too_many_arguments)]
pub fn upload_and_verify_backup(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    folder_id: &str,
    enc_file_path: &Path,
    remote_name: &str,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    expected_sha256: &str,
    expected_manifest_sha256: &str,
    expected_plaintext_bytes: u64,
    dataset_fingerprint: &str,
) -> AppResult<CloudRemoteBackup> {
    upload_and_verify_backup_with_mode(
        secrets,
        client_id,
        endpoint_override,
        folder_id,
        enc_file_path,
        remote_name,
        business_id,
        business_name,
        backup_id,
        created_at,
        expected_sha256,
        expected_manifest_sha256,
        expected_plaintext_bytes,
        dataset_fingerprint,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn upload_and_verify_backup_with_mode(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    folder_id: &str,
    enc_file_path: &Path,
    remote_name: &str,
    business_id: &str,
    business_name: &str,
    backup_id: &str,
    created_at: &str,
    expected_sha256: &str,
    expected_manifest_sha256: &str,
    expected_plaintext_bytes: u64,
    dataset_fingerprint: &str,
    attachments_included: bool,
) -> AppResult<CloudRemoteBackup> {
    let mut token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = http_client()?;
    let transfer_client = transfer_http_client()?;
    let expected_size = fs::metadata(enc_file_path)?.len();

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct UploadMeta<'a> {
        name: &'a str,
        parents: Vec<&'a str>,
        app_properties: HashMap<&'a str, String>,
    }

    let mut props = HashMap::new();
    props.insert("hisabAppId", "hisab".to_string());
    props.insert("hisabBusinessId", business_id.to_string());
    props.insert("hisabBusinessName", business_name.chars().take(80).collect());
    props.insert("hisabBackupId", backup_id.to_string());
    props.insert("hisabCreatedAt", created_at.to_string());
    props.insert("hisabSha256", expected_sha256.to_string());
    props.insert("hisabManifestSha256", expected_manifest_sha256.to_string());
    props.insert("hisabPlaintextBytes", expected_plaintext_bytes.to_string());
    props.insert("hisabFingerprint", dataset_fingerprint.to_string());
    props.insert(
        "hisabAttachmentsIncluded",
        if attachments_included { "true" } else { "false" }.to_string(),
    );

    let meta = UploadMeta {
        name: remote_name,
        parents: vec![folder_id],
        app_properties: props,
    };

    // Resumable upload initiation cleanly handles large encrypted backups & avoids multipart limits
    let init_url = format!(
        "{}/upload/drive/v3/files?uploadType=resumable&fields=id,name,size,sha256Checksum,trashed,appProperties",
        endpoints.api_base
    );
    let mut init_resp = client
        .post(&init_url)
        .bearer_auth(&token)
        .header("X-Upload-Content-Type", "application/octet-stream")
        .header("X-Upload-Content-Length", expected_size.to_string())
        .json(&meta)
        .send()
        .map_err(|e| AppError::Storage(format!("Drive upload session start failed: {e}")))?;
    if init_resp.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        init_resp = client
            .post(&init_url)
            .bearer_auth(&token)
            .header("X-Upload-Content-Type", "application/octet-stream")
            .header("X-Upload-Content-Length", expected_size.to_string())
            .json(&meta)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive upload session start failed: {e}")))?;
    }

    if !init_resp.status().is_success() {
        let s = init_resp.status();
        let b = init_resp.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    let session_uri = init_resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(|loc| {
            if loc.starts_with('/') {
                format!("{}{}", endpoints.api_base, loc)
            } else {
                loc.to_string()
            }
        })
        .ok_or_else(|| AppError::Storage("Drive upload response omitted Location header".into()))?;
    crate::cloud::ensure_isolated_cloud_url_allowed(&session_uri, "Google Drive upload session")?;
    if Url::parse(&endpoints.api_base).is_ok_and(|url| url.scheme() == "https")
        && Url::parse(&session_uri).is_ok_and(|url| url.scheme() == "http")
    {
        return Err(AppError::Validation("Drive upload session cannot downgrade HTTPS to HTTP".into()));
    }

    let uploaded: DriveFileItem = if expected_size <= DRIVE_RESUMABLE_CHUNK_BYTES as u64 {
        let mut file = File::open(enc_file_path)?;
        let mut small_buf = Vec::with_capacity(expected_size as usize);
        file.read_to_end(&mut small_buf)?;
        let put_resp = transfer_client
            .put(&session_uri)
            .header("Content-Type", "application/octet-stream")
            .body(small_buf)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive upload transfer interrupted: {e}")))?;

        if !put_resp.status().is_success() {
            let s = put_resp.status();
            let b = put_resp.text().unwrap_or_default();
            return Err(map_drive_http_error(s, &b));
        }
        put_resp
            .json()
            .map_err(|e| AppError::Storage(format!("Invalid Drive upload response JSON: {e}")))?
    } else {
        // Stream in 8 MiB resumable chunks so large 100 MB-1 GiB archives never exceed per-request timeouts or RAM.
        let mut file = File::open(enc_file_path)?;
        let mut chunk_buf = vec![0u8; DRIVE_RESUMABLE_CHUNK_BYTES];
        let mut offset = 0u64;
        let mut final_item: Option<DriveFileItem> = None;

        while offset < expected_size {
            let n = read_chunk_exact_or_eof(&mut file, &mut chunk_buf)?;
            if n == 0 {
                return Err(AppError::Storage(
                    "Unexpected EOF while streaming backup archive to Google Drive".into(),
                ));
            }
            let end = offset + (n as u64) - 1;
            let content_range = format!("bytes {offset}-{end}/{expected_size}");
            let is_last = end + 1 == expected_size;
            let chunk_slice = chunk_buf[..n].to_vec();

            let mut last_err: Option<AppError> = None;
            for attempt in 0..3 {
                let send_res = transfer_client
                    .put(&session_uri)
                    .header("Content-Type", "application/octet-stream")
                    .header("Content-Range", &content_range)
                    .body(chunk_slice.clone())
                    .send();

                match send_res {
                    Ok(resp) => {
                        let status = resp.status();
                        if status.as_u16() == 308 && !is_last {
                            last_err = None;
                            break;
                        }
                        if status.is_success() {
                            let item: DriveFileItem = resp.json().map_err(|e| {
                                AppError::Storage(format!("Invalid Drive upload response JSON: {e}"))
                            })?;
                            final_item = Some(item);
                            last_err = None;
                            break;
                        }
                        if (status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS)
                            && attempt < 2
                        {
                            std::thread::sleep(std::time::Duration::from_millis(500 * (attempt + 1) as u64));
                            continue;
                        }
                        let b = resp.text().unwrap_or_default();
                        return Err(map_drive_http_error(status, &b));
                    }
                    Err(e) => {
                        last_err = Some(AppError::Storage(format!(
                            "Drive upload chunk {offset}-{end} interrupted: {e}"
                        )));
                        if attempt < 2 {
                            std::thread::sleep(std::time::Duration::from_millis(500 * (attempt + 1) as u64));
                            continue;
                        }
                    }
                }
            }
            if let Some(err) = last_err {
                return Err(err);
            }
            offset = end + 1;
        }
        final_item.ok_or_else(|| {
            AppError::Storage("Drive chunked resumable upload completed without file metadata".into())
        })?
    };

    // Mandatory remote verification GET check before rotation may proceed
    let verify_url = format!(
        "{}/drive/v3/files/{}?fields=id,name,size,sha256Checksum,trashed,appProperties",
        endpoints.api_base, uploaded.id
    );
    let mut v_resp = client
        .get(&verify_url)
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Drive upload verification request failed: {e}")))?;
    if v_resp.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        v_resp = client
            .get(&verify_url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive upload verification request failed: {e}")))?;
    }
    if !v_resp.status().is_success() {
        let s = v_resp.status();
        let b = v_resp.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    let verified: DriveFileItem = v_resp
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid Drive verification JSON: {e}")))?;

    let remote_size = verified
        .size
        .as_deref()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| AppError::Validation("Drive uploaded file omitted verified size".into()))?;
    if verified.trashed.unwrap_or(false) || remote_size != expected_size {
        return Err(AppError::Validation(format!(
            "Drive uploaded file size mismatch (expected {expected_size}, got {remote_size})"
        )));
    }
    if let Some(ref remote_sha) = verified.sha256_checksum {
        if !remote_sha.eq_ignore_ascii_case(expected_sha256) {
            return Err(AppError::Validation(
                "Drive uploaded file SHA-256 verification mismatch".into(),
            ));
        }
    }
    let vp = verified.app_properties.as_ref().ok_or_else(|| {
        AppError::Validation("Drive uploaded file missing Hisab ownership metadata".into())
    })?;
    if vp.get("hisabAppId").map(String::as_str) != Some("hisab")
        || vp.get("hisabBusinessId").map(String::as_str) != Some(business_id)
        || vp.get("hisabSha256").map(String::as_str) != Some(expected_sha256)
    {
        return Err(AppError::Validation(
            "Drive uploaded file metadata ownership/checksum check failed".into(),
        ));
    }

    Ok(CloudRemoteBackup {
        provider: "google_drive".to_string(),
        remote_id: verified.id,
        remote_name: verified.name.unwrap_or_else(|| remote_name.to_string()),
        business_id: business_id.to_string(),
        business_name: business_name.to_string(),
        backup_id: backup_id.to_string(),
        created_at: created_at.to_string(),
        ciphertext_size_bytes: remote_size,
        plaintext_size_bytes: expected_plaintext_bytes,
        ciphertext_sha256: expected_sha256.to_string(),
        manifest_sha256: expected_manifest_sha256.to_string(),
        dataset_fingerprint: dataset_fingerprint.to_string(),
        verified: true,
        attachments_included,
    })
}

pub fn list_managed_backups(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    folder_id: Option<&str>,
    business_id_filter: Option<&str>,
) -> AppResult<Vec<CloudRemoteBackup>> {
    list_backup_candidates(secrets, client_id, endpoint_override, folder_id, business_id_filter, false)
}

pub(crate) fn list_restore_candidates(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    business_id: &str,
) -> AppResult<Vec<CloudRemoteBackup>> {
    list_backup_candidates(secrets, client_id, endpoint_override, None, Some(business_id), true)
}

fn list_backup_candidates(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    folder_id: Option<&str>,
    business_id_filter: Option<&str>,
    include_unverified: bool,
) -> AppResult<Vec<CloudRemoteBackup>> {
    let mut token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = http_client()?;

    let mut q = String::from("appProperties has { key='hisabAppId' and value='hisab' } and trashed = false");
    if let Some(fid) = folder_id.map(str::trim).filter(|s| !s.is_empty()) {
        q.push_str(&format!(" and '{fid}' in parents"));
    }

    let mut url = Url::parse(&format!("{}/drive/v3/files", endpoints.api_base))
        .map_err(|e| AppError::Internal(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("q", &q)
        .append_pair("fields", "nextPageToken,incompleteSearch,files(id,name,size,sha256Checksum,trashed,appProperties,createdTime)")
        .append_pair("pageSize", "100");

    let mut items = Vec::new();
    let mut next_token: Option<String> = None;
    let mut seen_tokens = HashSet::new();
    loop {
        let mut page_url = url.clone();
        if let Some(page_token) = &next_token {
            page_url.query_pairs_mut().append_pair("pageToken", page_token);
        }
        let fetch = |token: &str| {
            client.get(page_url.clone()).bearer_auth(token).send()
                .map_err(|err| AppError::Storage(format!("Drive list backups failed: {err}")))
        };
        let mut resp = fetch(&token)?;
        if resp.status() == StatusCode::UNAUTHORIZED {
            token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
            resp = fetch(&token)?;
        }
        if !resp.status().is_success() {
            let status = resp.status();
            return Err(map_drive_http_error(status, &resp.text().unwrap_or_default()));
        }

        let page: DriveFileListResp = resp.json()
            .map_err(|err| AppError::Storage(format!("Invalid Drive file list JSON: {err}")))?;
        if page.incomplete_search {
            return Err(AppError::Storage("Drive returned an incomplete backup listing".into()));
        }
        items.extend(page.files);
        let Some(next) = page.next_page_token.filter(|token| !token.is_empty()) else { break };
        if !seen_tokens.insert(next.clone()) {
            return Err(AppError::Storage("Drive returned a repeated backup page token".into()));
        }
        next_token = Some(next);
    }

    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for item in items {
        if item.trashed.unwrap_or(false) {
            continue;
        }
        let Some(props) = item.app_properties else {
            continue;
        };
        if props.get("hisabAppId").map(String::as_str) != Some("hisab") {
            continue;
        }
        let Some(bid) = props.get("hisabBusinessId").cloned() else {
            continue;
        };
        if let Some(filter) = business_id_filter {
            if bid != filter {
                continue;
            }
        }
        let Some(backup_id) = props.get("hisabBackupId").cloned() else {
            continue;
        };
        let sha = props.get("hisabSha256").cloned().unwrap_or_default();
        let size = item
            .size
            .as_deref()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let sha_matches = item
            .sha256_checksum
            .as_deref()
            .map(|r| r.eq_ignore_ascii_case(&sha))
            .unwrap_or(true);
        let verified = size > 0 && !sha.is_empty() && sha_matches;
        if (!verified && !include_unverified) || !seen_ids.insert(item.id.clone()) {
            continue;
        }
        out.push(CloudRemoteBackup {
            provider: "google_drive".to_string(),
            remote_id: item.id,
            remote_name: item.name.unwrap_or_else(|| format!("{backup_id}.hisab.enc")),
            business_id: bid,
            business_name: props.get("hisabBusinessName").cloned().unwrap_or_default(),
            backup_id,
            created_at: props
                .get("hisabCreatedAt")
                .cloned()
                .or(item.created_time)
                .unwrap_or_default(),
            ciphertext_size_bytes: size,
            plaintext_size_bytes: props
                .get("hisabPlaintextBytes")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0),
            ciphertext_sha256: sha,
            manifest_sha256: props.get("hisabManifestSha256").cloned().unwrap_or_default(),
            dataset_fingerprint: props.get("hisabFingerprint").cloned().unwrap_or_default(),
            verified,
            attachments_included: props
                .get("hisabAttachmentsIncluded")
                .map(|v| v != "false")
                .unwrap_or(true),
        });
    }
    sort_remote_backups_desc(&mut out);
    Ok(out)
}

pub fn download_verified_backup(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    backup: &CloudRemoteBackup,
    dest_enc_path: &Path,
) -> AppResult<()> {
    let mut token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = transfer_http_client()?;
    let dl_url = format!(
        "{}/drive/v3/files/{}?alt=media",
        endpoints.api_base, backup.remote_id
    );
    let mut resp = client
        .get(&dl_url)
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Drive backup download failed: {e}")))?;
    if resp.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        resp = client
            .get(&dl_url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive backup download failed: {e}")))?;
    }
    if !resp.status().is_success() {
        let s = resp.status();
        let b = resp.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    if let Some(parent) = dest_enc_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Some(expected_len) = resp.content_length() {
        if backup.ciphertext_size_bytes > 0 && expected_len != backup.ciphertext_size_bytes {
            return Err(AppError::Validation(format!(
                "Google Drive backup size mismatch: expected {} bytes, server advertised {} bytes",
                backup.ciphertext_size_bytes, expected_len
            )));
        }
    }
    let part_path = dest_enc_path.with_extension("part");
    let dl_res: AppResult<()> = (|| {
        let mut out = File::create(&part_path)?;
        let mut buf = [0u8; 64 * 1024];
        let mut downloaded_bytes: u64 = 0;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| AppError::Storage(format!("Drive download read interrupted: {e}")))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            downloaded_bytes = downloaded_bytes.saturating_add(n as u64);
        }
        out.sync_all()?;

        if backup.ciphertext_size_bytes > 0 && downloaded_bytes != backup.ciphertext_size_bytes {
            return Err(AppError::Storage(format!(
                "Google Drive download truncated: expected {} bytes, got {} bytes",
                backup.ciphertext_size_bytes, downloaded_bytes
            )));
        }

        let got_sha = crate::storage::sha256_file(&part_path)?;
        if !backup.ciphertext_sha256.is_empty()
            && !got_sha.eq_ignore_ascii_case(&backup.ciphertext_sha256)
        {
            return Err(AppError::Validation(
                "Downloaded Google Drive backup failed SHA-256 verification".into(),
            ));
        }
        if dest_enc_path.exists() {
            let _ = fs::remove_file(dest_enc_path);
        }
        fs::rename(&part_path, dest_enc_path)?;
        Ok(())
    })();
    if dl_res.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    dl_res
}

/// Permanently deletes an eligible Hisab-managed backup file from Google Drive
/// (`DELETE /drive/v3/files/{id}` — bypasses Trash), only after double-checking ownership.
pub fn delete_managed_backup_permanently(
    secrets: &dyn SecretStore,
    client_id: &str,
    endpoint_override: &str,
    file_id: &str,
    expected_business_id: &str,
) -> AppResult<()> {
    let mut token = ensure_valid_access_token(secrets, client_id, endpoint_override, false)?;
    let endpoints = GoogleDriveEndpoints::resolve_checked(endpoint_override)?;
    let client = http_client()?;

    // Verify ownership metadata directly from Drive right before deleting
    let verify_url = format!(
        "{}/drive/v3/files/{}?fields=id,appProperties",
        endpoints.api_base, file_id
    );
    let mut vr = client
        .get(&verify_url)
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Drive ownership verify before delete failed: {e}")))?;
    if vr.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        vr = client
            .get(&verify_url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive ownership verify before delete failed: {e}")))?;
    }
    if vr.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    if !vr.status().is_success() {
        let s = vr.status();
        let b = vr.text().unwrap_or_default();
        return Err(map_drive_http_error(s, &b));
    }
    let item: DriveFileItem = vr
        .json()
        .map_err(|e| AppError::Storage(format!("Invalid Drive metadata JSON: {e}")))?;
    let props = item.app_properties.unwrap_or_default();
    if props.get("hisabAppId").map(String::as_str) != Some("hisab")
        || props.get("hisabBusinessId").map(String::as_str) != Some(expected_business_id)
    {
        return Err(AppError::Prohibited(format!(
            "Refusing to delete Drive file {file_id}: ownership mismatch"
        )));
    }

    let del_url = format!("{}/drive/v3/files/{}", endpoints.api_base, file_id);
    let mut dr = client
        .delete(&del_url)
        .bearer_auth(&token)
        .send()
        .map_err(|e| AppError::Storage(format!("Drive permanent delete failed: {e}")))?;
    if dr.status() == StatusCode::UNAUTHORIZED {
        token = ensure_valid_access_token(secrets, client_id, endpoint_override, true)?;
        dr = client
            .delete(&del_url)
            .bearer_auth(&token)
            .send()
            .map_err(|e| AppError::Storage(format!("Drive permanent delete failed: {e}")))?;
    }
    if dr.status() == StatusCode::NOT_FOUND || dr.status().is_success() {
        return Ok(());
    }
    let s = dr.status();
    let b = dr.text().unwrap_or_default();
    Err(map_drive_http_error(s, &b))
}

impl AppError {
    #[allow(non_snake_case)]
    fn Unauthorized_msg(_msg: String) -> Self {
        AppError::Unauthorized
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::secrets::MemorySecretStore;
    use std::sync::{Arc, Mutex};

    #[test]
    fn large_backup_streams_in_8mib_resumable_chunks_and_verifies_sha256() {
        let total_bytes = (8 * 1024 * 1024) + (1024 * 1024); // 9 MiB -> 2 chunks (8 MiB + 1 MiB)
        let payload: Vec<u8> = (0..total_bytes).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
        let expected_sha = hex::encode(Sha256::digest(&payload));

        let tmp = tempfile::tempdir().unwrap();
        let enc_path = tmp.path().join("large_mock.hisab.enc");
        fs::write(&enc_path, &payload).unwrap();

        let received = Arc::new(Mutex::new(Vec::<u8>::new()));
        let ranges = Arc::new(Mutex::new(Vec::<String>::new()));
        let rec_clone = Arc::clone(&received);
        let rng_clone = Arc::clone(&ranges);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let expected_sha_srv = expected_sha.clone();
        let server_handle = std::thread::spawn(move || {
            let mut handled = 0usize;
            while handled < 4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 64 * 1024];
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let hdr_str = String::from_utf8_lossy(&raw[..pos]).to_string();
                            for line in hdr_str.lines() {
                                if let Some((k, v)) = line.split_once(':') {
                                    if k.eq_ignore_ascii_case("content-length") {
                                        content_len = v.trim().parse().unwrap_or(0);
                                    }
                                    if k.eq_ignore_ascii_case("content-range") {
                                        rng_clone.lock().unwrap().push(v.trim().to_string());
                                    }
                                }
                            }
                        }
                    }
                    if let Some(he) = header_end {
                        if raw.len() >= he + content_len {
                            break;
                        }
                    }
                }
                let he = header_end.unwrap();
                let req_head = String::from_utf8_lossy(&raw[..he]).to_string();
                let body = &raw[he..he + content_len];
                handled += 1;

                if req_head.starts_with("POST /upload/drive/v3/files?uploadType=resumable") {
                    let loc = format!("http://{addr}/upload_session/abc");
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nLocation: {loc}\r\nContent-Length: 0\r\n\r\n"
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else if req_head.starts_with("PUT /upload_session/abc") {
                    let mut rec = rec_clone.lock().unwrap();
                    rec.extend_from_slice(body);
                    if rec.len() < total_bytes {
                        stream.write_all(b"HTTP/1.1 308 Resume Incomplete\r\nContent-Length: 0\r\n\r\n").unwrap();
                    } else {
                        let json_body = serde_json::json!({
                            "id": "file_9mb",
                            "name": "large.hisab.enc",
                            "size": total_bytes.to_string(),
                            "sha256Checksum": hex::encode(Sha256::digest(&*rec)),
                            "trashed": false,
                            "appProperties": {
                                "hisabAppId": "hisab",
                                "hisabBusinessId": "biz_chunk",
                                "hisabBusinessName": "Chunk Biz",
                                "hisabBackupId": "bkp_chunk",
                                "hisabCreatedAt": "2026-12-07T00:00:00Z",
                                "hisabSha256": hex::encode(Sha256::digest(&*rec)),
                                "hisabManifestSha256": "msha",
                                "hisabPlaintextBytes": "9437184",
                                "hisabFingerprint": "fp"
                            }
                        })
                        .to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                            json_body.len(),
                            json_body
                        );
                        stream.write_all(resp.as_bytes()).unwrap();
                    }
                } else if req_head.starts_with("GET /drive/v3/files/file_9mb") {
                    let json_body = serde_json::json!({
                        "id": "file_9mb",
                        "name": "large.hisab.enc",
                        "size": total_bytes.to_string(),
                        "sha256Checksum": expected_sha_srv,
                        "trashed": false,
                        "appProperties": {
                            "hisabAppId": "hisab",
                            "hisabBusinessId": "biz_chunk",
                            "hisabBusinessName": "Chunk Biz",
                            "hisabBackupId": "bkp_chunk",
                            "hisabCreatedAt": "2026-12-07T00:00:00Z",
                            "hisabSha256": expected_sha_srv,
                            "hisabManifestSha256": "msha",
                            "hisabPlaintextBytes": "9437184",
                            "hisabFingerprint": "fp"
                        }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        json_body.len(),
                        json_body
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
            }
        });

        let secrets = MemorySecretStore::new();
        save_tokens(
            &secrets,
            &GoogleOAuthTokens {
                access_token: "mock_tok".into(),
                refresh_token: Some("mock_ref".into()),
                expires_at: (Utc::now() + Duration::hours(1)).to_rfc3339(),
            },
        )
        .unwrap();

        let base_url = format!("http://{addr}");
        let res = upload_and_verify_backup(
            &secrets,
            "mock_cid",
            &base_url,
            "folder_1",
            &enc_path,
            "large.hisab.enc",
            "biz_chunk",
            "Chunk Biz",
            "bkp_chunk",
            "2026-12-07T00:00:00Z",
            &expected_sha,
            "msha",
            total_bytes as u64,
            "fp",
        )
        .unwrap();
        server_handle.join().unwrap();

        assert_eq!(res.ciphertext_size_bytes, total_bytes as u64);
        assert_eq!(
            *ranges.lock().unwrap(),
            vec![
                "bytes 0-8388607/9437184".to_string(),
                "bytes 8388608-9437183/9437184".to_string(),
            ]
        );
        assert_eq!(received.lock().unwrap().len(), total_bytes);
    }
}
