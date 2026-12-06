//! Comprehensive end-to-end tests for Dual Cloud Backup (Google Drive + Cloudflare R2),
//! AES-256-GCM encryption, strict 2-per-provider rotation, fault tolerance, and
//! complete fresh-machine disaster recovery with financial reconciliation.

use chrono::{Duration, Utc};
use hisab_desktop_lib::{
    cloud::{
        crypto::{decrypt_backup_file_to_folder, encrypt_backup_folder_to_file},
        google_drive,
        secrets::{
            MemorySecretStore, SecretStore, SECRET_R2_ACCESS_KEY_ID,
            SECRET_R2_SECRET_ACCESS_KEY,
        },
        sync, CloudProviderKind, GoogleOAuthTokens, SaveR2ConfigInput,
    },
    models::{
        CreateCustomerInput, CreateExpenseInput, CreatePaymentInput, DateRangeFilter,
        PostSaleInput, SaleItemInput,
    },
    services::{accounting, analytics, customers, engine, expenses, ledger},
    state::AppState,
    storage,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;

#[path = "common/receipt_fixture.rs"]
mod receipt_fixture;

#[derive(Default)]
struct MockDriveFile {
    id: String,
    name: String,
    mime_type: String,
    _parents: Vec<String>,
    trashed: bool,
    app_properties: HashMap<String, String>,
    bytes: Vec<u8>,
    created_time: String,
}

#[derive(Default)]
struct MockR2Object {
    key: String,
    meta: HashMap<String, String>,
    bytes: Vec<u8>,
    last_modified: String,
}

#[derive(Default)]
struct MockCloudServerState {
    next_id: usize,
    drive_files: BTreeMap<String, MockDriveFile>,
    drive_upload_sessions: HashMap<String, (String, Vec<String>, HashMap<String, String>)>,
    r2_objects: BTreeMap<String, MockR2Object>,
    // Failure injection controls
    drive_fail_mode: Option<String>, // "quota", "auth_expired", "corrupt_sha", "network_500"
    r2_fail_mode: Option<String>,    // "auth_expired", "network_500", "corrupt_size"
    drive_refresh_should_fail: bool,
    r2_require_sigv4: bool,
    list_page_size: Option<usize>,
}

struct MockCloudServer {
    base_url: String,
    state: Arc<Mutex<MockCloudServerState>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockCloudServer {
    fn start(initial: MockCloudServerState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        let state = Arc::new(Mutex::new(initial));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let stop_clone = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        handle_http_connection(&mut stream, &st_clone);
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url,
            state,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for MockCloudServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_request(
    stream: &mut std::net::TcpStream,
) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }
    let header_str = String::from_utf8_lossy(&buf[..header_end - 4]).to_string();
    let mut lines = header_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let full_path = parts.next()?.to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_len = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    while buf.len() < header_end + content_len {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = buf[header_end..header_end + content_len].to_vec();
    Some((method, full_path, headers, body))
}

fn write_http_response(
    stream: &mut std::net::TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, String)],
    body: &[u8],
) {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn handle_http_connection(
    stream: &mut std::net::TcpStream,
    st_mutex: &Arc<Mutex<MockCloudServerState>>,
) {
    let Some((method, full_path, headers, body)) = read_http_request(stream) else {
        return;
    };
    let (path, query_str) = full_path.split_once('?').unwrap_or((&full_path, ""));
    let query: HashMap<String, String> = url::form_urlencoded::parse(query_str.as_bytes())
        .into_owned()
        .collect();

    let mut st = st_mutex.lock().unwrap();

    // ─── OAuth Token Endpoint ───────────────────────────────────────────────
    if method == "POST" && path == "/oauth2/token" {
        if st.drive_refresh_should_fail {
            let err = br#"{"error":"invalid_grant"}"#;
            write_http_response(stream, 400, "Bad Request", &[("Content-Type", "application/json".into())], err);
            return;
        }
        let tok = json!({
            "access_token": "mock_access_refreshed",
            "expires_in": 3600,
            "refresh_token": "mock_refresh_tok"
        });
        write_http_response(
            stream,
            200,
            "OK",
            &[("Content-Type", "application/json".into())],
            tok.to_string().as_bytes(),
        );
        return;
    }

    // ─── Google Drive v3 API ────────────────────────────────────────────────
    if path.starts_with("/drive/v3/") || path.starts_with("/upload/drive/v3/") {
        if let Some(ref mode) = st.drive_fail_mode {
            match mode.as_str() {
                "auth_expired" => {
                    write_http_response(stream, 401, "Unauthorized", &[], b"Token expired");
                    return;
                }
                "network_500" => {
                    write_http_response(stream, 500, "Internal Server Error", &[], b"Simulated network outage");
                    return;
                }
                _ => {}
            }
        }

        if method == "GET" && path == "/drive/v3/about" {
            let used: u64 = st.drive_files.values().map(|f| f.bytes.len() as u64).sum();
            let resp = json!({
                "user": { "emailAddress": "owner@hisab.example", "displayName": "Hisab Owner" },
                "storageQuota": { "limit": (15u64 * 1024 * 1024 * 1024).to_string(), "usage": used.to_string() }
            });
            write_http_response(
                stream,
                200,
                "OK",
                &[("Content-Type", "application/json".into())],
                resp.to_string().as_bytes(),
            );
            return;
        }

        if method == "GET" && path == "/drive/v3/files" {
            let q = query.get("q").cloned().unwrap_or_default();
            let wants_folder = q.contains("application/vnd.google-apps.folder");
            let mut list = Vec::new();
            for f in st.drive_files.values() {
                if f.trashed {
                    continue;
                }
                if wants_folder && f.mime_type != "application/vnd.google-apps.folder" {
                    continue;
                }
                if !wants_folder && f.mime_type == "application/vnd.google-apps.folder" {
                    continue;
                }
                if q.contains("hisabAppId")
                    && f.app_properties.get("hisabAppId").map(String::as_str) != Some("hisab")
                {
                    continue;
                }
                list.push(json!({
                    "id": f.id,
                    "name": f.name,
                    "size": f.bytes.len().to_string(),
                    "sha256Checksum": if f.bytes.is_empty() { Value::Null } else { json!(sha256_hex(&f.bytes)) },
                    "trashed": f.trashed,
                    "appProperties": f.app_properties,
                    "createdTime": f.created_time,
                }));
            }
            let offset = query.get("pageToken")
                .and_then(|value| value.strip_prefix("page+"))
                .and_then(|value| value.parse::<usize>().ok()).unwrap_or(0);
            let limit = if wants_folder { usize::MAX } else { st.list_page_size.unwrap_or(usize::MAX) };
            let end = offset.saturating_add(limit).min(list.len());
            let token = (end < list.len()).then(|| format!("page+{end}"));
            let page: Vec<_> = list.into_iter().skip(offset).take(limit).collect();
            let out = json!({ "files": page, "nextPageToken": token });
            write_http_response(
                stream,
                200,
                "OK",
                &[("Content-Type", "application/json".into())],
                out.to_string().as_bytes(),
            );
            return;
        }

        if method == "POST" && path == "/drive/v3/files" {
            let parsed: Value = serde_json::from_slice(&body).unwrap_or_default();
            st.next_id += 1;
            let id = format!("gd_folder_{}", st.next_id);
            let props: HashMap<String, String> = parsed["appProperties"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                        .collect()
                })
                .unwrap_or_default();
            st.drive_files.insert(
                id.clone(),
                MockDriveFile {
                    id: id.clone(),
                    name: parsed["name"].as_str().unwrap_or("folder").to_string(),
                    mime_type: parsed["mimeType"].as_str().unwrap_or_default().to_string(),
                    _parents: vec![],
                    trashed: false,
                    app_properties: props,
                    bytes: Vec::new(),
                    created_time: Utc::now().to_rfc3339(),
                },
            );
            let out = json!({ "id": id });
            write_http_response(
                stream,
                200,
                "OK",
                &[("Content-Type", "application/json".into())],
                out.to_string().as_bytes(),
            );
            return;
        }

        if method == "POST" && path == "/upload/drive/v3/files" {
            if st.drive_fail_mode.as_deref() == Some("quota") {
                write_http_response(
                    stream,
                    403,
                    "Forbidden",
                    &[],
                    br#"{"error":{"errors":[{"reason":"storageQuotaExceeded"}]}}"#,
                );
                return;
            }
            let parsed: Value = serde_json::from_slice(&body).unwrap_or_default();
            st.next_id += 1;
            let sid = format!("sess_{}", st.next_id);
            let name = parsed["name"].as_str().unwrap_or("backup.hisab.enc").to_string();
            let parents = parsed["parents"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let props: HashMap<String, String> = parsed["appProperties"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                        .collect()
                })
                .unwrap_or_default();
            st.drive_upload_sessions.insert(sid.clone(), (name, parents, props));
            let loc = format!("/upload/drive/v3/session/{sid}");
            write_http_response(stream, 200, "OK", &[("Location", loc)], &[]);
            return;
        }

        if method == "PUT" && path.starts_with("/upload/drive/v3/session/") {
            let sid = path.trim_start_matches("/upload/drive/v3/session/");
            let Some((name, parents, props)) = st.drive_upload_sessions.remove(sid) else {
                write_http_response(stream, 404, "Not Found", &[], b"Unknown upload session");
                return;
            };
            st.next_id += 1;
            let file_id = format!("gd_file_{}", st.next_id);
            let sha = if st.drive_fail_mode.as_deref() == Some("corrupt_sha") {
                "0000badsha".to_string()
            } else {
                sha256_hex(&body)
            };
            let len = body.len();
            let f = MockDriveFile {
                id: file_id.clone(),
                name: name.clone(),
                mime_type: "application/octet-stream".into(),
                _parents: parents,
                trashed: false,
                app_properties: props.clone(),
                bytes: body,
                created_time: Utc::now().to_rfc3339(),
            };
            st.drive_files.insert(file_id.clone(), f);
            let out = json!({
                "id": file_id,
                "name": name,
                "size": len.to_string(),
                "sha256Checksum": sha,
                "trashed": false,
                "appProperties": props,
            });
            write_http_response(
                stream,
                200,
                "OK",
                &[("Content-Type", "application/json".into())],
                out.to_string().as_bytes(),
            );
            return;
        }

        if let Some(fid) = path.strip_prefix("/drive/v3/files/") {
            if method == "GET" {
                let Some(f) = st.drive_files.get(fid) else {
                    write_http_response(stream, 404, "Not Found", &[], b"Not found");
                    return;
                };
                if query.get("alt").map(String::as_str) == Some("media") {
                    write_http_response(stream, 200, "OK", &[("Content-Type", "application/octet-stream".into())], &f.bytes);
                } else {
                    let sha = if st.drive_fail_mode.as_deref() == Some("corrupt_sha") && fid.starts_with("gd_file_") {
                        "0000badsha".to_string()
                    } else {
                        sha256_hex(&f.bytes)
                    };
                    let out = json!({
                        "id": f.id,
                        "name": f.name,
                        "size": f.bytes.len().to_string(),
                        "sha256Checksum": sha,
                        "trashed": f.trashed,
                        "appProperties": f.app_properties,
                    });
                    write_http_response(stream, 200, "OK", &[("Content-Type", "application/json".into())], out.to_string().as_bytes());
                }
                return;
            }
            if method == "DELETE" {
                if st.drive_fail_mode.as_deref() == Some("delete_forbidden") {
                    write_http_response(stream, 403, "Forbidden", &[], b"Delete not permitted");
                    return;
                }
                if st.drive_files.remove(fid).is_some() {
                    write_http_response(stream, 204, "No Content", &[], &[]);
                } else {
                    write_http_response(stream, 404, "Not Found", &[], b"Not found");
                }
                return;
            }
        }
    }

    // ─── Cloudflare R2 S3-Compatible API (/hisab-bucket/...) ────────────────
    if st.r2_require_sigv4 {
        let auth_hdr = headers.get("authorization").cloned().unwrap_or_default();
        if !auth_hdr.starts_with("AWS4-HMAC-SHA256 Credential=") {
            write_http_response(stream, 403, "Forbidden", &[], b"Missing AWS4-HMAC-SHA256 signature");
            return;
        }
    }
    if let Some(ref mode) = st.r2_fail_mode {
        match mode.as_str() {
            "auth_expired" => {
                write_http_response(stream, 403, "Forbidden", &[], b"<Error><Code>InvalidAccessKeyId</Code></Error>");
                return;
            }
            "network_500" => {
                write_http_response(stream, 500, "Internal Server Error", &[], b"Simulated R2 failure");
                return;
            }
            _ => {}
        }
    }

    let trimmed = path.trim_start_matches('/');
    let (bucket, key_part) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    if bucket != "hisab-bucket" {
        write_http_response(stream, 404, "Not Found", &[], b"NoSuchBucket");
        return;
    }

    if method == "GET" && key_part.is_empty() && query.get("list-type").map(String::as_str) == Some("2") {
        let prefix = query.get("prefix").cloned().unwrap_or_default();
        let objects: Vec<_> = st.r2_objects.values().filter(|obj| obj.key.starts_with(&prefix)).collect();
        let offset = query.get("continuation-token")
            .and_then(|value| value.strip_prefix("page+"))
            .and_then(|value| value.parse::<usize>().ok()).unwrap_or(0);
        let limit = st.list_page_size.unwrap_or(usize::MAX);
        let end = offset.saturating_add(limit).min(objects.len());
        let mut contents_xml = String::new();
        for obj in objects.iter().skip(offset).take(limit) {
            contents_xml.push_str(&format!(
                "<Contents><Key>{}</Key><Size>{}</Size><LastModified>{}</LastModified></Contents>",
                obj.key, obj.bytes.len(), obj.last_modified
            ));
        }
        let next = if end < objects.len() {
            format!("<IsTruncated>true</IsTruncated><NextContinuationToken>page+{end}</NextContinuationToken>")
        } else {
            "<IsTruncated>false</IsTruncated>".into()
        };
        let xml = format!("<ListBucketResult>{contents_xml}{next}</ListBucketResult>");
        write_http_response(stream, 200, "OK", &[("Content-Type", "application/xml".into())], xml.as_bytes());
        return;
    }

    if !key_part.is_empty() {
        if method == "PUT" {
            let mut meta = HashMap::new();
            for (k, v) in &headers {
                if k.starts_with("x-amz-meta-") {
                    meta.insert(k.clone(), v.clone());
                }
            }
            st.r2_objects.insert(
                key_part.to_string(),
                MockR2Object {
                    key: key_part.to_string(),
                    meta,
                    bytes: body,
                    last_modified: Utc::now().to_rfc3339(),
                },
            );
            write_http_response(stream, 200, "OK", &[("ETag", "\"ok\"".into())], &[]);
            return;
        }
        if method == "HEAD" {
            let Some(obj) = st.r2_objects.get(key_part) else {
                write_http_response(stream, 404, "Not Found", &[], &[]);
                return;
            };
            let fake_len = if st.r2_fail_mode.as_deref() == Some("corrupt_size") {
                1
            } else {
                obj.bytes.len()
            };
            let mut hdrs: Vec<(&str, String)> = vec![];
            for (k, v) in &obj.meta {
                hdrs.push((Box::leak(k.clone().into_boxed_str()), v.clone()));
            }
            // Note: Content-Length is automatically set; for HeadObject mock return body empty + custom X-Original or Content-Length
            let head_str = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {fake_len}\r\n{}\r\nConnection: close\r\n\r\n",
                hdrs.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\r\n")
            );
            let _ = stream.write_all(head_str.as_bytes());
            let _ = stream.flush();
            return;
        }
        if method == "GET" {
            let Some(obj) = st.r2_objects.get(key_part) else {
                write_http_response(stream, 404, "Not Found", &[], b"NoSuchKey");
                return;
            };
            write_http_response(stream, 200, "OK", &[("Content-Type", "application/octet-stream".into())], &obj.bytes);
            return;
        }
        if method == "DELETE" {
            st.r2_objects.remove(key_part);
            write_http_response(stream, 204, "No Content", &[], &[]);
            return;
        }
    }

    write_http_response(stream, 404, "Not Found", &[], b"Unhandled route");
}

fn setup_connected_state(
    data_dir: &Path,
    mock_url: &str,
    recovery_pw: &str,
) -> (Arc<AppState>, Arc<MemorySecretStore>) {
    let secrets = Arc::new(MemorySecretStore::new());
    let state = Arc::new(AppState::initialize_with_secrets(data_dir.to_path_buf(), secrets.clone()).unwrap());

    // Configure Google OAuth tokens + R2 credentials + recovery password in isolated MemorySecretStore
    google_drive::save_tokens(
        secrets.as_ref(),
        &GoogleOAuthTokens {
            access_token: "mock_access_ok".into(),
            refresh_token: Some("mock_refresh_ok".into()),
            expires_at: (Utc::now() + Duration::hours(1)).to_rfc3339(),
        },
    )
    .unwrap();
    secrets.set_secret(SECRET_R2_ACCESS_KEY_ID, "R2TESTKEY").unwrap();
    secrets.set_secret(SECRET_R2_SECRET_ACCESS_KEY, "R2TESTSECRET").unwrap();

    sync::set_recovery_password(&state, recovery_pw.to_string()).unwrap();

    state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_backup_settings
                 SET google_drive_enabled = 1,
                     google_client_id = 'test-client-id',
                     google_account_email = 'owner@hisab.example',
                     google_endpoint_override = ?1,
                     r2_enabled = 1,
                     r2_account_id = 'acc123',
                     r2_bucket_name = 'hisab-bucket',
                     r2_endpoint_override = ?1",
                [mock_url],
            )?;
            conn.execute(
                "UPDATE cloud_provider_state SET status = 'IDLE'",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    (state, secrets)
}

#[test]
fn portable_encryption_rejects_wrong_password_and_tampered_ciphertext() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize_with_secrets(dir.path().to_path_buf(), Arc::new(MemorySecretStore::new())).unwrap();
    state
        .with_conn(|conn| {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Crypto Customer".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(25_000),
                    opening_date: None,
                },
            )?;
            Ok(())
        })
        .unwrap();
    let bkp = state
        .with_conn(|conn| hisab_desktop_lib::backup::create_backup(conn, &state.paths, None, "enc_test"))
        .unwrap();

    let enc_file = dir.path().join("test.hisab.enc");
    encrypt_backup_folder_to_file(
        Path::new(&bkp.path),
        &enc_file,
        "StrongPortablePass#2026",
        "biz_1",
        "Hisab Biz",
        &bkp.backup_id,
        &bkp.created_at,
        "fp1",
    )
    .unwrap();

    let out_bad_pw = dir.path().join("bad_pw");
    assert!(
        decrypt_backup_file_to_folder(&enc_file, "WrongPassword#123", &out_bad_pw).is_err(),
        "Wrong recovery password must be rejected"
    );

    // Flip 1 byte in ciphertext tail -> AEAD authentication failure
    let mut bytes = fs::read(&enc_file).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    let corrupted_file = dir.path().join("corrupt.hisab.enc");
    fs::write(&corrupted_file, &bytes).unwrap();
    assert!(
        decrypt_backup_file_to_folder(&corrupted_file, "StrongPortablePass#2026", &dir.path().join("bad_ct")).is_err(),
        "Tampered ciphertext must fail AES-GCM verification"
    );
}

#[test]
fn ten_consecutive_dual_cloud_backups_keep_strictly_two_per_provider_and_preserve_unrelated() {
    let mut initial = MockCloudServerState::default();
    initial.r2_require_sigv4 = true;
    initial.list_page_size = Some(1);
    // Unrelated user file in Google Drive + unrelated object & another business's backup in R2
    initial.drive_files.insert(
        "unrelated_doc".into(),
        MockDriveFile {
            id: "unrelated_doc".into(),
            name: "PersonalTaxes.pdf".into(),
            mime_type: "application/pdf".into(),
            bytes: b"do-not-touch".to_vec(),
            created_time: Utc::now().to_rfc3339(),
            ..Default::default()
        },
    );
    initial.r2_objects.insert(
        "personal/photo.jpg".into(),
        MockR2Object {
            key: "personal/photo.jpg".into(),
            bytes: b"keep-me".to_vec(),
            last_modified: Utc::now().to_rfc3339(),
            ..Default::default()
        },
    );
    initial.r2_objects.insert(
        "hisab/businesses/other_business_id/backups/hisab_backup_other.hisab.enc".into(),
        MockR2Object {
            key: "hisab/businesses/other_business_id/backups/hisab_backup_other.hisab.enc".into(),
            bytes: b"other-biz".to_vec(),
            last_modified: Utc::now().to_rfc3339(),
            ..Default::default()
        },
    );

    let mock = MockCloudServer::start(initial);
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "MyPortableKey#99");

    let mut uploaded_ids = Vec::new();
    for i in 1..=10 {
        state
            .with_conn(|conn| {
                customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Cloud Client {i}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(i * 5000),
                        opening_date: None,
                    },
                )?;
                Ok(())
            })
            .unwrap();
        let res = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
        assert!(!res.skipped_unchanged);
        assert!(res.google_result.as_ref().unwrap().success);
        assert!(res.r2_result.as_ref().unwrap().success);
        assert_eq!(res.google_result.as_ref().unwrap().active_count, (i as usize).min(2));
        assert_eq!(res.r2_result.as_ref().unwrap().active_count, (i as usize).min(2));
        uploaded_ids.push(res.backup_id.unwrap());
        thread::sleep(std::time::Duration::from_millis(5));
    }

    // Overview matches disk & remote strictly (3 local, 2 Google Drive, 2 Cloudflare R2)
    let ov = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(ov.google_drive.active_backup_count, 2);
    assert_eq!(ov.cloudflare_r2.active_backup_count, 2);
    assert_eq!(ov.google_drive.backups[0].backup_id, uploaded_ids[9]);
    assert_eq!(ov.google_drive.backups[1].backup_id, uploaded_ids[8]);
    assert_eq!(ov.cloudflare_r2.backups[0].backup_id, uploaded_ids[9]);
    assert_eq!(ov.cloudflare_r2.backups[1].backup_id, uploaded_ids[8]);
    assert!(!ov.data_changed_since_last_cloud);

    // Unchanged scheduled sync must skip uploading duplicate snapshot cleanly
    let sched_skip = sync::run_cloud_sync(&state, false, None, "scheduler").unwrap();
    assert!(sched_skip.skipped_unchanged);

    // Verify unrelated Drive/R2 objects & other business backup were NEVER deleted
    let guard = mock.state.lock().unwrap();
    assert!(guard.drive_files.contains_key("unrelated_doc"));
    assert!(guard.r2_objects.contains_key("personal/photo.jpg"));
    assert!(guard
        .r2_objects
        .contains_key("hisab/businesses/other_business_id/backups/hisab_backup_other.hisab.enc"));

    let managed_drive_count = guard
        .drive_files
        .values()
        .filter(|f| f.mime_type != "application/vnd.google-apps.folder" && f.id != "unrelated_doc")
        .count();
    let managed_r2_count = guard
        .r2_objects
        .keys()
        .filter(|k| k.ends_with(".hisab.enc") && !k.contains("other_business_id"))
        .count();
    assert_eq!(managed_drive_count, 2);
    assert_eq!(managed_r2_count, 2);

    let local_count = fs::read_dir(&state.paths.backups_dir)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .map(|en| en.file_name().to_string_lossy().starts_with("hisab_backup_"))
                .unwrap_or(false)
        })
        .count();
    assert_eq!(local_count, 3, "Local retention must stay 3");
}

#[test]
fn independent_provider_failures_quota_corrupt_auth_and_pending_recovery_preserve_valid_backups() {
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "RecoverKey#123");

    // Seed 2 valid dual backups first
    for i in 1..=2 {
        state
            .with_conn(|conn| {
                customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Fault Client {i}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(1000),
                        opening_date: None,
                    },
                )?;
                Ok(())
            })
            .unwrap();
        let r = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
        assert!(r.google_result.unwrap().success);
        assert!(r.r2_result.unwrap().success);
        thread::sleep(std::time::Duration::from_millis(5));
    }

    // 1. Google Drive hits quota error -> Google preserves existing 2, R2 STILL succeeds with 3rd backup rotated to 2!
    mock.state.lock().unwrap().drive_fail_mode = Some("quota".into());
    state
        .with_conn(|conn| {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "During Drive Quota Failure".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(2000),
                    opening_date: None,
                },
            )?;
            Ok(())
        })
        .unwrap();
    let res_quota = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(!res_quota.google_result.as_ref().unwrap().success);
    assert!(res_quota.r2_result.as_ref().unwrap().success);

    let ov_err = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(ov_err.google_drive.status, "ERROR");
    assert!(ov_err.google_drive.pending_upload);
    assert_eq!(ov_err.google_drive.active_backup_count, 2, "Old Drive backups preserved!");
    assert_eq!(ov_err.cloudflare_r2.active_backup_count, 2);

    // 2. Connectivity recovers -> automatic scheduler sync retries pending Google Drive upload cleanly!
    mock.state.lock().unwrap().drive_fail_mode = None;
    let retry_res = sync::run_cloud_sync(&state, false, None, "connectivity_recovery").unwrap();
    assert!(!retry_res.skipped_unchanged);
    assert!(retry_res.google_result.unwrap().success);
    let ov_ok = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(ov_ok.google_drive.status, "IDLE");
    assert!(!ov_ok.google_drive.pending_upload);
    assert_eq!(ov_ok.google_drive.active_backup_count, 2);

    // 3. Corrupted remote SHA on Google Drive -> never deletes old 2 valid Drive backups
    mock.state.lock().unwrap().drive_fail_mode = Some("corrupt_sha".into());
    let res_corrupt = sync::run_cloud_sync(&state, true, Some(vec![CloudProviderKind::GoogleDrive]), "manual").unwrap();
    assert!(!res_corrupt.google_result.unwrap().success);
    assert_eq!(sync::get_cloud_overview(&state).unwrap().google_drive.active_backup_count, 2);

    // 4. Auth expiry on Google Drive -> status becomes AUTH_EXPIRED, existing backups preserved
    {
        let mut g = mock.state.lock().unwrap();
        g.drive_fail_mode = Some("auth_expired".into());
        g.drive_refresh_should_fail = true;
    }
    let res_auth = sync::run_cloud_sync(&state, true, Some(vec![CloudProviderKind::GoogleDrive]), "manual").unwrap();
    assert!(!res_auth.google_result.unwrap().success);
    assert_eq!(sync::get_cloud_overview(&state).unwrap().google_drive.status, "AUTH_EXPIRED");

    // 5. Concurrent sync attempts serialize via cloud_sync_lock cleanly
    {
        let mut g = mock.state.lock().unwrap();
        g.drive_fail_mode = None;
        g.drive_refresh_should_fail = false;
    }
    let st1 = Arc::clone(&state);
    let st2 = Arc::clone(&state);
    let t1 = thread::spawn(move || sync::run_cloud_sync(&st1, true, None, "concurrent_1").unwrap());
    let t2 = thread::spawn(move || sync::run_cloud_sync(&st2, true, None, "concurrent_2").unwrap());
    t1.join().unwrap();
    t2.join().unwrap();
    let final_ov = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(final_ov.google_drive.active_backup_count, 2);
    assert_eq!(final_ov.cloudflare_r2.active_backup_count, 2);
}

#[test]
fn fresh_laptop_disaster_recovery_restores_all_finances_and_attachments_identically() {
    let mock = MockCloudServer::start(MockCloudServerState::default());

    // ─── Laptop A: Live business with sales, payments, expenses, attachments ─
    let laptop_a_dir = tempfile::tempdir().unwrap();
    let (laptop_a, _) = setup_connected_state(
        laptop_a_dir.path(),
        &mock.base_url,
        "DisasterRecoverySecret#2026",
    );

    let original_receipt = receipt_fixture::receipt_png(false, false);
    let attachment = laptop_a
        .with_conn(|conn| {
            let att = storage::store_attachment_bytes(conn, &laptop_a.paths, "invoice_scan.png", &original_receipt)?;
            assert_eq!(att.mime_type, "image/webp");
            assert!(att.size_bytes < original_receipt.len() as i64);
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Mahalakshmi Hardware".into(),
                    phone: Some("9876543210".into()),
                    business_name: Some("Mahalakshmi Enterprises".into()),
                    gst_number: Some("29AABCM1234F1Z2".into()),
                    address: Some("Bengaluru".into()),
                    notes: None,
                    opening_balance_paise: Some(15_000),
                    opening_date: Some("2026-11-01".into()),
                },
            )?;
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Copper Coil".into(),
                        unit: "Kg".into(),
                        qty_milli: 2_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 1800,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(30_000),
                    }],
                    transportation_cost_paise: 2_000,
                    bill_discount_paise: 0,
                    cgst_paise: 9_000,
                    sgst_paise: 9_000,
                    igst_paise: 0,
                    paid_amount_paise: 50_000,
                    payment_method: Some("upi".into()),
                    reference_no: "UPI-REF-77".into(),
                    date: Some("2026-12-03".into()),
                    receipt_attachment_id: Some(att.id.clone()),
                    idempotency_key: "dr-sale-1".into(),
                    notes: "Verified batch".into(),
                },
            )?;
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id,
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise: 25_000,
                    reference_no: "NEFT-99".into(),
                    date: Some("2026-12-04".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "dr-pay-1".into(),
                    allow_duplicate: false,
                },
            )?;
            expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-12-04".into()),
                    category: "Rent".into(),
                    description: "Shop Rent".into(),
                    amount_paise: 12_000,
                    payment_method: "bank".into(),
                    is_paid: true,
                    vendor_name: Some("Landlord".into()),
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("dr-exp-1".into()),
                },
            )?;
            Ok(att)
        })
        .unwrap();

    // Capture exact Laptop A financial truth
    let (a_dash, a_analysis, a_trial) = laptop_a
        .with_conn(|conn| {
            let f = DateRangeFilter::default();
            let d = analytics::get_dashboard_stats(conn, &f)?;
            let an = analytics::get_analysis(conn, &f)?;
            let tb = accounting::get_trial_balance(conn, None)?;
            Ok((d, an, tb))
        })
        .unwrap();

    let sync_res = sync::run_cloud_sync(&laptop_a, true, None, "manual").unwrap();
    assert!(sync_res.google_result.unwrap().success);
    assert!(sync_res.r2_result.unwrap().success);

    // ─── Laptop B: Brand new installation (NO Laptop A keys or local DB!) ───
    let laptop_b_dir = tempfile::tempdir().unwrap();
    let laptop_b_secrets = Arc::new(MemorySecretStore::new());
    let laptop_b = Arc::new(
        AppState::initialize_with_secrets(laptop_b_dir.path().to_path_buf(), laptop_b_secrets.clone())
            .unwrap(),
    );
    assert!(sync::is_fresh_or_damaged_for_login_recovery(&laptop_b));

    // Step 1 on Laptop B: Provide R2 credentials, discover remote backups
    let r2_creds = SaveR2ConfigInput {
        account_id: "acc123".into(),
        bucket_name: "hisab-bucket".into(),
        access_key_id: "R2TESTKEY".into(),
        secret_access_key: "R2TESTSECRET".into(),
        endpoint_override: Some(mock.base_url.clone()),
        enabled: Some(true),
    };
    let discovered = sync::discover_cloud_backups(
        &laptop_b,
        CloudProviderKind::CloudflareR2,
        Some(r2_creds.clone()),
        true,
    )
    .unwrap();
    assert_eq!(discovered.len(), 1);
    let target_backup = discovered[0].clone();

    // Wrong recovery password must fail without overwriting fresh DB
    assert!(sync::restore_from_cloud_backup(
        &laptop_b,
        CloudProviderKind::CloudflareR2,
        target_backup.clone(),
        "WrongRecovery#11",
        "RESTORE",
        Some(r2_creds.clone()),
    )
    .is_err());

    // Correct recovery password restores everything atomically
    let pre_dir = sync::restore_from_cloud_backup(
        &laptop_b,
        CloudProviderKind::CloudflareR2,
        target_backup,
        "DisasterRecoverySecret#2026",
        "RESTORE",
        Some(r2_creds),
    )
    .unwrap();
    assert!(Path::new(&pre_dir).exists(), "Pre-restore safety snapshot preserved");

    // Step 2: Verify restored financial records, dashboard, analysis, trial balance & attachment match Laptop A identically!
    let (b_dash, b_analysis, b_trial, att_exists) = laptop_b
        .with_conn(|conn| {
            let f = DateRangeFilter::default();
            let d = analytics::get_dashboard_stats(conn, &f)?;
            let an = analytics::get_analysis(conn, &f)?;
            let tb = accounting::get_trial_balance(conn, None)?;
            let p = storage::resolve_attachment_path(conn, &laptop_b.paths, &attachment.id)?;
            assert_eq!(storage::sha256_file(&p)?, attachment.sha256);
            assert_eq!(storage::check_attachment_duplicates(conn, &original_receipt)?[0].attachment_id, attachment.id);
            Ok((d, an, tb, p.is_file()))
        })
        .unwrap();

    assert!(att_exists, "Restored commitment attachment must exist on Laptop B");
    assert_eq!(b_dash.total_sales_sent_paise, a_dash.total_sales_sent_paise);
    assert_eq!(b_dash.payments_received_paise, a_dash.payments_received_paise);
    assert_eq!(b_dash.total_receivables_paise, a_dash.total_receivables_paise);
    assert_eq!(b_dash.business_expenses_paise, a_dash.business_expenses_paise);
    assert_eq!(
        b_analysis.profit_and_loss.net_profit_paise,
        a_analysis.profit_and_loss.net_profit_paise
    );
    assert_eq!(b_trial.is_balanced, a_trial.is_balanced);
    assert_eq!(b_trial.total_debit_paise, a_trial.total_debit_paise);
    assert_eq!(b_trial.total_credit_paise, a_trial.total_credit_paise);

    // ─── Laptop C: Independent disaster recovery via Google Drive only ──────
    let laptop_c_dir = tempfile::tempdir().unwrap();
    let laptop_c_secrets = Arc::new(MemorySecretStore::new());
    let laptop_c = Arc::new(
        AppState::initialize_with_secrets(laptop_c_dir.path().to_path_buf(), laptop_c_secrets.clone())
            .unwrap(),
    );
    google_drive::save_tokens(
        laptop_c_secrets.as_ref(),
        &GoogleOAuthTokens {
            access_token: "mock_access_ok".into(),
            refresh_token: Some("mock_refresh_ok".into()),
            expires_at: (Utc::now() + Duration::hours(1)).to_rfc3339(),
        },
    )
    .unwrap();
    let gd_list = google_drive::list_managed_backups(
        laptop_c_secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        None,
        None,
    )
    .unwrap();
    assert_eq!(gd_list.len(), 1);
    laptop_c
        .with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_backup_settings SET google_client_id = 'test-client-id', google_endpoint_override = ?1 WHERE id = 1",
                [&mock.base_url],
            )?;
            Ok(())
        })
        .unwrap();
    sync::restore_from_cloud_backup(
        &laptop_c,
        CloudProviderKind::GoogleDrive,
        gd_list[0].clone(),
        "DisasterRecoverySecret#2026",
        "RESTORE",
        None,
    )
    .unwrap();
    let c_dash = laptop_c
        .with_conn(|conn| {
            let path = storage::resolve_attachment_path(conn, &laptop_c.paths, &attachment.id)?;
            assert_eq!(storage::sha256_file(&path)?, attachment.sha256);
            assert_eq!(storage::check_attachment_duplicates(conn, &original_receipt)?[0].attachment_id, attachment.id);
            analytics::get_dashboard_stats(conn, &DateRangeFilter::default())
        })
        .unwrap();
    assert_eq!(c_dash.total_sales_sent_paise, a_dash.total_sales_sent_paise);
    assert_eq!(c_dash.total_receivables_paise, a_dash.total_receivables_paise);
}

#[test]
fn packaging_failure_preserves_all_existing_local_recovery_generations() {
    use hisab_desktop_lib::{backup, cloud::secrets::SECRET_RECOVERY_PASSWORD};

    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, secrets) = setup_connected_state(dir.path(), &mock.base_url, "SyntheticBackupPassword");
    let seed = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(seed.google_result.unwrap().success && seed.r2_result.unwrap().success);
    state.with_conn(|conn| {
        for _ in 0..2 { backup::create_backup(conn, &state.paths, None, "manual")?; }
        Ok(())
    }).unwrap();
    let existing = backup::list_backups(&state.paths, None).unwrap();
    assert_eq!(existing.len(), 3);
    let remote_keys = || {
        let provider = mock.state.lock().unwrap();
        let drive = provider.drive_files.iter()
            .filter(|(_, file)| file.name.ends_with(".hisab.enc"))
            .map(|(id, _)| id.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let r2 = provider.r2_objects.keys().cloned().collect::<std::collections::BTreeSet<_>>();
        (drive, r2)
    };
    let remote_before = remote_keys();
    assert_eq!((remote_before.0.len(), remote_before.1.len()), (1, 1));
    secrets.set_secret(SECRET_RECOVERY_PASSWORD, "short").unwrap();
    let error = sync::run_cloud_sync(&state, true, None, "manual").unwrap_err();
    assert!(error.to_string().contains("at least 8 characters"));
    let present = backup::list_backups(&state.paths, None).unwrap();
    assert_eq!(present.len(), 3);
    assert_eq!(remote_keys(), remote_before);
    for entry in existing {
        assert!(present.iter().any(|backup| backup.backup_id == entry.backup_id && backup.manifest_valid));
    }
}

#[test]
fn cloud_restore_blocks_pre_cleanup_generation_on_origin_and_fresh_profile() {
    use hisab_desktop_lib::{
        auth::hash_password,
        services::data_management::{
            execute_cleanup, get_cleanup_generation, preview_cleanup, CleanupExecuteRequest,
            CleanupPreviewRequest, CONFIRMATION_PHRASE,
        },
    };
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let source_dir = tempfile::tempdir().unwrap();
    let fresh_dir = tempfile::tempdir().unwrap();
    let password = "PortableSyntheticQA#1";
    let pin = "SyntheticCleanupQA#1";
    let (source, _) = setup_connected_state(source_dir.path(), &mock.base_url, password);
    let (fresh, _) = setup_connected_state(fresh_dir.path(), &mock.base_url, password);

    let (customer, payment) = source.with_conn(|conn| {
        let customer = customers::create_customer(conn, CreateCustomerInput {
            name: "Cloud cleanup customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(5_000),
            opening_date: Some("2009-12-01".into()),
        })?;
        let (payment, _) = ledger::create_payment(conn, CreatePaymentInput {
            customer_id: customer.id.clone(),
            payment_type: "received".into(),
            payment_method: "cash".into(),
            amount_paise: 2_500,
            reference_no: String::new(),
            date: Some("2010-07-01".into()),
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: "cleanup-cloud-payment".into(),
            allow_duplicate: false,
        })?;
        Ok((customer.id, payment.id))
    }).unwrap();
    let snapshot = |state: &AppState| state.with_conn(|conn| {
        let present = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1)", [&payment], |row| row.get::<_, bool>(0),
        )?;
        let due = customers::get_customer_by_id(conn, &customer)?.current_due_paise;
        Ok((get_cleanup_generation(conn), present, due))
    }).unwrap();
    let list = |state: &AppState| {
        sync::discover_cloud_backups(state, CloudProviderKind::GoogleDrive, None, true).unwrap()
    };
    let upload = || {
        let result = sync::run_cloud_sync(
            &source, true, Some(vec![CloudProviderKind::GoogleDrive]), "cleanup-test",
        ).unwrap();
        assert!(result.google_result.unwrap().success);
    };
    let restore = |state: &AppState, backup| {
        sync::restore_from_cloud_backup(
            state, CloudProviderKind::GoogleDrive, backup, password, "RESTORE", None,
        )
    };

    upload();
    let stale = list(&source).remove(0);
    assert_eq!(snapshot(&source), (0, true, 2_500));

    source.with_conn(|conn| {
        let account_id: String = conn.query_row(
            "SELECT id FROM auth_account WHERE username = 'business'", [], |row| row.get(0),
        )?;
        conn.execute(
            "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
            rusqlite::params![hash_password(pin)?, account_id],
        )?;
        let preview = preview_cleanup(conn, CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(customer.clone()),
            cutoff_date: Some("2011-01-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        })?;
        assert!(preview.can_execute, "{:?}", preview.blockers);
        assert_eq!(preview.transactions_to_delete, 1);
        execute_cleanup(conn, &source.paths, &account_id, CleanupExecuteRequest {
            preview_id: preview.preview_id,
            pin: pin.into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        })?;
        Ok(())
    }).unwrap();
    assert_eq!(snapshot(&source), (1, false, 2_500));
    let error = restore(&source, stale.clone()).unwrap_err();
    assert!(error.to_string().contains("cleanup on this installation"), "{error}");
    assert_eq!(snapshot(&source), (1, false, 2_500));

    upload();
    assert_eq!(list(&fresh).len(), 2);
    let error = restore(&fresh, stale.clone()).unwrap_err();
    assert!(error.to_string().contains("newer cloud backup"), "{error}");
    assert!(sync::is_fresh_or_damaged_for_login_recovery(&fresh));

    // A provider checksum mismatch must not hide the newer cleanup generation.
    let newer_id = list(&fresh)[0].remote_id.clone();
    let flip_byte = || {
        let mut cloud = mock.state.lock().unwrap();
        cloud.drive_files.get_mut(&newer_id).unwrap().bytes[100] ^= 1;
    };
    flip_byte();
    assert_eq!(list(&fresh).len(), 1);
    let error = restore(&fresh, stale).unwrap_err();
    assert!(error.to_string().contains("Could not confirm the cleanup generation"), "{error}");
    assert!(sync::is_fresh_or_damaged_for_login_recovery(&fresh));
    flip_byte();

    // Both backups with the new cleanup generation remain usable.
    upload();
    let current = list(&fresh);
    assert_eq!(current.len(), 2);
    for entry in current.into_iter().rev() {
        restore(&fresh, entry).unwrap();
        assert_eq!(snapshot(&fresh), (1, false, 2_500));
    }
}

#[test]
fn sanitized_replacement_reports_partial_deletion_and_keeps_cached_counts_exact() {
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "RecoverKey#123");
    let original = sync::run_cloud_sync(&state, true, None, "manual")
        .unwrap()
        .backup_id
        .unwrap();

    mock.state.lock().unwrap().drive_fail_mode = Some("delete_forbidden".into());
    let partial = sync::replace_cloud_backups_with_sanitized(&state).unwrap();
    let replacement = partial.backup_id.as_deref().unwrap();
    assert_eq!(partial.google_deleted, 0);
    assert_eq!(partial.r2_deleted, 1);
    assert!(partial.warnings.iter().any(|warning| {
        warning.starts_with("Google Drive: Some older backups")
    }));
    let overview = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(overview.google_drive.active_backup_count, 2);
    assert!(overview.google_drive.backups.iter().any(|b| b.backup_id == original));
    assert_eq!(overview.cloudflare_r2.active_backup_count, 1);
    assert_eq!(overview.cloudflare_r2.backups[0].backup_id, replacement);
    assert_eq!(
        overview.cloudflare_r2.total_bytes_used,
        overview.cloudflare_r2.backups[0].ciphertext_size_bytes
    );

    mock.state.lock().unwrap().drive_fail_mode = None;
    let complete = sync::replace_cloud_backups_with_sanitized(&state).unwrap();
    assert_eq!(complete.google_deleted, 1);
    assert_eq!(complete.r2_deleted, 1);
    assert!(!complete.warnings.iter().any(|warning| warning.starts_with("Google Drive")));
    let overview = sync::get_cloud_overview(&state).unwrap();
    for provider in [overview.google_drive, overview.cloudflare_r2] {
        assert_eq!(provider.active_backup_count, 1);
        assert_eq!(provider.backups[0].backup_id, complete.backup_id.as_deref().unwrap());
        assert_eq!(provider.total_bytes_used, provider.backups[0].ciphertext_size_bytes);
    }
    let remote = mock.state.lock().unwrap();
    assert_eq!(remote.drive_files.values().filter(|file| file.name.ends_with(".hisab.enc")).count(), 1);
    assert_eq!(remote.r2_objects.len(), 1);
}

#[test]
fn recovered_device_missing_recovery_secret_reports_unconfigured_until_resaved() {
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "RecoverKey#123");

    // Simulate a database restored onto a new PC where SQLite says recovery_key_configured = 1,
    // but the new PC's OS credential vault does not yet contain SECRET_RECOVERY_PASSWORD.
    state
        .secrets
        .delete_secret(hisab_desktop_lib::cloud::secrets::SECRET_RECOVERY_PASSWORD)
        .unwrap();

    let overview_missing = sync::get_cloud_overview(&state).unwrap();
    assert!(
        !overview_missing.recovery_key_configured,
        "Must not report recovery_key_configured=true when OS credential vault lacks the secret"
    );
    let warn = overview_missing.outdated_warning.as_deref().unwrap_or("");
    assert!(
        warn.contains("credential vault"),
        "Expected prompt to re-save recovery password in credential vault, got: {warn}"
    );

    let err = sync::run_cloud_sync(&state, true, None, "manual").unwrap_err();
    assert!(
        err.to_string().contains("Cloud Recovery Password"),
        "Expected missing recovery password error, got: {err}"
    );

    // Re-saving the recovery password on the new PC restores configured status and lets scheduled sync resume.
    let overview_restored = sync::set_recovery_password(&state, "RecoverKey#123".into()).unwrap();
    assert!(overview_restored.recovery_key_configured);

    let sync_res = sync::run_cloud_sync(&state, false, None, "scheduled").unwrap();
    assert!(sync_res.google_result.as_ref().unwrap().success);
    assert!(sync_res.r2_result.as_ref().unwrap().success);
}
