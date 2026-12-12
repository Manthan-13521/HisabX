use chrono::{Duration, NaiveDate};
use hisab_desktop_lib::{
    auth::hash_password,
    backup,
    cloud::secrets::{MemorySecretStore, SecretStore},
    db::{run_migrations, verify_db_integrity, verify_foreign_keys, SCHEMA_VERSION},
    models::{CreateCustomerInput, CreatePaymentInput, PostSaleInput, SaleItemInput},
    services::{
        accounting::{get_cash_flow, get_profit_and_loss, get_trial_balance},
        analytics::{get_analysis, get_dashboard_stats, get_sales_trends_as_of},
        customers::{create_customer, get_customer_detail},
        data_management::{
            execute_cleanup, expected_confirmation_phrase, preview_cleanup,
            CleanupExecuteRequest, CleanupPreviewRequest,
        },
        engine::{post_sale, reverse_transaction},
        ledger::create_payment,
    },
    state::AppState,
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
    qty_milli: i64,
    price_paise: i64,
    discount_paise: i64,
    freight_paise: i64,
    igst_paise: i64,
    date: &str,
    key: &str,
) -> PostSaleInput {
    PostSaleInput {
        customer_id: customer_id.into(),
        sale_type: sale_type.into(),
        transportation_cost_paise: freight_paise,
        bill_discount_paise: discount_paise,
        cgst_paise: 0,
        sgst_paise: 0,
        igst_paise,
        paid_amount_paise: 0,
        payment_method: None,
        reference_no: "".into(),
        date: Some(date.into()),
        receipt_attachment_id: None,
        idempotency_key: format!("sales-trends-key-{key}"),
        notes: "".into(),
        items: vec![SaleItemInput {
            product_id: None,
            name: "Fan Unit".into(),
            unit: "Pcs".into(),
            qty_milli,
            price_paise,
            discount_paise: 0,
            tax_bps: 0,
            hsn_code: "".into(),
            direct_cost_paise: Some(price_paise / 2),
        }],
    }
}

#[test]
fn sales_trends_net_sales_accuracy_reversals_backdates_fy_and_negative_periods() {
    let (_dir, state, _) = setup_isolated();
    let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();

    state
        .with_conn(|conn| {
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Delta Traders".into(),
                    phone: Some("9800011223".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(500_000), // Opening balance must NEVER enter sales trends
                    opening_date: Some("2026-04-01".into()),
                },
            )?;

            // Sale on 2026-12-10: 100 * 500 = 50,000 - 2,000 bill discount = 48,000 net sales
            // (+ 1,500 freight + 8,640 IGST must be excluded from net sales)
            post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sent",
                    100_000,
                    50_000,
                    200_000,
                    150_000,
                    864_000,
                    "2026-12-10",
                    "st-1",
                ),
            )?;

            // Sale on 2026-12-08 that gets reversed -> must leave 2026-12-08 at 0
            let rev_sale = post_sale(
                conn,
                make_sale(&cust.id, "sent", 10_000, 10_000, 0, 0, 0, "2026-12-08", "st-2"),
            )?;
            reverse_transaction(
                conn,
                hisab_desktop_lib::models::ReverseTransactionInput {
                    original_tx_id: rev_sale.tx_id,
                    reason: "Entry mistake".into(),
                    date: Some("2026-12-09".into()),
                    idempotency_key: "sales-trends-rev-2".into(),
                },
            )?;

            // Sales return exceeding sales on 2026-12-05 -> negative net sales (-10,000)
            post_sale(
                conn,
                make_sale(&cust.id, "sent", 5_000, 100_000, 0, 0, 0, "2026-12-05", "st-3"),
            )?;
            let ret = post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "received",
                    15_000,
                    100_000,
                    0,
                    0,
                    0,
                    "2026-12-05",
                    "st-4",
                ),
            )?;
            // Engine defaults `received` to PURCHASE unless received_kind is SALES_RETURN:
            // Note that test exercises purchase (ignored) vs SALES_RETURN (explicit via SALE_RETURN input below)
            let _ = ret;

            // Regular purchase & customer payment recovery -> must NEVER affect Sales Trends
            create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 2_500_000,
                    reference_no: "UTR1".into(),
                    date: Some("2026-12-09".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "sales-trends-pay-1".into(),
                    allow_duplicate: true,
                },
            )?;

            // Explicit sales return on 2026-12-05 via engine sale_type="sales_return"
            post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sales_return",
                    15_000,
                    100_000,
                    0,
                    0,
                    0,
                    "2026-12-05",
                    "st-4b",
                ),
            )?;

            // Cross-FY backdated sales: 31 Mar 2026 (FY 25-26) & 01 Apr 2026 (FY 26-27)
            post_sale(
                conn,
                make_sale(&cust.id, "sent", 20_000, 100_000, 0, 0, 0, "2026-03-31", "st-5"),
            )?;
            post_sale(
                conn,
                make_sale(&cust.id, "sent", 30_000, 100_000, 0, 0, 0, "2026-04-01", "st-6"),
            )?;

            // Daily: 7 buckets
            let daily = get_sales_trends_as_of(conn, "daily", today)?;
            assert_eq!(daily.buckets.len(), 7);
            assert_eq!(daily.buckets[1].key, "2026-12-05");
            assert_eq!(daily.buckets[1].net_sales_paise, -1_000_000); // 5,000 - 15,000 = -₹10,000
            assert_eq!(daily.buckets[4].key, "2026-12-08");
            assert_eq!(daily.buckets[4].net_sales_paise, 0); // reversed sale zeroed
            assert_eq!(daily.buckets[6].key, "2026-12-10");
            assert_eq!(daily.buckets[6].net_sales_paise, 4_800_000); // ₹48,000
            assert_eq!(daily.total_net_sales_paise, 3_800_000);

            // Weekly: 4 rolling 7-day periods
            let weekly = get_sales_trends_as_of(conn, "weekly", today)?;
            assert_eq!(weekly.buckets.len(), 4);
            assert_eq!(weekly.buckets[3].net_sales_paise, 3_800_000);
            assert_eq!(weekly.total_net_sales_paise, 3_800_000);

            // Monthly: 12 buckets (Jan 2026 .. Dec 2026)
            let monthly = get_sales_trends_as_of(conn, "monthly", today)?;
            assert_eq!(monthly.buckets.len(), 12);
            assert_eq!(monthly.buckets[2].key, "2026-03");
            assert_eq!(monthly.buckets[2].net_sales_paise, 2_000_000);
            assert_eq!(monthly.buckets[3].key, "2026-04");
            assert_eq!(monthly.buckets[3].net_sales_paise, 3_000_000);
            assert_eq!(monthly.buckets[11].key, "2026-12");
            assert_eq!(monthly.buckets[11].net_sales_paise, 3_800_000);

            // Yearly: 10 FY buckets (default fyStart = 4)
            let yearly = get_sales_trends_as_of(conn, "yearly", today)?;
            assert_eq!(yearly.buckets.len(), 10);
            assert_eq!(yearly.financial_year_start_month, 4);
            assert_eq!(yearly.buckets[8].key, "FY 2025-26");
            assert_eq!(yearly.buckets[8].net_sales_paise, 2_000_000);
            assert_eq!(yearly.buckets[9].key, "FY 2026-27");
            assert_eq!(yearly.buckets[9].net_sales_paise, 6_800_000); // Apr ₹30k + Dec ₹38k

            // Parity against authoritative Profit & Loss & Dashboard Stats
            let pnl = get_profit_and_loss(conn, None, None)?;
            let dash = get_dashboard_stats(conn, &Default::default())?;
            assert_eq!(yearly.total_net_sales_paise, pnl.sales_revenue_paise);
            assert_eq!(yearly.total_net_sales_paise, dash.total_sales_sent_paise);

            // Verify missing dates never fabricated DB rows
            let row_count: i64 =
                conn.query_row("SELECT COUNT(*) FROM sales_daily_summaries", [], |r| r.get(0))?;
            assert_eq!(row_count, 4); // only 2026-03-31, 2026-04-01, 2026-12-05, 2026-12-10
            Ok(())
        })
        .unwrap();
}

#[test]
fn sales_trends_preserved_across_carry_forward_and_delete_records_before_date() {
    let (_dir, state, account_id) = setup_isolated();
    let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();

    let (cust_id, pre_net_sales) = state
        .with_conn(|conn| {
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Cleanup Party".into(),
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
                conn,
                make_sale(&cust.id, "sent", 50_000, 100_000, 0, 0, 0, "2026-11-15", "cl-1"),
            )?;
            post_sale(
                conn,
                make_sale(
                    &cust.id,
                    "sales_return",
                    10_000,
                    100_000,
                    0,
                    0,
                    0,
                    "2026-11-16",
                    "cl-2",
                ),
            )?;
            post_sale(
                conn,
                make_sale(&cust.id, "sent", 25_000, 100_000, 0, 0, 0, "2026-12-08", "cl-3"),
            )?;

            let pnl = get_profit_and_loss(conn, None, None)?;
            assert_eq!(pnl.sales_revenue_paise, 6_500_000); // 50k - 10k + 25k = 65k
            Ok((cust.id, pnl.sales_revenue_paise))
        })
        .unwrap();

    // 1. Execute Delete Records Before Date (cutoff 2026-12-01)
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let req = CleanupPreviewRequest {
            operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
            customer_id: Some(cust_id.clone()),
            cutoff_date: Some("2026-12-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        };
        let prev = preview_cleanup(conn, req).unwrap();
        assert!(prev.can_execute);
        execute_cleanup(
            conn,
            &state.paths,
            &account_id,
            CleanupExecuteRequest {
                preview_id: prev.preview_id,
                pin: "OwnerPin@2026".into(),
                confirmation_phrase: expected_confirmation_phrase("DELETE_CUSTOMER_BEFORE_DATE").into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap();

        let trends = get_sales_trends_as_of(conn, "monthly", today).unwrap();
        let pnl = get_profit_and_loss(conn, None, None).unwrap();
        assert_eq!(trends.total_net_sales_paise, pre_net_sales);
        assert_eq!(pnl.sales_revenue_paise, pre_net_sales);
    }

    // 2. Execute Carry Forward Balance on the customer
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let req = CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(cust_id),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        };
        let prev = preview_cleanup(conn, req).unwrap();
        assert!(prev.can_execute);
        execute_cleanup(
            conn,
            &state.paths,
            &account_id,
            CleanupExecuteRequest {
                preview_id: prev.preview_id,
                pin: "OwnerPin@2026".into(),
                confirmation_phrase: expected_confirmation_phrase("RESET_CUSTOMER_WITH_BALANCE").into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap();

        let trends = get_sales_trends_as_of(conn, "yearly", today).unwrap();
        let pnl = get_profit_and_loss(conn, None, None).unwrap();
        assert_eq!(trends.total_net_sales_paise, pre_net_sales);
        assert_eq!(pnl.sales_revenue_paise, pre_net_sales);
        let active_sales: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE category = 'SALE'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active_sales, 0);
    }
}

#[test]
fn sales_trends_migration_v12_to_v13_and_backup_restore() {
    let (_dir, state, account_id) = setup_isolated();
    let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();

    // Seed active sale, sales return, reversed sale, and an archived historical summary
    let (expected_total, backup_dir) = {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let cust = create_customer(
            conn,
            CreateCustomerInput {
                name: "Migration Party".into(),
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
            conn,
            make_sale(&cust.id, "sent", 10_000, 100_000, 0, 0, 0, "2026-06-10", "m-1"),
        )
        .unwrap();
        let prev = preview_cleanup(
            conn,
            CleanupPreviewRequest {
                operation: "DELETE_CUSTOMER_BEFORE_DATE".into(),
                customer_id: Some(cust.id.clone()),
                cutoff_date: Some("2026-07-01".into()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        execute_cleanup(
            conn,
            &state.paths,
            &account_id,
            CleanupExecuteRequest {
                preview_id: prev.preview_id,
                pin: "OwnerPin@2026".into(),
                confirmation_phrase: expected_confirmation_phrase("DELETE_CUSTOMER_BEFORE_DATE").into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap();

        post_sale(
            conn,
            make_sale(&cust.id, "sent", 20_000, 100_000, 0, 0, 0, "2026-12-07", "m-2"),
        )
        .unwrap();
        post_sale(
            conn,
            make_sale(
                &cust.id,
                "sales_return",
                5_000,
                100_000,
                0,
                0,
                0,
                "2026-12-08",
                "m-3",
            ),
        )
        .unwrap();

        let pnl = get_profit_and_loss(conn, None, None).unwrap();
        assert_eq!(pnl.sales_revenue_paise, 2_500_000);
        let pre_dash = get_dashboard_stats(conn, &Default::default()).unwrap();
        let pre_cf = get_cash_flow(conn, None, None).unwrap();
        let pre_tb = get_trial_balance(conn, None).unwrap();
        let pre_analysis = get_analysis(conn, &Default::default()).unwrap();
        let pre_cust = get_customer_detail(conn, &cust.id).unwrap();

        // Simulate Schema v12 database state before v13 migration
        conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql")).unwrap();
        conn.execute_batch(
            "DROP TABLE IF EXISTS sales_daily_summaries;
             DROP TRIGGER payment_rollup_insert;
             DROP TRIGGER payment_rollup_delete;
             DROP TRIGGER payment_rollup_update;
             DROP TABLE payment_daily_rollups;
             DELETE FROM schema_migrations WHERE version >= 13;",
        )
        .unwrap();
        let ver = run_migrations(conn, &state.paths.db_path, &state.paths.backups_dir).unwrap();
        assert_eq!(ver, SCHEMA_VERSION);
        verify_db_integrity(conn).unwrap();
        assert!(verify_foreign_keys(conn).unwrap());

        // Verify ALL existing financial reports & balances remain identical after v12 -> v13 migration
        let post_pnl = get_profit_and_loss(conn, None, None).unwrap();
        let post_dash = get_dashboard_stats(conn, &Default::default()).unwrap();
        let post_cf = get_cash_flow(conn, None, None).unwrap();
        let post_tb = get_trial_balance(conn, None).unwrap();
        let post_analysis = get_analysis(conn, &Default::default()).unwrap();
        let post_cust = get_customer_detail(conn, &cust.id).unwrap();

        assert_eq!(post_pnl.sales_revenue_paise, pre_pnl_eq(&pnl));
        assert_eq!(post_pnl.net_profit_paise, pnl.net_profit_paise);
        assert_eq!(post_dash.total_sales_sent_paise, pre_dash.total_sales_sent_paise);
        assert_eq!(post_dash.total_receivables_paise, pre_dash.total_receivables_paise);
        assert_eq!(post_cf.net_cash_flow_paise, pre_cf.net_cash_flow_paise);
        assert_eq!(post_tb.total_debit_paise, pre_tb.total_debit_paise);
        assert_eq!(post_tb.total_credit_paise, pre_tb.total_credit_paise);
        assert_eq!(post_analysis.customer_balances.len(), pre_analysis.customer_balances.len());
        assert_eq!(
            post_cust.financials.current_balance_paise,
            pre_cust.financials.current_balance_paise
        );

        let trends = get_sales_trends_as_of(conn, "yearly", today).unwrap();
        assert_eq!(trends.total_net_sales_paise, pnl.sales_revenue_paise);

        let bkp = backup::create_backup(conn, &state.paths, None, "v13_trends").unwrap();
        (pnl.sales_revenue_paise, bkp.path)
    };

    // Verify corrupted/interrupted transaction rolls back cleanly without partial updates
    {
        let mut guard = state.conn.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let before_net: i64 = conn
            .query_row("SELECT COALESCE(SUM(net_sales_paise), 0) FROM sales_daily_summaries", [], |r| r.get(0))
            .unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute(
            "INSERT INTO sales_daily_summaries (summary_date, gross_sales_paise, sales_returns_paise, net_sales_paise, sales_count, returns_count, updated_at)
             VALUES ('2099-01-01', 99900, 0, 99900, 1, 0, '2026-12-10T00:00:00Z')",
            [],
        ).unwrap();
        tx.rollback().unwrap();
        let after_net: i64 = conn
            .query_row("SELECT COALESCE(SUM(net_sales_paise), 0) FROM sales_daily_summaries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after_net, before_net);
        verify_db_integrity(conn).unwrap();
        assert!(verify_foreign_keys(conn).unwrap());
    }

    // Restore backup into fresh isolated AppState directory and verify summaries survive & rollover works after restart
    let (restore_dir, restored_state, _) = setup_isolated();
    let restore_paths = restored_state.paths.clone();
    drop(restored_state);
    backup::validate_and_restore_backup(&restore_paths, std::path::Path::new(&backup_dir))
        .unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let reopened =
        AppState::initialize_with_secrets(restore_dir.path().to_path_buf(), secrets).unwrap();
    reopened
        .with_conn(|conn| {
            let trends = get_sales_trends_as_of(conn, "yearly", today)?;
            assert_eq!(trends.total_net_sales_paise, expected_total);

            // Overnight / month-end / year-end / FY-boundary rollover after restart:
            // On 2026-12-10 daily (Dec 4..Dec 10) sees Dec 7 (+2M) and Dec 8 (-500k) = 1.5M
            let d1 = get_sales_trends_as_of(conn, "daily", NaiveDate::from_ymd_opt(2026, 12, 10).unwrap())?;
            assert_eq!(d1.total_net_sales_paise, 1_500_000);
            // Overnight rollover to 2026-12-15 shifts Dec 7 & Dec 8 out cleanly with 0 DB writes
            let d2 = get_sales_trends_as_of(conn, "daily", NaiveDate::from_ymd_opt(2026, 12, 15).unwrap())?;
            assert_eq!(d2.total_net_sales_paise, 0);
            // Year-end rollover (2027-01-01): Monthly drops Jan 2026, still includes Jun & Dec 2026 (= 2.5M)
            let m_ny = get_sales_trends_as_of(conn, "monthly", NaiveDate::from_ymd_opt(2027, 1, 1).unwrap())?;
            assert_eq!(m_ny.total_net_sales_paise, expected_total);
            // FY rollover (2027-04-01): Yearly adds FY 2027-28 as 10th bucket while preserving FY 2026-27 (= 2.5M)
            let y_fy = get_sales_trends_as_of(conn, "yearly", NaiveDate::from_ymd_opt(2027, 4, 1).unwrap())?;
            assert_eq!(y_fy.buckets[9].key, "FY 2027-28");
            assert_eq!(y_fy.buckets[9].net_sales_paise, 0);
            assert_eq!(y_fy.buckets[8].key, "FY 2026-27");
            assert_eq!(y_fy.buckets[8].net_sales_paise, expected_total);
            verify_db_integrity(conn)?;
            assert!(verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();
}

fn pre_pnl_eq(p: &hisab_desktop_lib::models::ProfitAndLossReport) -> i64 {
    p.sales_revenue_paise
}

#[test]
fn sales_trends_benchmark_10_years_latency_and_storage_overhead() {
    let dir = TempDir::new().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let state =
        Arc::new(AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets).unwrap());
    let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();

    state
        .with_conn(|conn| {
            let before_pages: i64 = conn.query_row("PRAGMA page_count;", [], |r| r.get(0))?;
            let page_size: i64 = conn.query_row("PRAGMA page_size;", [], |r| r.get(0))?;

            let tx = conn.unchecked_transaction()?;
            {
                let mut stmt = tx.prepare(
                    "INSERT INTO sales_daily_summaries (
                        summary_date, gross_sales_paise, sales_returns_paise,
                        net_sales_paise, sales_count, returns_count, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, 3, 0, '2026-12-10T00:00:00Z')",
                )?;
                for d in 0..3650i64 {
                    let dt = (today - Duration::days(d)).format("%Y-%m-%d").to_string();
                    let gross = 150_000 + (d % 97) * 5_000;
                    let ret = if d % 25 == 0 { 10_000 } else { 0 };
                    stmt.execute(params![dt, gross, ret, gross - ret])?;
                }
            }
            tx.commit()?;

            let after_pages: i64 = conn.query_row("PRAGMA page_count;", [], |r| r.get(0))?;
            let added_bytes = (after_pages - before_pages) * page_size;
            let exact_table_bytes: i64 = conn
                .query_row(
                    "SELECT SUM(pgsize) FROM dbstat WHERE name = 'sales_daily_summaries'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(added_bytes);

            let plan_monthly: String = conn.query_row(
                "EXPLAIN QUERY PLAN
                 SELECT substr(summary_date, 1, 7) AS ym, COALESCE(SUM(net_sales_paise), 0)
                 FROM sales_daily_summaries
                 WHERE summary_date >= '2026-01-01' AND summary_date <= '2026-12-31'
                 GROUP BY ym",
                [],
                |r| r.get(3),
            )?;

            let d_res = get_sales_trends_as_of(conn, "daily", today)?;
            let w_res = get_sales_trends_as_of(conn, "weekly", today)?;
            let m_res = get_sales_trends_as_of(conn, "monthly", today)?;
            let y_res = get_sales_trends_as_of(conn, "yearly", today)?;

            eprintln!(
                "BENCHMARK 3,650 rows (10y): table_bytes={exact_table_bytes} (page_delta={added_bytes}), \
                 daily={}us, weekly={}us, monthly={}us, yearly={}us, plan='{plan_monthly}'",
                d_res.query_duration_us,
                w_res.query_duration_us,
                m_res.query_duration_us,
                y_res.query_duration_us
            );

            assert_eq!(d_res.buckets.len(), 7);
            assert_eq!(w_res.buckets.len(), 4);
            assert_eq!(m_res.buckets.len(), 12);
            assert_eq!(y_res.buckets.len(), 10);
            assert!(
                exact_table_bytes < 512 * 1024,
                "Expected <500KB for 10 years, measured {exact_table_bytes} bytes"
            );
            assert!(plan_monthly.contains("sales_daily_summaries"));
            assert!(!plan_monthly.contains("transactions"));
            Ok(())
        })
        .unwrap();
}
