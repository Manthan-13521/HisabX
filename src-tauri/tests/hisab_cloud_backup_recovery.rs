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
    r2_hide_next_upload_from_listing: bool,
    r2_hidden_list_key: Option<String>,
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
        let objects: Vec<_> = st.r2_objects.values().filter(|obj| {
            obj.key.starts_with(&prefix) && Some(obj.key.as_str()) != st.r2_hidden_list_key.as_deref()
        }).collect();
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
            if st.r2_hide_next_upload_from_listing && key_part.ends_with(".hisab.enc") {
                st.r2_hidden_list_key = Some(key_part.to_string());
                st.r2_hide_next_upload_from_listing = false;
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
        assert_eq!(res.r2_result.as_ref().unwrap().rotated_deleted_count, usize::from(i > 2));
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

    assert_r2_upload_missing_from_listing_does_not_rotate_prior_verified_backups();
}

fn assert_r2_upload_missing_from_listing_does_not_rotate_prior_verified_backups() {
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "SyntheticPortableQA#2030");
    for _ in 0..2 {
        let result = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
        assert!(result.r2_result.unwrap().success);
    }
    let before = mock.state.lock().unwrap().r2_objects.keys().cloned().collect::<Vec<_>>();
    assert_eq!(before.len(), 2);
    mock.state.lock().unwrap().r2_hide_next_upload_from_listing = true;

    let result = sync::run_cloud_sync(&state, true, None, "manual").unwrap().r2_result.unwrap();
    assert!(!result.success);
    assert_eq!(result.rotated_deleted_count, 0);
    let provider = mock.state.lock().unwrap();
    for key in &before {
        assert!(provider.r2_objects.contains_key(key));
    }
    let hidden = provider.r2_hidden_list_key.as_ref().unwrap();
    assert!(provider.r2_objects.contains_key(hidden));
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
    // Occupy the gate deterministically so a duplicate must fail before packaging.
    let active = state.cloud_sync_lock.lock().unwrap();
    let other = Arc::clone(&state);
    let (tx, rx) = std::sync::mpsc::channel();
    let duplicate = thread::spawn(move || {
        let result = sync::run_cloud_sync(&other, true, None, "manual");
        tx.send(result.map(|_| ()).map_err(|err| err.to_string())).unwrap();
    });
    let result = rx.recv_timeout(std::time::Duration::from_secs(5));
    drop(active);
    duplicate.join().unwrap();
    assert!(result.unwrap().unwrap_err().contains("already running"));
    sync::run_cloud_sync(&state, true, None, "manual").unwrap();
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
            CleanupPreviewRequest,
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
        Ok((get_cleanup_generation(conn).unwrap(), present, due))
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
            confirmation_phrase: hisab_desktop_lib::services::data_management::DELETE_RECORDS_CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        })?;
        Ok(())
    }).unwrap();
    assert_eq!(snapshot(&source), (1, false, 2_500));
    let error = restore(&source, stale.clone()).unwrap_err();
    assert!(error.to_string().contains("cleanup on this installation"), "{error}");
    assert_eq!(snapshot(&source), (1, false, 2_500));

    // Simulate a legacy/external stale cloud backup remaining alongside a newer backup on Drive
    source
        .with_conn(|c| {
            c.execute("UPDATE cloud_provider_state SET sanitized_cleanup_pending = 0", [])?;
            Ok(())
        })
        .unwrap();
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

#[test]
fn cloud_attachment_toggle_two_year_accumulation_and_dual_recovery_modes() {
    use hisab_desktop_lib::{
        backup,
        cloud::{
            r2,
            UpdateCloudSettingsInput,
        },
    };

    let mock = MockCloudServer::start(MockCloudServerState::default());
    let workspace = tempfile::tempdir().unwrap();
    let workspace_path = workspace.path().to_path_buf();
    let (state, secrets) = setup_connected_state(&workspace_path, &mock.base_url, "ToggleSecret#2026");

    // 1. Default setting must be ON and cadence Once daily (24h).
    let initial_ov = sync::get_cloud_overview(&state).unwrap();
    assert!(initial_ov.include_attachments);
    assert_eq!(initial_ov.interval_hours, 24);
    assert_eq!(initial_ov.schedule_cadence_label, "Once daily");

    let png_y0 = receipt_fixture::receipt_png(false, false);
    let pdf_y0 = b"%PDF-1.4\n%Synthetic-Y0-Invoice\n".to_vec();
    let (cust_id, att_png_y0, rel_png_y0, att_pdf_y0, rel_pdf_y0) = state
        .with_conn(|conn| {
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Toggle QA Customer".into(),
                    phone: Some("9876543210".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(15_000),
                    opening_date: Some("2026-01-01".into()),
                },
            )?;
            let a1 = storage::store_attachment_bytes(conn, &state.paths, "y0_bill.png", &png_y0)?;
            let r1: String = conn.query_row("SELECT relative_path FROM attachments WHERE id = ?1", [&a1.id], |r| r.get(0))?;
            let a2 = storage::store_attachment_bytes(conn, &state.paths, "y0_doc.pdf", &pdf_y0)?;
            let r2: String = conn.query_row("SELECT relative_path FROM attachments WHERE id = ?1", [&a2.id], |r| r.get(0))?;

            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Starter Fan".into(),
                        unit: "pcs".into(),
                        qty_milli: 2000,
                        price_paise: 120_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: Some(90_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 40_000,
                    payment_method: Some("cash".into()),
                    reference_no: "Y0-S1".into(),
                    date: Some("2026-04-10".into()),
                    receipt_attachment_id: Some(a1.id.clone()),
                    idempotency_key: "y0-sale-1".into(),
                    notes: "".into(),
                },
            )?;
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    date: Some("2026-04-11".into()),
                    payment_type: "received".into(),
                    amount_paise: 50_000,
                    payment_method: "upi".into(),
                    reference_no: "Y0-P1".into(),
                    notes: None,
                    receipt_attachment_id: Some(a2.id.clone()),
                    idempotency_key: "y0-pay-1".into(),
                    allow_duplicate: false,
                },
            )?;
            Ok((cust.id, a1, r1, a2, r2))
        })
        .unwrap();

    // Test 1: Toggle ON -> both Google Drive and Cloudflare R2 include all committed attachments.
    let res_on_1 = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(res_on_1.google_result.unwrap().success);
    assert!(res_on_1.r2_result.unwrap().success);
    let bkp_on_1_id = res_on_1.backup_id.unwrap();

    let business_id = state
        .with_conn(|conn| hisab_desktop_lib::db::get_db_instance_id(conn))
        .unwrap();
    let gd_list_1 = google_drive::list_managed_backups(
        secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        None,
        Some(&business_id),
    )
    .unwrap();
    assert_eq!(gd_list_1[0].backup_id, bkp_on_1_id);
    assert!(gd_list_1[0].attachments_included);

    let r2_cfg = r2::R2Config {
        account_id: "r2acc".into(),
        bucket_name: "hisab-bucket".into(),
        access_key_id: "r2ak".into(),
        secret_access_key: "r2sk".into(),
        endpoint_override: mock.base_url.clone(),
    };
    let r2_list_1 = r2::list_managed_backups(&r2_cfg, Some(&business_id)).unwrap();
    assert_eq!(r2_list_1[0].backup_id, bkp_on_1_id);
    assert!(r2_list_1[0].attachments_included);

    let unpack_1 = tempfile::tempdir().unwrap();
    let dl_1 = unpack_1.path().join("on1.hisab.enc");
    r2::download_verified_backup(&r2_cfg, &r2_list_1[0], &dl_1).unwrap();
    let hdr_1 = decrypt_backup_file_to_folder(&dl_1, "ToggleSecret#2026", &unpack_1.path().join("ext")).unwrap();
    assert!(hdr_1.attachments_included);
    assert!(unpack_1.path().join("ext/attachments").join(&rel_png_y0).is_file());
    assert!(unpack_1.path().join("ext/attachments").join(&rel_pdf_y0).is_file());

    // Test 2 & 6: Toggle OFF -> persists across restart -> excludes attachments on cloud, preserves local files & full local backups.
    let ov_off = sync::update_cloud_settings(
        &state,
        UpdateCloudSettingsInput {
            auto_cloud_enabled: None,
            include_attachments: Some(false),
            interval_hours: None,
            google_client_id: None,
            google_client_secret: None,
            google_endpoint_override: None,
        },
    )
    .unwrap();
    assert!(!ov_off.include_attachments);
    assert!(ov_off.data_changed_since_last_cloud);

    // Simulate application restart and confirm toggle persistence.
    drop(state);
    let state = Arc::new(AppState::initialize_with_secrets(workspace_path.clone(), secrets.clone()).unwrap());
    let ov_after_restart = sync::get_cloud_overview(&state).unwrap();
    assert!(!ov_after_restart.include_attachments);

    let res_off_1 = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(res_off_1.google_result.unwrap().success);
    assert!(res_off_1.r2_result.unwrap().success);
    let bkp_off_1_id = res_off_1.backup_id.unwrap();

    // Local backups stay full (attachments_included = true) and local files stay untouched on disk.
    let local_bkps = backup::list_backups(&state.paths, None).unwrap();
    assert!(local_bkps.iter().all(|b| b.backup_id != bkp_off_1_id));
    assert!(state.paths.attachments_dir.join(&rel_png_y0).is_file());
    assert!(state.paths.attachments_dir.join(&rel_pdf_y0).is_file());

    let r2_list_off = r2::list_managed_backups(&r2_cfg, Some(&business_id)).unwrap();
    let off_entry_r2 = r2_list_off.iter().find(|b| b.backup_id == bkp_off_1_id).unwrap().clone();
    assert!(!off_entry_r2.attachments_included);
    let gd_list_off = google_drive::list_managed_backups(
        secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        None,
        Some(&business_id),
    )
    .unwrap();
    let off_entry_gd = gd_list_off.iter().find(|b| b.backup_id == bkp_off_1_id).unwrap().clone();
    assert!(!off_entry_gd.attachments_included);

    let unpack_off = tempfile::tempdir().unwrap();
    let dl_off = unpack_off.path().join("off1.hisab.enc");
    google_drive::download_verified_backup(
        secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        &off_entry_gd,
        &dl_off,
    )
    .unwrap();
    let hdr_off = decrypt_backup_file_to_folder(&dl_off, "ToggleSecret#2026", &unpack_off.path().join("ext")).unwrap();
    assert!(!hdr_off.attachments_included);
    assert!(!unpack_off.path().join("ext/attachments").exists());

    // Test 3: Two years of attachment accumulation while OFF -> re-enable ON -> ALL existing committed attachments included!
    let png_y1 = receipt_fixture::receipt_png(false, true);
    let pdf_y2 = b"%PDF-1.4\n%Synthetic-Y2-Freight-Doc\n".to_vec();
    let (att_y1, rel_y1, att_y2, rel_y2) = state
        .with_conn(|conn| {
            let a_y1 = storage::store_attachment_bytes(conn, &state.paths, "y1_receipt.png", &png_y1)?;
            let r_y1: String = conn.query_row("SELECT relative_path FROM attachments WHERE id = ?1", [&a_y1.id], |r| r.get(0))?;
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust_id.clone(),
                    date: Some("2027-06-15".into()),
                    payment_type: "received".into(),
                    amount_paise: 25_000,
                    payment_method: "bank".into(),
                    reference_no: "Y1-P2".into(),
                    notes: None,
                    receipt_attachment_id: Some(a_y1.id.clone()),
                    idempotency_key: "y1-pay-2".into(),
                    allow_duplicate: false,
                },
            )?;
            let a_y2 = storage::store_attachment_bytes(conn, &state.paths, "y2_freight.pdf", &pdf_y2)?;
            let r_y2: String = conn.query_row("SELECT relative_path FROM attachments WHERE id = ?1", [&a_y2.id], |r| r.get(0))?;
            expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2028-09-20".into()),
                    category: "Travel & Transport".into(),
                    description: "Year 2 Freight".into(),
                    amount_paise: 12_500,
                    payment_method: "cash".into(),
                    is_paid: true,
                    vendor_name: Some("Courier".into()),
                    notes: None,
                    receipt_attachment_id: Some(a_y2.id.clone()),
                    idempotency_key: Some("y2-exp-1".into()),
                },
            )?;
            Ok((a_y1, r_y1, a_y2, r_y2))
        })
        .unwrap();

    // Intermediate backup while OFF still excludes all attachments.
    let res_off_y2 = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    let bkp_off_y2_id = res_off_y2.backup_id.unwrap();
    let r2_y2_off = r2::list_managed_backups(&r2_cfg, Some(&business_id)).unwrap();
    let entry_off_y2 = r2_y2_off.iter().find(|b| b.backup_id == bkp_off_y2_id).unwrap().clone();
    assert!(!entry_off_y2.attachments_included);

    // Re-enable toggle ON and verify ALL 4 attachments (Y0 PNG, Y0 PDF, Y1 PNG, Y2 PDF) are packaged!
    sync::update_cloud_settings(
        &state,
        UpdateCloudSettingsInput {
            auto_cloud_enabled: None,
            include_attachments: Some(true),
            interval_hours: None,
            google_client_id: None,
            google_client_secret: None,
            google_endpoint_override: None,
        },
    )
    .unwrap();
    let res_on_y2 = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    let bkp_on_y2_id = res_on_y2.backup_id.unwrap();
    let gd_on_y2 = google_drive::list_managed_backups(
        secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        None,
        Some(&business_id),
    )
    .unwrap();
    let full_y2_entry = gd_on_y2.iter().find(|b| b.backup_id == bkp_on_y2_id).unwrap().clone();
    assert!(full_y2_entry.attachments_included);
    assert!(full_y2_entry.ciphertext_size_bytes > entry_off_y2.ciphertext_size_bytes);

    let unpack_full_y2 = tempfile::tempdir().unwrap();
    let dl_full_y2 = unpack_full_y2.path().join("full_y2.hisab.enc");
    google_drive::download_verified_backup(
        secrets.as_ref(),
        "test-client-id",
        &mock.base_url,
        &full_y2_entry,
        &dl_full_y2,
    )
    .unwrap();
    let ext_full_dir = unpack_full_y2.path().join("ext");
    decrypt_backup_file_to_folder(&dl_full_y2, "ToggleSecret#2026", &ext_full_dir).unwrap();
    for (rel, name) in [
        (&rel_png_y0, &att_png_y0.original_filename),
        (&rel_pdf_y0, &att_pdf_y0.original_filename),
        (&rel_y1, &att_y1.original_filename),
        (&rel_y2, &att_y2.original_filename),
    ] {
        assert!(
            ext_full_dir.join("attachments").join(rel).is_file(),
            "Expected accumulated attachment {name} ({rel}) to be included after toggling ON",
        );
    }

    // Test 4: Toggle OFF again -> subsequent cloud backup excludes all attachments again.
    sync::update_cloud_settings(
        &state,
        UpdateCloudSettingsInput {
            auto_cloud_enabled: None,
            include_attachments: Some(false),
            interval_hours: None,
            google_client_id: None,
            google_client_secret: None,
            google_endpoint_override: None,
        },
    )
    .unwrap();
    let res_off_2 = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    let bkp_off_2_id = res_off_2.backup_id.unwrap();
    let r2_after_off_2 = r2::list_managed_backups(&r2_cfg, Some(&business_id)).unwrap();
    let off_2_entry = r2_after_off_2.iter().find(|b| b.backup_id == bkp_off_2_id).unwrap().clone();
    assert!(!off_2_entry.attachments_included);

    // Expected accounting figures on source before restores:
    let expected_dash = state
        .with_conn(|conn| analytics::get_dashboard_stats(conn, &DateRangeFilter::default()))
        .unwrap();

    // Test 5A: Database-only restore onto a fresh empty workspace preserves accounting & attachment refs and marks missing files safely.
    let db_only_dir = tempfile::tempdir().unwrap();
    let db_only_secrets = Arc::new(MemorySecretStore::new());
    db_only_secrets.set_secret(SECRET_R2_ACCESS_KEY_ID, "r2ak").unwrap();
    db_only_secrets.set_secret(SECRET_R2_SECRET_ACCESS_KEY, "r2sk").unwrap();
    let db_only_app = Arc::new(
        AppState::initialize_with_secrets(db_only_dir.path().to_path_buf(), db_only_secrets).unwrap(),
    );
    sync::save_and_test_r2_config(
        &db_only_app,
        SaveR2ConfigInput {
            account_id: "r2acc".into(),
            bucket_name: "hisab-bucket".into(),
            access_key_id: "r2ak".into(),
            secret_access_key: "r2sk".into(),
            endpoint_override: Some(mock.base_url.clone()),
            enabled: Some(true),
        },
    )
    .unwrap();
    sync::restore_from_cloud_backup(
        &db_only_app,
        CloudProviderKind::CloudflareR2,
        off_2_entry.clone(),
        "ToggleSecret#2026",
        "RESTORE",
        None,
    )
    .unwrap();
    db_only_app
        .with_conn(|conn| {
            let d = analytics::get_dashboard_stats(conn, &DateRangeFilter::default())?;
            assert_eq!(d.total_receivables_paise, expected_dash.total_receivables_paise);
            assert_eq!(d.business_expenses_paise, expected_dash.business_expenses_paise);
            let att_cnt: i64 = conn.query_row("SELECT COUNT(*) FROM attachments WHERE status='COMMITTED'", [], |r| r.get(0))?;
            assert_eq!(att_cnt, 4);
            let unavailable = storage::get_attachment_preview(conn, &db_only_app.paths, &att_y2.id, false)?;
            assert!(!unavailable.info.file_exists);
            assert!(unavailable.data_url.is_empty());
            assert_eq!(unavailable.info.sha256, att_y2.sha256);
            Ok(())
        })
        .unwrap();

    // Test 5B: Database-only restore onto workspace that ALREADY has one matching verified local attachment preserves that file!
    let dest_match = db_only_app.paths.attachments_dir.join(&rel_y1);
    fs::create_dir_all(dest_match.parent().unwrap()).unwrap();
    fs::copy(state.paths.attachments_dir.join(&rel_y1), &dest_match).unwrap();
    sync::restore_from_cloud_backup(
        &db_only_app,
        CloudProviderKind::CloudflareR2,
        off_2_entry,
        "ToggleSecret#2026",
        "RESTORE",
        None,
    )
    .unwrap();
    db_only_app
        .with_conn(|conn| {
            let present = storage::get_attachment_preview(conn, &db_only_app.paths, &att_y1.id, false)?;
            assert!(present.info.file_exists);
            assert!(present.data_url.starts_with("data:"));
            assert_eq!(
                storage::sha256_file(&storage::resolve_attachment_path(conn, &db_only_app.paths, &att_y1.id)?)?,
                att_y1.sha256
            );
            let still_missing = storage::get_attachment_preview(conn, &db_only_app.paths, &att_y2.id, false)?;
            assert!(!still_missing.info.file_exists);
            Ok(())
        })
        .unwrap();

    // Test 5C: Full (with attachments) restore onto a fresh empty workspace restores ALL 4 attachments and balances cleanly.
    let full_dir = tempfile::tempdir().unwrap();
    let full_secrets = Arc::new(MemorySecretStore::new());
    google_drive::save_tokens(
        full_secrets.as_ref(),
        &GoogleOAuthTokens {
            access_token: "mock_access_ok".into(),
            refresh_token: Some("mock_refresh_ok".into()),
            expires_at: (Utc::now() + Duration::hours(1)).to_rfc3339(),
        },
    )
    .unwrap();
    let full_app = Arc::new(
        AppState::initialize_with_secrets(full_dir.path().to_path_buf(), full_secrets).unwrap(),
    );
    full_app
        .with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_backup_settings SET google_client_id = 'test-client-id', google_endpoint_override = ?1 WHERE id = 1",
                [&mock.base_url],
            )?;
            Ok(())
        })
        .unwrap();
    sync::restore_from_cloud_backup(
        &full_app,
        CloudProviderKind::GoogleDrive,
        full_y2_entry,
        "ToggleSecret#2026",
        "RESTORE",
        None,
    )
    .unwrap();
    full_app
        .with_conn(|conn| {
            let d = analytics::get_dashboard_stats(conn, &DateRangeFilter::default())?;
            assert_eq!(d.total_receivables_paise, expected_dash.total_receivables_paise);
            assert_eq!(d.business_expenses_paise, expected_dash.business_expenses_paise);
            for att in [&att_png_y0, &att_pdf_y0, &att_y1, &att_y2] {
                let preview = storage::get_attachment_preview(conn, &full_app.paths, &att.id, false)?;
                assert!(preview.info.file_exists);
                assert_eq!(
                    storage::sha256_file(&storage::resolve_attachment_path(conn, &full_app.paths, &att.id)?)?,
                    att.sha256
                );
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn once_daily_schedule_missed_catchup_no_same_day_duplicate_and_provider_retry() {
    use hisab_desktop_lib::cloud::UpdateCloudSettingsInput;

    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let (state, secrets) = setup_connected_state(&root, &mock.base_url, "DailySched#2026");

    // 1. Initial scheduled run succeeds on both providers (Once daily).
    let run1 = sync::run_cloud_sync(&state, false, None, "startup").unwrap();
    assert!(!run1.skipped_unchanged);
    assert!(run1.google_result.unwrap().success);
    assert!(run1.r2_result.unwrap().success);

    // 2. Adding a transaction LATER THE SAME DAY + restarting app must NOT run a duplicate automatic backup today.
    let cust_id = state
        .with_conn(|conn| {
            let c = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Daily Sched Customer".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(1_000),
                    opening_date: None,
                },
            )?;
            Ok(c.id)
        })
        .unwrap();
    let same_day_skip = sync::run_cloud_sync(&state, false, None, "scheduler").unwrap();
    assert!(same_day_skip.skipped_unchanged);

    drop(state);
    let state = Arc::new(AppState::initialize_with_secrets(root.clone(), secrets.clone()).unwrap());
    let restart_same_day_skip = sync::run_cloud_sync(&state, false, None, "startup").unwrap();
    assert!(restart_same_day_skip.skipped_unchanged);

    // Manual Back Up Now on the same day still works immediately.
    let manual_same_day = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(!manual_same_day.skipped_unchanged);
    assert!(manual_same_day.google_result.unwrap().success);
    assert!(manual_same_day.r2_result.unwrap().success);

    // 3. Simulate app closed across a day boundary (backdate last_success_at to yesterday) WITH NO changes -> still skips unchanged!
    let yesterday = (Utc::now() - Duration::hours(25)).to_rfc3339();
    state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_provider_state SET last_success_at = ?1",
                [&yesterday],
            )?;
            Ok(())
        })
        .unwrap();
    let unchanged_new_day = sync::run_cloud_sync(&state, false, None, "startup").unwrap();
    assert!(unchanged_new_day.skipped_unchanged);

    // 4. Missed backup with data or config change while closed -> runs immediately on next startup!
    state
        .with_conn(|conn| {
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust_id.clone(),
                    date: Some("2026-12-07".into()),
                    payment_type: "received".into(),
                    amount_paise: 500,
                    payment_method: "cash".into(),
                    reference_no: "DAY2".into(),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "day2-pay-1".into(),
                    allow_duplicate: false,
                },
            )?;
            Ok(())
        })
        .unwrap();
    let missed_catchup = sync::run_cloud_sync(&state, false, None, "startup").unwrap();
    assert!(!missed_catchup.skipped_unchanged);
    assert!(missed_catchup.google_result.unwrap().success);
    assert!(missed_catchup.r2_result.unwrap().success);

    // 5. Independent failure retry when R2 fails while Drive succeeds (even same day!).
    state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_provider_state SET last_success_at = ?1",
                [&yesterday],
            )?;
            Ok(())
        })
        .unwrap();
    sync::update_cloud_settings(
        &state,
        UpdateCloudSettingsInput {
            auto_cloud_enabled: None,
            include_attachments: Some(false), // backup config change triggers next scheduled run
            interval_hours: None,
            google_client_id: None,
            google_client_secret: None,
            google_endpoint_override: None,
        },
    )
    .unwrap();
    mock.state.lock().unwrap().r2_fail_mode = Some("network_500".into());
    let partial_fail = sync::run_cloud_sync(&state, false, None, "scheduler").unwrap();
    assert!(!partial_fail.skipped_unchanged);
    assert!(partial_fail.google_result.unwrap().success);
    assert!(!partial_fail.r2_result.unwrap().success);

    let ov_err = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(ov_err.google_drive.status, "IDLE");
    assert_eq!(ov_err.cloudflare_r2.status, "ERROR");
    assert!(ov_err.cloudflare_r2.pending_upload);

    // Clear R2 fault -> retry runs ONLY R2 without duplicating Drive!
    mock.state.lock().unwrap().r2_fail_mode = None;
    let retry_r2_only = sync::run_cloud_sync(&state, false, None, "connectivity_recovery").unwrap();
    assert!(!retry_r2_only.skipped_unchanged);
    assert!(retry_r2_only.google_result.is_none());
    assert!(retry_r2_only.r2_result.unwrap().success);

    // Latest-2 retention enforced independently on both providers.
    let ov_final = sync::get_cloud_overview(&state).unwrap();
    assert_eq!(ov_final.google_drive.active_backup_count, 2);
    assert_eq!(ov_final.cloudflare_r2.active_backup_count, 2);
}

#[test]
fn live_storage_usage_avoids_dedup_double_counting_and_refreshes_remote() {
    let mock = MockCloudServer::start(MockCloudServerState::default());
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = setup_connected_state(dir.path(), &mock.base_url, "StorageStats#2026");

    let dup_png = receipt_fixture::receipt_png(false, false);
    let uniq_png = receipt_fixture::receipt_png(false, true);
    let (a1_id, a2_id, u_id) = state
        .with_conn(|conn| {
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Storage Dedup Party".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;
            let a1 = storage::store_attachment_bytes(conn, &state.paths, "dup1.png", &dup_png)?;
            let a2 = storage::store_attachment_bytes(conn, &state.paths, "dup2.png", &dup_png)?;
            let u = storage::store_attachment_bytes(conn, &state.paths, "uniq.png", &uniq_png)?;

            for (idx, att_id) in [&a1.id, &a2.id, &u.id].iter().enumerate() {
                ledger::create_payment(
                    conn,
                    CreatePaymentInput {
                        customer_id: cust.id.clone(),
                        date: Some("2026-12-07".into()),
                        payment_type: "received".into(),
                        amount_paise: 100,
                        payment_method: "cash".into(),
                        reference_no: format!("REF-{idx}"),
                        notes: None,
                        receipt_attachment_id: Some((*att_id).clone()),
                        idempotency_key: format!("storage-dedup-idem-{idx}"),
                        allow_duplicate: true,
                    },
                )?;
            }
            Ok((a1.id, a2.id, u.id))
        })
        .unwrap();
    assert_eq!(a1_id, a2_id);
    assert_ne!(a1_id, u_id);

    let sync_res = sync::run_cloud_sync(&state, true, None, "manual").unwrap();
    assert!(sync_res.google_result.unwrap().success);
    assert!(sync_res.r2_result.unwrap().success);

    let usage = sync::get_cloud_storage_usage(&state, true).unwrap();
    assert!(usage.refreshed_from_remote);

    let (tx_att_ref_sum, physical_obj_bytes, physical_thumb_bytes) = state
        .with_conn(|conn| {
            let ref_sum: i64 = conn.query_row(
                "SELECT COALESCE(SUM(a.size_bytes), 0)
                 FROM transactions t JOIN attachments a ON t.receipt_attachment_id = a.id",
                [],
                |r| r.get(0),
            )?;
            Ok((
                ref_sum as u64,
                hisab_desktop_lib::services::housekeeping::dir_size_bytes(&state.paths.objects_dir),
                hisab_desktop_lib::services::housekeeping::dir_size_bytes(&state.paths.thumbs_dir),
            ))
        })
        .unwrap();
    assert!(
        tx_att_ref_sum > physical_obj_bytes,
        "Expected referenced transaction attachment sum ({tx_att_ref_sum}) > deduplicated physical objects_dir bytes ({physical_obj_bytes})"
    );
    assert_eq!(usage.attachments_bytes, physical_obj_bytes);
    assert_eq!(usage.thumbnails_bytes, physical_thumb_bytes);
    assert_eq!(
        usage.total_with_attachments_bytes,
        usage.database_bytes + physical_obj_bytes + physical_thumb_bytes
    );
    assert_eq!(usage.total_without_attachments_bytes, usage.database_bytes);

    let guard = mock.state.lock().unwrap();
    let expected_drive: u64 = guard
        .drive_files
        .values()
        .filter(|f| f.name.ends_with(".hisab.enc"))
        .map(|f| f.bytes.len() as u64)
        .sum();
    let expected_r2: u64 = guard
        .r2_objects
        .values()
        .filter(|o| o.key.ends_with(".hisab.enc"))
        .map(|o| o.bytes.len() as u64)
        .sum();
    assert_eq!(usage.google_drive_usage_bytes, expected_drive);
    assert_eq!(usage.cloudflare_r2_usage_bytes, expected_r2);
    assert_eq!(usage.latest_compressed_backup_bytes, Some(expected_r2));
    assert_eq!(usage.latest_backup_attachments_included, Some(true));
    assert!(usage.last_successful_backup_at.is_some());
}
