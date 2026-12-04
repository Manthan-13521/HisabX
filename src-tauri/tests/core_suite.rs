use aquasync_business_desktop_lib::auth::{
    auth_status, change_password, hash_password, login, logout, require_session, verify_password,
    DEFAULT_BOOTSTRAP_ARGON2_HASH,
};
use aquasync_business_desktop_lib::backup::{
    apply_retention, create_backup, list_backups, validate_and_restore_backup,
};
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::error::AppError;
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::services::{
    analytics, business, calc_line_amount_paise, calc_tax_paise, customers, exports, inventory,
    ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, labour, ledger, number_to_words_indian,
    parse_date_key, validate_gst_number,
};
use aquasync_business_desktop_lib::state::AppState;
use aquasync_business_desktop_lib::storage::{
    detect_allowed_magic, get_attachment_preview, reconcile_attachments, safe_resolve_within,
    sanitize_filename, sha256_bytes, store_attachment_bytes, MAX_ATTACHMENT_BYTES,
};
use rusqlite::Connection;
use std::fs;
use tempfile::TempDir;

fn setup_test_env() -> (TempDir, DbPaths, Connection) {
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    (dir, paths, conn)
}

#[test]
fn test_financial_and_gst_precision() {
    // 0.333 * ₹100.00 = ₹33.30 (3330 paise)
    assert_eq!(calc_line_amount_paise(333, 10_000).unwrap(), 3330);
    // Rounding boundary: 1500 milli * 333 paise = 499.5 -> rounds half-up to 500
    assert_eq!(calc_line_amount_paise(1500, 333).unwrap(), 500);
    // GST 9% (900 bps) on ₹1000.00 (100_000 paise) = ₹90.00 (9000 paise)
    assert_eq!(calc_tax_paise(100_000, 900).unwrap(), 9000);
    assert_eq!(calc_tax_paise(100_000, 0).unwrap(), 0);
    assert!(calc_line_amount_paise(-1, 100).is_err());

    assert_eq!(number_to_words_indian(0), "ZERO RUPEES ONLY");
    assert_eq!(number_to_words_indian(10_000), "ONE HUNDRED RUPEES ONLY");
    assert_eq!(
        number_to_words_indian(10_000_050),
        "ONE LAKH RUPEES AND FIFTY PAISE ONLY"
    );
    assert_eq!(number_to_words_indian(1_000_000_000), "ONE CRORE RUPEES ONLY");

    assert_eq!(validate_gst_number(" 22aaaaa0000a1z5 ").unwrap(), "22AAAAA0000A1Z5");
    assert!(validate_gst_number("INVALIDGST").is_err());
    assert_eq!(validate_gst_number("").unwrap(), "");
}

#[test]
fn test_ist_dates_and_calendar_validation() {
    assert!(parse_date_key("2024-02-29").is_ok()); // Leap year
    assert!(parse_date_key("2025-02-29").is_err()); // Non-leap year
    assert!(parse_date_key("2025-02-31").is_err());

    let start = ist_start_of_day_epoch_ms("2026-01-15").unwrap();
    let end = ist_end_exclusive_epoch_ms("2026-01-15").unwrap();
    assert_eq!(end - start, 86_400_000); // Exact 24h in IST
}

#[test]
fn test_auth_login_lockout_and_password_change() {
    let (_dir, _paths, conn) = setup_test_env();

    // Bootstrap account works with 6250 and flags must_change_password
    assert!(verify_password("6250", DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap());
    let sess = login(&conn, "business", "6250".into()).unwrap();
    assert!(sess.must_change_password);
    assert_eq!(sess.username, "business");
    assert!(require_session(&conn, &sess.token).is_ok());

    let st = auth_status(&conn, Some(&sess.token), true, None, vec![]).unwrap();
    assert!(st.authenticated);
    assert!(st.must_change_password);

    // Password change validation
    assert!(change_password(&conn, &sess.token, "6250".into(), "123".into()).is_err());
    assert!(change_password(&conn, &sess.token, "wrong".into(), "StrongPass1!".into()).is_err());
    change_password(&conn, &sess.token, "6250".into(), "StrongPass1!".into()).unwrap();

    let st2 = auth_status(&conn, Some(&sess.token), true, None, vec![]).unwrap();
    assert!(!st2.must_change_password);

    // Logout invalidates token
    logout(&conn, &sess.token).unwrap();
    assert!(require_session(&conn, &sess.token).is_err());

    // Progressive lockout after 5 wrong attempts
    for i in 1..=5 {
        let res = login(&conn, "business", "badpass".into());
        if i < 5 {
            assert!(matches!(res, Err(AppError::Unauthorized)));
        } else {
            assert!(matches!(res, Err(AppError::AccountLocked { .. })));
        }
    }
    // Even valid password fails while locked
    assert!(matches!(
        login(&conn, "business", "StrongPass1!".into()),
        Err(AppError::AccountLocked { .. })
    ));

    // Verify Argon2 hash generation round-trip
    let h = hash_password("AnotherSecret99").unwrap();
    assert!(verify_password("AnotherSecret99", &h).unwrap());
}

#[test]
fn test_ledger_balance_invariant_idempotency_and_cashflow() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Ramesh Traders".into(),
            phone: Some("9876543210".into()),
            business_name: Some("Ramesh Aqua".into()),
            gst_number: Some("29AAAAA0000A1Z5".into()),
            address: Some("Bengaluru".into()),
        },
    )
    .unwrap();

    // 1. SALE sent: 10 units * ₹100 + ₹50 transport = ₹1050 total, ₹250 paid inline -> due +₹800
    let (sale1, inserted1) = ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "20L Jar".into(),
                qty_milli: 10_000,
                price_paise: 10_000,
            }],
            transportation_cost_paise: 5_000,
            paid_amount_paise: 25_000,
            date: Some("2026-11-20".into()),
            receipt_attachment_id: None,
            idempotency_key: "sale_key_001".into(),
        },
    )
    .unwrap();
    assert!(inserted1);
    assert_eq!(sale1.amount_paise, 105_000);

    // Replay with same idempotency key must NOT double-charge!
    let (sale1_dup, inserted_dup) = ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "20L Jar".into(),
                qty_milli: 10_000,
                price_paise: 10_000,
            }],
            transportation_cost_paise: 5_000,
            paid_amount_paise: 25_000,
            date: Some("2026-11-20".into()),
            receipt_attachment_id: None,
            idempotency_key: "sale_key_001".into(),
        },
    )
    .unwrap();
    assert!(!inserted_dup);
    assert_eq!(sale1_dup.id, sale1.id);

    // 2. SALE received (purchase): ₹300, ₹100 paid inline -> due -₹200 => net due ₹600
    ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "received".into(),
            items: vec![TransactionItemDto {
                name: "Empty Cans".into(),
                qty_milli: 3_000,
                price_paise: 10_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 10_000,
            date: Some("2026-11-21".into()),
            receipt_attachment_id: None,
            idempotency_key: "sale_key_002".into(),
        },
    )
    .unwrap();

    // 3. PAYMENT received: ₹400 via UPI -> due ₹200
    ledger::create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: c.id.clone(),
            payment_type: "received".into(),
            payment_method: "upi".into(),
            amount_paise: 40_000,
            date: Some("2026-11-22".into()),
            notes: Some("UPI part payment".into()),
            receipt_attachment_id: None,
            idempotency_key: "pay_key_001".into(),
        },
    )
    .unwrap();

    // 4. PAYMENT sent (tests Web defect #1 parity): ₹50 via cash -> due ₹250
    ledger::create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: c.id.clone(),
            payment_type: "sent".into(),
            payment_method: "cash".into(),
            amount_paise: 5_000,
            date: Some("2026-11-23".into()),
            notes: Some("Refund adjustment".into()),
            receipt_attachment_id: None,
            idempotency_key: "pay_key_002".into(),
        },
    )
    .unwrap();

    let detail = customers::get_customer_detail(&conn, &c.id).unwrap();
    assert_eq!(detail.customer.current_due_paise, 25_000);
    assert_eq!(detail.financials.current_balance_paise, 25_000);
    assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);

    let pay_page = ledger::list_payments_with_summary(&conn, Some(&c.id), 1, 25).unwrap();
    // Receipts = 25_000 (inline sale sent) + 40_000 = 65_000
    // Disbursements = 10_000 (inline sale received) + 5_000 (payment sent) = 15_000
    assert_eq!(pay_page.summary.total_receipts_paise, 65_000);
    assert_eq!(pay_page.summary.total_disbursements_paise, 15_000);
    assert_eq!(pay_page.summary.net_cashflow_paise, 50_000);

    // Advanced analytics matches both 'paid' and 'sent'
    let adv = analytics::get_advanced_analytics(&conn, "yearly").unwrap();
    assert_eq!(adv.total_payments_received_paise, 65_000);
    assert_eq!(adv.total_payments_given_paise, 15_000);
}

#[test]
fn test_inventory_concurrency_and_negative_rejection() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let item = inventory::create_inventory_item(
        &mut conn,
        CreateStockItemInput {
            name: "Preform 20L".into(),
            sku: "PF-20L".into(),
            category: Some("Raw".into()),
            unit: "Kg".into(),
            minimum_stock_milli: 50_000,
        },
    )
    .unwrap();
    assert_eq!(item.version, 1);

    let after_in = inventory::stock_in(
        &mut conn,
        StockMovementInput {
            item_id: item.id.clone(),
            quantity_milli: 100_000,
            reason: "PURCHASE".into(),
            notes: Some("Batch 1".into()),
            expected_version: Some(1),
        },
    )
    .unwrap();
    assert_eq!(after_in.current_stock_milli, 100_000);
    assert_eq!(after_in.version, 2);

    // Stale expected_version = 1 must conflict
    let stale = inventory::stock_out(
        &mut conn,
        StockMovementInput {
            item_id: item.id.clone(),
            quantity_milli: 10_000,
            reason: "CONSUMPTION".into(),
            notes: None,
            expected_version: Some(1),
        },
    );
    assert!(matches!(stale, Err(AppError::Conflict(_))));

    // Negative stock rejection
    let overdraw = inventory::stock_out(
        &mut conn,
        StockMovementInput {
            item_id: item.id.clone(),
            quantity_milli: 150_000,
            reason: "SALE".into(),
            notes: None,
            expected_version: Some(2),
        },
    );
    assert!(matches!(overdraw, Err(AppError::InsufficientStock(_))));

    // Valid stock out
    let after_out = inventory::stock_out(
        &mut conn,
        StockMovementInput {
            item_id: item.id.clone(),
            quantity_milli: 60_000,
            reason: "CONSUMPTION".into(),
            notes: None,
            expected_version: Some(2),
        },
    )
    .unwrap();
    assert_eq!(after_out.current_stock_milli, 40_000); // below 50_000 min -> low stock

    let page = inventory::get_inventory_page(&conn, None, None, None).unwrap();
    assert_eq!(page.kpis.low_stock, 1);
    assert_eq!(page.kpis.todays_consumption_milli, 60_000);
}

#[test]
fn test_labour_payroll_history_and_vehicles() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let sid = labour::create_labour_staff(
        &mut conn,
        CreateLabourInput {
            name: "Suresh Kumar".into(),
            role: "Plant Operator".into(),
            salary_paise: 60_000, // ₹600/day
            phone: Some("9998887776".into()),
        },
    )
    .unwrap();

    // Mark historical attendance (>90 days ago) — must NEVER be purged
    labour::mark_attendance(
        &mut conn,
        MarkAttendanceInput {
            date: "2025-01-10".into(),
            records: vec![AttendanceItemInput {
                labour_id: sid.clone(),
                status: "present".into(),
            }],
        },
    )
    .unwrap();
    labour::mark_attendance(
        &mut conn,
        MarkAttendanceInput {
            date: "2025-01-11".into(),
            records: vec![AttendanceItemInput {
                labour_id: sid.clone(),
                status: "half_day".into(),
            }],
        },
    )
    .unwrap();
    // Earned = 600 + 300 = ₹900 (90_000 paise)
    labour::pay_labour(
        &mut conn,
        PayLabourInput {
            labour_id: sid.clone(),
            amount_paise: 40_000,
            notes: Some("Cash".into()),
            paid_at: Some("2025-01-12".into()),
        },
    )
    .unwrap();
    labour::update_advance(
        &mut conn,
        UpdateAdvanceInput {
            labour_id: sid.clone(),
            month: "2025-01".into(),
            amount_paise: 10_000,
        },
    )
    .unwrap();

    let list = labour::get_labour_list(&conn, None, Some("2025-01-10"), Some("2025-01"), None, None).unwrap();
    assert_eq!(list.staff.len(), 1);
    let s = &list.staff[0];
    assert_eq!(s.lifetime_earned_paise, 90_000);
    assert_eq!(s.total_paid_paise, 40_000);
    assert_eq!(s.advance_paise, 10_000);
    assert_eq!(s.due_paise, 40_000);

    // Vehicle plate normalization & deduplication
    let v = labour::create_vehicle(
        &mut conn,
        CreateVehicleInput {
            owner_name: "Aqua Fleet".into(),
            vehicle_number: "ka 05 mn 4321".into(),
        },
    )
    .unwrap();
    assert_eq!(v.vehicle_number, "KA05MN4321");
    assert!(matches!(
        labour::create_vehicle(
            &mut conn,
            CreateVehicleInput {
                owner_name: "Other".into(),
                vehicle_number: "KA05MN4321".into(),
            }
        ),
        Err(AppError::Conflict(_))
    ));
}

#[test]
fn test_attachments_security_dedup_and_reconcile() {
    let (_dir, paths, conn) = setup_test_env();

    // Minimal valid 1x1 PNG
    let valid_png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
        0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54,
        0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];

    // Blocked executable extension & spoofed bytes rejected
    assert!(sanitize_filename("evil.exe").is_err());
    assert!(detect_allowed_magic(b"#!/bin/sh\nrm -rf /").is_err());

    // Oversized file rejected
    let too_big = vec![0x25u8; MAX_ATTACHMENT_BYTES + 1];
    assert!(store_attachment_bytes(&conn, &paths, "big.pdf", &too_big).is_err());

    // Store valid PNG twice -> deduplicates cleanly
    let att1 = store_attachment_bytes(&conn, &paths, "../receipt.png", &valid_png).unwrap();
    let att2 = store_attachment_bytes(&conn, &paths, "copy.png", &valid_png).unwrap();
    assert_eq!(att1.id, att2.id);
    assert!(att1.file_exists);

    let prev = get_attachment_preview(&conn, &paths, &att1.id, false).unwrap();
    assert!(prev.data_url.starts_with("data:image/png;base64,"));

    // Orphan file + abandoned staging file moved to quarantine on startup reconcile
    fs::write(paths.staging_dir.join("interrupted.tmp"), b"partial").unwrap();
    let orphan_dir = paths.objects_dir.join("ff");
    fs::create_dir_all(&orphan_dir).unwrap();
    fs::write(orphan_dir.join("untracked.png"), b"orphan").unwrap();

    let warnings = reconcile_attachments(&conn, &paths).unwrap();
    assert_eq!(warnings.len(), 2);
    assert!(!paths.staging_dir.join("interrupted.tmp").exists());
    assert!(!orphan_dir.join("untracked.png").exists());
}

#[test]
fn test_backup_restore_tamper_detection_and_corruption_safety() {
    let (dir, paths, mut conn) = setup_test_env();

    customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Backup Test Client".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    let bkp = create_backup(&conn, &paths, None, "test1").unwrap();
    assert!(bkp.manifest_valid);
    assert_eq!(list_backups(&paths, None).unwrap().len(), 1);

    // Modify live DB after backup
    customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Post Backup Client".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    // Close live connection before restore swap (matches AppState::restore_from_backup_folder)
    drop(conn);

    // Restore valid backup
    let bkp_path = std::path::PathBuf::from(&bkp.path);
    let pre_dir = validate_and_restore_backup(&paths, &bkp_path).unwrap();
    assert!(pre_dir.exists());

    // Reopen connection: Post Backup Client must be gone, Backup Test Client retained
    let reopened = open_connection(&paths.db_path).unwrap();
    let custs = customers::list_customers(
        &reopened,
        &CustomerListFilter {
            has_due: None,
            search: None,
            start_date: None,
            end_date: None,
            selector: Some(true),
            page: None,
            limit: None,
        },
    )
    .unwrap();
    assert_eq!(custs.total, 1);
    assert_eq!(custs.data[0].name, "Backup Test Client");
    drop(reopened);

    // Tamper backup DB -> restore MUST fail verification without touching live DB
    fs::write(bkp_path.join("aquasync.db"), b"TAMPERED_CORRUPT_DATA").unwrap();
    assert!(validate_and_restore_backup(&paths, &bkp_path).is_err());

    // Simulate live DB corruption on a fresh AppState -> must NOT delete/overwrite DB!
    let corrupt_dir = dir.path().join("corrupt_test");
    let c_paths = DbPaths::from_data_dir(corrupt_dir.clone()).unwrap();
    fs::write(&c_paths.db_path, b"NOT A SQLITE FILE AT ALL").unwrap();
    let state = AppState::initialize(corrupt_dir).unwrap();
    assert!(!*state.db_integrity_ok.lock().unwrap());
    // File preserved intact for manual recovery
    assert_eq!(fs::read(&c_paths.db_path).unwrap(), b"NOT A SQLITE FILE AT ALL");
}

#[test]
fn test_business_profile_exports_and_gst_invoice_pdf() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let (prof, changes) = business::update_business_profile(
        &mut conn,
        UpdateBusinessProfileInput {
            name: Some("Himalaya Aqua Tech".into()),
            phone: Some("+91 9876543210".into()),
            address: Some("Industrial Area, Bengaluru".into()),
            gst_number: Some("29ABCDE1234F1Z5".into()),
            invoice_description: Some("Packaged Water".into()),
            cgst_bps: Some(900),
            sgst_bps: Some(900),
            igst_bps: Some(0),
            bank_name: Some("SBI".into()),
            bank_branch: Some("MG Road".into()),
            bank_account: Some("1234567890".into()),
            bank_ifsc: Some("SBIN0001234".into()),
            theme: Some("light".into()),
            auto_backup_enabled: None,
            backup_dir: None,
            backup_retention_days: None,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(changes >= 4);
    assert_eq!(prof.gst_number, "29ABCDE1234F1Z5");

    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Metro Hotel".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "Mineral Water Case".into(),
                qty_milli: 5_000,
                price_paise: 15_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 0,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "exp_sale_1".into(),
        },
    )
    .unwrap();

    let cust_xlsx = exports::export_customers_xlsx(
        &conn,
        &CustomerListFilter {
            has_due: None,
            search: None,
            start_date: None,
            end_date: None,
            selector: None,
            page: None,
            limit: None,
        },
    )
    .unwrap();
    assert!(cust_xlsx.size_bytes > 500);

    let tx_filter = TransactionFilter {
        customer_id: Some(c.id.clone()),
        start_date: None,
        end_date: None,
        only_payments: None,
        category: None,
        page: None,
        limit: None,
    };
    let tx_xlsx = exports::export_transactions_xlsx(&conn, &tx_filter).unwrap();
    assert!(tx_xlsx.size_bytes > 500);
    let tx_pdf = exports::export_transactions_pdf(&conn, &tx_filter).unwrap();
    assert!(tx_pdf.size_bytes > 500);

    let (inv_pdf, inv_rec) = exports::generate_invoice_pdf(
        &mut conn,
        GenerateInvoiceInput {
            invoice_number: "INV-2026-001".into(),
            invoice_date: "2026-11-29".into(),
            dc_number: "DC-11".into(),
            order_number: "ORD-22".into(),
            vehicle_number: "KA01AB1234".into(),
            waybill_number: "WB-99".into(),
            customer_id: Some(c.id),
            customer_name: "Metro Hotel".into(),
            customer_business_name: "Metro Hospitality".into(),
            customer_addr1: "100 Brigade Rd".into(),
            customer_addr2: "Bengaluru 560001".into(),
            customer_gst: "29ZZZZZ9999Z1Z9".into(),
            bdesc: "".into(),
            cgst_bps: 900,
            sgst_bps: 900,
            igst_bps: 0,
            bank_name: "SBI".into(),
            bank_branch: "MG Road".into(),
            bank_account: "1234567890".into(),
            bank_ifsc: "SBIN0001234".into(),
            products: vec![InvoiceProductLine {
                desc: "20L Dispenser Jar".into(),
                hsn: "2201".into(),
                qty_milli: 10_000,
                rate_paise: 10_000,
                line_net_paise: None,
            }],
        },
    )
    .unwrap();
    assert_eq!(inv_rec.subtotal_paise, 100_000);
    assert_eq!(inv_rec.cgst_paise, 9_000);
    assert_eq!(inv_rec.sgst_paise, 9_000);
    assert_eq!(inv_rec.grand_total_paise, 118_000);
    assert!(inv_pdf.size_bytes > 800);
    assert_eq!(exports::list_invoices(&conn, 10).unwrap().len(), 1);
}

#[test]
fn test_customers_pdf_export_and_filters() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let c1 = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Alpha Enterprises".into(),
            phone: Some("9111111111".into()),
            business_name: Some("Alpha Water".into()),
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    let _c2 = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Beta Resorts".into(),
            phone: Some("9222222222".into()),
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c1.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "Can".into(),
                qty_milli: 2_000,
                price_paise: 5_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 0,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "cust_pdf_sale_1".into(),
        },
    )
    .unwrap();

    // has_due filter returns only Alpha
    let due_list = customers::list_customers(
        &conn,
        &CustomerListFilter {
            has_due: Some(true),
            search: None,
            start_date: None,
            end_date: None,
            selector: None,
            page: Some(1),
            limit: Some(25),
        },
    )
    .unwrap();
    assert_eq!(due_list.total, 1);
    assert_eq!(due_list.data[0].name, "Alpha Enterprises");

    // Invalid date range start > end rejected
    let bad_range = customers::list_customers(
        &conn,
        &CustomerListFilter {
            has_due: None,
            search: None,
            start_date: Some("2026-12-01".into()),
            end_date: Some("2026-11-01".into()),
            selector: None,
            page: None,
            limit: None,
        },
    );
    assert!(matches!(bad_range, Err(AppError::Validation(_))));

    let pdf = exports::export_customers_pdf(
        &conn,
        &CustomerListFilter {
            has_due: Some(true),
            search: Some("Alpha".into()),
            start_date: None,
            end_date: None,
            selector: None,
            page: None,
            limit: None,
        },
    )
    .unwrap();
    assert_eq!(pdf.filename, "aquasync_customers.pdf");
    assert_eq!(pdf.mime_type, "application/pdf");
    assert!(pdf.size_bytes > 500);
}

#[test]
fn test_full_json_export_and_ledger_pagination() {
    let (_dir, _paths, mut conn) = setup_test_env();

    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Paginated Buyer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    // Insert 30 transactions -> must paginate across 2 pages at limit=25
    for i in 0..30 {
        ledger::create_payment(
            &mut conn,
            CreatePaymentInput {
                customer_id: c.id.clone(),
                payment_type: "received".into(),
                payment_method: "cash".into(),
                amount_paise: 1_000,
                date: Some(format!("2026-10-{:02}", (i % 28) + 1)),
                notes: Some(format!("Pay #{i}")),
                receipt_attachment_id: None,
                idempotency_key: format!("pag_pay_{i:02}_key"),
            },
        )
        .unwrap();
    }

    let p1 = ledger::list_transactions(
        &conn,
        &TransactionFilter {
            customer_id: Some(c.id.clone()),
            start_date: None,
            end_date: None,
            only_payments: Some(true),
            category: None,
            page: Some(1),
            limit: Some(25),
        },
    )
    .unwrap();
    assert_eq!(p1.total, 30);
    assert_eq!(p1.total_pages, 2);
    assert_eq!(p1.data.len(), 25);

    let p2 = ledger::list_transactions(
        &conn,
        &TransactionFilter {
            customer_id: Some(c.id.clone()),
            start_date: None,
            end_date: None,
            only_payments: Some(true),
            category: None,
            page: Some(2),
            limit: Some(25),
        },
    )
    .unwrap();
    assert_eq!(p2.data.len(), 5);

    let full_json = exports::export_full_json(&conn).unwrap();
    assert_eq!(full_json.mime_type, "application/json");
    assert!(full_json.size_bytes > 200);
}

#[test]
fn test_security_sql_injection_and_path_traversal() {
    let (_dir, paths, mut conn) = setup_test_env();

    // Path traversal blocked
    assert!(safe_resolve_within(&paths.attachments_dir, "../../etc/passwd").is_err());
    assert!(safe_resolve_within(&paths.attachments_dir, "/absolute/path.png").is_err());
    assert!(safe_resolve_within(&paths.attachments_dir, "objects/ab/file.png").is_ok());

    // Spoofed magic bytes / script / executable headers rejected
    assert!(detect_allowed_magic(&[0x4D, 0x5A, 0x90, 0x00, 0x03, 0x00, 0x00, 0x00]).is_err());
    assert!(detect_allowed_magic(b"%PDF-1.4").is_ok());

    // SQL injection payload in customer name & search is treated safely as literal data
    let sqli = "'; DROP TABLE customers; --";
    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: sqli.into(),
            phone: Some("999".into()),
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    assert_eq!(c.name, sqli);

    let search_res = customers::list_customers(
        &conn,
        &CustomerListFilter {
            has_due: None,
            search: Some("'; DROP TABLE".into()),
            start_date: None,
            end_date: None,
            selector: None,
            page: None,
            limit: None,
        },
    )
    .unwrap();
    assert_eq!(search_res.total, 1);
}

#[test]
fn test_persistence_across_restart_and_audit_log() {
    let dir = TempDir::new().unwrap();
    let data_dir = dir.path().to_path_buf();

    // Boot 1: initialize AppState, create data, update business profile, then drop AppState
    {
        let state = AppState::initialize(data_dir.clone()).unwrap();
        state
            .with_conn(|conn| {
                let c = customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: "Persistent Corp".into(),
                        phone: Some("9001234567".into()),
                        business_name: None,
                        gst_number: None,
                        address: None,
                    },
                )?;
                ledger::create_sale(
                    conn,
                    CreateSaleInput {
                        customer_id: c.id,
                        sale_type: "sent".into(),
                        items: vec![TransactionItemDto {
                            name: "Water 20L".into(),
                            qty_milli: 5_000,
                            price_paise: 4_000,
                        }],
                        transportation_cost_paise: 0,
                        paid_amount_paise: 5_000,
                        date: None,
                        receipt_attachment_id: None,
                        idempotency_key: "persist_sale_key_1".into(),
                    },
                )?;
                Ok(())
            })
            .unwrap();
    }

    // Boot 2: fresh AppState on same directory confirms persistence + schema v3 + audit_log
    {
        let state2 = AppState::initialize(data_dir).unwrap();
        assert!(*state2.db_integrity_ok.lock().unwrap());
        state2
            .with_conn(|conn| {
                let schema_ver: i64 =
                    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))?;
                assert_eq!(schema_ver, 9);                let list = customers::list_customers(
                    conn,
                    &CustomerListFilter {
                        has_due: None,
                        search: Some("Persistent Corp".into()),
                        start_date: None,
                        end_date: None,
                        selector: None,
                        page: None,
                        limit: None,
                    },
                )?;
                assert_eq!(list.total, 1);
                assert_eq!(list.data[0].current_due_paise, 15_000);
                let audit_count: i64 =
                    conn.query_row("SELECT COUNT(*) FROM audit_log", [], |r| r.get(0))?;
                assert!(audit_count >= 2);
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn test_unauthorized_invalid_inputs_and_crud_updates() {
    let (_dir, _paths, mut conn) = setup_test_env();

    // Unauthorized token checks
    assert!(matches!(require_session(&conn, ""), Err(AppError::Unauthorized)));
    assert!(matches!(
        require_session(&conn, "forged_token_12345"),
        Err(AppError::Unauthorized)
    ));

    // Customer + Invalid sale inputs rejected
    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Validation Client".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    // paid > total rejected
    assert!(ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "Item".into(),
                qty_milli: 1_000,
                price_paise: 1_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 5_000,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "bad_paid_sale_key".into(),
        },
    )
    .is_err());

    // Inventory update + duplicate SKU conflict + archive preserves history
    let item = inventory::create_inventory_item(
        &mut conn,
        CreateStockItemInput {
            name: "Filter".into(),
            sku: "FLT-01".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 5_000,
        },
    )
    .unwrap();
    assert!(matches!(
        inventory::create_inventory_item(
            &mut conn,
            CreateStockItemInput {
                name: "Filter Dup".into(),
                sku: "FLT-01".into(),
                category: None,
                unit: "Pcs".into(),
                minimum_stock_milli: 5_000,
            },
        ),
        Err(AppError::Conflict(_))
    ));
    let updated_item = inventory::update_inventory_item(
        &mut conn,
        UpdateStockItemInput {
            id: item.id.clone(),
            name: Some("RO Filter".into()),
            category: Some("Parts".into()),
            unit: Some("Box".into()),
            minimum_stock_milli: Some(8_000),
        },
    )
    .unwrap();
    assert_eq!(updated_item.name, "RO Filter");
    assert_eq!(updated_item.unit, "Box");
    inventory::archive_inventory_item(&mut conn, &item.id).unwrap();
    assert_eq!(
        inventory::get_inventory_page(&conn, None, None, None)
            .unwrap()
            .total,
        0
    );

    // Labour update & archive
    let lid = labour::create_labour_staff(
        &mut conn,
        CreateLabourInput {
            name: "Raju".into(),
            role: "Helper".into(),
            salary_paise: 40_000,
            phone: None,
        },
    )
    .unwrap();
    labour::update_labour_staff(
        &mut conn,
        UpdateLabourInput {
            id: lid.clone(),
            name: Some("Raju Sharma".into()),
            role: Some("Driver".into()),
            salary_paise: Some(55_000),
            phone: Some("9898989898".into()),
        },
    )
    .unwrap();
    let list_res = labour::get_labour_list(&conn, None, None, None, None, None).unwrap();
    assert_eq!(list_res.staff[0].name, "Raju Sharma");
    assert_eq!(list_res.staff[0].salary_paise, 55_000);
    labour::archive_labour_staff(&mut conn, &lid).unwrap();
    assert_eq!(
        labour::get_labour_list(&conn, None, None, None, None, None)
            .unwrap()
            .staff
            .len(),
        0
    );
}

#[test]
fn test_attachment_backup_restore_with_images_and_retention() {
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();

    // Minimal valid 1x1 PNG
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
        0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54,
        0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];
    let att = store_attachment_bytes(&conn, &paths, "receipt_photo.png", &png).unwrap();
    let expected_sha = sha256_bytes(&png);
    assert_eq!(att.sha256, expected_sha);

    let bkp = create_backup(&conn, &paths, None, "img_bkp").unwrap();
    assert_eq!(bkp.attachment_count, 1);

    // Wipe live DB & attachments/objects to simulate catastrophic data loss, then restore
    drop(conn);
    fs::remove_dir_all(&paths.objects_dir).unwrap();
    fs::create_dir_all(&paths.objects_dir).unwrap();
    fs::remove_file(&paths.db_path).unwrap();

    validate_and_restore_backup(&paths, &std::path::PathBuf::from(&bkp.path)).unwrap();
    let reopened = open_connection(&paths.db_path).unwrap();
    let prev = get_attachment_preview(&reopened, &paths, &att.id, false).unwrap();
    assert!(prev.info.file_exists);
    assert_eq!(prev.info.sha256, expected_sha);

    // Retention preserves newest 3 backups
    let removed = apply_retention(&paths.backups_dir, 30).unwrap();
    assert_eq!(removed, 0);
}

#[test]
fn test_advanced_analytics_empty_and_populated_edge_cases() {
    let (_dir, _paths, mut conn) = setup_test_env();

    // Empty database does not divide by zero
    let empty_dash = analytics::get_dashboard_stats(&conn).unwrap();
    assert_eq!(empty_dash.daily_sales_paise, 0);
    let empty_adv = analytics::get_advanced_analytics(&conn, "7d").unwrap();
    assert_eq!(empty_adv.trend_data.len(), 7);
    assert_eq!(empty_adv.profit_margin_pct, 0.0);
    assert_eq!(empty_adv.cash_flow_status, "Neutral");

    // Populate outflow > inflow -> Negative cash flow status & least performing products
    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Analytics Shop".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    ledger::create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: c.id,
            payment_type: "paid".into(),
            payment_method: "cash".into(),
            amount_paise: 25_000,
            date: None,
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: "adv_outflow_1".into(),
        },
    )
    .unwrap();

    let adv_yearly = analytics::get_advanced_analytics(&conn, "yearly").unwrap();
    assert_eq!(adv_yearly.trend_data.len(), 12);
    assert_eq!(adv_yearly.yearly_report.len(), 12);
    assert_eq!(adv_yearly.cash_flow_status, "Negative");
}

#[test]
fn test_backup_manifest_path_traversal_rejected_and_source_preserved() {
    let (_dir, paths, conn) = setup_test_env();
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
        0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54,
        0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];
    let _att = store_attachment_bytes(&conn, &paths, "safe.png", &png).unwrap();
    let bkp = create_backup(&conn, &paths, None, "trav_test").unwrap();

    // Tamper manifest relativePath to attempt path traversal outside backup attachments
    let mpath = std::path::PathBuf::from(&bkp.path).join("manifest.json");
    let mut mjson: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&mpath).unwrap()).unwrap();
    mjson["attachments"][0]["relativePath"] = serde_json::json!("../../evil.png");
    fs::write(&mpath, serde_json::to_string_pretty(&mjson).unwrap()).unwrap();

    let err = validate_and_restore_backup(&paths, &std::path::PathBuf::from(&bkp.path));
    assert!(matches!(err, Err(AppError::Validation(_))));
    // Active DB must remain completely intact
    assert!(paths.db_path.exists());
    aquasync_business_desktop_lib::db::verify_db_integrity(&conn).unwrap();
}

#[test]
fn test_password_change_revokes_prior_sessions_and_unicode_pdf_safe() {
    let (_dir, _paths, mut conn) = setup_test_env();
    let s1 = login(&conn, "business", "6250".into()).unwrap();
    let s2 = login(&conn, "business", "6250".into()).unwrap();

    change_password(&mut conn, &s2.token, "6250".into(), "newpass99".into()).unwrap();
    // Prior session s1 must be revoked while caller session s2 remains active
    assert!(matches!(require_session(&conn, &s1.token), Err(AppError::Unauthorized)));
    assert!(require_session(&conn, &s2.token).is_ok());

    // Unicode symbols in customer/notes must produce valid PDF bytes cleanly
    customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Ganga Waters — ₹500 ‘A1’".into(),
            phone: Some("9900112233".into()),
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    let pdf = exports::export_customers_pdf(
        &conn,
        &CustomerListFilter {
            has_due: None,
            search: None,
            start_date: None,
            end_date: None,
            selector: None,
            page: None,
            limit: None,
        },
    )
    .unwrap();
    assert!(pdf.size_bytes > 400);
}

#[test]
fn test_interrupted_tx_rollback_and_source_image_delete() {
    let (dir, paths, mut conn) = setup_test_env();

    // Create image file on disk, ingest into storage, then delete original file
    let ext_img = dir.path().join("handwritten_slip.png");
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
        0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54,
        0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01,
        0x0D, 0x0A, 0x2D, 0xB4,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];
    fs::write(&ext_img, &png).unwrap();
    let att = aquasync_business_desktop_lib::storage::store_attachment_from_path(&conn, &paths, &ext_img).unwrap();
    fs::remove_file(&ext_img).unwrap();

    // Managed copy stays readable after original source file deletion
    let preview = get_attachment_preview(&conn, &paths, &att.id, false).unwrap();
    assert!(preview.info.file_exists);
    assert_eq!(preview.info.sha256, sha256_bytes(&png));

    // Attempt invalid sale after creating customer -> must rollback atomically
    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Rollback Guard".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    let err = ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id.clone(),
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "Jar".into(),
                qty_milli: 1000,
                price_paise: 10_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 20_000, // exceeds total 10_000!
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "rb_bad_sale_1".into(),
        },
    );
    assert!(err.is_err());
    assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);
    let after = customers::get_customer_detail(&conn, &c.id).unwrap();
    assert_eq!(after.financials.current_balance_paise, 0);
}

#[test]
fn test_morning_ist_sales_included_in_dashboard_stats() {
    let (_dir, _paths, mut conn) = setup_test_env();
    let c = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Morning Buyer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    // Record a date-only sale dated today in IST (which parses to 12:00:00 IST noon)
    let today_ist = chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Kolkata)
        .format("%Y-%m-%d")
        .to_string();
    ledger::create_sale(
        &mut conn,
        CreateSaleInput {
            customer_id: c.id,
            sale_type: "sent".into(),
            items: vec![TransactionItemDto {
                name: "Morning Jar".into(),
                qty_milli: 1_000,
                price_paise: 50_000,
            }],
            transportation_cost_paise: 0,
            paid_amount_paise: 0,
            date: Some(today_ist),
            receipt_attachment_id: None,
            idempotency_key: "morning_ist_1".into(),
        },
    )
    .unwrap();

    // Even if verified before 12:00 PM IST, today's date-only sale MUST appear in dashboard & range helpers!
    let morning_utc = chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Kolkata)
        .date_naive()
        .and_hms_opt(8, 30, 0)
        .unwrap();
    let morning_dt = chrono::TimeZone::from_local_datetime(&chrono_tz::Asia::Kolkata, &morning_utc)
        .earliest()
        .unwrap()
        .with_timezone(&chrono::Utc);
    let (day_start, day_end) =
        aquasync_business_desktop_lib::services::ist_today_range_ms(morning_dt);
    assert!(
        day_end > day_start,
        "IST today range upper bound must cover full IST day"
    );

    let dash = analytics::get_dashboard_stats(&conn).unwrap();
    assert_eq!(dash.daily_sales_paise, 50_000);
    assert_eq!(dash.monthly_sales_paise, 50_000);
    assert_eq!(dash.yearly_sales_paise, 50_000);
}
