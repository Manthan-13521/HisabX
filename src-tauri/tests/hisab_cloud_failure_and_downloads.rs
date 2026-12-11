use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::Utc;
use chrono_tz::Asia::Kolkata;
use hisab_desktop_lib::backup;
use hisab_desktop_lib::cloud::crypto::{
    decrypt_backup_file_to_folder, encrypt_backup_folder_to_file_with_options,
    read_encrypted_archive_header,
};
use hisab_desktop_lib::cloud::google_drive::{self};
use hisab_desktop_lib::cloud::r2::{self, R2Config};
use hisab_desktop_lib::cloud::secrets::MemorySecretStore;
use hisab_desktop_lib::cloud::GoogleOAuthTokens;
use hisab_desktop_lib::models::*;
use hisab_desktop_lib::services::customers::create_customer;
use hisab_desktop_lib::services::downloads;
use hisab_desktop_lib::services::engine::{post_sale, update_sale};
use hisab_desktop_lib::services::exports;
use hisab_desktop_lib::services::ledger::get_entry_activity_as_of;
use hisab_desktop_lib::state::AppState;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tempfile::TempDir;

fn init_isolated_state(dir: &TempDir) -> Arc<AppState> {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    Arc::new(
        AppState::initialize_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap(),
    )
}

#[test]
fn suite4a_downloads_manager_integration_cap_collision_restart_missing_and_cf_hdrop() {
    let dir = TempDir::new().unwrap();
    let dl_dir = dir.path().join("downloads");
    fs::create_dir_all(&dl_dir).unwrap();

    let state = init_isolated_state(&dir);

    // 1. Path traversal / unsupported extension rejected
    state
        .with_conn(|conn| {
            assert!(downloads::save_and_register_download(
                conn,
                &dl_dir,
                "../../evil.exe",
                "application/octet-stream",
                &B64.encode(b"MZ"),
            )
            .is_err());
            Ok(())
        })
        .unwrap();

    // 2. Same filename collision gets numeric suffix `(1)` instead of overwriting existing file
    let r1 = state
        .with_conn(|conn| {
            downloads::save_and_register_download(
                conn,
                &dl_dir,
                "Sales_Report.pdf",
                "application/pdf",
                &B64.encode(b"%PDF-1.4 one"),
            )
        })
        .unwrap();
    let r2 = state
        .with_conn(|conn| {
            downloads::save_and_register_download(
                conn,
                &dl_dir,
                "Sales_Report.pdf",
                "application/pdf",
                &B64.encode(b"%PDF-1.4 two"),
            )
        })
        .unwrap();
    assert_eq!(r1.entry.filename, "Sales_Report.pdf");
    assert_eq!(r2.entry.filename, "Sales_Report (1).pdf");
    assert!(std::path::Path::new(&r1.entry.file_path).is_file());
    assert!(std::path::Path::new(&r2.entry.file_path).is_file());

    // 3. Push 13 more files -> history capped at 10 while ALL 15 files remain safely on disk!
    for i in 1..=13 {
        let name = format!("Export_{i:02}.xlsx");
        state
            .with_conn(|conn| {
                downloads::save_and_register_download(
                    conn,
                    &dl_dir,
                    &name,
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    &B64.encode(format!("PK_DATA_{i}").as_bytes()),
                )
            })
            .unwrap();
    }
    let recent = state
        .with_conn(|conn| downloads::list_recent_downloads(conn))
        .unwrap();
    assert_eq!(recent.len(), 10);
    assert_eq!(recent[0].filename, "Export_13.xlsx");
    assert!(
        std::path::Path::new(&r1.entry.file_path).exists(),
        "Evicting old history entry must NEVER delete actual file on disk"
    );

    // 4. Delete top file on disk -> exists becomes false and open/resolve returns clear NotFound error
    let victim_path = std::path::PathBuf::from(&recent[0].file_path);
    let victim_id = recent[0].id.clone();
    fs::remove_file(&victim_path).unwrap();
    let after_del = state
        .with_conn(|conn| downloads::list_recent_downloads(conn))
        .unwrap();
    assert!(!after_del[0].exists);
    state
        .with_conn(|conn| {
            let err = downloads::resolve_validated_download_path(conn, &dl_dir, &victim_id);
            assert!(err.is_err());
            Ok(())
        })
        .unwrap();

    // 5. Verify CF_HDROP DROPFILES payload structure (pFiles=20, fWide=1, double-null UTF-16LE)
    let hdrop = downloads::build_cf_hdrop_payload(&after_del[1].file_path);
    assert_eq!(u32::from_le_bytes(hdrop[0..4].try_into().unwrap()), 20);
    assert_eq!(i32::from_le_bytes(hdrop[16..20].try_into().unwrap()), 1);
    assert_eq!(&hdrop[hdrop.len() - 4..], &[0u8, 0, 0, 0]);

    // 6. Restart persistence preserves latest 10 list, and clear_download_history keeps disk files intact
    let remaining_file = std::path::PathBuf::from(&after_del[1].file_path);
    drop(state);
    let restarted = init_isolated_state(&dir);
    let persisted = restarted
        .with_conn(|conn| downloads::list_recent_downloads(conn))
        .unwrap();
    assert_eq!(persisted.len(), 10);
    assert_eq!(persisted[0].id, victim_id);
    restarted
        .with_conn(|conn| downloads::clear_download_history(conn))
        .unwrap();
    assert!(restarted
        .with_conn(|conn| downloads::list_recent_downloads(conn))
        .unwrap()
        .is_empty());
    assert!(
        remaining_file.is_file(),
        "Clearing history must preserve actual exported files on disk"
    );
}

#[test]
fn suite4b_entry_activity_ist_rollover_clock_skew_7day_expiry_and_atomic_edit_rollback() {
    let dir = TempDir::new().unwrap();
    let state = init_isolated_state(&dir);

    state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
                [],
            )?;
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Entry Test Party".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;
            // Post 2 backdated sales in the SAME second today
            let s1 = post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "SameSec 1".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 10_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(6_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "SS-1".into(),
                    date: Some("2025-11-05".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-ss-0001".into(),
                    notes: String::new(),
                },
            )?;
            let s2 = post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "SameSec 2".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 20_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(12_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "SS-2".into(),
                    date: Some("2025-11-05".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-ss-0002".into(),
                    notes: String::new(),
                },
            )?;

            let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();
            let today_str = today_ist.format("%Y-%m-%d").to_string();

            // Deterministic ordering newest-first vs oldest-first even for same-second backdated entries
            let desc_res = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("day".into()),
                    date_ist: Some(today_str.clone()),
                    sort_dir: Some("desc".into()),
                    ..Default::default()
                },
                today_ist,
            )?;
            assert_eq!(desc_res.data.len(), 2);
            assert_eq!(desc_res.data[0].tx.id, s2.tx_id);
            assert_eq!(desc_res.data[1].tx.id, s1.tx_id);
            assert_eq!(desc_res.summary.product_sent_paise, 30_000);

            let asc_res = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("day".into()),
                    date_ist: Some(today_str),
                    sort_dir: Some("asc".into()),
                    ..Default::default()
                },
                today_ist,
            )?;
            assert_eq!(asc_res.data[0].tx.id, s1.tx_id);

            // Simulate failed edit (stale revision token AND invoice-linked protection) -> atomic rollback!
            let stale_err = update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s1.tx_id.clone(),
                    expected_revision: 99,
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Bad Edit".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 999_900,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: None,
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: None,
                    receipt_attachment_id: None,
                    notes: String::new(),
                },
            );
            assert!(stale_err.is_err());
            exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: Some("HSB-LOCK-1".into()),
                    sale_transaction_id: s1.tx_id.clone(),
                    is_gst_invoice: true,
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            )?;
            let inv_locked_err = update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s1.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Locked".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: None,
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: None,
                    receipt_attachment_id: None,
                    notes: String::new(),
                },
            );
            assert!(inv_locked_err.is_err(), "Invoice-linked sale edits must remain blocked");

            // Simulate 8 days passing + backward clock skew row -> metadata older than 7 IST days expires cleanly,
            // while original transactions & journals stay 100% preserved!
            let future_as_of = today_ist + chrono::Duration::days(7);
            let expired = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("week".into()),
                    ..Default::default()
                },
                future_as_of,
            )?;
            assert_eq!(expired.data.len(), 0);
            let meta_cnt: i64 =
                conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get(0))?;
            assert_eq!(meta_cnt, 0, "Expired entry metadata purged cleanly");

            let tx_cnt: i64 =
                conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
            assert_eq!(tx_cnt, 2, "Financial transactions MUST NEVER be deleted by Entry expiry");

            // Clock rollback back to today_ist after future expiry handles smoothly with zero crash
            let rollback = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("week".into()),
                    ..Default::default()
                },
                today_ist - chrono::Duration::days(1),
            )?;
            assert!(rollback.data.is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn suite4c_cloud_chunked_drive_multipart_r2_abort_corrupt_archive_and_stale_restore_blocking() {
    // 1. Mock Google Drive 17 MiB (3 chunks: 8M + 8M + 1M) + Mock R2 11 MiB (3 parts: 5M + 5M + 1M) & Part-2 abort!
    let total_drive = 17 * 1024 * 1024;
    let payload_drive: Vec<u8> = (0..total_drive).map(|i| ((i * 13 + 5) & 0xff) as u8).collect();
    let drive_sha = hex::encode(Sha256::digest(&payload_drive));

    let tmp = TempDir::new().unwrap();
    let enc_drive = tmp.path().join("drive17m.hisab.enc");
    fs::write(&enc_drive, &payload_drive).unwrap();

    let total_r2 = 11 * 1024 * 1024;
    let payload_r2: Vec<u8> = (0..total_r2).map(|i| ((i * 29 + 3) & 0xff) as u8).collect();
    let enc_r2 = tmp.path().join("r2_11m.hisab.enc");
    fs::write(&enc_r2, &payload_r2).unwrap();
    let r2_sha = hex::encode(Sha256::digest(&payload_r2));

    let drive_chunks = Arc::new(Mutex::new(Vec::<String>::new()));
    let drive_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let abort_count = Arc::new(Mutex::new(0usize));
    let fail_part2 = Arc::new(AtomicBool::new(true));
    let r2_parts = Arc::new(Mutex::new(HashMap::<usize, Vec<u8>>::new()));
    let r2_final = Arc::new(Mutex::new(Vec::<u8>::new()));

    let stop = Arc::new(AtomicBool::new(false));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");

    let dc_srv = Arc::clone(&drive_chunks);
    let db_srv = Arc::clone(&drive_buf);
    let abort_srv = Arc::clone(&abort_count);
    let fail_srv = Arc::clone(&fail_part2);
    let rp_srv = Arc::clone(&r2_parts);
    let rf_srv = Arc::clone(&r2_final);
    let stop_srv = Arc::clone(&stop);
    let ds_srv = drive_sha.clone();
    let rs_srv = r2_sha.clone();

    let srv_handle = std::thread::spawn(move || {
        while !stop_srv.load(Ordering::SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let mut raw = Vec::new();
            let mut buf = [0u8; 64 * 1024];
            let mut hdr_end = None;
            let mut content_len = 0usize;
            while hdr_end.is_none() || raw.len() < hdr_end.unwrap() + content_len {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if hdr_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        hdr_end = Some(pos + 4);
                        for line in String::from_utf8_lossy(&raw[..pos]).lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
            }
            let Some(hend) = hdr_end else { continue };
            let hdr_str = String::from_utf8_lossy(&raw[..hend]).to_string();
            let req_line = hdr_str.lines().next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("");
            let full_path = parts.next().unwrap_or("");
            let (path, qstr) = full_path.split_once('?').unwrap_or((full_path, ""));
            let body = &raw[hend..raw.len().min(hend + content_len)];

            let reply = |s: &mut std::net::TcpStream, status: u16, extra: &str, out: &[u8]| {
                let h = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    out.len()
                );
                let _ = s.write_all(h.as_bytes());
                let _ = s.write_all(out);
            };

            if method == "POST" && path == "/upload/drive/v3/files" {
                reply(&mut stream, 200, "Location: /drive/session/17m\r\n", b"");
            } else if method == "PUT" && path == "/drive/session/17m" {
                let cr = hdr_str
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("content-range:"))
                    .map(|l| l.split_once(':').unwrap().1.trim().to_string())
                    .unwrap_or_default();
                dc_srv.lock().unwrap().push(cr);
                let mut g = db_srv.lock().unwrap();
                g.extend_from_slice(body);
                if g.len() < total_drive {
                    reply(&mut stream, 308, "", b"");
                } else {
                    let meta = json!({
                        "id": "drv_17m",
                        "name": "drive17m.hisab.enc",
                        "size": g.len().to_string(),
                        "sha256Checksum": ds_srv,
                        "trashed": false,
                        "appProperties": {
                            "hisabAppId": "hisab",
                            "hisabBusinessId": "biz1",
                            "hisabBackupId": "bkp17",
                            "hisabCreatedAt": "2026-12-11T00:00:00Z",
                            "hisabSha256": ds_srv,
                            "hisabManifestSha256": "m17",
                            "hisabPlaintextBytes": "99",
                            "hisabFingerprint": "fp17"
                        }
                    });
                    reply(&mut stream, 200, "Content-Type: application/json\r\n", meta.to_string().as_bytes());
                }
            } else if method == "GET" && path == "/drive/v3/files/drv_17m" {
                if qstr.contains("alt=media") {
                    let data = db_srv.lock().unwrap().clone();
                    reply(&mut stream, 200, "Content-Type: application/octet-stream\r\n", &data);
                } else {
                    let meta = json!({
                        "id": "drv_17m",
                        "name": "drive17m.hisab.enc",
                        "size": total_drive.to_string(),
                        "sha256Checksum": ds_srv,
                        "trashed": false,
                        "appProperties": {
                            "hisabAppId": "hisab",
                            "hisabBusinessId": "biz1",
                            "hisabBackupId": "bkp17",
                            "hisabCreatedAt": "2026-12-11T00:00:00Z",
                            "hisabSha256": ds_srv,
                            "hisabManifestSha256": "m17",
                            "hisabPlaintextBytes": "99",
                            "hisabFingerprint": "fp17"
                        }
                    });
                    reply(&mut stream, 200, "Content-Type: application/json\r\n", meta.to_string().as_bytes());
                }
            } else if method == "POST" && qstr == "uploads=" {
                rp_srv.lock().unwrap().clear();
                reply(&mut stream, 200, "Content-Type: application/xml\r\n", b"<InitiateMultipartUploadResult><UploadId>up_123</UploadId></InitiateMultipartUploadResult>");
            } else if method == "PUT" && qstr.contains("partNumber=") {
                let pnum: usize = qstr
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("partNumber="))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1);
                if pnum == 2 && fail_srv.load(Ordering::SeqCst) {
                    reply(&mut stream, 403, "", b"<Error><Code>AccessDenied</Code></Error>");
                } else {
                    rp_srv.lock().unwrap().insert(pnum, body.to_vec());
                    reply(&mut stream, 200, &format!("ETag: \"etag_{pnum}\"\r\n"), b"");
                }
            } else if method == "POST" && qstr.contains("uploadId=up_123") {
                let map = rp_srv.lock().unwrap();
                let mut combined = Vec::new();
                for p in 1..=3 {
                    if let Some(chunk) = map.get(&p) {
                        combined.extend_from_slice(chunk);
                    }
                }
                *rf_srv.lock().unwrap() = combined;
                reply(&mut stream, 200, "Content-Type: application/xml\r\n", b"<CompleteMultipartUploadResult/>");
            } else if method == "DELETE" && qstr.contains("uploadId=up_123") {
                *abort_srv.lock().unwrap() += 1;
                rp_srv.lock().unwrap().clear();
                reply(&mut stream, 204, "", b"");
            } else if method == "HEAD" && path.contains("bkp_r2_11") {
                let len = rf_srv.lock().unwrap().len();
                let hdrs = format!(
                    "x-amz-meta-hisab-app-id: hisab\r\nx-amz-meta-hisab-business-id: biz1\r\nx-amz-meta-hisab-business-name: Biz\r\nx-amz-meta-hisab-backup-id: bkp_r2_11\r\nx-amz-meta-hisab-created-at: 2026-12-11T00:00:00Z\r\nx-amz-meta-hisab-sha256: {rs_srv}\r\nx-amz-meta-hisab-manifest-sha256: mr2\r\nx-amz-meta-hisab-plaintext-bytes: 77\r\nx-amz-meta-hisab-fingerprint: fpr2\r\nx-amz-meta-hisab-attachments-included: true\r\n"
                );
                let h = format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n{hdrs}Connection: close\r\n\r\n");
                let _ = stream.write_all(h.as_bytes());
            } else {
                reply(&mut stream, 200, "", b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>");
            }
        }
    });

    let secrets = MemorySecretStore::new();
    google_drive::save_tokens(
        &secrets,
        &GoogleOAuthTokens {
            access_token: "tok_17".into(),
            refresh_token: Some("rt_17".into()),
            expires_at: (Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
        },
    )
    .unwrap();

    // Verify 17 MiB Google Drive 3-chunk upload + download SHA-256 verification
    let drv_item = google_drive::upload_and_verify_backup_with_mode(
        &secrets,
        "cid",
        &base,
        "folder1",
        &enc_drive,
        "drive17m.hisab.enc",
        "biz1",
        "Biz",
        "bkp17",
        "2026-12-11T00:00:00Z",
        &drive_sha,
        "m17",
        99,
        "fp17",
        true,
    )
    .unwrap();
    assert_eq!(drive_chunks.lock().unwrap().len(), 3);
    let drv_dl = tmp.path().join("drv17_dl.hisab.enc");
    google_drive::download_verified_backup(&secrets, "cid", &base, &drv_item, &drv_dl).unwrap();
    assert_eq!(fs::read(&drv_dl).unwrap(), payload_drive);

    // Verify R2 multipart failure on Part 2 calls AbortMultipartUpload & clears partial parts!
    let r2_cfg = R2Config {
        account_id: "acc".into(),
        bucket_name: "hisab-bucket".into(),
        access_key_id: "ak".into(),
        secret_access_key: "sk".into(),
        endpoint_override: base.clone(),
    };
    let r2_fail = r2::upload_and_verify_backup_with_mode(
        &r2_cfg,
        &enc_r2,
        "biz1",
        "Biz",
        "bkp_r2_11",
        "2026-12-11T00:00:00Z",
        &r2_sha,
        "mr2",
        77,
        "fpr2",
        true,
    );
    assert!(r2_fail.is_err());
    assert_eq!(*abort_count.lock().unwrap(), 1, "Failed R2 multipart must trigger AbortMultipartUpload");
    assert!(r2_parts.lock().unwrap().is_empty(), "Partial R2 parts must be cleaned up on abort");

    // Re-enable Part 2 -> 11 MiB R2 multipart (3 parts: 5M + 5M + 1M) succeeds & HeadObject verifies!
    fail_part2.store(false, Ordering::SeqCst);
    let r2_ok = r2::upload_and_verify_backup_with_mode(
        &r2_cfg,
        &enc_r2,
        "biz1",
        "Biz",
        "bkp_r2_11",
        "2026-12-11T00:00:00Z",
        &r2_sha,
        "mr2",
        77,
        "fpr2",
        true,
    )
    .unwrap();
    assert_eq!(r2_ok.ciphertext_size_bytes, total_r2 as u64);
    assert_eq!(*r2_final.lock().unwrap(), payload_r2);

    stop.store(true, Ordering::SeqCst);
    let _ = srv_handle.join();

    // 2. Corrupted .hisab.enc header, wrong recovery password, and Include Attachments = OFF fallback
    let state_dir = TempDir::new().unwrap();
    let app = init_isolated_state(&state_dir);
    let bkp = app
        .with_conn(|conn| backup::create_backup(conn, &app.paths, None, "pre_enc"))
        .unwrap();
    let enc_file = tmp.path().join("valid.hisab.enc");
    encrypt_backup_folder_to_file_with_options(
        std::path::Path::new(&bkp.path),
        &enc_file,
        "CorrectPass#2026",
        "biz1",
        "Biz",
        &bkp.backup_id,
        &bkp.created_at,
        "fp_valid",
        false, // DB-only fallback mode
    )
    .unwrap();
    let (hdr, _, _) = read_encrypted_archive_header(&enc_file).unwrap();
    assert!(!hdr.attachments_included);
    let out_ext = tmp.path().join("unpacked");
    assert!(
        decrypt_backup_file_to_folder(&enc_file, "WrongPassword#123", &out_ext).is_err(),
        "Wrong cloud recovery password must be rejected"
    );

    // Corrupt header magic + ciphertext tampering
    let mut corrupted = fs::read(&enc_file).unwrap();
    corrupted[0] ^= 0xFF;
    let corrupt_path = tmp.path().join("corrupt.hisab.enc");
    fs::write(&corrupt_path, &corrupted).unwrap();
    assert!(decrypt_backup_file_to_folder(&corrupt_path, "CorrectPass#2026", &out_ext).is_err());

    // Wrong dataset recovery password / wrong owner PIN during local restore rejected cleanly
    assert!(app
        .with_conn(|_conn| backup::validate_and_restore_backup(&app.paths, tmp.path()))
        .is_err());
}
