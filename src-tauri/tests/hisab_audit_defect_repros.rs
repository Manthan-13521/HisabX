use chrono::Utc;
use hisab_desktop_lib::auth::{hash_password, DEFAULT_BOOTSTRAP_ARGON2_HASH};
use hisab_desktop_lib::backup;
use hisab_desktop_lib::cloud::google_drive;
use hisab_desktop_lib::cloud::r2::{self, R2Config};
use hisab_desktop_lib::cloud::secrets::MemorySecretStore;
use hisab_desktop_lib::cloud::GoogleOAuthTokens;
use hisab_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use hisab_desktop_lib::error::AppError;
use hisab_desktop_lib::models::{
    CreateCustomerInput, CreateExpenseInput, DateRangeFilter, ExpenseFilter, PostSaleInput,
    SaleItemInput,
};
use hisab_desktop_lib::services::accounting::{
    get_cash_flow, get_profit_and_loss, get_trial_balance,
};
use hisab_desktop_lib::services::analytics::get_analysis;
use hisab_desktop_lib::services::customers::create_customer;
use hisab_desktop_lib::services::data_management::{
    execute_cleanup, get_data_management_overview, preview_cleanup, CleanupExecuteRequest,
    CleanupPreviewRequest, CONFIRMATION_PHRASE, DELETE_RECORDS_CONFIRMATION_PHRASE,
};
use hisab_desktop_lib::services::engine::{post_sale, update_sale};
use hisab_desktop_lib::services::expenses::{create_expense, list_expenses, mark_expense_paid};
use hisab_desktop_lib::services::housekeeping::{
    run_automatic_housekeeping, run_due_maintenance_tasks,
};
use hisab_desktop_lib::services::ledger::create_payment;
use hisab_desktop_lib::state::AppState;
use rusqlite::{params, Connection};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use tempfile::TempDir;

fn setup_isolated_db() -> (TempDir, DbPaths, Connection, String) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    std::fs::create_dir_all(&paths.db_dir).unwrap();
    std::fs::create_dir_all(&paths.attachments_dir).unwrap();
    std::fs::create_dir_all(&paths.objects_dir).unwrap();
    std::fs::create_dir_all(&paths.thumbs_dir).unwrap();
    std::fs::create_dir_all(&paths.backups_dir).unwrap();

    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
        [],
    )
    .unwrap();
    let account_id: String = conn
        .query_row("SELECT id FROM auth_account LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let pin_hash = hash_password("OwnerPin@2026").unwrap();
    conn.execute(
        "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
        params![pin_hash, account_id],
    )
    .unwrap();
    (dir, paths, conn, account_id)
}

#[test]
fn repro_01_data_management_overview_products_count_queries_wrong_table() {
    let (_dir, paths, conn, _acc) = setup_isolated_db();
    let now = Utc::now().to_rfc3339();
    for i in 1..=2 {
        conn.execute(
            "INSERT INTO product_catalog (
                id, name, name_lower, unit, hsn_code, default_sell_price_paise,
                default_direct_cost_paise, default_gst_bps, is_active, created_at, updated_at
             ) VALUES (?1, ?2, ?3, 'Pcs', '8414', 10000, 6000, 0, 1, ?4, ?4)",
            params![
                format!("prod-{i}"),
                format!("Item {i}"),
                format!("item {i}"),
                now
            ],
        )
        .unwrap();
    }
    let ov = get_data_management_overview(&conn, &paths).unwrap();
    assert_eq!(
        ov.counts.products, 2,
        "Expected product_catalog count = 2, got {}",
        ov.counts.products
    );
}

#[test]
fn repro_02_create_customer_opening_balance_bypasses_closed_period() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();
    let seed = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Seed Cust".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(0),
            opening_date: None,
        },
    )
    .unwrap();
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: seed.id,
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Fan".into(),
                unit: "Pcs".into(),
                qty_milli: 1000,
                price_paise: 10_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: String::new(),
                direct_cost_paise: Some(5000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 10_000,
            payment_method: Some("cash".into()),
            reference_no: String::new(),
            date: Some("2024-06-15".into()),
            receipt_attachment_id: None,
            idempotency_key: "repro02-s1".into(),
            notes: String::new(),
        },
    )
    .unwrap();

    let prev = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "CLOSE_FINANCIAL_PERIOD".into(),
            customer_id: None,
            cutoff_date: None,
            period_key: Some("FY2024-25".into()),
            period_label: Some("FY 2024-25".into()),
            start_date: Some("2024-04-01".into()),
            end_date: Some("2025-03-31".into()),
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: prev.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();

    let res = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Closed Period Opener".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(25_000),
            opening_date: Some("2024-08-01".into()),
        },
    );
    assert!(
        matches!(res, Err(AppError::Conflict(_))),
        "Opening balance inside closed period must be rejected, got {:?}",
        res
    );
}

#[test]
fn repro_03_expense_payment_date_inconsistency_across_periods_and_archival() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();
    let exp = create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2015-03-20".into()),
            category: "Logistics".into(),
            description: "March Freight Bill".into(),
            amount_paise: 50_000,
            payment_method: "bank".into(),
            is_paid: false,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("repro03-exp1".into()),
        },
    )
    .unwrap();
    mark_expense_paid(&mut conn, &exp.id, Some("bank"), Some("2015-04-05")).unwrap();

    let check_consistency = |db: &Connection, tag: &str| {
        for (start, end, expected_cash_paid) in [
            ("2015-03-01", "2015-03-31", 0i64),
            ("2015-04-01", "2015-04-30", 50_000i64),
        ] {
            let cf = get_cash_flow(db, Some(start), Some(end)).unwrap();
            assert_eq!(cf.expense_payments_paise, expected_cash_paid, "{tag} CashFlow");
            let le = list_expenses(
                db,
                &ExpenseFilter {
                    start_date: Some(start.into()),
                    end_date: Some(end.into()),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                le.paid_amount_paise + le.historical_paid_amount_paise,
                expected_cash_paid,
                "{tag} list_expenses({start}..{end}) paid_amount ({}) + historical ({}) must match Cash Flow ({expected_cash_paid})",
                le.paid_amount_paise,
                le.historical_paid_amount_paise,
            );
        }
    };

    check_consistency(&conn, "before_archival");

    let prev = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "DELETE_RECORDS_BEFORE_DATE".into(),
            customer_id: None,
            cutoff_date: Some("2015-04-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: prev.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();

    check_consistency(&conn, "after_archival");
}

#[test]
fn repro_04_auto_daily_backup_skips_redundant_backups_on_idle_days() {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Create 3 distinct backups on Day 1
    let mut initial_ids = Vec::new();
    for i in 1..=3 {
        state
            .with_conn(|conn| {
                create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Backup Cust {i}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(0),
                        opening_date: None,
                    },
                )?;
                let b = backup::create_backup(conn, &state.paths, None, &format!("manual_{i}"))?;
                initial_ids.push(b.backup_id);
                Ok(())
            })
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    // First auto-backup syncs initial fingerprint if absent; then simulate 3 idle days with NO changes
    state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE business_profile SET auto_backup_enabled = 1, last_auto_backup_at = '2020-01-01T00:00:00Z' WHERE id = 1",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    state.run_auto_backup_if_due();

    let after_day1: Vec<String> = backup::list_backups(&state.paths, None)
        .unwrap()
        .into_iter()
        .map(|b| b.backup_id)
        .collect();

    // Now simulate 3 more idle days without ANY data change
    for _ in 0..3 {
        state
            .with_conn(|conn| {
                conn.execute(
                    "UPDATE business_profile SET last_auto_backup_at = '2020-01-01T00:00:00Z' WHERE id = 1",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        state.run_auto_backup_if_due();
    }

    let after_idle_days: Vec<String> = backup::list_backups(&state.paths, None)
        .unwrap()
        .into_iter()
        .map(|b| b.backup_id)
        .collect();
    assert_eq!(
        after_idle_days, after_day1,
        "Idle days with unchanged data must NOT create redundant daily backups and overwrite existing recovery points"
    );
}

#[test]
fn repro_05_google_drive_retries_once_on_401_across_all_endpoints() {
    let secrets = MemorySecretStore::new();
    let tok = GoogleOAuthTokens {
        access_token: "stale_access".into(),
        refresh_token: Some("valid_refresh".into()),
        expires_at: (Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
    };
    google_drive::save_tokens(&secrets, &tok).unwrap();

    let refresh_calls = Arc::new(AtomicUsize::new(0));
    let refresh_calls_srv = Arc::clone(&refresh_calls);
    let stored_bytes = Arc::new(Mutex::new(Vec::<u8>::new()));
    let stored_clone = Arc::clone(&stored_bytes);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");

    let handle = std::thread::spawn(move || {
        // Expect up to 30 requests for this sequence
        for _ in 0..30 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut hdr_end = None;
            let mut content_len = 0usize;
            while hdr_end.is_none() || buf.len() < hdr_end.unwrap() + content_len {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if hdr_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        hdr_end = Some(pos + 4);
                        for line in String::from_utf8_lossy(&buf[..pos]).lines() {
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
            let hdr_str = String::from_utf8_lossy(&buf[..hend]).to_string();
            let req_line = hdr_str.lines().next().unwrap_or("");
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("");
            let body = &buf[hend..buf.len().min(hend + content_len)];

            let is_stale_auth = hdr_str
                .lines()
                .any(|l| l.to_ascii_lowercase().starts_with("authorization:") && l.contains("stale_access"));

            let reply = |s: &mut std::net::TcpStream, status: u16, hdrs: &str, body_bytes: &[u8]| {
                let head = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\n{hdrs}Connection: close\r\n\r\n",
                    body_bytes.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(body_bytes);
            };

            if method == "POST" && path == "/oauth2/token" {
                let n = refresh_calls_srv.fetch_add(1, Ordering::SeqCst) + 1;
                let fresh = format!("fresh_access_{n}");
                let js = json!({"access_token": fresh, "expires_in": 3600, "refresh_token": "valid_refresh"});
                reply(&mut stream, 200, "Content-Type: application/json\r\n", js.to_string().as_bytes());
                continue;
            }
            if is_stale_auth && !path.starts_with("/upload/session/") {
                reply(&mut stream, 401, "", b"Unauthorized");
                continue;
            }
            if method == "GET" && path.starts_with("/drive/v3/files?") {
                let js = json!({"files": []});
                reply(&mut stream, 200, "Content-Type: application/json\r\n", js.to_string().as_bytes());
            } else if method == "POST" && path.starts_with("/drive/v3/files?") {
                let js = json!({"id": "folder_1"});
                reply(&mut stream, 200, "Content-Type: application/json\r\n", js.to_string().as_bytes());
            } else if method == "POST" && path.starts_with("/upload/drive/v3/files") {
                reply(&mut stream, 200, "Location: /upload/session/1\r\n", b"");
            } else if method == "PUT" && path == "/upload/session/1" {
                *stored_clone.lock().unwrap() = body.to_vec();
                let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(body));
                let js = json!({
                    "id": "file_1",
                    "name": "bkp.hisab.enc",
                    "size": body.len().to_string(),
                    "sha256Checksum": sha,
                    "trashed": false,
                    "appProperties": {
                        "hisabAppId": "hisab",
                        "hisabBusinessId": "biz_1",
                        "hisabBackupId": "bkp_1",
                        "hisabCreatedAt": "2026-12-11T00:00:00Z",
                        "hisabSha256": sha,
                        "hisabManifestSha256": sha,
                        "hisabPlaintextBytes": "10",
                        "hisabFingerprint": "fp1"
                    }
                });
                reply(&mut stream, 200, "Content-Type: application/json\r\n", js.to_string().as_bytes());
            } else if method == "GET" && path.starts_with("/drive/v3/files/file_1?alt=media") {
                let data = stored_clone.lock().unwrap().clone();
                reply(&mut stream, 200, "Content-Type: application/octet-stream\r\n", &data);
            } else if method == "GET" && path.starts_with("/drive/v3/files/file_1") {
                let bytes = stored_clone.lock().unwrap();
                let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&*bytes));
                let js = json!({
                    "id": "file_1",
                    "name": "bkp.hisab.enc",
                    "size": bytes.len().to_string(),
                    "sha256Checksum": sha,
                    "trashed": false,
                    "appProperties": {
                        "hisabAppId": "hisab",
                        "hisabBusinessId": "biz_1",
                        "hisabBackupId": "bkp_1",
                        "hisabCreatedAt": "2026-12-11T00:00:00Z",
                        "hisabSha256": sha,
                        "hisabManifestSha256": sha,
                        "hisabPlaintextBytes": "10",
                        "hisabFingerprint": "fp1"
                    }
                });
                reply(&mut stream, 200, "Content-Type: application/json\r\n", js.to_string().as_bytes());
            } else if method == "DELETE" && path == "/drive/v3/files/file_1" {
                reply(&mut stream, 204, "", b"");
                break;
            } else {
                reply(&mut stream, 404, "", b"not found");
            }
        }
    });

    // Ensure every operation retries cleanly when initial access token is revoked (401)
    let fid = google_drive::ensure_hisab_folder(&secrets, "cid", &base, None).unwrap();
    assert_eq!(fid, "folder_1");

    // Re-inject stale token before upload
    google_drive::save_tokens(&secrets, &tok).unwrap();
    let tmp = TempDir::new().unwrap();
    let enc_path = tmp.path().join("test.hisab.enc");
    let payload = b"encrypted_backup_payload".to_vec();
    std::fs::write(&enc_path, &payload).unwrap();
    let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&payload));
    let uploaded = google_drive::upload_and_verify_backup_with_mode(
        &secrets,
        "cid",
        &base,
        &fid,
        &enc_path,
        "test.hisab.enc",
        "biz_1",
        "Biz",
        "bkp_1",
        "2026-12-11T00:00:00Z",
        &sha,
        &sha,
        10,
        "fp1",
        false,
    )
    .unwrap();

    // Re-inject stale token before download
    google_drive::save_tokens(&secrets, &tok).unwrap();
    let dl_path = tmp.path().join("dl.hisab.enc");
    google_drive::download_verified_backup(&secrets, "cid", &base, &uploaded, &dl_path).unwrap();

    // Re-inject stale token before delete
    google_drive::save_tokens(&secrets, &tok).unwrap();
    google_drive::delete_managed_backup_permanently(&secrets, "cid", &base, &uploaded.remote_id, "biz_1")
        .unwrap();

    let _ = handle.join();
    assert!(refresh_calls.load(Ordering::SeqCst) >= 4);
}

#[test]
fn repro_06_r2_readonly_credentials_must_fail_test_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);

    let handle = std::thread::spawn(move || {
        while !stop_srv.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let req_line = req.lines().next().unwrap_or("");
                    let method = req_line.split_whitespace().next().unwrap_or("");
                    if method == "GET" {
                        let body = b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(body);
                    } else {
                        let body = b"<Error><Code>AccessDenied</Code></Error>";
                        let head = format!(
                            "HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(body);
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let cfg = R2Config {
        account_id: "acc".into(),
        bucket_name: "hisab-bucket".into(),
        access_key_id: "readonly".into(),
        secret_access_key: "secret".into(),
        endpoint_override: base,
    };
    let res = r2::test_connection(&cfg);
    stop.store(true, Ordering::SeqCst);
    let _ = handle.join();
    assert!(
        res.is_err(),
        "Read-only R2 credentials (403 on PutObject/DeleteObject) must FAIL test_connection"
    );
}

#[test]
fn repro_07_semiannual_cleanup_review_ignores_statutory_protection_and_legal_hold() {
    let (_dir, paths, mut conn, _acc) = setup_isolated_db();
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'REGULAR_ITC', entity_type = 'PRIVATE_LIMITED' WHERE id = 1",
        [],
    )
    .unwrap();
    let cust = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Statutory Held Cust".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(0),
            opening_date: None,
        },
    )
    .unwrap();
    // Sale 400 days ago -> > 1 year old, but PROTECTED by 8-year GST / Companies Act retention!
    let protected_date = (Utc::now().date_naive() - chrono::Duration::days(400))
        .format("%Y-%m-%d")
        .to_string();
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id,
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Unit".into(),
                unit: "Pcs".into(),
                qty_milli: 1000,
                price_paise: 10_000,
                discount_paise: 0,
                tax_bps: 1800,
                hsn_code: "8414".into(),
                direct_cost_paise: Some(5000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 900,
            sgst_paise: 900,
            igst_paise: 0,
            paid_amount_paise: 11_800,
            payment_method: Some("cash".into()),
            reference_no: String::new(),
            date: Some(protected_date),
            receipt_attachment_id: None,
            idempotency_key: "repro07-s1".into(),
            notes: String::new(),
        },
    )
    .unwrap();

    let sched = run_due_maintenance_tasks(&conn, &paths).unwrap();
    assert!(
        sched.eligible_cleanup_recommendation.is_none(),
        "Statutorily protected transactions must NOT be recommended as eligible for deletion: {:?}",
        sched.eligible_cleanup_recommendation
    );
}

#[test]
fn repro_08_deleted_party_leaks_and_statutory_archive_is_preserved() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'REGULAR_ITC' WHERE id = 1",
        [],
    )
    .unwrap();
    let marker = "ZEBRA_SYNTHETIC_SECRET_PARTY_99123";
    let ref_marker = "INV-ZEBRA-SECRET-99123";
    let cust = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: marker.into(),
            phone: None,
            business_name: Some("Zebra Secret Org".into()),
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(10_000),
            opening_date: Some("2010-01-10".into()),
        },
    )
    .unwrap();
    let sale = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Fan".into(),
                unit: "Pcs".into(),
                qty_milli: 1000,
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
            reference_no: ref_marker.into(),
            date: Some("2010-01-15".into()),
            receipt_attachment_id: None,
            idempotency_key: "repro08-s1".into(),
            notes: format!("Private note for {marker}"),
        },
    )
    .unwrap();
    // Edit recent copy in recent period? Wait: edit old sale directly -> creates TX_EDITED in audit_log!
    update_sale(
        &mut conn,
        hisab_desktop_lib::models::UpdateSaleInput {
            tx_id: sale.tx_id.clone(),
            expected_revision: 1,
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Fan".into(),
                unit: "Pcs".into(),
                qty_milli: 1000,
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
            reference_no: ref_marker.into(),
            date: Some("2010-01-15".into()),
            receipt_attachment_id: None,
            notes: format!("Updated private note for {marker}"),
        },
    )
    .unwrap();

    // Settle completely
    create_payment(
        &mut conn,
        hisab_desktop_lib::models::CreatePaymentInput {
            customer_id: cust.id.clone(),
            payment_type: "received".into(),
            amount_paise: 30_000,
            payment_method: "cash".into(),
            reference_no: String::new(),
            notes: Some(String::new()),
            date: Some("2010-01-20".into()),
            receipt_attachment_id: None,
            idempotency_key: "repro08-p1".into(),
            allow_duplicate: false,
        },
    )
    .unwrap();

    // A nominally expired archive has no verified legal release or proceedings history.
    conn.execute(
        "INSERT INTO statutory_archived_transactions (
            id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type, doc_kind,
            amount_paise, paid_amount_paise, retention_reason, retention_until_date,
            original_created_at, archived_at
         ) VALUES ('stat-expired-1', 'other-cust', '2010-02-01', 1264982400000, 'SALE', 'sent', 'SALE',
                   10000, 10000, 'GST_ACT_72_MONTHS', '2018-03-31', '2010-02-01T00:00:00Z', '2010-02-01T00:00:00Z')",
        [],
    )
    .unwrap();

    let pre_tb = get_trial_balance(&conn, None).unwrap();
    let pre_pnl = get_profit_and_loss(&conn, None, None).unwrap();
    let pre_cf = get_cash_flow(&conn, None, None).unwrap();

    // First delete transactions before 2010-02-01 (populates historical_party_daily_summaries with marker name)
    let p1 = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: Some("2010-02-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p1.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: DELETE_RECORDS_CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();

    // Now permanently delete customer
    let p2 = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "PERMANENT_DELETE_CUSTOMER".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p2.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();

    run_automatic_housekeeping(&conn, &paths).unwrap();

    // Trial balance, P&L, and Cash Flow must stay completely preserved!
    let post_tb = get_trial_balance(&conn, None).unwrap();
    let post_pnl = get_profit_and_loss(&conn, None, None).unwrap();
    let post_cf = get_cash_flow(&conn, None, None).unwrap();
    assert!(post_tb.is_balanced);
    assert_eq!(post_tb.total_debit_paise, pre_tb.total_debit_paise);
    assert_eq!(post_tb.total_credit_paise, pre_tb.total_credit_paise);
    assert_eq!(post_pnl.net_revenue_paise, pre_pnl.net_revenue_paise);
    assert_eq!(post_pnl.net_profit_paise, pre_pnl.net_profit_paise);
    assert_eq!(post_cf.net_cash_flow_paise, pre_cf.net_cash_flow_paise);

    // Zero deleted party/tx PII may remain anywhere across opening journals, audit_log, party summaries, or cleanup audit
    let je_leaks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM journal_entries WHERE narration LIKE ?1",
            [format!("%{marker}%")],
            |r| r.get(0),
        )
        .unwrap();
    let party_sum_leaks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM historical_party_daily_summaries WHERE customer_id = ?1 OR customer_name LIKE ?2",
            params![&cust.id, format!("%{marker}%")],
            |r| r.get(0),
        )
        .unwrap();
    let audit_log_leaks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit_log WHERE details_json LIKE ?1 OR details_json LIKE ?2",
            params![format!("%{marker}%"), format!("%{ref_marker}%")],
            |r| r.get(0),
        )
        .unwrap();
    let cleanup_audit_leaks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM data_cleanup_audit WHERE target_party_id = ?1 OR scope_label LIKE ?2",
            params![&cust.id, format!("%{marker}%")],
            |r| r.get(0),
        )
        .unwrap();
    let expired_stat_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM statutory_archived_transactions WHERE id = 'stat-expired-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    assert_eq!(je_leaks, 0, "Opening journal narration leaked deleted customer name");
    assert_eq!(party_sum_leaks, 0, "Orphan historical_party_daily_summaries leaked deleted party");
    assert_eq!(audit_log_leaks, 0, "Operational audit_log leaked deleted transaction PII");
    assert_eq!(cleanup_audit_leaks, 0, "data_cleanup_audit leaked deleted customer name");
    assert_eq!(expired_stat_cnt, 1, "A nominal retention date cannot authorize statutory archive deletion");
}

#[test]
fn repro_09_analysis_trend_data_includes_expense_only_days() {
    let (_dir, _paths, mut conn, _acc) = setup_isolated_db();
    create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2026-03-15".into()),
            category: "Rent".into(),
            description: "Zero-sale day rent".into(),
            amount_paise: 15_000,
            payment_method: "cash".into(),
            is_paid: true,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("repro09-e1".into()),
        },
    )
    .unwrap();

    let ana = get_analysis(&conn, &DateRangeFilter::default()).unwrap();
    let pt = ana.trend_data.iter().find(|t| t.date == "2026-03-15");
    assert!(
        pt.is_some(),
        "trend_data dropped expense-only day 2026-03-15 completely!"
    );
    let pt = pt.unwrap();
    assert_eq!(pt.expenses_paise, 15_000);
    assert_eq!(pt.net_profit_paise, -15_000);
}
