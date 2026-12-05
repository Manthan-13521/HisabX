use hisab_desktop_lib::auth::{hash_password, login, DEFAULT_BOOTSTRAP_ARGON2_HASH};
use hisab_desktop_lib::backup;
use hisab_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use hisab_desktop_lib::models::{
    CreateAdjustmentInput, CreateCustomerInput, CreateExpenseInput, CreatePaymentInput,
    CustomerListFilter, DateRangeFilter, PostSaleInput, ReverseTransactionInput, SaleItemInput,
    TransactionFilter,
};
use hisab_desktop_lib::services::accounting::{get_cash_flow, get_profit_and_loss, get_trial_balance};
use hisab_desktop_lib::services::analytics::{get_analysis, get_dashboard_stats};
use hisab_desktop_lib::services::customers::{create_customer, get_customer_by_id, list_customers};
use hisab_desktop_lib::services::data_management::{
    execute_cleanup, get_cleanup_generation, get_customer_data_status,
    get_data_management_overview, preview_cleanup, toggle_customer_legal_hold,
    CleanupExecuteRequest, CleanupPreviewRequest, CONFIRMATION_PHRASE,
};
use hisab_desktop_lib::services::engine::{create_adjustment, post_sale, reverse_transaction};
use hisab_desktop_lib::services::expenses::create_expense;
use hisab_desktop_lib::services::health::count_balance_mismatches;
use hisab_desktop_lib::services::housekeeping::{clean_unnecessary_files, run_automatic_housekeeping};
use hisab_desktop_lib::services::ledger::{create_payment, list_payments_with_summary, list_sales_register};
use hisab_desktop_lib::state::AppState;
use rusqlite::{params, Connection};
use std::time::Instant;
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
    conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", []).unwrap();

    let (account_id, username): (String, String) = conn
        .query_row("SELECT id, username FROM auth_account LIMIT 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    let hash = hash_password("OwnerPin@2026").unwrap();
    conn.execute(
        "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
        params![&hash, &account_id],
    )
    .unwrap();
    let _sess = login(&conn, &username, "OwnerPin@2026".to_string()).unwrap();

    (dir, paths, conn, account_id)
}

#[test]
fn customer_and_supplier_ledger_resets_preserve_exact_finances_and_block_invalid_actions() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();

    // Create a customer & a supplier
    let cust = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Alpha Traders".into(),
            business_name: Some("Alpha".into()),
            phone: Some("9876543210".into()),
            address: Some("Delhi".into()),
            gst_number: None,
            opening_balance_paise: Some(0),
            opening_date: None,
            notes: None,
        },
    )
    .unwrap();
    let supp = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Beta Mills".into(),
            business_name: Some("Beta".into()),
            phone: Some("9876543211".into()),
            address: Some("Surat".into()),
            gst_number: None,
            opening_balance_paise: Some(0),
            opening_date: None,
            notes: None,
        },
    )
    .unwrap();
    let zero_party = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Settled Party".into(),
            business_name: None,
            phone: None,
            address: None,
            gst_number: None,
            opening_balance_paise: Some(0),
            opening_date: None,
            notes: None,
        },
    )
    .unwrap();

    // Post sales & payments for customer -> net balance = ₹25,000 (2_500_000 paise)
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Yarn Box".into(),
                unit: "Box".into(),
                qty_milli: 10_000,
                price_paise: 500_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "".into(),
                direct_cost_paise: Some(300_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 1_000_000,
            payment_method: Some("bank".into()),
            reference_no: "".into(),
            date: Some("2025-01-15".into()),
            notes: "Sale 1".into(),
            receipt_attachment_id: None,
            idempotency_key: "sale_alpha_001".into(),
        },
    )
    .unwrap();
    create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: cust.id.clone(),
            payment_type: "received".into(),
            amount_paise: 1_500_000,
            payment_method: "upi".into(),
            reference_no: "UTR1".into(),
            date: Some("2025-02-10".into()),
            notes: Some("Part payment".into()),
            receipt_attachment_id: None,
            idempotency_key: "pay_alpha_001".into(),
            allow_duplicate: false,
        },
    )
    .unwrap();

    // Supplier purchase -> net payable -₹12,000 (-1_200_000 paise)
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: supp.id.clone(),
            sale_type: "received".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Raw Cotton".into(),
                unit: "Kg".into(),
                qty_milli: 20_000,
                price_paise: 100_000,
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
            paid_amount_paise: 800_000,
            payment_method: Some("cash".into()),
            reference_no: "".into(),
            date: Some("2025-01-20".into()),
            notes: "Purchase 1".into(),
            receipt_attachment_id: None,
            idempotency_key: "purch_beta_001".into(),
        },
    )
    .unwrap();

    // Settled party: 1 sale + full payment -> ₹0.00
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: zero_party.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Sample".into(),
                unit: "Pcs".into(),
                qty_milli: 1_000,
                price_paise: 100_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "".into(),
                direct_cost_paise: Some(60_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 100_000,
            payment_method: Some("cash".into()),
            reference_no: "".into(),
            date: Some("2025-01-25".into()),
            notes: "".into(),
            receipt_attachment_id: None,
            idempotency_key: "sale_zero_001".into(),
        },
    )
    .unwrap();

    // Capture baseline financial truth
    let pnl_before = get_profit_and_loss(&conn, None, None).unwrap();
    let cf_before = get_cash_flow(&conn, None, None).unwrap();
    let dash_before = get_dashboard_stats(&conn, &DateRangeFilter::default()).unwrap();
    let tb_before = get_trial_balance(&conn, None).unwrap();
    assert!(tb_before.is_balanced);

    // Fresh zero reset must be BLOCKED for non-zero customer
    let bad_zero = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_FRESH_ZERO".into(),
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
    assert!(!bad_zero.can_execute);

    // Permanent delete must be BLOCKED for non-zero customer
    let bad_del = preview_cleanup(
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
    assert!(!bad_del.can_execute);

    // Legal hold blocks reset
    toggle_customer_legal_hold(&mut conn, &cust.id, true, "Audit review").unwrap();
    let held_prev = preview_cleanup(
        &conn,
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
    )
    .unwrap();
    assert!(!held_prev.can_execute);
    toggle_customer_legal_hold(&mut conn, &cust.id, false, "").unwrap();

    // Execute A: Reset Alpha Traders keeping ₹25,000 balance
    let p_alpha = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(cust.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: Some("Reset Alpha".into()),
        },
    )
    .unwrap();
    assert!(p_alpha.can_execute);
    assert_eq!(p_alpha.before_balance_paise, 2_500_000);
    assert_eq!(p_alpha.after_balance_paise, 2_500_000);

    // Wrong PIN must fail
    assert!(execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_alpha.preview_id.clone(),
            pin: "wrong".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .is_err());

    let res_alpha = execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_alpha.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    assert_eq!(res_alpha.deleted_transactions, 2);
    assert_eq!(res_alpha.after_balance_paise, 2_500_000);
    assert_eq!(res_alpha.balance_mismatches, 0);
    assert!(res_alpha.trial_balance_ok);

    // Verify Alpha customer has 0 SALE/PAYMENT rows, 1 OPENING_RECEIVABLE row, and exact ₹25,000 due
    let alpha_after = get_customer_by_id(&conn, &cust.id).unwrap();
    assert_eq!(alpha_after.current_due_paise, 2_500_000);
    let non_open_cnt: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions WHERE customer_id = ?1 AND category != 'OPENING'",
            [&cust.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(non_open_cnt, 0);

    // Execute A on Supplier Beta Mills keeping -₹12,000 payable
    let p_beta = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(supp.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    let res_beta = execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_beta.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    assert_eq!(res_beta.after_balance_paise, -1_200_000);

    // Execute D: Permanently delete Settled Party
    let p_zero = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "PERMANENT_DELETE_CUSTOMER".into(),
            customer_id: Some(zero_party.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    assert!(p_zero.can_execute);
    let res_zero = execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_zero.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    assert_eq!(res_zero.deleted_parties, 1);
    let all_parties = list_customers(&conn, &CustomerListFilter::default()).unwrap();
    assert!(!all_parties.data.iter().any(|c| c.id == zero_party.id));

    // Verify P&L, Cash Flow, Dashboard, Trial Balance, and Register totals are EXACT to ₹0.00!
    let pnl_after = get_profit_and_loss(&conn, None, None).unwrap();
    let cf_after = get_cash_flow(&conn, None, None).unwrap();
    let dash_after = get_dashboard_stats(&conn, &DateRangeFilter::default()).unwrap();
    let tb_after = get_trial_balance(&conn, None).unwrap();
    assert_eq!(pnl_after.sales_revenue_paise, pnl_before.sales_revenue_paise);
    assert_eq!(pnl_after.net_profit_paise, pnl_before.net_profit_paise);
    assert_eq!(cf_after.total_cash_in_paise, cf_before.total_cash_in_paise);
    assert_eq!(cf_after.total_cash_out_paise, cf_before.total_cash_out_paise);
    assert_eq!(dash_after.total_sales_sent_paise, dash_before.total_sales_sent_paise);
    assert_eq!(dash_after.total_receivables_paise, dash_before.total_receivables_paise);
    assert_eq!(dash_after.total_payables_paise, dash_before.total_payables_paise);
    assert_eq!(tb_after.total_debit_paise, tb_before.total_debit_paise);
    assert!(tb_after.is_balanced);
    assert_eq!(count_balance_mismatches(&conn).unwrap(), 0);

    // Verify Sales Register active + historical = original
    let sreg = list_sales_register(&conn, &TransactionFilter::default()).unwrap();
    assert_eq!(sreg.sent_total_paise, 0);
    assert_eq!(sreg.historical_sent_total_paise, 5_100_000);
    let preg = list_payments_with_summary(&conn, &TransactionFilter::default()).unwrap();
    assert_eq!(preg.summary.historical_receipts_paise, 2_600_000);
}

#[test]
fn financial_period_closing_stale_preview_gst_protection_and_backup_generation() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();

    // Mark business as GST registered -> 6-year GST invoice protection active
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'REGULAR_ITC', gst_number = '27AAAAA0000A1Z5' WHERE id = 1",
        [],
    )
    .unwrap();

    let cust = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "GST Client".into(),
            business_name: None,
            phone: None,
            address: None,
            gst_number: None,
            opening_balance_paise: Some(0),
            opening_date: None,
            notes: None,
        },
    )
    .unwrap();

    // Historical FY2024-25 non-GST sale + expense + GST invoice
    post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Item A".into(),
                unit: "Pcs".into(),
                qty_milli: 2_000,
                price_paise: 100_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "".into(),
                direct_cost_paise: Some(50_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 50_000,
            payment_method: Some("cash".into()),
            reference_no: "".into(),
            date: Some("2024-06-15".into()),
            notes: "".into(),
            receipt_attachment_id: None,
            idempotency_key: "fy24_sale_1".into(),
        },
    )
    .unwrap();

    let gst_sale = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "GST Item".into(),
                unit: "Pcs".into(),
                qty_milli: 1_000,
                price_paise: 200_000,
                discount_paise: 0,
                tax_bps: 1800,
                hsn_code: "5208".into(),
                direct_cost_paise: Some(120_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 18_000,
            sgst_paise: 18_000,
            igst_paise: 0,
            paid_amount_paise: 236_000,
            payment_method: Some("bank".into()),
            reference_no: "".into(),
            date: Some("2024-07-01".into()),
            notes: "".into(),
            receipt_attachment_id: None,
            idempotency_key: "fy24_gst_sale".into(),
        },
    )
    .unwrap();

    // Link a statutory GST invoice from 2024-07-01
    conn.execute(
        "INSERT INTO invoices (id, invoice_number, customer_id, linked_sale_tx_id, invoice_date, invoice_date_epoch_ms, is_gst_invoice, subtotal_paise, total_amount_paise, created_at)
         VALUES ('inv_gst_1', 'HSB-1', ?1, ?2, '2024-07-01', 1719815400000, 1, 200000, 236000, '2024-07-01T10:00:00Z')",
        params![cust.id, gst_sale.tx_id],
    )
    .unwrap();

    create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2024-08-05".into()),
            category: "Transport".into(),
            description: "Old freight".into(),
            amount_paise: 25_000,
            payment_method: "cash".into(),
            is_paid: true,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("fy24_exp_1".into()),
        },
    )
    .unwrap();

    // Create a pre-cleanup backup (generation 0)
    let pre_bkp = backup::create_backup(&conn, &paths, None, "before_fy_close").unwrap();
    assert_eq!(
        backup::read_backup_cleanup_generation(&std::path::PathBuf::from(&pre_bkp.path)).unwrap(),
        0
    );

    // Stale preview test: generate preview, then mutate DB, then verify execute fails
    let stale_prev = preview_cleanup(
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

    create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2024-08-06".into()),
            category: "Office Expenses".into(),
            description: "Extra expense after preview".into(),
            amount_paise: 10_000,
            payment_method: "cash".into(),
            is_paid: true,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("fy24_exp_2".into()),
        },
    )
    .unwrap();

    let stale_err = execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: stale_prev.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    );
    assert!(stale_err.is_err());

    let pnl_before = get_profit_and_loss(&conn, Some("2024-04-01"), Some("2025-03-31")).unwrap();
    let cf_before = get_cash_flow(&conn, Some("2024-04-01"), Some("2025-03-31")).unwrap();

    // Fresh preview & execute CLOSE_FINANCIAL_PERIOD
    let fresh_prev = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "CLOSE_FINANCIAL_PERIOD".into(),
            customer_id: None,
            cutoff_date: None,
            period_key: Some("FY2024-25".into()),
            period_label: Some("FY 2024-25".into()),
            start_date: Some("2024-04-01".into()),
            end_date: Some("2025-03-31".into()),
            notes: Some("Close FY 2024-25".into()),
        },
    )
    .unwrap();
    assert!(fresh_prev.can_execute);
    assert_eq!(fresh_prev.transactions_to_delete, 0); // retain the entire registered ledger within the window
    assert_eq!(fresh_prev.protected_tx_skipped, 2); // both sales require retention
    assert_eq!(fresh_prev.expenses_to_delete, 0);

    let res = execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: fresh_prev.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    assert_eq!(res.cleanup_generation, 1);
    assert_eq!(get_cleanup_generation(&conn), 1);

    // Custom date range P&L & Cash Flow remain identical to ₹0.00!
    let pnl_after = get_profit_and_loss(&conn, Some("2024-04-01"), Some("2025-03-31")).unwrap();
    let cf_after = get_cash_flow(&conn, Some("2024-04-01"), Some("2025-03-31")).unwrap();
    assert_eq!(pnl_after.sales_revenue_paise, pnl_before.sales_revenue_paise);
    assert_eq!(pnl_after.operating_expenses_paise, pnl_before.operating_expenses_paise);
    assert_eq!(pnl_after.net_profit_paise, pnl_before.net_profit_paise);
    assert_eq!(cf_after.net_cash_flow_paise, cf_before.net_cash_flow_paise);

    // Backdated writes inside closed FY2024-25 MUST be rejected
    assert!(post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Blocked".into(),
                unit: "Pcs".into(),
                qty_milli: 1_000,
                price_paise: 10_000,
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
            payment_method: None,
            reference_no: "".into(),
            date: Some("2024-10-01".into()),
            notes: "".into(),
            receipt_attachment_id: None,
            idempotency_key: "blocked_backdate_sale".into(),
        },
    )
    .is_err());

    assert!(reverse_transaction(
        &mut conn,
        ReverseTransactionInput {
            original_tx_id: gst_sale.tx_id.clone(),
            reason: "Try reversing closed period".into(),
            date: Some("2026-04-01".into()),
            idempotency_key: "blocked_rev_closed".into(),
        },
    )
    .is_err());

    // Current-date adjustment works!
    assert!(create_adjustment(
        &mut conn,
        CreateAdjustmentInput {
            customer_id: cust.id.clone(),
            direction: "receivable".into(),
            amount_paise: 5_000,
            date: Some("2026-04-02".into()),
            notes: "Post-close adjustment".into(),
            receipt_attachment_id: None,
            idempotency_key: "open_adj_1".into(),
        },
    )
    .is_ok());

    // Replace local backups with sanitized backup
    let san = backup::replace_local_backups_with_sanitized(&conn, &paths).unwrap();
    assert_eq!(san.cleanup_generation, 1);
    assert_eq!(san.removed_local_backups, 1);
    let backups = backup::list_backups(&paths, None).unwrap();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].backup_id, san.new_backup_id);

    // Verify customer data status reflects protected GST tx
    let st = get_customer_data_status(&conn, &cust.id).unwrap();
    assert_eq!(st.protected_gst_tx_count, 1);
    assert!(!st.can_permanent_delete);
}

#[test]
fn housekeeping_and_20_year_simulation_benchmark() {
    let (_dir, paths, mut conn, _account_id) = setup_isolated_db();

    // Seed 20 years of historical daily summaries (7,300 days) + 20 closed financial periods
    let tx = conn.transaction().unwrap();
    for day_idx in 0..7300i64 {
        let year = 2007 + (day_idx / 365);
        let doy = (day_idx % 365) as u32;
        let month = (doy / 30).min(11) + 1;
        let day = (doy % 28) + 1;
        let d = format!("{:04}-{:02}-{:02}", year, month, day);
        let sid = format!("hs_{day_idx}");
        let esid = format!("hes_{day_idx}");
        tx.execute(
            "INSERT OR IGNORE INTO historical_tx_daily_summaries (
                id, summary_date, summary_date_epoch_ms, payment_method,
                sales_sent_count, sales_sent_amount_paise, sales_sent_subtotal_paise,
                sales_sent_freight_paise, sales_sent_paid_paise, sales_sent_direct_cost_paise,
                costed_lines_count, uncosted_lines_count,
                products_received_count, products_received_amount_paise, products_received_paid_paise,
                payments_received_paise, payments_given_paise,
                adj_receivable_paise, adj_payable_paise,
                cgst_paise, sgst_paise, igst_paise, created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, 'bank',
                3, 1500000, 1400000, 100000, 1200000, 900000,
                3, 0,
                1, 500000, 400000,
                300000, 100000,
                0, 0, 0, 0, 0,
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'
             )",
            params![sid, d, 1_167_609_600_000i64 + day_idx * 86_400_000],
        )
        .unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO historical_expense_daily_summaries (
                id, summary_date, summary_date_epoch_ms, category,
                total_amount_paise, paid_amount_paise, expense_count, created_at, updated_at
             ) VALUES (?1, ?2, ?3, 'Transport', 120000, 120000, 2, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            params![esid, d, 1_167_609_600_000i64 + day_idx * 86_400_000],
        )
        .unwrap();
    }
    for y in 2007..2027 {
        tx.execute(
            "INSERT INTO closed_financial_periods (
                id, period_key, label, start_date, end_date, start_epoch_ms, end_exclusive_epoch_ms,
                closed_at, total_sales_paise, total_expenses_paise
             ) VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, '2026-01-01T00:00:00Z', 547500000, 43800000)",
            params![
                format!("cp_{y}"),
                format!("FY{y}-{}", (y + 1) % 100),
                format!("FY {y}-{}", (y + 1) % 100),
                format!("{y}-04-01"),
                format!("{}-03-31", y + 1),
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();

    // Benchmark 20-year query latencies
    let t0 = Instant::now();
    let overview = get_data_management_overview(&conn, &paths).unwrap();
    let overview_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let pnl = get_profit_and_loss(&conn, None, None).unwrap();
    let pnl_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    let cf = get_cash_flow(&conn, None, None).unwrap();
    let cf_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    let dash = get_dashboard_stats(&conn, &DateRangeFilter::default()).unwrap();
    let dash_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    let analysis = get_analysis(&conn, &DateRangeFilter::default()).unwrap();
    let analysis_ms = t4.elapsed().as_secs_f64() * 1000.0;

    // Test housekeeping on expired session + orphan attachment file
    conn.execute(
        "INSERT INTO auth_sessions (token_hash, account_id, created_at, expires_at, last_seen_at)
         VALUES ('expired_tok', ?1, '2020-01-01T00:00:00Z', '2020-01-02T00:00:00Z', '2020-01-01T00:00:00Z')",
        [&_account_id],
    )
    .unwrap();
    let hk = run_automatic_housekeeping(&conn, &paths).unwrap();
    assert!(hk.expired_sessions_deleted >= 1);
    let _clean = clean_unnecessary_files(&conn, &paths).unwrap();

    // Test AppState::optimize_database (VACUUM + WAL truncate)
    drop(conn);
    let state = AppState::initialize(_dir.path().to_path_buf()).unwrap();
    let opt = hisab_desktop_lib::services::housekeeping::optimize_database(&state).unwrap();

    println!(
        "BENCHMARK_20YR: db_bytes={} after_vacuum={} overview_ms={:.2} pnl_ms={:.2} cf_ms={:.2} dash_ms={:.2} analysis_ms={:.2} closed_periods={} hist_tx_days={} sales_paise={} net_cash_paise={}",
        overview.db_size_bytes,
        opt.after_db_bytes,
        overview_ms,
        pnl_ms,
        cf_ms,
        dash_ms,
        analysis_ms,
        overview.closed_periods.len(),
        overview.counts.historical_tx_summaries,
        pnl.sales_revenue_paise,
        cf.net_cash_flow_paise
    );
    assert!(dash.total_sales_sent_paise > 0);
    assert!(analysis.profit_and_loss.sales_revenue_paise > 0);
    assert!(overview_ms < 2000.0 && pnl_ms < 2000.0 && cf_ms < 2000.0);
}

#[test]
fn shared_receipt_survives_first_party_reset_and_is_removed_after_last_reference() {
    use base64::Engine as _;
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();
    let png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO5NMswAAAAASUVORK5CYII=").unwrap();
    let attachment = hisab_desktop_lib::storage::store_attachment_bytes(&conn, &paths, "shared.png", &png).unwrap();
    let relative: String = conn.query_row("SELECT relative_path FROM attachments WHERE id=?1", [&attachment.id], |r| r.get(0)).unwrap();
    let file = paths.attachments_dir.join(&relative);
    let original = std::fs::read(&file).unwrap();
    let mut parties = Vec::new();
    let mut ids = Vec::new();
    for name in ["Shared receipt A", "Shared receipt B"] {
        let party = create_customer(&mut conn, CreateCustomerInput {
            name: name.into(), phone: None, business_name: None, gst_number: None,
            address: None, notes: None, opening_balance_paise: Some(0), opening_date: None,
        }).unwrap();
        let mut party_ids = Vec::new();
        for kind in ["received", "paid"] {
            let (record, created) = create_payment(&mut conn, CreatePaymentInput {
                customer_id: party.id.clone(), payment_type: kind.into(), amount_paise: 1051,
                payment_method: "cash".into(), reference_no: "".into(), date: Some("2010-03-31".into()),
                notes: None, receipt_attachment_id: Some(attachment.id.clone()),
                idempotency_key: format!("shared-{}-{kind}",party.id), allow_duplicate: true,
            }).unwrap();
            assert!(created);party_ids.push(record.id);
        }
        parties.push(party.id);ids.push(party_ids);
    }
    let trial = get_trial_balance(&conn, None).unwrap();
    for (index, party) in parties.iter().enumerate() {
        let preview = preview_cleanup(&conn, CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_FRESH_ZERO".into(), customer_id: Some(party.clone()),
            cutoff_date: None, period_key: None, period_label: None, start_date: None, end_date: None, notes: None,
        }).unwrap();
        assert!(preview.can_execute,"{:?}",preview.blockers);
        assert_eq!(preview.transactions_to_delete,2);
        execute_cleanup(&mut conn,&paths,&account_id,CleanupExecuteRequest {
            preview_id: preview.preview_id, pin:"OwnerPin@2026".into(), confirmation_phrase:CONFIRMATION_PHRASE.into(),acknowledge_backup_copies:true,
        }).unwrap();
        for deleted in &ids[index] {
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM transactions WHERE id=?1",[deleted],|r| r.get::<_,i64>(0)).unwrap(),0);
        }
        assert_eq!(get_trial_balance(&conn,None).unwrap().total_debit_paise,trial.total_debit_paise);
        assert_eq!(get_trial_balance(&conn,None).unwrap().total_credit_paise,trial.total_credit_paise);
        if index == 0 {
            assert_eq!(std::fs::read(&file).unwrap(),original);
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM attachments WHERE id=?1",[&attachment.id],|r|r.get::<_,i64>(0)).unwrap(),1);
            for protected in &ids[1] {
                assert_eq!(conn.query_row("SELECT receipt_attachment_id FROM transactions WHERE id=?1",[protected],|r|r.get::<_,String>(0)).unwrap(),attachment.id);
            }
        } else {
            assert!(!file.exists());
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM attachments WHERE id=?1",[&attachment.id],|r|r.get::<_,i64>(0)).unwrap(),0);
        }
        hisab_desktop_lib::db::verify_db_integrity(&conn).unwrap();
        assert!(hisab_desktop_lib::db::verify_foreign_keys(&conn).unwrap());
    }
}
