#[path = "common/receipt_fixture.rs"]
mod receipt_fixture;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use hisab_desktop_lib::{
    auth::{hash_password, login},
    backup,
    cloud::{
        crypto::decrypt_backup_file_to_folder,
        secrets::{
            MemorySecretStore, SecretStore, SECRET_R2_ACCESS_KEY_ID,
            SECRET_R2_SECRET_ACCESS_KEY,
        },
        sync, CloudProviderKind,
    },
    models::{
        CreateCustomerInput, CreateExpenseInput, CreatePaymentInput, DateRangeFilter,
        PostSaleInput, SaleItemInput, TransactionFilter,
    },
    services::{
        accounting::{get_cash_flow, get_profit_and_loss, get_trial_balance},
        analytics::{get_analysis, get_dashboard_stats},
        customers::{create_customer, get_customer_detail},
        data_management::{
            execute_cleanup, expected_confirmation_phrase, get_cleanup_generation, preview_cleanup,
            toggle_customer_legal_hold, CleanupExecuteRequest, CleanupPreviewRequest,
        },
        engine::post_sale,
        expenses::create_expense,
        health::count_balance_mismatches,
        ledger::{create_payment, list_transactions},
        maintenance::{get_maintenance_status, run_pending_maintenance},
    },
    state::AppState,
    storage,
};
use rusqlite::{params, Connection};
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
use tempfile::TempDir;

// ─── Minimal R2 Loopback Mock Server for Sanitized Cloud Backup Acceptance ────

#[derive(Default)]
struct MockR2Obj {
    key: String,
    meta: HashMap<String, String>,
    bytes: Vec<u8>,
    last_modified: String,
}

#[derive(Default)]
struct MockR2State {
    objects: BTreeMap<String, MockR2Obj>,
    fail_mode: Option<String>, // "network_500"
}

struct MockR2Server {
    base_url: String,
    state: Arc<Mutex<MockR2State>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockR2Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        let state = Arc::new(Mutex::new(MockR2State::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let st_clone = Arc::clone(&state);
        let stop_clone = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        handle_r2_http(&mut stream, &st_clone);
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

impl Drop for MockR2Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_req(
    stream: &mut std::net::TcpStream,
) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end = None;
    while header_end.is_none() {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos + 4);
        }
    }
    let header_end = header_end?;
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
    Some((
        method,
        full_path,
        headers,
        buf[header_end..header_end + content_len].to_vec(),
    ))
}

fn write_http_resp(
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

fn handle_r2_http(stream: &mut std::net::TcpStream, st_mutex: &Arc<Mutex<MockR2State>>) {
    let Some((method, full_path, headers, body)) = read_http_req(stream) else {
        return;
    };
    let (path, query_str) = full_path.split_once('?').unwrap_or((&full_path, ""));
    let query: HashMap<String, String> = url::form_urlencoded::parse(query_str.as_bytes())
        .into_owned()
        .collect();
    let mut st = st_mutex.lock().unwrap();
    if st.fail_mode.as_deref() == Some("network_500") {
        write_http_resp(stream, 500, "Internal Server Error", &[], b"Offline mock");
        return;
    }
    let trimmed = path.trim_start_matches('/');
    let (bucket, key_part) = trimmed.split_once('/').unwrap_or((trimmed, ""));
    if bucket != "hisab-bucket" {
        write_http_resp(stream, 404, "Not Found", &[], b"NoSuchBucket");
        return;
    }
    if method == "GET"
        && key_part.is_empty()
        && query.get("list-type").map(String::as_str) == Some("2")
    {
        let prefix = query.get("prefix").cloned().unwrap_or_default();
        let mut contents_xml = String::new();
        for obj in st.objects.values().filter(|o| o.key.starts_with(&prefix)) {
            contents_xml.push_str(&format!(
                "<Contents><Key>{}</Key><Size>{}</Size><LastModified>{}</LastModified></Contents>",
                obj.key,
                obj.bytes.len(),
                obj.last_modified
            ));
        }
        let xml = format!(
            "<ListBucketResult>{contents_xml}<IsTruncated>false</IsTruncated></ListBucketResult>"
        );
        write_http_resp(
            stream,
            200,
            "OK",
            &[("Content-Type", "application/xml".into())],
            xml.as_bytes(),
        );
        return;
    }
    if !key_part.is_empty() {
        match method.as_str() {
            "PUT" => {
                let mut meta = HashMap::new();
                for (k, v) in &headers {
                    if k.starts_with("x-amz-meta-") {
                        meta.insert(k.clone(), v.clone());
                    }
                }
                st.objects.insert(
                    key_part.to_string(),
                    MockR2Obj {
                        key: key_part.to_string(),
                        meta,
                        bytes: body,
                        last_modified: Utc::now().to_rfc3339(),
                    },
                );
                write_http_resp(stream, 200, "OK", &[("ETag", "\"ok\"".into())], &[]);
                return;
            }
            "HEAD" => {
                let Some(obj) = st.objects.get(key_part) else {
                    write_http_resp(stream, 404, "Not Found", &[], &[]);
                    return;
                };
                let mut hdr_str =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n", obj.bytes.len());
                for (k, v) in &obj.meta {
                    hdr_str.push_str(&format!("{k}: {v}\r\n"));
                }
                hdr_str.push_str("Connection: close\r\n\r\n");
                let _ = stream.write_all(hdr_str.as_bytes());
                let _ = stream.flush();
                return;
            }
            "GET" => {
                let Some(obj) = st.objects.get(key_part) else {
                    write_http_resp(stream, 404, "Not Found", &[], b"NoSuchKey");
                    return;
                };
                write_http_resp(
                    stream,
                    200,
                    "OK",
                    &[("Content-Type", "application/octet-stream".into())],
                    &obj.bytes,
                );
                return;
            }
            "DELETE" => {
                st.objects.remove(key_part);
                write_http_resp(stream, 204, "No Content", &[], &[]);
                return;
            }
            _ => {}
        }
    }
    write_http_resp(stream, 404, "Not Found", &[], b"NotFound");
}

// ─── Shared Test Setup & Posting Helpers ──────────────────────────────────────

fn init_isolated_state(
    mock_r2_url: Option<&str>,
) -> (TempDir, Arc<AppState>, Arc<MemorySecretStore>, String) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    let dyn_secrets: Arc<dyn SecretStore> = secrets.clone();
    let state =
        Arc::new(AppState::initialize_with_secrets(dir.path().to_path_buf(), dyn_secrets).unwrap());

    let account_id = state
        .with_conn(|conn| {
            conn.execute(
                "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
                [],
            )?;
            let (aid, username): (String, String) =
                conn.query_row("SELECT id, username FROM auth_account LIMIT 1", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            let hash = hash_password("OwnerPin@2026")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
                params![&hash, &aid],
            )?;
            let _ = login(conn, &username, "OwnerPin@2026".into())?;
            Ok(aid)
        })
        .unwrap();

    if let Some(url) = mock_r2_url {
        secrets
            .set_secret(SECRET_R2_ACCESS_KEY_ID, "R2TESTKEY")
            .unwrap();
        secrets
            .set_secret(SECRET_R2_SECRET_ACCESS_KEY, "R2TESTSECRET")
            .unwrap();
        sync::set_recovery_password(&state, "RecoverMe#2026".into()).unwrap();
        state
            .with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_backup_settings
                     SET auto_cloud_enabled = 1,
                         include_attachments = 1,
                         r2_enabled = 1,
                         r2_account_id = 'acc123',
                         r2_bucket_name = 'hisab-bucket',
                         r2_endpoint_override = ?1",
                    [url],
                )?;
                conn.execute(
                    "UPDATE cloud_provider_state SET status = 'IDLE' WHERE provider = 'cloudflare_r2'",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
    }

    (dir, state, secrets, account_id)
}

fn post_credit_sale(
    conn: &mut Connection,
    customer_id: &str,
    date: &str,
    amount_paise: i64,
    direct_cost_paise: Option<i64>,
    attachment_id: Option<&str>,
    key: &str,
) -> String {
    post_sale(
        conn,
        PostSaleInput {
            customer_id: customer_id.into(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Standard Goods".into(),
                unit: "pcs".into(),
                qty_milli: 1_000,
                price_paise: amount_paise,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "".into(),
                direct_cost_paise,
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 0,
            payment_method: Some("credit".into()),
            reference_no: key.into(),
            date: Some(date.into()),
            notes: "Credit sale".into(),
            receipt_attachment_id: attachment_id.map(str::to_string),
            idempotency_key: format!("acc-sale-{key}"),
        },
    )
    .unwrap()
    .tx_id
}

fn post_supplier_purchase(
    conn: &mut Connection,
    supplier_id: &str,
    date: &str,
    amount_paise: i64,
    attachment_id: Option<&str>,
    key: &str,
) -> String {
    post_sale(
        conn,
        PostSaleInput {
            customer_id: supplier_id.into(),
            sale_type: "received".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Raw Material".into(),
                unit: "pcs".into(),
                qty_milli: 1_000,
                price_paise: amount_paise,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "".into(),
                direct_cost_paise: None,
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 0,
            payment_method: Some("credit".into()),
            reference_no: key.into(),
            date: Some(date.into()),
            notes: "Credit purchase".into(),
            receipt_attachment_id: attachment_id.map(str::to_string),
            idempotency_key: format!("acc-purch-{key}"),
        },
    )
    .unwrap()
    .tx_id
}

fn post_pay_rx(
    conn: &mut Connection,
    customer_id: &str,
    date: &str,
    amount_paise: i64,
    attachment_id: Option<&str>,
    key: &str,
) {
    create_payment(
        conn,
        CreatePaymentInput {
            customer_id: customer_id.into(),
            payment_type: "received".into(),
            amount_paise,
            payment_method: "bank".into(),
            reference_no: key.into(),
            date: Some(date.into()),
            notes: Some("Payment received".into()),
            receipt_attachment_id: attachment_id.map(str::to_string),
            idempotency_key: format!("acc-payrx-{key}"),
            allow_duplicate: true,
        },
    )
    .unwrap();
}

fn post_pay_given(
    conn: &mut Connection,
    supplier_id: &str,
    date: &str,
    amount_paise: i64,
    attachment_id: Option<&str>,
    key: &str,
) {
    create_payment(
        conn,
        CreatePaymentInput {
            customer_id: supplier_id.into(),
            payment_type: "paid".into(),
            amount_paise,
            payment_method: "upi".into(),
            reference_no: key.into(),
            date: Some(date.into()),
            notes: Some("Payment given".into()),
            receipt_attachment_id: attachment_id.map(str::to_string),
            idempotency_key: format!("acc-paygv-{key}"),
            allow_duplicate: true,
        },
    )
    .unwrap();
}

fn exec_op(
    conn: &mut Connection,
    paths: &hisab_desktop_lib::db::DbPaths,
    account_id: &str,
    req: CleanupPreviewRequest,
) -> hisab_desktop_lib::services::data_management::CleanupExecuteResult {
    let expected_phrase = expected_confirmation_phrase(&req.operation);
    let preview = preview_cleanup(conn, req).unwrap();
    assert!(preview.can_execute, "Preview blocked: {:?}", preview.blockers);
    execute_cleanup(
        conn,
        paths,
        account_id,
        CleanupExecuteRequest {
            preview_id: preview.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: expected_phrase.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap()
}

// ─── Suite 1: Complete ₹5L / ₹4L Ledger Reset, Post-Reset Sales/Payments & Supplier Isolation ──

#[test]
fn acceptance_complete_ledger_reset_and_post_reset_activity_with_supplier_isolation() {
    let (_dir, state, _sec, account_id) = init_isolated_state(None);
    let mut guard = state.conn.lock().unwrap();
    let conn = guard.as_mut().unwrap();

    let cust = create_customer(
        conn,
        CreateCustomerInput {
            name: "Customer ₹5L".into(),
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
    let other_party = create_customer(
        conn,
        CreateCustomerInput {
            name: "Isolated Supplier".into(),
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

    // Customer: ₹5,00,000 sales and ₹4,00,000 payments received => ₹1,00,000 due
    post_credit_sale(conn, &cust.id, "2026-01-05", 30_000_000, Some(20_000_000), None, "r-s1");
    post_credit_sale(conn, &cust.id, "2026-02-10", 20_000_000, Some(15_000_000), None, "r-s2");
    post_pay_rx(conn, &cust.id, "2026-01-15", 25_000_000, None, "r-p1");
    post_pay_rx(conn, &cust.id, "2026-02-20", 15_000_000, None, "r-p2");

    // Supplier: ₹2,00,000 received goods, ₹50,000 paid => ₹1,50,000 payable (-15_000_000 paise)
    post_supplier_purchase(conn, &other_party.id, "2026-01-20", 20_000_000, None, "sup-p1");
    post_pay_given(conn, &other_party.id, "2026-01-25", 5_000_000, None, "sup-pay1");

    // Operating expense: ₹25,000 paid
    create_expense(
        conn,
        CreateExpenseInput {
            expense_date: Some("2026-02-01".into()),
            category: "Rent".into(),
            description: "Warehouse Rent".into(),
            amount_paise: 2_500_000,
            payment_method: "bank".into(),
            is_paid: true,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("exp-rent-1".into()),
        },
    )
    .unwrap();

    let pnl_before = get_profit_and_loss(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap();
    let cf_before = get_cash_flow(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap();
    let tb_before = get_trial_balance(conn, None).unwrap();
    let dash_before = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
    let analysis_before = get_analysis(conn, &DateRangeFilter::default()).unwrap();
    assert!(tb_before.is_balanced);
    assert_eq!(dash_before.total_sales_sent_paise, 50_000_000);
    assert_eq!(dash_before.payments_received_paise, 40_000_000);
    assert_eq!(pnl_before.net_revenue_paise, 50_000_000);
    assert_eq!(cf_before.customer_payments_received_paise, 40_000_000);

    // Execute complete ledger reset ONLY on `cust`
    let exec = exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    assert_eq!(exec.deleted_transactions, 4);
    assert_eq!(exec.protected_records_retained, 0);
    assert_eq!(exec.before_balance_paise, 10_000_000);
    assert_eq!(exec.after_balance_paise, 10_000_000);
    assert!(exec.trial_balance_ok);
    assert_eq!(exec.balance_mismatches, 0);

    // Check Customer page immediately after reset:
    let detail_after = get_customer_detail(conn, &cust.id).unwrap();
    assert_eq!(detail_after.financials.product_sent_paise, 0, "Customer sales counter must reset to ₹0");
    assert_eq!(detail_after.financials.payment_received_paise, 0, "Customer received counter must reset to ₹0");
    assert_eq!(detail_after.financials.current_balance_paise, 10_000_000, "Outstanding ₹1,00,000 must remain");

    let ledger_rows = list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(cust.id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ledger_rows.total, 1, "Customer ledger must contain 1 carry-forward entry");
    assert_eq!(ledger_rows.data[0].doc_kind, "OPENING_RECEIVABLE");
    assert_eq!(ledger_rows.data[0].notes, "Balance Carried Forward");
    assert_eq!(ledger_rows.data[0].amount_paise, 10_000_000);

    // Verify Supplier completely isolated and untouched:
    let sup_detail = get_customer_detail(conn, &other_party.id).unwrap();
    assert_eq!(sup_detail.financials.product_received_paise, 20_000_000);
    assert_eq!(sup_detail.financials.payment_given_paise, 5_000_000);
    assert_eq!(sup_detail.financials.current_balance_paise, -15_000_000);

    // Verify Business Analysis, P&L, Cash Flow, Trial Balance, Dashboard, and Customer-wise balances unchanged:
    let pnl_after = get_profit_and_loss(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap();
    let cf_after = get_cash_flow(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap();
    let tb_after = get_trial_balance(conn, None).unwrap();
    let dash_after = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
    let analysis_after = get_analysis(conn, &DateRangeFilter::default()).unwrap();
    assert_eq!(pnl_after.net_revenue_paise, pnl_before.net_revenue_paise);
    assert_eq!(pnl_after.net_profit_paise, pnl_before.net_profit_paise);
    assert_eq!(cf_after.total_cash_in_paise, cf_before.total_cash_in_paise);
    assert_eq!(cf_after.net_cash_flow_paise, cf_before.net_cash_flow_paise);
    assert!(tb_after.is_balanced);
    assert_eq!(tb_after.total_debit_paise, tb_before.total_debit_paise);
    assert_eq!(dash_after.total_sales_sent_paise, 50_000_000);
    assert_eq!(dash_after.payments_received_paise, 40_000_000);

    let cust_hist_after = analysis_after
        .customer_balances
        .iter()
        .find(|c| c.id == cust.id)
        .unwrap();
    let cust_hist_before = analysis_before
        .customer_balances
        .iter()
        .find(|c| c.id == cust.id)
        .unwrap();
    assert_eq!(cust_hist_after.product_sent_paise, cust_hist_before.product_sent_paise);
    assert_eq!(cust_hist_after.payment_received_paise, cust_hist_before.payment_received_paise);
    assert_eq!(cust_hist_after.current_balance_paise, 10_000_000);

    // Post new sale ₹30,000 & payment ₹10,000 after reset:
    post_credit_sale(conn, &cust.id, "2026-05-10", 3_000_000, Some(1_800_000), None, "r-s3");
    post_pay_rx(conn, &cust.id, "2026-05-12", 1_000_000, None, "r-p3");

    let detail_post = get_customer_detail(conn, &cust.id).unwrap();
    assert_eq!(detail_post.financials.product_sent_paise, 3_000_000, "Customer sales: ₹30,000");
    assert_eq!(detail_post.financials.payment_received_paise, 1_000_000, "Customer received: ₹10,000");
    assert_eq!(detail_post.financials.current_balance_paise, 12_000_000, "Outstanding due: ₹1,20,000");

    let dash_post = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
    let analysis_post = get_analysis(conn, &DateRangeFilter::default()).unwrap();
    assert_eq!(dash_post.total_sales_sent_paise, 53_000_000, "Business Analysis sales: ₹5,30,000");
    assert_eq!(dash_post.payments_received_paise, 41_000_000, "Business Analysis received: ₹4,10,000");
    assert_eq!(analysis_post.profit_and_loss.net_revenue_paise, 53_000_000);
    assert_eq!(analysis_post.cash_flow.customer_payments_received_paise, 41_000_000);

    // Repeated reset carries ₹1,20,000 forward and still leaves Business Analysis at ₹5,30,000 / ₹4,10,000!
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let detail_repeat = get_customer_detail(conn, &cust.id).unwrap();
    assert_eq!(detail_repeat.financials.product_sent_paise, 0);
    assert_eq!(detail_repeat.financials.payment_received_paise, 0);
    assert_eq!(detail_repeat.financials.current_balance_paise, 12_000_000);
    let dash_repeat = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
    assert_eq!(dash_repeat.total_sales_sent_paise, 53_000_000);
    assert_eq!(dash_repeat.payments_received_paise, 41_000_000);
    assert!(get_trial_balance(conn, None).unwrap().is_balanced);
}

// ─── Suite 2: Seven-Record Date-Based Deletion + FY / CY Boundaries + Counters Preserved ──

#[test]
fn acceptance_seven_record_cutoff_example_and_fy_calendar_boundaries() {
    let (_dir, state, _sec, account_id) = init_isolated_state(None);
    let mut guard = state.conn.lock().unwrap();
    let conn = guard.as_mut().unwrap();

    let cust = create_customer(
        conn,
        CreateCustomerInput {
            name: "Seven Record Buyer".into(),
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

    // 7 exact records across FY 2025-26 and FY 2026-27 (CY 2026)
    post_credit_sale(conn, &cust.id, "2026-01-05", 20_000_000, None, None, "7r-1"); // ₹2,00,000
    post_pay_rx(conn, &cust.id, "2026-01-15", 10_000_000, None, "7r-2"); // ₹1,00,000
    post_credit_sale(conn, &cust.id, "2026-02-10", 10_000_000, None, None, "7r-3"); // ₹1,00,000
    post_pay_rx(conn, &cust.id, "2026-02-20", 15_000_000, None, "7r-4"); // ₹1,50,000
    post_credit_sale(conn, &cust.id, "2026-04-10", 15_000_000, None, None, "7r-5"); // ₹1,50,000
    post_pay_rx(conn, &cust.id, "2026-04-20", 15_000_000, None, "7r-6"); // ₹1,50,000
    post_credit_sale(conn, &cust.id, "2026-05-05", 5_000_000, None, None, "7r-7"); // ₹50,000

    let fy25_26 = DateRangeFilter {
        start_date: Some("2025-04-01".into()),
        end_date: Some("2026-03-31".into()),
    };
    let fy26_27 = DateRangeFilter {
        start_date: Some("2026-04-01".into()),
        end_date: Some("2027-03-31".into()),
    };
    let cy_2026 = DateRangeFilter {
        start_date: Some("2026-01-01".into()),
        end_date: Some("2026-12-31".into()),
    };

    // Baseline check before deletion:
    assert_eq!(get_profit_and_loss(conn, Some("2025-04-01"), Some("2026-03-31")).unwrap().net_revenue_paise, 30_000_000);
    assert_eq!(get_cash_flow(conn, Some("2025-04-01"), Some("2026-03-31")).unwrap().customer_payments_received_paise, 25_000_000);
    assert_eq!(get_profit_and_loss(conn, Some("2026-04-01"), Some("2027-03-31")).unwrap().net_revenue_paise, 20_000_000);
    assert_eq!(get_cash_flow(conn, Some("2026-04-01"), Some("2027-03-31")).unwrap().customer_payments_received_paise, 15_000_000);
    assert_eq!(get_profit_and_loss(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap().net_revenue_paise, 50_000_000);
    assert_eq!(get_cash_flow(conn, Some("2026-01-01"), Some("2026-12-31")).unwrap().customer_payments_received_paise, 40_000_000);

    // Select cutoff 2026-04-01:
    let exec = exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: Some("2026-04-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    assert_eq!(exec.deleted_transactions, 4);
    assert_eq!(exec.after_balance_paise, 10_000_000);

    // Expected customer page totals MUST be preserved (₹5L / ₹4L / ₹1L):
    let detail = get_customer_detail(conn, &cust.id).unwrap();
    assert_eq!(detail.financials.product_sent_paise, 50_000_000);
    assert_eq!(detail.financials.payment_received_paise, 40_000_000);
    assert_eq!(detail.financials.current_balance_paise, 10_000_000);

    // Visible records = 4: 1 Apr Balance Carried Forward ₹50,000 + 10 Apr + 20 Apr + 5 May
    let rows = list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(cust.id.clone()),
            sort_by: Some("date".into()),
            sort_dir: Some("asc".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rows.total, 4);
    assert_eq!(rows.data[0].tx_date, "2026-04-01");
    assert_eq!(rows.data[0].doc_kind, "OPENING_RECEIVABLE");
    assert_eq!(rows.data[0].notes, "Balance Carried Forward");
    assert_eq!(rows.data[0].amount_paise, 5_000_000); // ₹50,000
    assert_eq!(rows.data[1].tx_date, "2026-04-10");
    assert_eq!(rows.data[2].tx_date, "2026-04-20");
    assert_eq!(rows.data[3].tx_date, "2026-05-05");

    // Expected FY 25-26, FY 26-27, CY 2026 & custom ranges unchanged after deletion:
    let a_fy25 = get_analysis(conn, &fy25_26).unwrap();
    let a_fy26 = get_analysis(conn, &fy26_27).unwrap();
    let a_cy26 = get_analysis(conn, &cy_2026).unwrap();
    assert_eq!(a_fy25.profit_and_loss.net_revenue_paise, 30_000_000);
    assert_eq!(a_fy25.cash_flow.customer_payments_received_paise, 25_000_000);
    assert_eq!(a_fy26.profit_and_loss.net_revenue_paise, 20_000_000);
    assert_eq!(a_fy26.cash_flow.customer_payments_received_paise, 15_000_000);
    assert_eq!(a_cy26.profit_and_loss.net_revenue_paise, 50_000_000);
    assert_eq!(a_cy26.cash_flow.customer_payments_received_paise, 40_000_000);

    // Customer-wise historical analysis across FY 25-26 and CY 2026 without double counting:
    let bal_fy25 = a_fy25.customer_balances.iter().find(|c| c.id == cust.id).unwrap();
    assert_eq!(bal_fy25.product_sent_paise, 30_000_000);
    assert_eq!(bal_fy25.payment_received_paise, 25_000_000);
    let bal_cy26 = a_cy26.customer_balances.iter().find(|c| c.id == cust.id).unwrap();
    assert_eq!(bal_cy26.product_sent_paise, 50_000_000);
    assert_eq!(bal_cy26.payment_received_paise, 40_000_000);

    // Custom mid-period date check (e.g. Feb only):
    let feb_only = get_analysis(
        conn,
        &DateRangeFilter {
            start_date: Some("2026-02-01".into()),
            end_date: Some("2026-02-28".into()),
        },
    )
    .unwrap();
    assert_eq!(feb_only.profit_and_loss.net_revenue_paise, 10_000_000);
    assert_eq!(feb_only.cash_flow.customer_payments_received_paise, 15_000_000);

    // Exact cutoff date preservation & repeated cutoff deletion (cutoff 2026-04-20):
    // 2026-04-01 carry-forward ₹50,000 + 2026-04-10 sale ₹1,50,000 = ₹2,00,000 rolled forward onto 2026-04-20;
    // 2026-04-20 received ₹1,50,000 is ON cutoff date so it MUST be preserved!
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: Some("2026-04-20".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let detail_r2 = get_customer_detail(conn, &cust.id).unwrap();
    assert_eq!(detail_r2.financials.product_sent_paise, 50_000_000);
    assert_eq!(detail_r2.financials.payment_received_paise, 40_000_000);
    assert_eq!(detail_r2.financials.current_balance_paise, 10_000_000);
    let rows_r2 = list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(cust.id.clone()),
            sort_by: Some("date".into()),
            sort_dir: Some("asc".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rows_r2.total, 3);
    assert_eq!(rows_r2.data[0].tx_date, "2026-04-20");
    assert_eq!(rows_r2.data[0].doc_kind, "OPENING_RECEIVABLE");
    assert_eq!(rows_r2.data[0].amount_paise, 20_000_000); // ₹50k + ₹150k = ₹2,00,000
    assert_eq!(rows_r2.data[1].tx_date, "2026-04-20"); // Preserved exact cutoff date payment
    assert_eq!(rows_r2.data[1].amount_paise, 15_000_000);
    assert_eq!(rows_r2.data[2].tx_date, "2026-05-05");
    assert!(get_trial_balance(conn, None).unwrap().is_balanced);
}

// ─── Suite 3: Zero Balances, Advances, Negative Balances & Supplier Payables ──

#[test]
fn acceptance_zero_advance_negative_and_supplier_ledger_actions() {
    let (_dir, state, _sec, account_id) = init_isolated_state(None);
    let mut guard = state.conn.lock().unwrap();
    let conn = guard.as_mut().unwrap();

    let adv_cust = create_customer(
        conn,
        CreateCustomerInput {
            name: "Advance Buyer".into(),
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
    let zero_cust = create_customer(
        conn,
        CreateCustomerInput {
            name: "Zero Buyer".into(),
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
    let supplier = create_customer(
        conn,
        CreateCustomerInput {
            name: "Metal Supplier".into(),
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

    // Advance customer: sale ₹10,000, paid ₹15,000 -> -₹5,000 advance (credit)
    post_credit_sale(conn, &adv_cust.id, "2026-01-10", 1_000_000, None, None, "adv-s1");
    post_pay_rx(conn, &adv_cust.id, "2026-01-12", 1_500_000, None, "adv-p1");

    // Zero customer: sale ₹8,000, paid ₹8,000 -> ₹0 settled
    post_credit_sale(conn, &zero_cust.id, "2026-01-10", 800_000, None, None, "zr-s1");
    post_pay_rx(conn, &zero_cust.id, "2026-01-12", 800_000, None, "zr-p1");

    // Supplier: purchase ₹40,000, paid ₹25,000 -> -₹15,000 supplier payable; post-cutoff ₹10,000
    post_supplier_purchase(conn, &supplier.id, "2026-02-01", 4_000_000, None, "sp-1");
    post_pay_given(conn, &supplier.id, "2026-02-15", 2_500_000, None, "sp-2");
    post_supplier_purchase(conn, &supplier.id, "2026-04-10", 1_000_000, None, "sp-3");

    // Reset Advance Buyer -> carries -₹5,000 forward cleanly as OPENING_PAYABLE
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(adv_cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let adv_det = get_customer_detail(conn, &adv_cust.id).unwrap();
    assert_eq!(adv_det.financials.current_balance_paise, -500_000);
    assert_eq!(adv_det.financials.product_sent_paise, 0);
    let adv_rows = list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(adv_cust.id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(adv_rows.total, 1);
    assert_eq!(adv_rows.data[0].doc_kind, "OPENING_PAYABLE");
    assert_eq!(adv_rows.data[0].notes, "Balance Carried Forward");

    // Reset Zero Buyer -> 0 rows in ledger, 0 counters, ₹0 due
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(zero_cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let zr_det = get_customer_detail(conn, &zero_cust.id).unwrap();
    assert_eq!(zr_det.financials.current_balance_paise, 0);
    assert_eq!(
        list_transactions(
            conn,
            &TransactionFilter {
                customer_id: Some(zero_cust.id.clone()),
                ..Default::default()
            }
        )
        .unwrap()
        .total,
        0
    );

    // Supplier cutoff 2026-04-01 -> preserves supplier counters ₹50,000 received / ₹25,000 given, carries -₹15,000 payable
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(supplier.id.clone()),
            cutoff_date: Some("2026-04-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let sup_det = get_customer_detail(conn, &supplier.id).unwrap();
    assert_eq!(sup_det.financials.product_received_paise, 5_000_000);
    assert_eq!(sup_det.financials.payment_given_paise, 2_500_000);
    assert_eq!(sup_det.financials.current_balance_paise, -2_500_000);

    // Supplier full reset -> zeroes supplier counters, single Balance Carried Forward ₹25,000 payable
    exec_op(
        conn,
        &state.paths,
        &account_id,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(supplier.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    );
    let sup_reset = get_customer_detail(conn, &supplier.id).unwrap();
    assert_eq!(sup_reset.financials.product_received_paise, 0);
    assert_eq!(sup_reset.financials.payment_given_paise, 0);
    assert_eq!(sup_reset.financials.current_balance_paise, -2_500_000);
    assert!(get_trial_balance(conn, None).unwrap().is_balanced);
}

// ─── Suite 4: Statutory Protections, Legal Hold, Unreferenced vs Shared Attachments ──

#[test]
fn acceptance_protected_records_legal_hold_and_shared_vs_unreferenced_attachments() {
    let (_dir, state, _sec, account_id) = init_isolated_state(None);
    let receipt_unique = receipt_fixture::receipt_png(false, false);
    let receipt_shared = receipt_fixture::receipt_png(false, true);

    let (cust_a_id, cust_b_id, att_unique_id, att_shared_id) = {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let a1 = storage::store_attachment_from_base64(
            conn,
            &state.paths,
            "unique.png",
            &STANDARD.encode(&receipt_unique),
            false,
        )
        .unwrap();
        let a2 = storage::store_attachment_from_base64(
            conn,
            &state.paths,
            "shared.png",
            &STANDARD.encode(&receipt_shared),
            false,
        )
        .unwrap();

        let ca = create_customer(
            conn,
            CreateCustomerInput {
                name: "Attachment Party A".into(),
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
        let cb = create_customer(
            conn,
            CreateCustomerInput {
                name: "Attachment Party B".into(),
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

        post_credit_sale(conn, &ca.id, "2026-01-10", 500_000, None, Some(&a1.id), "att-a1");
        post_credit_sale(conn, &ca.id, "2026-01-11", 600_000, None, Some(&a2.id), "att-a2");
        post_credit_sale(conn, &cb.id, "2026-01-12", 700_000, None, Some(&a2.id), "att-b2");

        (ca.id, cb.id, a1.id, a2.id)
    };

    // 1) Legal hold blocks reset & reports blocker clearly before confirmation
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        toggle_customer_legal_hold(conn, &cust_a_id, true, "Audit dispute").unwrap();
        let prev = preview_cleanup(
            conn,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_a_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert!(!prev.can_execute);
        assert!(!prev.blockers.is_empty());

        // GST-registered business: recent GST records move to separate statutory archive instead of blocking active ledger reset
        toggle_customer_legal_hold(conn, &cust_a_id, false, "").unwrap();
        conn.execute(
            "UPDATE business_profile SET gst_registration_type = 'REGULAR_ITC'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE transactions SET cgst_paise = 5000 WHERE idempotency_key = 'acc-sale-att-a1'",
            [],
        )
        .unwrap();
        let prev_all_stat = preview_cleanup(
            conn,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_a_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert_eq!(prev_all_stat.statutory_records_to_archive, 2, "Both GST invoices slated for statutory archive");
        assert_eq!(prev_all_stat.transactions_to_delete, 0);
        assert!(prev_all_stat.can_execute, "Carry Forward Balance must work even when statutory records exist");

        // Age att-a1 beyond 8-year GST retention (2015-01-01) so 1 is permanently deleted & 1 is statutorily archived
        conn.execute(
            "UPDATE transactions SET tx_date = '2015-01-01', tx_date_epoch_ms = 1420070400000 WHERE idempotency_key = 'acc-sale-att-a1'",
            [],
        )
        .unwrap();
        let prev_partial = preview_cleanup(
            conn,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_a_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert_eq!(prev_partial.statutory_records_to_archive, 1, "Statutory record separated");
        assert_eq!(prev_partial.transactions_to_delete, 1, "Non-statutory record permanently deleted");
        assert!(prev_partial.can_execute);
        assert!(!prev_partial.warnings.is_empty(), "Statutory archive summary notice must appear");

        // Now mark as UNREGISTERED so all records on Party A can be permanently deleted, and reset Party A
        conn.execute(
            "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
            [],
        )
        .unwrap();
        exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_a_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
    }

    // Run automatic maintenance after resetting Party A:
    let st1 = run_pending_maintenance(&state).unwrap();
    assert_eq!(st1.phase, "BACKUP_CLEANUP_PENDING");
    assert!(st1.pending_local_backup);
    let before = backup::list_backups(&state.paths, None).unwrap().len();

    // Verify unique attachment physically gone, while shared attachment still exists on disk & in Party B!
    let shared_path_still_present = state
        .with_conn(|conn| {
            let uniq_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM attachments WHERE id = ?1",
                [&att_unique_id],
                |r| r.get(0),
            )?;
            assert_eq!(uniq_cnt, 0, "Unreferenced unique attachment DB row must be removed");
            let shared_p = storage::resolve_attachment_path(conn, &state.paths, &att_shared_id)?;
            assert!(shared_p.is_file(), "Shared attachment blob must remain while Party B still references it");
            Ok(shared_p)
        })
        .unwrap();

    // Now reset Party B (final reference removed) and run maintenance:
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_b_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
    }
    let st2 = run_pending_maintenance(&state).unwrap();
    assert_eq!(st2.phase, "BACKUP_CLEANUP_PENDING");
    assert!(st2.target_cleanup_generation > st1.target_cleanup_generation);
    assert_eq!(backup::list_backups(&state.paths, None).unwrap().len(), before);
    scheduled_day(&state);
    assert_eq!(state.with_conn(|c| get_maintenance_status(c)).unwrap().phase, "COMPLETED");
    assert_eq!(backup::list_backups(&state.paths, None).unwrap().len(), 1);
    assert!(!shared_path_still_present.exists(), "Final reference removed -> shared attachment file must now be physically deleted");
}

// Advance a disposable fixture to an overdue local and remote schedule.
fn scheduled_day(state: &AppState) {
    state.with_conn(|c| {
        c.execute("INSERT OR REPLACE INTO app_metadata(key,value) VALUES ('daily_backup_time','00:00')",[])?;
        c.execute("UPDATE business_profile SET last_auto_backup_at=NULL",[])?;
        c.execute("UPDATE cloud_provider_state SET last_success_at=NULL",[])?;
        Ok(())
    }).unwrap();
    state.run_auto_backup_if_due();
    sync::run_scheduled_cloud_sync_if_due(&state.paths, state, "scheduler");
}

// ─── Suite 5: Automatic Sanitized Local & Cloud Maintenance, Offline Pending, Crash Recovery & Stale Restore Guard ──

#[test]
fn acceptance_automatic_maintenance_cloud_sanitization_offline_retry_crash_and_stale_restore_guard() {
    let mock = MockR2Server::start();
    let (dir, state, secrets, account_id) = init_isolated_state(Some(&mock.base_url));
    let receipt = receipt_fixture::receipt_png(false, false);

    let (cust_id, preserved_att_sha) = {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let att_deleted = storage::store_attachment_from_base64(
            conn,
            &state.paths,
            "inv_att.png",
            &STANDARD.encode(&receipt),
            false,
        )
        .unwrap();
        let att_preserved = storage::store_attachment_from_base64(
            conn,
            &state.paths,
            "preserved_other.png",
            &STANDARD.encode(&receipt_fixture::receipt_png(false, true)),
            false,
        )
        .unwrap();
        let cust = create_customer(
            conn,
            CreateCustomerInput {
                name: "Cloud Sanitization Buyer".into(),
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
        let other_cust = create_customer(
            conn,
            CreateCustomerInput {
                name: "Retained Attachment Buyer".into(),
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
        post_credit_sale(conn, &cust.id, "2026-01-05", 50_000_000, Some(30_000_000), Some(&att_deleted.id), "cl-s1");
        post_pay_rx(conn, &cust.id, "2026-01-15", 40_000_000, None, "cl-p1");
        // Seed 450 small sales + offsetting payment so net due stays ₹1,00,000 while DB grows > 256 pages (>1 MiB)
        for idx in 0..450 {
            post_credit_sale(
                conn,
                &cust.id,
                "2026-01-20",
                100,
                None,
                None,
                &format!("bloat-{idx:04}"),
            );
        }
        post_pay_rx(conn, &cust.id, "2026-01-21", 45_000, None, "bloat-pay-all");
        post_credit_sale(conn, &other_cust.id, "2026-02-01", 2_000_000, None, Some(&att_preserved.id), "pres-s1");
        (cust.id, att_preserved.sha256)
    };
    state.checkpoint_wal_truncate();
    let db_bytes_before = fs::metadata(&state.paths.db_path).unwrap().len();

    // Create a pre-cleanup local backup AND sync pre-cleanup backup to Mock R2!
    let pre_local_backup = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "pre_cleanup_manual"))
        .unwrap();
    let pre_sync = sync::run_cloud_sync(&state, true, None, "test_pre_cleanup").unwrap();
    assert!(pre_sync.r2_result.as_ref().unwrap().success);
    let pre_r2_list = sync::get_cloud_overview(&state).unwrap().cloudflare_r2.backups;
    assert_eq!(pre_r2_list.len(), 1);
    let pre_r2_backup = pre_r2_list[0].clone();

    // Simulate OFFLINE cloud while executing permanent ledger reset (crash/interrupt between cleanup and maintenance)
    mock.state.lock().unwrap().fail_mode = Some("network_500".into());
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let res = exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
        assert_eq!(res.cleanup_generation, 1);
    }

    // Immediately after cleanup (before running maintenance), simulate application restart!
    drop(state);
    let dyn_secrets: Arc<dyn SecretStore> = secrets.clone();
    let restarted_state = Arc::new(
        AppState::initialize_with_secrets(dir.path().to_path_buf(), dyn_secrets).unwrap(),
    );

    // Persisted maintenance job must NOT report Completed before maintenance resumes
    let pending_view = restarted_state.with_conn(|conn| get_maintenance_status(conn)).unwrap();
    assert_ne!(pending_view.phase, "COMPLETED");
    assert!(pending_view.pending_local_backup);
    assert!(pending_view.pending_cloud_backup);

    // Run maintenance while R2 is STILL OFFLINE -> local backup sanitizes, cloud stays BACKUP_CLEANUP_PENDING!
    run_pending_maintenance(&restarted_state).unwrap();
    assert!(Path::new(&pre_local_backup.path).exists());
    scheduled_day(&restarted_state);
    let offline_status = restarted_state.with_conn(|c| get_maintenance_status(c)).unwrap();
    assert_eq!(offline_status.phase, "BACKUP_CLEANUP_PENDING");
    assert!(!offline_status.pending_local_backup);
    assert!(offline_status.cloud_cleanup_pending);
    assert!(
        !Path::new(&pre_local_backup.path).exists(),
        "Old pre-cleanup local backup must have been replaced"
    );

    // Bring R2 back ONLINE and trigger maintenance retry (bypassing once-daily cadence!):
    mock.state.lock().unwrap().fail_mode = None;
    sync::run_scheduled_cloud_sync_if_due(&restarted_state.paths, &restarted_state, "scheduler");
    let recovered_status = restarted_state.with_conn(|c| get_maintenance_status(c)).unwrap();
    assert_eq!(recovered_status.phase, "COMPLETED");
    assert_eq!(recovered_status.status_label, "Maintenance completed");
    assert!(!recovered_status.cloud_cleanup_pending);

    // Verify stale pre-cleanup R2 object is gone, DB shrank via automatic VACUUM, and sanitized backup remains
    restarted_state.checkpoint_wal_truncate();
    let db_bytes_after = fs::metadata(&restarted_state.paths.db_path).unwrap().len();
    assert!(
        db_bytes_after < db_bytes_before,
        "Automatic VACUUM should shrink hisab.db: before={db_bytes_before}, after={db_bytes_after}"
    );
    let post_r2_list = sync::get_cloud_overview(&restarted_state)
        .unwrap()
        .cloudflare_r2
        .backups;
    assert_eq!(post_r2_list.len(), 1);
    assert_ne!(post_r2_list[0].remote_id, pre_r2_backup.remote_id);
    assert!(!preserved_att_sha.is_empty());
    let size_with_attachments = post_r2_list[0].ciphertext_size_bytes;
    let encrypted_with_att = mock
        .state
        .lock()
        .unwrap()
        .objects
        .get(&post_r2_list[0].remote_id)
        .unwrap()
        .bytes
        .clone();

    // Restore sanitized R2 backup into a fresh AppState via public restore_from_cloud_backup + verify contents!
    {
        let fresh_dir = TempDir::new().unwrap();
        let fresh_secrets = Arc::new(MemorySecretStore::new());
        fresh_secrets
            .set_secret(SECRET_R2_ACCESS_KEY_ID, "R2TESTKEY")
            .unwrap();
        fresh_secrets
            .set_secret(SECRET_R2_SECRET_ACCESS_KEY, "R2TESTSECRET")
            .unwrap();
        let dyn_fresh: Arc<dyn SecretStore> = fresh_secrets.clone();
        let fresh_state =
            AppState::initialize_with_secrets(fresh_dir.path().to_path_buf(), dyn_fresh).unwrap();
        let dec_dir = fresh_dir.path().join("dec_san");
        let tmp_enc = fresh_dir.path().join("san.enc");
        fs::write(&tmp_enc, &encrypted_with_att).unwrap();
        let _hdr = decrypt_backup_file_to_folder(&tmp_enc, "RecoverMe#2026", &dec_dir).unwrap();
        assert_eq!(backup::read_backup_cleanup_generation(&dec_dir).unwrap(), 1);
        assert!(
            dec_dir.join("attachments").exists(),
            "Sanitized backup with toggle ON must carry attachment folder"
        );

        let r2_override = hisab_desktop_lib::cloud::SaveR2ConfigInput {
            account_id: "acc123".into(),
            bucket_name: "hisab-bucket".into(),
            access_key_id: "R2TESTKEY".into(),
            secret_access_key: "R2TESTSECRET".into(),
            endpoint_override: Some(mock.base_url.clone()),
            enabled: Some(true),
        };
        sync::restore_from_cloud_backup(
            &fresh_state,
            CloudProviderKind::CloudflareR2,
            post_r2_list[0].clone(),
            "RecoverMe#2026",
            "RESTORE",
            Some(r2_override),
        )
        .unwrap();
        fresh_state
            .with_conn(|conn| {
                let d = get_customer_detail(conn, &cust_id)?;
                assert_eq!(d.financials.current_balance_paise, 10_000_000);
                assert_eq!(d.financials.product_sent_paise, 0);
                let dash = get_dashboard_stats(conn, &DateRangeFilter::default())?;
                assert_eq!(dash.total_sales_sent_paise, 52_045_000);
                assert_eq!(dash.payments_received_paise, 40_045_000);
                assert_eq!(count_balance_mismatches(conn)?, 0);
                assert!(get_trial_balance(conn, None)?.is_balanced);
                Ok(())
            })
            .unwrap();
    }

    // Wait for toggle OFF second reset; remove unused att2 creation since other_cust already holds att_preserved
    restarted_state
        .with_conn(|conn| {
            conn.execute("UPDATE cloud_backup_settings SET include_attachments = 0", [])?;
            Ok(())
        })
        .unwrap();

    // Post another sale on cust_id then reset it while c2 still holds att2:
    {
        let mut guard = restarted_state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        post_credit_sale(conn, &cust_id, "2026-06-01", 1_000_000, None, None, "cl-s2");
        exec_op(
            conn,
            &restarted_state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(cust_id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
    }
    run_pending_maintenance(&restarted_state).unwrap();
    restarted_state.run_auto_backup_if_due();
    assert!(restarted_state.with_conn(|c| get_maintenance_status(c)).unwrap().pending_local_backup);
    scheduled_day(&restarted_state);
    let gen2_status = restarted_state.with_conn(|c| get_maintenance_status(c)).unwrap();
    assert_eq!(gen2_status.phase, "COMPLETED");
    assert_eq!(
        restarted_state.with_conn(|c| get_cleanup_generation(c)).unwrap(),
        2
    );

    let r2_gen2 = sync::get_cloud_overview(&restarted_state)
        .unwrap()
        .cloudflare_r2
        .backups;
    assert_eq!(r2_gen2.len(), 1);
    assert!(!r2_gen2[0].attachments_included, "Cloud backup with toggle OFF must exclude attachments");
    assert!(
        r2_gen2[0].ciphertext_size_bytes <= size_with_attachments,
        "DB-only cloud backup should not bloat above attachment backup"
    );

    // Local sanitized backup must STILL include attachments regardless of cloud toggle:
    let local_bkps = backup::list_backups(&restarted_state.paths, None).unwrap();
    assert_eq!(local_bkps.len(), 1);
    assert!(local_bkps[0].attachment_count >= 1, "Local sanitized backup must continue including attachments");

    // Pre-cleanup local backup gone & attempting to restore pre_r2_backup fails cleanly without resurrecting deleted rows:
    assert!(!Path::new(&pre_local_backup.path).exists());
    let err = sync::restore_from_cloud_backup(
        &restarted_state,
        CloudProviderKind::CloudflareR2,
        pre_r2_backup,
        "RecoverMe#2026",
        "RESTORE",
        None,
    )
    .unwrap_err();
    assert!(!err.to_string().is_empty());
}

// ─── Suite 6: Exact Harsith Example, Current-Month Carry Forward, 1,000 Nov + 100 Dec Cutoff & Statutory Archive ──

#[test]
fn acceptance_harsith_current_month_and_thousand_november_cutoff_with_statutory_archive() {
    use chrono_tz::Asia::Kolkata;
    let (_dir, state, _sec, account_id) = init_isolated_state(None);
    let today_ist = Utc::now()
        .with_timezone(&Kolkata)
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();

    // 1) Exact Harsith example with current-month/today records: ₹8,75,560 sent, ₹5,00,000 received -> ₹3,75,560 receivable
    let harsith_id = {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let h = create_customer(
            conn,
            CreateCustomerInput {
                name: "Harsith".into(),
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
        post_credit_sale(conn, &h.id, &today_ist, 50_000_000, Some(30_000_000), None, "har-s1");
        post_credit_sale(conn, &h.id, &today_ist, 37_556_000, Some(20_000_000), None, "har-s2");
        post_pay_rx(conn, &h.id, &today_ist, 50_000_000, None, "har-p1");

        let pre = get_customer_detail(conn, &h.id).unwrap();
        assert_eq!(pre.financials.product_sent_paise, 87_556_000);
        assert_eq!(pre.financials.product_received_paise, 0);
        assert_eq!(pre.financials.payment_received_paise, 50_000_000);
        assert_eq!(pre.financials.payment_given_paise, 0);
        assert_eq!(pre.financials.current_balance_paise, 37_556_000);

        let dash_before = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
        let res = exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(h.id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
        assert_eq!(res.deleted_transactions, 3);
        assert_eq!(res.archived_statutory_records, 0);

        let post = get_customer_detail(conn, &h.id).unwrap();
        assert_eq!(post.financials.product_sent_paise, 0);
        assert_eq!(post.financials.product_received_paise, 0);
        assert_eq!(post.financials.payment_received_paise, 0);
        assert_eq!(post.financials.payment_given_paise, 0);
        assert_eq!(post.financials.current_balance_paise, 37_556_000);

        let ledger = list_transactions(
            conn,
            &TransactionFilter {
                customer_id: Some(h.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(ledger.total, 1);
        assert_eq!(ledger.data[0].tx_date, today_ist);
        assert_eq!(ledger.data[0].notes, "Balance Carried Forward");
        assert_eq!(ledger.data[0].amount_paise, 37_556_000);

        // Business Analysis & Dashboard remain identical after Carry Forward Balance:
        let dash_after = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
        assert_eq!(dash_after.total_sales_sent_paise, dash_before.total_sales_sent_paise);
        assert_eq!(dash_after.payments_received_paise, dash_before.payments_received_paise);

        // Subsequent sales & payments build cleanly on ₹3,75,560:
        post_credit_sale(conn, &h.id, &today_ist, 2_444_000, None, None, "har-s3-post");
        post_pay_rx(conn, &h.id, &today_ist, 10_000_000, None, "har-p2-post");
        let after_new = get_customer_detail(conn, &h.id).unwrap();
        assert_eq!(after_new.financials.product_sent_paise, 2_444_000);
        assert_eq!(after_new.financials.payment_received_paise, 10_000_000);
        assert_eq!(after_new.financials.current_balance_paise, 30_000_000);
        h.id
    };

    // 2) Exact 1,000 November + 100 December records -> Cutoff 2026-12-01 -> 101 active entries remain
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let bulk = create_customer(
            conn,
            CreateCustomerInput {
                name: "Nov-Dec Bulk Party".into(),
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
        for i in 0..1000 {
            let day = (i % 28) + 1;
            let dt = format!("2026-11-{day:02}");
            post_credit_sale(conn, &bulk.id, &dt, 10_000, Some(6_000), None, &format!("nov-tx-{i:04}"));
        }
        for i in 0..100 {
            let day = (i % 28) + 1;
            let dt = format!("2026-12-{day:02}");
            post_credit_sale(conn, &bulk.id, &dt, 20_000, Some(12_000), None, &format!("dec-tx-{i:03}"));
        }
        let dash_before = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
        let bulk_before = get_customer_detail(conn, &bulk.id).unwrap();
        assert_eq!(bulk_before.financials.product_sent_paise, 12_000_000); // 1000*₹100 + 100*₹200

        let exec = exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
                customer_id: Some(bulk.id.clone()),
                cutoff_date: Some("2026-12-01".into()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
        assert_eq!(exec.deleted_transactions, 1000);
        assert_eq!(exec.archived_statutory_records, 0);

        let bulk_after = get_customer_detail(conn, &bulk.id).unwrap();
        assert_eq!(bulk_after.financials.product_sent_paise, 12_000_000);
        assert_eq!(bulk_after.financials.current_balance_paise, 12_000_000);

        let active_cnt: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE customer_id = ?1",
                [&bulk.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_cnt, 101, "1 Balance Carried Forward + 100 December records = 101");

        let dash_after = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
        assert_eq!(dash_after.total_sales_sent_paise, dash_before.total_sales_sent_paise);
    }

    // 3) GST Statutory Archive Separation: Carry Forward Balance archives GST rows + preserves attachment without active clutter
    let receipt = receipt_fixture::receipt_png(false, false);
    let stat_att_path = {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        conn.execute(
            "UPDATE business_profile SET gst_registration_type = 'REGULAR_ITC'",
            [],
        )
        .unwrap();
        let att_stat = storage::store_attachment_from_base64(
            conn,
            &state.paths,
            "gst_statutory.png",
            &STANDARD.encode(&receipt),
            false,
        )
        .unwrap();
        let p = storage::resolve_attachment_path(conn, &state.paths, &att_stat.id).unwrap();
        let gst_party = create_customer(
            conn,
            CreateCustomerInput {
                name: "GST Statutory Party".into(),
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
        post_credit_sale(conn, &gst_party.id, &today_ist, 5_000_000, Some(3_000_000), Some(&att_stat.id), "gst-cur-1");
        post_pay_rx(conn, &gst_party.id, &today_ist, 2_000_000, None, "gst-cur-2");

        let exec_gst = exec_op(
            conn,
            &state.paths,
            &account_id,
            CleanupPreviewRequest {
                operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                customer_id: Some(gst_party.id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        );
        assert_eq!(exec_gst.deleted_transactions, 0);
        assert_eq!(exec_gst.archived_statutory_records, 2);

        let active_rows = list_transactions(
            conn,
            &TransactionFilter {
                customer_id: Some(gst_party.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(active_rows.total, 1, "Active GST party ledger starts fresh with 1 Carry Forward entry");
        assert_eq!(active_rows.data[0].notes, "Balance Carried Forward");
        assert_eq!(active_rows.data[0].amount_paise, 3_000_000);

        let archived_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM statutory_archived_transactions WHERE customer_id = ?1",
                [&gst_party.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(archived_rows, 2);
        let archived_items: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM statutory_archived_transaction_items si JOIN statutory_archived_transactions sa ON sa.id = si.archived_tx_id WHERE sa.customer_id = ?1",
                [&gst_party.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(archived_items, 1);
        assert!(get_trial_balance(conn, None).unwrap().is_balanced);
        // Verify Harsith untouched by GST party archive:
        assert_eq!(get_customer_detail(conn, &harsith_id).unwrap().financials.current_balance_paise, 30_000_000);
        p
    };

    // Run full maintenance and verify statutory archive attachment was NEVER deleted!
    run_pending_maintenance(&state).unwrap();
    scheduled_day(&state);
    let m = state.with_conn(|c| get_maintenance_status(c)).unwrap();
    assert_eq!(m.phase, "COMPLETED");
    assert!(stat_att_path.is_file(), "Statutory archived record attachment must never be deleted");
}

// ─── Suite 7: Windows/Desktop Single-Instance Focus Handoff, Dataset Isolation & Rapid Reopen ──

#[test]
fn acceptance_single_instance_focus_isolation_and_rapid_reopen() {
    use hisab_desktop_lib::single_instance::{
        acquire_or_focus_existing, resolve_webview_data_dir, InstanceAcquireResult,
    };
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    let dir_a = TempDir::new().unwrap();
    let dir_b = TempDir::new().unwrap();
    assert_ne!(
        resolve_webview_data_dir(dir_a.path()),
        resolve_webview_data_dir(dir_b.path()),
        "Separate datasets must have separate WebView2 UserDataFolder directories"
    );

    let focus_hits = Arc::new(AtomicUsize::new(0));
    let guard_a = match acquire_or_focus_existing::<Box<dyn Fn() + Send + Sync>>(dir_a.path()).unwrap() {
        InstanceAcquireResult::Acquired(g) => g,
        InstanceAcquireResult::FocusedExisting { .. } => panic!("First acquire must succeed"),
    };
    let hits_cb = Arc::clone(&focus_hits);
    guard_a.set_focus_handler(Box::new(move || {
        hits_cb.fetch_add(1, AtomicOrdering::SeqCst);
    }));

    // Simultaneous launch on SAME data_dir focuses existing instead of erroring or colliding
    match acquire_or_focus_existing::<Box<dyn Fn() + Send + Sync>>(dir_a.path()).unwrap() {
        InstanceAcquireResult::FocusedExisting { .. } => {}
        InstanceAcquireResult::Acquired(_) => panic!("Duplicate launch on same dir must not acquire"),
    }
    assert_eq!(focus_hits.load(AtomicOrdering::SeqCst), 1);

    // Distinct data_dir acquires cleanly in parallel
    let mut guard_b = match acquire_or_focus_existing::<Box<dyn Fn() + Send + Sync>>(dir_b.path()).unwrap() {
        InstanceAcquireResult::Acquired(g) => g,
        InstanceAcquireResult::FocusedExisting { .. } => panic!("Distinct dataset must acquire cleanly"),
    };
    guard_b.shutdown();

    // Rapid close -> reopen on dir_a succeeds cleanly over multiple consecutive launches
    drop(guard_a);
    for _ in 0..3 {
        let mut g = match acquire_or_focus_existing::<Box<dyn Fn() + Send + Sync>>(dir_a.path()).unwrap() {
            InstanceAcquireResult::Acquired(g) => g,
            InstanceAcquireResult::FocusedExisting { .. } => panic!("Reopen after clean close must acquire"),
        };
        g.shutdown();
    }
}
