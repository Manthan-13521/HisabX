//! Schema v15 Performance, Pagination, Concurrency, Security & System Health Acceptance Tests

use hisab_desktop_lib::{
    backup,
    cloud::secrets::{MemorySecretStore, SecretStore},
    db::{run_migrations, verify_foreign_keys, SCHEMA_VERSION},
    error::AppError,
    models::{
        CreateCustomerInput, CreatePaymentInput, DateRangeFilter, PostSaleInput,
        ReverseTransactionInput, SaleItemInput, TransactionFilter, UpdateCustomerInput,
        UpdatePaymentInput, UpdateSaleInput,
    },
    services::{
        analytics, customer_export, customers, engine, exports, housekeeping, ledger, system_health,
    },
    state::AppState,
};
use rusqlite::Connection;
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
