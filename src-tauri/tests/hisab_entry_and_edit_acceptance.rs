use chrono::{Duration, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use hisab_desktop_lib::{
    auth::hash_password,
    backup,
    cloud::secrets::{MemorySecretStore, SecretStore},
    db::{run_migrations, verify_db_integrity, verify_foreign_keys, SCHEMA_VERSION},
    models::{
        CreateCustomerInput, CreatePaymentInput, EntryActivityFilter, GenerateLinkedInvoiceInput,
        PostSaleInput, ReverseTransactionInput, SaleItemInput, UpdatePaymentInput, UpdateSaleInput,
    },
    services::{
        accounting::{get_cash_flow, get_profit_and_loss, get_trial_balance},
        analytics::{get_dashboard_stats, get_sales_trends_as_of},
        customers::{create_customer, get_customer_detail},
        data_management::{
            execute_cleanup, expected_confirmation_phrase, preview_cleanup,
            toggle_customer_legal_hold, CleanupExecuteRequest, CleanupPreviewRequest,
        },
        engine::{post_sale, reverse_transaction, update_sale},
        exports::generate_linked_invoice_pdf,
        ledger::{
            attach_receipt_to_transaction, create_payment, get_entry_activity_as_of,
            purge_expired_entry_activity_at, update_payment,
        },
    },
    state::AppState,
    storage::store_attachment_bytes,
};
use rusqlite::params;
use std::sync::Arc;
use tempfile::TempDir;

fn setup_isolated() -> (TempDir, Arc<AppState>, String) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let state =
        Arc::new(AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets).unwrap());
    let account_id = state
        .with_conn(|conn| {
            let aid: String =
                conn.query_row("SELECT id FROM auth_account LIMIT 1", [], |r| r.get(0))?;
            let hash = hash_password("OwnerPin@2026")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
                params![&hash, &aid],
            )?;
            Ok(aid)
        })
        .unwrap();
    (dir, state, account_id)
}

fn make_sale(
    customer_id: &str,
    sale_type: &str,
    items: Vec<SaleItemInput>,
    transport_paise: i64,
    bill_discount_paise: i64,
    cgst_paise: i64,
    sgst_paise: i64,
    igst_paise: i64,
    paid_amount_paise: i64,
    date: &str,
    key: &str,
) -> PostSaleInput {
    PostSaleInput {
        customer_id: customer_id.into(),
        sale_type: sale_type.into(),
        items,
        transportation_cost_paise: transport_paise,
        bill_discount_paise,
        cgst_paise,
        sgst_paise,
        igst_paise,
        paid_amount_paise,
        payment_method: if paid_amount_paise > 0 {
            Some("cash".into())
        } else {
            None
        },
        reference_no: String::new(),
        date: Some(date.into()),
        receipt_attachment_id: None,
        idempotency_key: format!("entry-test-{key}"),
        notes: format!("Sale note {key}"),
    }
}

#[test]
fn entry_v13_to_v14_migration_zero_fabricated_entries_and_financial_parity() {
    let (_dir, state, _) = setup_isolated();

    state
        .with_conn(|conn| {
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Migration Alpha".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(25_000),
                    opening_date: Some("2026-04-01".into()),
                },
            )?;
            post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Pump Set".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(70_000),
                    }],
                    5_000,
                    0,
                    18_000,
                    18_000,
                    0,
                    0,
                    "2026-12-01",
                    "mig-s1",
                ),
            )?;
            create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 100_000,
                    reference_no: "UTR-MIG-1".into(),
                    date: Some("2026-12-02".into()),
                    notes: Some("Pre-v14 payment".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-mig-p1".into(),
                    allow_duplicate: false,
                },
            )?;

            let pre_pnl = get_profit_and_loss(conn, None, None)?;
            let pre_cf = get_cash_flow(conn, None, None)?;
            let pre_tb = get_trial_balance(conn, None)?;
            let pre_dash = get_dashboard_stats(conn, &Default::default())?;
            let pre_cust = get_customer_detail(conn, &cust.id)?;

            // Simulate upgrading from Schema v13 where entry_activity_log did not exist
            conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))?;
            conn.execute_batch(
                "DROP TABLE IF EXISTS entry_activity_log;
                 DROP TRIGGER payment_rollup_insert;
             DROP TRIGGER payment_rollup_delete;
             DROP TRIGGER payment_rollup_update;
             DROP TABLE payment_daily_rollups;
             DELETE FROM schema_migrations WHERE version >= 14;",
            )?;
            let ver = run_migrations(conn, &state.paths.db_path, &state.paths.backups_dir)?;
            assert_eq!(ver, SCHEMA_VERSION);
            assert!(SCHEMA_VERSION >= 14);

            // Must NEVER fabricate entry timestamps for pre-existing historical transactions
            let entry_cnt: i64 =
                conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get(0))?;
            assert_eq!(entry_cnt, 0);

            let post_pnl = get_profit_and_loss(conn, None, None)?;
            let post_cf = get_cash_flow(conn, None, None)?;
            let post_tb = get_trial_balance(conn, None)?;
            let post_dash = get_dashboard_stats(conn, &Default::default())?;
            let post_cust = get_customer_detail(conn, &cust.id)?;

            assert_eq!(post_pnl.sales_revenue_paise, pre_pnl.sales_revenue_paise);
            assert_eq!(post_pnl.net_profit_paise, pre_pnl.net_profit_paise);
            assert_eq!(post_cf.net_cash_flow_paise, pre_cf.net_cash_flow_paise);
            assert_eq!(post_tb.total_debit_paise, pre_tb.total_debit_paise);
            assert_eq!(post_tb.total_credit_paise, pre_tb.total_credit_paise);
            assert_eq!(
                post_dash.total_receivables_paise,
                pre_dash.total_receivables_paise
            );
            assert_eq!(
                post_cust.financials.current_balance_paise,
                pre_cust.financials.current_balance_paise
            );
            verify_db_integrity(conn)?;
            assert!(verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();
}

#[test]
fn entry_chronology_backdates_same_second_7day_expiration_and_restore() {
    let (_dir, state, _) = setup_isolated();
    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();
    let d_t0 = today_ist.format("%Y-%m-%d").to_string();
    let d_t1 = (today_ist - Duration::days(1)).format("%Y-%m-%d").to_string();
    let d_t6 = (today_ist - Duration::days(6)).format("%Y-%m-%d").to_string();
    let d_t7 = (today_ist - Duration::days(7)).format("%Y-%m-%d").to_string();
    let d_t8 = (today_ist - Duration::days(8)).format("%Y-%m-%d").to_string();

    let (backup_folder, tx_expired_id, tx_same_sec_a, tx_same_sec_b) = state
        .with_conn(|conn| {
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Entry Flow Party".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;

            // Backdated 01-11 sale entered on today, plus inline paid sale & normal sales
            let s_old = post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Expired Entry Metadata Sale".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 25_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(15_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    "2026-11-01",
                    "exp-t8",
                ),
            )?;
            let att = store_attachment_bytes(conn, &state.paths, "bill.pdf", b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n")?;
            attach_receipt_to_transaction(conn, &s_old.tx_id, &att.id)?;

            let s_t7 = post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Boundary Day 7 Sale".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 30_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(15_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    &d_t7,
                    "exp-t7",
                ),
            )?;

            let s_t6 = post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Oldest Retained Day 6".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 40_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(20_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    10_000, // inline cash receipt
                    &d_t6,
                    "keep-t6",
                ),
            )?;

            let (p_t1, _) = create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    payment_type: "paid".into(),
                    payment_method: "bank".into(),
                    amount_paise: 15_000,
                    reference_no: "UTR-T1".into(),
                    date: Some(d_t1.clone()),
                    notes: Some("Yesterday payout".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-keep-t1".into(),
                    allow_duplicate: false,
                },
            )?;

            // Two rapid entries created in the exact same IST second on today, with backdated tx_date
            let s_a = post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Same-Second First".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(25_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    "2026-12-08",
                    "same-sec-a",
                ),
            )?;
            let (p_b, _) = create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 20_000,
                    reference_no: "UTR-SAME-SEC".into(),
                    date: Some("2026-12-08".into()),
                    notes: Some("Same-second second".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-same-sec-b".into(),
                    allow_duplicate: false,
                },
            )?;

            // Assign exact target IST dates and identical timestamp on the two rapid entries
            let same_ts = format!("{d_t0}T23:30:00+05:30");
            conn.execute(
                "UPDATE entry_activity_log SET entry_date_ist = ?1, entered_at = ?2 WHERE tx_id = ?3",
                params![d_t8, format!("{d_t8}T10:00:00+05:30"), s_old.tx_id],
            )?;
            conn.execute(
                "UPDATE entry_activity_log SET entry_date_ist = ?1, entered_at = ?2 WHERE tx_id = ?3",
                params![d_t7, format!("{d_t7}T10:00:00+05:30"), s_t7.tx_id],
            )?;
            conn.execute(
                "UPDATE entry_activity_log SET entry_date_ist = ?1, entered_at = ?2 WHERE tx_id = ?3",
                params![d_t6, format!("{d_t6}T10:00:00+05:30"), s_t6.tx_id],
            )?;
            conn.execute(
                "UPDATE entry_activity_log SET entry_date_ist = ?1, entered_at = ?2 WHERE tx_id = ?3",
                params![d_t1, format!("{d_t1}T15:00:00+05:30"), p_t1.id],
            )?;
            conn.execute(
                "UPDATE entry_activity_log SET entry_date_ist = ?1, entered_at = ?2 WHERE tx_id IN (?3, ?4)",
                params![d_t0, same_ts, s_a.tx_id, p_b.id],
            )?;

            // Day view on today triggers automatic 7-day purge for T-8 and T-7 ONLY
            let day_today = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("day".into()),
                    date_ist: Some(d_t0.clone()),
                    sort_dir: Some("desc".into()),
                    limit: Some(1), // test period summary is computed across ALL day rows, not just limit=1
                    ..Default::default()
                },
                today_ist,
            )?;
            assert_eq!(day_today.available_days.len(), 7);
            assert_eq!(day_today.total, 2);
            assert_eq!(day_today.summary.product_sent_paise, 50_000);
            assert_eq!(day_today.summary.payment_received_paise, 20_000);
            // Desc puts p_b before s_a even though entered_at timestamp is identical
            assert_eq!(day_today.data.len(), 1);
            assert_eq!(day_today.data[0].tx.id, p_b.id);
            assert_eq!(day_today.data[0].tx.tx_date, "2026-12-08");
            assert!(day_today.has_more);

            // Oldest-first puts s_a first
            let day_asc = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("day".into()),
                    date_ist: Some(d_t0.clone()),
                    sort_dir: Some("asc".into()),
                    ..Default::default()
                },
                today_ist,
            )?;
            assert_eq!(day_asc.data[0].tx.id, s_a.tx_id);
            assert_eq!(day_asc.data[1].tx.id, p_b.id);

            // Week view spans T-6 .. T0 cleanly, including inline payment 10_000 without double-counting
            let week = get_entry_activity_as_of(
                conn,
                &EntryActivityFilter {
                    mode: Some("week".into()),
                    ..Default::default()
                },
                today_ist,
            )?;
            assert_eq!(week.total, 4);
            assert_eq!(week.summary.product_sent_paise, 90_000); // s_t6 (40k) + s_a (50k)
            assert_eq!(week.summary.payment_received_paise, 30_000); // inline 10k + p_b 20k
            assert_eq!(week.summary.payment_given_paise, 15_000);

            // CRITICAL: Expired rows T-8 and T-7 were deleted from entry_activity_log ONLY;
            // original transactions, attachments & GL remain 100% preserved
            let remaining_log: i64 =
                conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get(0))?;
            assert_eq!(remaining_log, 4);
            let tx_still_exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1 AND receipt_attachment_id IS NOT NULL)",
                [&s_old.tx_id],
                |r| r.get(0),
            )?;
            assert!(tx_still_exists);
            let je_still_exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM journal_entries WHERE source_id = ?1)",
                [&s_old.tx_id],
                |r| r.get(0),
            )?;
            assert!(je_still_exists);

            // Re-insert an old metadata row right before backup to simulate restoring stale backup after offline period
            conn.execute(
                "INSERT INTO entry_activity_log (tx_id, entry_date_ist, entered_at) VALUES (?1, ?2, ?3)",
                params![s_old.tx_id, d_t8, format!("{d_t8}T10:00:00+05:30")],
            )?;
            let bkp = backup::create_backup(conn, &state.paths, None, "entry_stale_test")?;
            Ok((bkp.path, s_old.tx_id, s_a.tx_id, p_b.id))
        })
        .unwrap();

    // Restore backup into fresh isolated instance and verify startup auto-purges restored expired metadata
    let (restore_dir, restored_state, _) = setup_isolated();
    let restore_paths = restored_state.paths.clone();
    drop(restored_state);
    backup::validate_and_restore_backup(&restore_paths, std::path::Path::new(&backup_folder))
        .unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let reopened =
        AppState::initialize_with_secrets(restore_dir.path().to_path_buf(), secrets).unwrap();

    reopened
        .with_conn(|conn| {
            let expired_gone: bool = conn.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM entry_activity_log WHERE tx_id = ?1)",
                [&tx_expired_id],
                |r| r.get(0),
            )?;
            assert!(expired_gone, "Startup after restore must purge expired entry metadata");
            let active_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get(0))?;
            assert_eq!(active_count, 4);

            // Midnight / extended offline rollover (simulate 5 days later -> T+5):
            // T-6 and T-1 relative to today are now 11d and 6d old -> T-6 expires, T-1 & today stay
            let future = today_ist + Duration::days(5);
            let pruned = purge_expired_entry_activity_at(conn, future)?;
            assert_eq!(pruned, 1);
            let after_rollover: i64 =
                conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get(0))?;
            assert_eq!(after_rollover, 3);
            let rapid_still_present: i64 = conn.query_row(
                "SELECT COUNT(*) FROM entry_activity_log WHERE tx_id IN (?1, ?2)",
                params![tx_same_sec_a, tx_same_sec_b],
                |r| r.get(0),
            )?;
            assert_eq!(rapid_still_present, 2);
            verify_db_integrity(conn)?;
            assert!(verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();
}

#[test]
fn safe_transaction_editing_full_accounting_parity_and_safeguards() {
    // DB A: create A -> edit multi-product + customer + date + repeat edit + payment edit
    let (_dir_a, state_a, account_id) = setup_isolated();
    // DB B: clean ground-truth reference where final values are posted directly from scratch
    let (_dir_b, state_b, _) = setup_isolated();

    let (cust_a_due, cust_b_due, sale_id, pay_id) = state_a
        .with_conn(|conn| {
            let ca = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Customer A".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;
            let cb = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Customer B".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;

            // Initial Sale on 2026-12-08 for Customer A (with inline paid 20_000 for legacy inline test on separate sale too)
            let s1 = post_sale(
                conn,
                make_sale(
                    &ca.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Initial Item".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(30_000),
                    }],
                    5_000,
                    0,
                    9_000,
                    9_000,
                    0,
                    0,
                    "2026-12-08",
                    "edit-s1",
                ),
            )?;
            let (orig_seq, orig_entered): (i64, String) = conn.query_row(
                "SELECT entry_seq, entered_at FROM entry_activity_log WHERE tx_id = ?1",
                [&s1.tx_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            // Initial Payment on 2026-12-08 for Customer A
            let (p1, _) = create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: ca.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 30_000,
                    reference_no: "UTR-P1".into(),
                    date: Some("2026-12-08".into()),
                    notes: Some("Orig payment".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-edit-p1".into(),
                    allow_duplicate: false,
                },
            )?;

            // Edit 1 (Customer A -> Customer B, single -> 2 products, change date 12-08 -> 12-09, transport, bill discount, GST, COGS)
            let att_new = store_attachment_bytes(conn, &state_a.paths, "edited.pdf", b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n")?;
            update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s1.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: cb.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: None,
                            name: "Temp Fan".into(),
                            unit: "Pcs".into(),
                            qty_milli: 3_000,
                            price_paise: 40_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: String::new(),
                            direct_cost_paise: Some(25_000),
                        },
                    ],
                    transportation_cost_paise: 1_000,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 10_000,
                    reference_no: String::new(),
                    date: Some("2026-12-09".into()),
                    receipt_attachment_id: Some(att_new.id.clone()),
                    notes: "Intermediate edit".into(),
                },
            )?;

            // Edit 2 (Repeated edit on same tx -> final state: 2 products, date 2026-12-10, CGST+SGST, line+bill discount, freight)
            update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s1.tx_id.clone(),
                    expected_revision: 2,
                    customer_id: cb.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: None,
                            name: "Ceiling Fan".into(),
                            unit: "Pcs".into(),
                            qty_milli: 4_000,     // 4 x 550 = 2,200.00 (220,000)
                            price_paise: 55_000,
                            discount_paise: 5_000, // -50.00 => 215,000
                            tax_bps: 0,
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(40_000), // cost = 160,000
                        },
                        SaleItemInput {
                            product_id: None,
                            name: "Wall Switch".into(),
                            unit: "Box".into(),
                            qty_milli: 2_000,     // 2 x 200 = 400.00 (40,000)
                            price_paise: 20_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "8536".into(),
                            direct_cost_paise: Some(12_000), // cost = 24,000
                        },
                    ],
                    transportation_cost_paise: 10_000, // +100.00
                    bill_discount_paise: 15_000,       // -150.00 => net_subtotal = 215,000 + 40,000 - 15,000 = 240,000
                    cgst_paise: 15_000,
                    sgst_paise: 15_000,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: Some(att_new.id.clone()),
                    notes: "Final edited sale".into(),
                },
            )?;

            // Verify entry_seq and entered_at remained IDENTICAL, zero duplicate transactions created
            let (after_seq, after_entered): (i64, String) = conn.query_row(
                "SELECT entry_seq, entered_at FROM entry_activity_log WHERE tx_id = ?1",
                [&s1.tx_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert_eq!(after_seq, orig_seq);
            assert_eq!(after_entered, orig_entered);
            let active_tx_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM transactions WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(active_tx_cnt, 2);

            // Edit Payment (same UTR "UTR-P1", change method -> upi, date -> 2026-12-10, amount -> 50,000) without duplicate block
            update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: p1.id.clone(),
                    expected_revision: 1,
                    customer_id: cb.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 50_000,
                    reference_no: "UTR-P1".into(),
                    date: Some("2026-12-10".into()),
                    notes: Some("Final edited payment".into()),
                    receipt_attachment_id: None,
                    allow_duplicate: false,
                },
            )?;

            // Verify audit_log contains before/after snapshots
            let audit_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_log WHERE action = 'TX_EDITED' AND entity_id IN (?1, ?2)",
                params![s1.tx_id, p1.id],
                |r| r.get(0),
            )?;
            assert_eq!(audit_cnt, 3); // 2 sale edits + 1 payment edit

            // Legacy inline paid_amount preservation + rollback when total < inline paid
            let s_inline = post_sale(
                conn,
                make_sale(
                    &ca.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Inline Item".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(60_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    40_000, // 400 paid inline
                    "2026-12-10",
                    "inline-1",
                ),
            )?;
            // Reject reduction below inline paid 40_000 & confirm rollback
            let bad_inline = update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s_inline.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: ca.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Bad Tiny".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 20_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(10_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: String::new(),
                },
            );
            assert!(bad_inline.is_err());
            // Valid edit on s_inline preserves paid_amount_paise = 40_000
            update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s_inline.tx_id.clone(),
                    expected_revision: 1,
                    customer_id: ca.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Inline Item".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 60_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(35_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: "Edited inline".into(),
                },
            )?;
            let inline_paid: i64 = conn.query_row(
                "SELECT paid_amount_paise FROM transactions WHERE id = ?1",
                [&s_inline.tx_id],
                |r| r.get(0),
            )?;
            assert_eq!(inline_paid, 40_000);

            // Duplicate payment guard against ANOTHER payment (with rollback)
            let (p2, _) = create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cb.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 10_000,
                    reference_no: "UTR-OTHER".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-edit-p2".into(),
                    allow_duplicate: false,
                },
            )?;
            let dup_err = update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: p2.id.clone(),
                    expected_revision: 1,
                    customer_id: cb.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 10_000,
                    reference_no: "UTR-P1".into(), // collides with p1!
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: false,
                },
            );
            assert!(dup_err.is_err());

            // Invoice-linked sale guard
            generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: Some("INV-LOCK-01".into()),
                    sale_transaction_id: s_inline.tx_id.clone(),
                    is_gst_invoice: false,
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            )?;
            let inv_err = update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s_inline.tx_id.clone(),
                    expected_revision: 2,
                    customer_id: ca.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Should fail".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(50_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    reference_no: String::new(),
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: String::new(),
                },
            );
            assert!(inv_err.is_err());

            // Closed financial period guard
            conn.execute(
                "INSERT INTO closed_financial_periods (
                    id, period_key, label, start_date, end_date, start_epoch_ms, end_exclusive_epoch_ms,
                    closed_at, total_sales_paise, total_expenses_paise
                 ) VALUES ('cp_25', 'FY25-26', 'FY 2025-26', '2025-04-01', '2026-03-31', 0, 0, '2026-04-01T00:00:00Z', 0, 0)",
                [],
            )?;
            let closed_err = update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: p2.id.clone(),
                    expected_revision: 1,
                    customer_id: cb.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 10_000,
                    reference_no: "UTR-OTHER".into(),
                    date: Some("2025-06-15".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: true,
                },
            );
            assert!(closed_err.is_err());

            // Legal hold guard
            toggle_customer_legal_hold(conn, &ca.id, true, "Audit hold")?;
            let hold_err = update_sale(
                conn,
                UpdateSaleInput {
                    tx_id: s1.tx_id.clone(),
                    expected_revision: 3,
                    customer_id: ca.id.clone(), // target under legal hold
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Blocked".into(),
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
                    date: Some("2026-12-10".into()),
                    receipt_attachment_id: None,
                    notes: String::new(),
                },
            );
            assert!(hold_err.is_err());
            toggle_customer_legal_hold(conn, &ca.id, false, "")?;

            // Invalid attachment ID triggers full rollback
            let bad_att = update_payment(
                conn,
                UpdatePaymentInput {
                    tx_id: p2.id.clone(),
                    expected_revision: 1,
                    customer_id: cb.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 99_999,
                    reference_no: "UTR-ROLLBACK".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: Some("missing-attachment-id".into()),
                    allow_duplicate: true,
                },
            );
            assert!(bad_att.is_err());

            // Reverse p2 cleanly so A & B comparison matches clean state (s1 + p1 + s_inline + p2? Keep p2 for full comparison!)
            let det_a = get_customer_detail(conn, &ca.id)?;
            let det_b = get_customer_detail(conn, &cb.id)?;
            Ok((
                det_a.financials.current_balance_paise,
                det_b.financials.current_balance_paise,
                s1.tx_id,
                p1.id,
            ))
        })
        .unwrap();

    // Populate Reference DB B cleanly from scratch with exact final states of s1, p1, s_inline, p2
    state_b
        .with_conn(|conn_b| {
            let ca_b = create_customer(
                conn_b,
                CreateCustomerInput {
                    name: "Customer A".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;
            let cb_b = create_customer(
                conn_b,
                CreateCustomerInput {
                    name: "Customer B".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;
            post_sale(
                conn_b,
                make_sale(
                    &cb_b.id,
                    "sent",
                    vec![
                        SaleItemInput {
                            product_id: None,
                            name: "Ceiling Fan".into(),
                            unit: "Pcs".into(),
                            qty_milli: 4_000,
                            price_paise: 55_000,
                            discount_paise: 5_000,
                            tax_bps: 0,
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(40_000),
                        },
                        SaleItemInput {
                            product_id: None,
                            name: "Wall Switch".into(),
                            unit: "Box".into(),
                            qty_milli: 2_000,
                            price_paise: 20_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "8536".into(),
                            direct_cost_paise: Some(12_000),
                        },
                    ],
                    10_000,
                    15_000,
                    15_000,
                    15_000,
                    0,
                    0,
                    "2026-12-10",
                    "ref-s1",
                ),
            )?;
            create_payment(
                conn_b,
                CreatePaymentInput {
                    customer_id: cb_b.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 50_000,
                    reference_no: "UTR-P1".into(),
                    date: Some("2026-12-10".into()),
                    notes: Some("Final edited payment".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-ref-p1".into(),
                    allow_duplicate: false,
                },
            )?;
            post_sale(
                conn_b,
                make_sale(
                    &ca_b.id,
                    "sent",
                    vec![SaleItemInput {
                        product_id: None,
                        name: "Inline Item".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 60_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(35_000),
                    }],
                    0,
                    0,
                    0,
                    0,
                    0,
                    40_000,
                    "2026-12-10",
                    "ref-inline",
                ),
            )?;
            create_payment(
                conn_b,
                CreatePaymentInput {
                    customer_id: cb_b.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 10_000,
                    reference_no: "UTR-OTHER".into(),
                    date: Some("2026-12-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "entry-test-ref-p2".into(),
                    allow_duplicate: false,
                },
            )?;

            let ref_a = get_customer_detail(conn_b, &ca_b.id)?;
            let ref_b = get_customer_detail(conn_b, &cb_b.id)?;
            assert_eq!(cust_a_due, ref_a.financials.current_balance_paise);
            assert_eq!(cust_b_due, ref_b.financials.current_balance_paise);

            let ref_pnl = get_profit_and_loss(conn_b, None, None)?;
            let ref_cf = get_cash_flow(conn_b, None, None)?;
            let ref_tb = get_trial_balance(conn_b, None)?;
            let ref_dash = get_dashboard_stats(conn_b, &Default::default())?;
            let ref_trends = get_sales_trends_as_of(
                conn_b,
                "daily",
                NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
            )?;

            state_a.with_conn(|conn_a| {
                let a_pnl = get_profit_and_loss(conn_a, None, None)?;
                let a_cf = get_cash_flow(conn_a, None, None)?;
                let a_tb = get_trial_balance(conn_a, None)?;
                let a_dash = get_dashboard_stats(conn_a, &Default::default())?;
                let a_trends = get_sales_trends_as_of(
                    conn_a,
                    "daily",
                    NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                )?;
                let a_tb_08 = get_trial_balance(conn_a, Some("2026-12-08"))?;
                assert!(a_tb.is_balanced);
                assert!(a_tb_08.is_balanced);
                assert_eq!(a_tb_08.total_debit_paise, 0);

                // Net account positions on Trial Balance must match 100%
                for (ra, rb) in a_tb.rows.iter().zip(ref_tb.rows.iter()) {
                    assert_eq!(ra.net_debit_paise, rb.net_debit_paise, "Mismatch debit on {}", ra.code);
                    assert_eq!(ra.net_credit_paise, rb.net_credit_paise, "Mismatch credit on {}", ra.code);
                }

                assert_eq!(a_pnl.sales_revenue_paise, ref_pnl.sales_revenue_paise);
                assert_eq!(a_pnl.freight_recovered_paise, ref_pnl.freight_recovered_paise);
                assert_eq!(a_pnl.recorded_direct_cost_paise, ref_pnl.recorded_direct_cost_paise);
                assert_eq!(a_pnl.gross_profit_paise, ref_pnl.gross_profit_paise);
                assert_eq!(a_pnl.net_profit_paise, ref_pnl.net_profit_paise);
                assert_eq!(a_cf.net_cash_flow_paise, ref_cf.net_cash_flow_paise);
                assert_eq!(a_dash.total_sales_sent_paise, ref_dash.total_sales_sent_paise);
                assert_eq!(a_dash.total_receivables_paise, ref_dash.total_receivables_paise);
                assert_eq!(a_trends.total_net_sales_paise, ref_trends.total_net_sales_paise);
                // 2026-12-08 & 2026-12-09 must be 0 on DB A after date moved to 2026-12-10
                assert_eq!(a_trends.buckets[4].net_sales_paise, 0);
                assert_eq!(a_trends.buckets[5].net_sales_paise, 0);
                assert_eq!(a_trends.buckets[6].net_sales_paise, 360_000); // 240k + 120k

                // Subsequent reversal of the edited Sale & edited Payment works cleanly
                reverse_transaction(
                    conn_a,
                    ReverseTransactionInput {
                        original_tx_id: sale_id.clone(),
                        reason: "Post-edit reversal check".into(),
                        date: Some("2026-12-10".into()),
                        idempotency_key: "rev-after-edit-s1".into(),
                    },
                )?;
                reverse_transaction(
                    conn_a,
                    ReverseTransactionInput {
                        original_tx_id: pay_id.clone(),
                        reason: "Post-edit pay reversal".into(),
                        date: Some("2026-12-10".into()),
                        idempotency_key: "rev-after-edit-p1".into(),
                    },
                )?;

                // Also test Carry Forward Balance & historical deletion compatibility on Customer B
                let prev = preview_cleanup(
                    conn_a,
                    CleanupPreviewRequest {
                        operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                        customer_id: conn_a.query_row("SELECT id FROM customers WHERE name = 'Customer B'", [], |r| r.get(0)).ok(),
                        cutoff_date: None,
                        period_key: None,
                        period_label: None,
                        start_date: None,
                        end_date: None,
                        notes: None,
                    },
                )?;
                execute_cleanup(
                    conn_a,
                    &state_a.paths,
                    &account_id,
                    CleanupExecuteRequest {
                        preview_id: prev.preview_id,
                        pin: "OwnerPin@2026".into(),
                        confirmation_phrase: expected_confirmation_phrase("RESET_CUSTOMER_WITH_BALANCE").into(),
                        acknowledge_backup_copies: true,
                    },
                )?;

                let post_cleanup_tb = get_trial_balance(conn_a, None)?;
                assert!(post_cleanup_tb.is_balanced);
                verify_db_integrity(conn_a)?;
                assert!(verify_foreign_keys(conn_a)?);
                Ok(())
            })
        })
        .unwrap();
}

#[test]
fn entry_benchmark_100_1k_10k_per_day_storage_and_latency() {
    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();

    for entries_per_day in [100i64, 1_000, 10_000] {
        let dir = TempDir::new().unwrap();
        let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let state =
            Arc::new(AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets).unwrap());

        state
            .with_conn(|conn| {
                let cust = create_customer(
                    conn,
                    CreateCustomerInput {
                        name: "Bench Party".into(),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(0),
                        opening_date: None,
                    },
                )?;

                // Simulate 7 days x entries_per_day + 5,000 old historical transactions (20yr history outside entry log)
                let total_rows = entries_per_day * 7;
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
                            created_at, updated_at
                        ) VALUES (
                            ?1, ?2, ?3, 1765391400000,
                            'SALE', 'sent', 10000, 0,
                            0, 0, 0,
                            0, 0, 0, 10000,
                            NULL, '', '', NULL,
                            ?4, 'SALE', NULL, 0, NULL,
                            5000, 5000, 'COSTED',
                            ?5, ?5
                        )",
                    )?;
                    let mut st_item = tx.prepare_cached(
                        "INSERT INTO transaction_items (
                            transaction_id, line_order, product_id, name, unit,
                            qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
                        ) VALUES (?1, 0, NULL, 'Bench Item', 'Pcs', 1000, 10000, 0, 0, '', 5000)",
                    )?;
                    let mut st_entry = tx.prepare_cached(
                        "INSERT INTO entry_activity_log (tx_id, entry_date_ist, entered_at)
                         VALUES (?1, ?2, ?3)",
                    )?;

                    // 5,000 older transactions NOT in entry_activity_log (testing 20-yr DB scale isolation)
                    for h in 0..5_000i64 {
                        let hid = format!("hist-{h}");
                        st_tx.execute(params![
                            hid,
                            cust.id,
                            "2010-05-01",
                            format!("hk-{h}"),
                            "2010-05-01T10:00:00+05:30"
                        ])?;
                    }

                    for d in 0..7i64 {
                        let dt = (today_ist - Duration::days(d)).format("%Y-%m-%d").to_string();
                        let ts = format!("{dt}T11:30:00+05:30");
                        for i in 0..entries_per_day {
                            let tid = format!("b-{d}-{i}");
                            st_tx.execute(params![
                                tid,
                                cust.id,
                                dt,
                                format!("bk-{d}-{i}"),
                                ts
                            ])?;
                            st_item.execute([&tid])?;
                            st_entry.execute(params![tid, dt, ts])?;
                        }
                    }
                }
                tx.commit()?;

                let entry_table_bytes: i64 = conn.query_row(
                    "SELECT COALESCE(SUM(pgsize), 0) FROM dbstat
                     WHERE name IN ('entry_activity_log', 'idx_entry_activity_date_seq')
                        OR name LIKE 'sqlite_autoindex_entry_activity_log%'",
                    [],
                    |r| r.get(0),
                )?;

                let plan_day: String = conn.query_row(
                    "EXPLAIN QUERY PLAN
                     SELECT t.id FROM entry_activity_log e
                     JOIN transactions t ON t.id = e.tx_id
                     WHERE e.entry_date_ist >= ?1 AND e.entry_date_ist <= ?1
                       AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
                     ORDER BY e.entry_seq DESC LIMIT 200",
                    [today_ist.format("%Y-%m-%d").to_string()],
                    |r| r.get(3),
                )?;

                let res_day = get_entry_activity_as_of(
                    conn,
                    &EntryActivityFilter {
                        mode: Some("day".into()),
                        limit: Some(200),
                        ..Default::default()
                    },
                    today_ist,
                )?;
                let res_week = get_entry_activity_as_of(
                    conn,
                    &EntryActivityFilter {
                        mode: Some("week".into()),
                        limit: Some(200),
                        ..Default::default()
                    },
                    today_ist,
                )?;

                eprintln!(
                    "BENCHMARK entries/day={entries_per_day} (7d_rows={total_rows}): \
                     entry_log+indexes_bytes={entry_table_bytes}, \
                     day_us={}, week_us={}, plan='{plan_day}'",
                    res_day.query_elapsed_us, res_week.query_elapsed_us
                );

                assert_eq!(res_day.total, entries_per_day);
                assert_eq!(res_week.total, total_rows);
                assert!(plan_day.contains("idx_entry_activity_date_seq"));
                Ok(())
            })
            .unwrap();
    }
}
