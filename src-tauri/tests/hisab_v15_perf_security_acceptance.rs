//! Schema v15 Performance, Pagination, Concurrency, Security & System Health Acceptance Tests

use hisab_desktop_lib::{
    backup,
    cloud::{
        crypto::{decrypt_backup_file_to_folder, encrypt_backup_folder_to_file},
        secrets::{MemorySecretStore, SecretStore},
    },
    db::{run_migrations, verify_foreign_keys, SCHEMA_VERSION},
    error::AppError,
    models::{
        CreateCustomerInput, CreatePaymentInput, DateRangeFilter, PostSaleInput,
        ReverseTransactionInput, SaleItemInput, TransactionFilter, UpdateCustomerInput,
        UpdatePaymentInput, UpdateSaleInput,
    },
    services::{
        analytics, customer_export, customers, engine, exports, housekeeping, ledger,
        report_exports, system_health,
    },
    state::AppState,
};
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::sync::Arc;
use tempfile::TempDir;

fn setup_isolated_state() -> (TempDir, AppState) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let state = AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets).unwrap();
    (dir, state)
}

#[test]
fn v15_pagination_over_650_transactions_cursor_and_summary_parity() {
    let (_dir, state) = setup_isolated_state();

    let (cust_id, total_expected_sent) = state
        .with_conn(|conn| {
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Paginated Merchant".into(),
                    phone: Some("9898989898".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            let mut total_sent = 0i64;
            for i in 0..650i64 {
                let day = 1 + (i % 28);
                let month = 1 + ((i / 28) % 12);
                let date_str = format!("2026-{month:02}-{day:02}");
                let price = 10_000 + (i % 50) * 100;
                total_sent += price;
                engine::post_sale(
                    conn,
                    PostSaleInput {
                        customer_id: cust.id.clone(),
                        sale_type: "sent".into(),
                        items: vec![SaleItemInput {
                            product_id: None,
                            name: format!("Item-{:03}", i),
                            unit: "Pcs".into(),
                            qty_milli: 1_000,
                            price_paise: price,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: String::new(),
                            direct_cost_paise: Some(price / 2),
                        }],
                        transportation_cost_paise: 0,
                        bill_discount_paise: 0,
                        cgst_paise: 0,
                        sgst_paise: 0,
                        igst_paise: 0,
                        paid_amount_paise: 0,
                        payment_method: None,
                        reference_no: String::new(),
                        date: Some(date_str),
                        receipt_attachment_id: None,
                        idempotency_key: format!("pg-sale-{i}"),
                        notes: String::new(),
                    },
                )?;
            }
            Ok((cust.id, total_sent))
        })
        .unwrap();

    // Traverse EVERY page across page sizes 50, 100, and 200 (both offset AND keyset cursor!)
    state
        .with_conn(|conn| {
            for limit in [50i64, 100, 200] {
                let mut seen_offset = HashSet::new();
                let mut page = 1i64;
                loop {
                    let res = ledger::list_transactions(
                        conn,
                        &TransactionFilter {
                            customer_id: Some(cust_id.clone()),
                            include_reversed: Some(false),
                            page: Some(page),
                            limit: Some(limit),
                            ..Default::default()
                        },
                    )?;
                    assert_eq!(res.total, 650);
                    for row in &res.data {
                        assert!(
                            seen_offset.insert(row.id.clone()),
                            "Duplicate ID via offset pagination at limit={limit}"
                        );
                    }
                    if page >= res.total_pages {
                        break;
                    }
                    page += 1;
                }
                assert_eq!(seen_offset.len(), 650, "Offset pagination missed rows at limit={limit}");

                // Keyset cursor traversal forward + backward parity
                let mut seen_cursor = Vec::new();
                let mut cur = None;
                let mut p = 1i64;
                loop {
                    let res = ledger::list_sales_register(
                        conn,
                        &TransactionFilter {
                            customer_id: Some(cust_id.clone()),
                            include_reversed: Some(false),
                            page: Some(p),
                            limit: Some(limit),
                            cursor_epoch_ms: cur.as_ref().map(|c: &hisab_desktop_lib::models::LedgerPageCursor| c.epoch_ms),
                            cursor_created_at: cur.as_ref().map(|c| c.created_at.clone()),
                            cursor_id: cur.as_ref().map(|c| c.id.clone()),
                            cursor_dir: cur.as_ref().map(|_| "next".to_string()),
                            ..Default::default()
                        },
                    )?;
                    assert_eq!(res.sent_total_paise, total_expected_sent);
                    assert_eq!(res.total, 650);
                    for row in &res.data {
                        seen_cursor.push(row.id.clone());
                    }
                    if p >= res.total_pages {
                        // Also verify prev_cursor goes cleanly back to page - 1 when > 1 page
                        if let Some(prev_c) = res.prev_cursor {
                            let back = ledger::list_sales_register(
                                conn,
                                &TransactionFilter {
                                    customer_id: Some(cust_id.clone()),
                                    include_reversed: Some(false),
                                    page: Some(p - 1),
                                    limit: Some(limit),
                                    cursor_epoch_ms: Some(prev_c.epoch_ms),
                                    cursor_created_at: Some(prev_c.created_at),
                                    cursor_id: Some(prev_c.id),
                                    cursor_dir: Some("prev".to_string()),
                                    ..Default::default()
                                },
                            )?;
                            assert_eq!(back.data.len(), limit as usize);
                        }
                        break;
                    }
                    cur = res.next_cursor;
                    assert!(cur.is_some());
                    p += 1;
                }
                let unique: HashSet<_> = seen_cursor.into_iter().collect();
                assert_eq!(unique.len(), 650, "Cursor traversal missed or duplicated rows");
            }

            // Full export must match 650 records regardless of UI pagination
            let full_export = customer_export::export_customer_history_xlsx(
                conn,
                &hisab_desktop_lib::models::CustomerHistoryExportFilter {
                    customer_id: cust_id.clone(),
                    ..Default::default()
                },
            )?;
            assert!(full_export.size_bytes > 1000);
            Ok(())
        })
        .unwrap();
}

#[test]
fn v15_mandatory_optimistic_concurrency_and_idempotency() {
    let (_dir, state) = setup_isolated_state();

    state
        .with_conn(|conn| {
            let c = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Concurrency Trader".into(),
                    phone: Some("9999900000".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            assert_eq!(c.revision, 1);

            // Rapid duplicate idempotency check
            let s_first = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Pump".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(70_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "same-sale-click-10x".into(),
                    notes: String::new(),
                },
            )?;
            let s_dup = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Pump".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(70_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "same-sale-click-10x".into(),
                    notes: String::new(),
                },
            )?;
            assert_eq!(s_first.tx_id, s_dup.tx_id);
            assert!(!s_dup.is_new);

            // Edit 1 succeeds with expected_revision = 1 -> bumps to 2
            engine::update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s_first.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: c.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Pump V2".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(70_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: "Updated".into(),
                },
            )?;

            // Stale sale edit with old revision 1 MUST fail atomically with Conflict
            let stale_sale_err = engine::update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s_first.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: c.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Stale Clobber".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(25_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: "Should fail".into(),
                },
            )
            .unwrap_err();
            assert!(matches!(stale_sale_err, AppError::Conflict(_)));

            let reloaded_sale = ledger::get_transaction_by_id(conn, &s_first.tx_id)?;
            assert_eq!(reloaded_sale.revision, 2);
            assert_eq!(reloaded_sale.amount_paise, 200_000);

            // Payment revision test
            let (pay, _) = ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: c.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 50_000,
                    reference_no: "UTR-REV-1".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "pay-rev-1".into(),
                    allow_duplicate: false,
                },
            )?;
            let pay_updated = ledger::update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: pay.id.clone(),
                    expected_revision: pay.revision,
                    customer_id: c.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 60_000,
                    reference_no: "UTR-REV-1".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: false,
                },
            )?;
            assert_eq!(pay_updated.revision, 2);

            let stale_pay_err = ledger::update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: pay.id.clone(),
                    expected_revision: 1,
                    customer_id: c.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 99_999,
                    reference_no: "UTR-REV-1".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: false,
                },
            )
            .unwrap_err();
            assert!(matches!(stale_pay_err, AppError::Conflict(_)));

            // Customer revision check
            let cust_up = customers::update_customer(
                conn,
                UpdateCustomerInput {
                    id: c.id.clone(),
                    expected_revision: 1,
                    name: "Concurrency Trader Updated".into(),
                    phone: Some("9999900000".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                },
            )?;
            assert_eq!(cust_up.revision, 2);

            let stale_cust_err = customers::update_customer(
                conn,
                UpdateCustomerInput {
                    id: c.id.clone(),
                    expected_revision: 1,
                    name: "Stale Name".into(),
                    phone: Some("9999900000".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                },
            )
            .unwrap_err();
            assert!(matches!(stale_cust_err, AppError::Conflict(_)));

            // Reversing increments revision & rejects stale edits cleanly
            engine::reverse_transaction(
                conn,
                ReverseTransactionInput {
                    original_tx_id: pay.id.clone(),
                    reason: "Test rev".into(),
                    date: None,
                    idempotency_key: "rev-pay-1".into(),
                },
            )?;
            let rev_err = ledger::update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: pay.id,
                    expected_revision: 2,
                    customer_id: c.id,
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 60_000,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: true,
                },
            )
            .unwrap_err();
            assert!(matches!(rev_err, AppError::Conflict(_)));
            Ok(())
        })
        .unwrap();
}

#[test]
fn v15_export_concurrency_guard_disk_preflight_and_system_health() {
    let (_dir, state) = setup_isolated_state();

    // Global export_lock prevents overlapping exports
    {
        let guard = state.export_lock.try_lock().unwrap();
        assert!(state.export_lock.try_lock().is_err());
        drop(guard);
    }
    assert!(state.export_lock.try_lock().is_ok());

    // Low-disk preflight rejects accurately when available < required
    let low_disk = housekeeping::check_disk_space_bytes(Some(10 * 1024 * 1024), 50 * 1024 * 1024, "backup");
    assert!(matches!(low_disk, Err(AppError::PreconditionFailed(_))));
    assert!(housekeeping::check_disk_space_bytes(Some(100 * 1024 * 1024), 50 * 1024 * 1024, "backup").is_ok());

    state
        .with_conn(|conn| {
            let summary = system_health::get_system_health_summary(conn, &state.paths)?;
            assert_eq!(summary.schema_version, SCHEMA_VERSION);
            assert!(summary.last_integrity_check_at.is_none());
            assert!(summary.available_disk_bytes.is_some());

            let report = system_health::run_system_integrity_check(conn, &state.paths)?;
            assert!(report.healthy);
            assert!(report.db_integrity_ok);
            assert!(report.foreign_key_ok);
            assert_eq!(report.customer_balance_mismatches, 0);

            let after = system_health::get_system_health_summary(conn, &state.paths)?;
            assert_eq!(after.last_integrity_ok, Some(true));
            assert_eq!(after.last_integrity_mismatches, Some(0));
            assert!(after.last_integrity_check_at.is_some());

            // Validate SQLite EXPLAIN QUERY PLAN uses partial covering indexes cleanly
            let plan_sales: String = conn.query_row(
                "EXPLAIN QUERY PLAN SELECT id FROM transactions WHERE category = 'SALE' AND is_reversed = 0 AND doc_kind != 'REVERSAL' ORDER BY tx_date_epoch_ms DESC, created_at DESC, id DESC LIMIT 50",
                [],
                |r| r.get(3),
            )?;
            assert!(
                plan_sales.contains("idx_tx_active_cat_sort"),
                "Expected idx_tx_active_cat_sort in plan: {plan_sales}"
            );
            assert!(verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();
}

#[test]
fn v15_migration_from_v14_and_backup_restore_parity() {
    let dir = TempDir::new().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let state = AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets).unwrap();

    let (dash_before, bkp_path) = state
        .with_conn(|conn| {
            let c = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Migration Check Party".into(),
                    phone: Some("9111122222".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c.id,
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Motor".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 120_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(85_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "mig-sale-v15-01".into(),
                    notes: String::new(),
                },
            )?;
            let dash = analytics::get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let bkp = backup::create_backup(conn, &state.paths, None, "v15_parity")?;
            Ok((dash, bkp.path))
        })
        .unwrap();

    // Simulate a Schema v14 database inside a restored DB copy and re-run migrations cleanly
    let sim_dir = TempDir::new().unwrap();
    let sim_db = sim_dir.path().join("v14_sim.db");
    std::fs::copy(std::path::Path::new(&bkp_path).join("hisab.db"), &sim_db).unwrap();
    {
        let mut conn = Connection::open(&sim_db).unwrap();
        conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql")).unwrap();
        conn.execute_batch("DROP TRIGGER payment_rollup_insert;
            DROP TRIGGER payment_rollup_delete; DROP TRIGGER payment_rollup_update;
            DROP TABLE payment_daily_rollups;").unwrap();
        conn.execute("DELETE FROM schema_migrations WHERE version >= 15", [])
            .unwrap();
        let ver = run_migrations(&mut conn, &sim_db, &state.paths.backups_dir).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        let dash_after = analytics::get_dashboard_stats(&conn, &DateRangeFilter::default()).unwrap();
        assert_eq!(dash_before.total_sales_sent_paise, dash_after.total_sales_sent_paise);
        assert_eq!(dash_before.total_receivables_paise, dash_after.total_receivables_paise);
        assert!(verify_foreign_keys(&conn).unwrap());
    }
    let _ = exports::list_invoices_paginated;
}

fn read_rss_mb() -> f64 {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
        {
            let kb = String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<f64>()
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

#[test]
fn v15_large_export_rss_and_cloud_backup_archive_size() {
    let (_dir, state) = setup_isolated_state();

    // Check low-disk preflight wording matches disk-full tests ("no space")
    let low_disk =
        housekeeping::check_disk_space_bytes(Some(2 * 1024 * 1024), 8 * 1024 * 1024, "exporting report")
            .unwrap_err();
    assert!(
        low_disk.to_string().to_ascii_lowercase().contains("no space"),
        "Expected 'no space' wording in error: {low_disk}"
    );

    // Seed 50,000 Schema v15 transactions directly for realistic large-export + encrypted backup sizing
    state
        .with_conn(|conn| {
            let cid = "cust-exp-50k";
            conn.execute(
                "INSERT INTO customers (
                    id, name, name_lower, phone, business_name, business_name_lower,
                    gst_number, address, notes, opening_balance_paise,
                    total_purchase_paise, total_paid_paise, current_due_paise,
                    created_at, created_at_epoch_ms, updated_at, revision
                 ) VALUES (?1, 'Bulk Export Party', 'bulk export party', '9988776655', 'Bulk Ltd', 'bulk ltd', '', 'IN', '', 0, 2500000000, 0, 2500000000, '2026-01-01T00:00:00Z', 1767225600000, '2026-01-01T00:00:00Z', 1)",
                [cid],
            )?;
            let tx = conn.unchecked_transaction()?;
            {
                let mut st_tx = tx.prepare_cached(
                    "INSERT INTO transactions (
                        id, customer_id, tx_date, tx_date_epoch_ms,
                        category, transaction_type, amount_paise, paid_amount_paise,
                        transportation_cost_paise, outward_freight_paise, discount_paise,
                        cgst_paise, sgst_paise, igst_paise, subtotal_paise,
                        payment_method, reference_no, notes, receipt_attachment_id,
                        idempotency_key, doc_kind, received_kind, is_reversed, reversal_of_tx_id,
                        total_direct_cost_paise, gross_profit_paise, cost_status,
                        created_at, updated_at, revision
                    ) VALUES (
                        ?1, ?2, '2026-12-05', ?3,
                        'SALE', 'sent', 50000, 0,
                        0, 0, 0,
                        0, 0, 0, 50000,
                        NULL, '', 'Large export line', NULL,
                        ?4, 'SALE', NULL, 0, NULL,
                        30000, 20000, 'COSTED',
                        '2026-12-05T10:00:00+05:30', '2026-12-05T10:00:00+05:30', 1
                    )",
                )?;
                let mut st_item = tx.prepare_cached(
                    "INSERT INTO transaction_items (
                        transaction_id, line_order, product_id, name, unit,
                        qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
                    ) VALUES (?1, 0, NULL, 'Heavy Ceiling Fan', 'Pcs', 2000, 25000, 0, 0, '8414', 15000)",
                )?;
                for i in 0..50_000i64 {
                    let tid = format!("exp50k-{i:06}");
                    st_tx.execute(params![tid, cid, 1764912600000i64 + i, format!("ik-e50k-{i}")])?;
                    st_item.execute(params![tid])?;
                }
            }
            tx.commit()?;
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
        .unwrap();

    let rss_before = read_rss_mb();
    let (xlsx_size, pdf_size, sreg_xlsx_size, sreg_pdf_size, bkp_dir, enc_bytes) = state
        .with_conn(|conn| {
            let filter = TransactionFilter {
                include_reversed: Some(false),
                ..Default::default()
            };
            let tx_xlsx = exports::export_transactions_xlsx(conn, &filter)?;
            let tx_pdf = exports::export_transactions_pdf(conn, &filter)?;
            let sr_xlsx = report_exports::export_sales_register_xlsx(conn, &filter)?;
            let sr_pdf = report_exports::export_sales_register_pdf(conn, &filter)?;

            let bkp = backup::create_backup(conn, &state.paths, None, "v15_50k_cloud_test")?;
            let enc_out = tempfile::tempdir()?;
            let enc_file = enc_out.path().join("backup_50k.hisab.enc");
            let archive_meta = encrypt_backup_folder_to_file(
                std::path::Path::new(&bkp.path),
                &enc_file,
                "CloudPass#2026!",
                "biz_test",
                "Test Biz",
                &bkp.backup_id,
                &bkp.created_at,
                "fp-50k",
            )?;
            let restored_dir = enc_out.path().join("decrypted");
            std::fs::create_dir(&restored_dir)?;
            decrypt_backup_file_to_folder(&enc_file, "CloudPass#2026!", &restored_dir)?;
            assert!(restored_dir.join("hisab.db").exists());
            Ok((
                tx_xlsx.size_bytes,
                tx_pdf.size_bytes,
                sr_xlsx.size_bytes,
                sr_pdf.size_bytes,
                bkp.db_size_bytes,
                archive_meta.ciphertext_size_bytes,
            ))
        })
        .unwrap();
    let rss_after = read_rss_mb();
    let ratio = bkp_dir as f64 / enc_bytes.max(1) as f64;
    eprintln!(
        "LARGE_EXPORT_50K: rss_before_mb={rss_before:.1}, rss_after_mb={rss_after:.1}, \
         tx_xlsx_bytes={xlsx_size}, tx_pdf_bytes={pdf_size}, sreg_xlsx_bytes={sreg_xlsx_size}, sreg_pdf_bytes={sreg_pdf_size}, \
         raw_db_bytes={bkp_dir}, enc_cloud_bytes={enc_bytes}, ratio={ratio:.2}x"
    );
    assert!(xlsx_size > 100_000 && pdf_size > 100_000);
    assert!(sreg_xlsx_size > 100_000 && sreg_pdf_size > 100_000);
    // Schema v15 indexed SQLite compresses dramatically under tar.gz (expect > 2.5x compression)
    assert!(ratio > 2.5, "Expected > 2.5x tar.gz compression ratio, got {ratio:.2}x");
    // Compressed encrypted archive stays well below the 1 GiB cloud ceiling
    assert!(enc_bytes < 1024 * 1024 * 1024);
}
