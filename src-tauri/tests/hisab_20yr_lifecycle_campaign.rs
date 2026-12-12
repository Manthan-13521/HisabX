#[path = "common/receipt_fixture.rs"]
mod receipt_fixture;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[path = "common/windows_daily_restart.rs"]
mod windows_daily_restart;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[path = "common/workday_checkpoint.rs"]
mod workday_checkpoint;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
use workday_checkpoint as checkpoint;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Datelike, Duration, NaiveDate};
use hisab_desktop_lib::auth::hash_password;
use hisab_desktop_lib::backup;
use hisab_desktop_lib::cloud::crypto::{
    decrypt_backup_file_to_folder, encrypt_backup_folder_to_file_with_options,
};
use hisab_desktop_lib::cloud::secrets::MemorySecretStore;
use hisab_desktop_lib::db::{verify_db_integrity, verify_foreign_keys, SCHEMA_VERSION};
use hisab_desktop_lib::models::*;
use hisab_desktop_lib::services::accounting::{
    get_cash_flow, get_profit_and_loss, get_trial_balance,
};
use hisab_desktop_lib::services::analytics::{get_dashboard_stats, get_sales_trends_as_of};
use hisab_desktop_lib::services::customers::{create_customer_in_tx, get_customer_detail};
use hisab_desktop_lib::services::data_management::{
    execute_cleanup, preview_cleanup, CleanupExecuteRequest, CleanupPreviewRequest,
    CARRY_FORWARD_CONFIRMATION_PHRASE, CONFIRMATION_PHRASE,
};
use hisab_desktop_lib::services::engine::{
    create_adjustment_in_tx, post_sale_in_tx, reverse_transaction_in_tx, update_sale_in_tx,
};
use hisab_desktop_lib::services::expenses::create_expense_in_tx;
use hisab_desktop_lib::services::health::count_balance_mismatches;
use hisab_desktop_lib::services::housekeeping::{optimize_database, run_automatic_housekeeping};
use hisab_desktop_lib::services::ledger::{create_payment_in_tx, purge_expired_entry_activity_at};
use hisab_desktop_lib::state::AppState;
use hisab_desktop_lib::storage;
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;
use tempfile::TempDir;

#[cfg_attr(all(target_os = "windows", target_arch = "x86_64"), derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize))]
#[derive(Default, Clone)]
struct DayAccum {
    gross_sales: i128,
    sales_returns: i128,
    freight_recovered: i128,
    adjustments_income: i128,
    cogs: i128,
    costed_lines: i64,
    uncosted_lines: i64,
    products_received_total: i128,
    payments_received: i128,
    payments_given: i128,
    cash_inflows: i128,
    cash_outflows: i128,
    operating_expenses: i128,
    expense_payments: i128,
}

#[derive(Default)]
struct CompactShadowOracle {
    days: BTreeMap<String, DayAccum>,
    customer_balances: HashMap<String, i128>,
    deleted_customer_ids: HashMap<String, bool>,
}

impl CompactShadowOracle {
    fn totals_in(&self, start: Option<&str>, end: Option<&str>) -> DayAccum {
        let mut t = DayAccum::default();
        for (d, a) in &self.days {
            if start.is_some_and(|s| d.as_str() < s) || end.is_some_and(|e| d.as_str() > e) {
                continue;
            }
            t.gross_sales += a.gross_sales;
            t.sales_returns += a.sales_returns;
            t.freight_recovered += a.freight_recovered;
            t.adjustments_income += a.adjustments_income;
            t.cogs += a.cogs;
            t.costed_lines += a.costed_lines;
            t.uncosted_lines += a.uncosted_lines;
            t.products_received_total += a.products_received_total;
            t.payments_received += a.payments_received;
            t.payments_given += a.payments_given;
            t.cash_inflows += a.cash_inflows;
            t.cash_outflows += a.cash_outflows;
            t.operating_expenses += a.operating_expenses;
            t.expense_payments += a.expense_payments;
        }
        t
    }

    fn verify_checkpoint(&self, conn: &Connection, tag: &str) {
        assert_eq!(
            count_balance_mismatches(conn).unwrap(),
            0,
            "{tag} balance mismatch"
        );
        let tb = get_trial_balance(conn, None).unwrap();
        assert!(tb.is_balanced, "{tag} Trial Balance not balanced");
        assert_eq!(tb.total_debit_paise, tb.total_credit_paise);

        let all = self.totals_in(None, None);
        let dash = get_dashboard_stats(conn, &DateRangeFilter::default()).unwrap();
        let pnl = get_profit_and_loss(conn, None, None).unwrap();
        let cf = get_cash_flow(conn, None, None).unwrap();

        let exp_sales_rev = all.gross_sales - all.sales_returns;
        let exp_net_rev = exp_sales_rev + all.freight_recovered;
        let exp_gp = exp_net_rev - all.cogs;
        let exp_np = exp_gp + all.adjustments_income - all.operating_expenses;
        let exp_net_cf = all.cash_inflows - all.cash_outflows;

        assert_eq!(
            i128::from(dash.total_sales_sent_paise),
            exp_sales_rev,
            "{tag} dash sales"
        );
        assert_eq!(
            i128::from(dash.total_products_received_paise),
            all.products_received_total,
            "{tag} dash recv"
        );
        assert_eq!(
            i128::from(dash.payments_received_paise),
            all.payments_received,
            "{tag} dash pay_in"
        );
        assert_eq!(
            i128::from(dash.payments_given_paise),
            all.payments_given,
            "{tag} dash pay_out"
        );
        assert_eq!(
            i128::from(dash.business_expenses_paise),
            all.operating_expenses,
            "{tag} dash opex"
        );
        assert_eq!(
            i128::from(dash.net_cash_movement_paise),
            exp_net_cf,
            "{tag} dash net_cash"
        );

        assert_eq!(
            i128::from(pnl.net_revenue_paise),
            exp_net_rev,
            "{tag} pnl net_rev"
        );
        assert_eq!(
            i128::from(pnl.recorded_direct_cost_paise),
            all.cogs,
            "{tag} pnl cogs"
        );
        assert_eq!(i128::from(pnl.gross_profit_paise), exp_gp, "{tag} pnl gp");
        assert_eq!(i128::from(pnl.net_profit_paise), exp_np, "{tag} pnl np");
        assert_eq!(
            i128::from(cf.total_cash_in_paise),
            all.cash_inflows,
            "{tag} cf in"
        );
        assert_eq!(
            i128::from(cf.total_cash_out_paise),
            all.cash_outflows,
            "{tag} cf out"
        );
        assert_eq!(
            i128::from(cf.net_cash_flow_paise),
            exp_net_cf,
            "{tag} cf net"
        );

        // Verify expected receivables/payables sum
        let mut exp_rec = 0i128;
        let mut exp_pay = 0i128;
        for (cid, &bal) in &self.customer_balances {
            if self.deleted_customer_ids.contains_key(cid) {
                assert_eq!(bal, 0, "{tag} deleted party {cid} had non-zero balance");
                continue;
            }
            if bal > 0 {
                exp_rec += bal;
            } else if bal < 0 {
                exp_pay += -bal;
            }
        }
        assert_eq!(
            i128::from(dash.total_receivables_paise),
            exp_rec,
            "{tag} dash total_rec"
        );
        assert_eq!(
            i128::from(dash.total_payables_paise),
            exp_pay,
            "{tag} dash total_pay"
        );

        // Sample 25 active customers end-to-end
        for (cid, &bal) in self
            .customer_balances
            .iter()
            .filter(|(id, _)| !self.deleted_customer_ids.contains_key(*id))
            .take(25)
        {
            let det = get_customer_detail(conn, cid).unwrap();
            assert_eq!(
                i128::from(det.financials.current_balance_paise),
                bal,
                "{tag} cust {cid} bal"
            );
        }
    }
}

fn read_rss_mb() -> f64 {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
    {
        let kb: u64 = String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .unwrap_or(0);
        return kb as f64 / 1024.0;
    }
    0.0
}

fn print_44_table_audit(conn: &Connection, db_path: &std::path::Path, tag: &str) {
    let mut tbl_stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    let tables: Vec<String> = tbl_stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    let mut size_map = HashMap::<String, i64>::new();
    if let Ok(mut st) = conn.prepare("SELECT name, SUM(pgsize) FROM dbstat GROUP BY name") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for r in rows.flatten() {
                size_map.insert(r.0, r.1);
            }
        }
    }
    let db_bytes = std::fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    let wal_bytes = std::fs::metadata(db_path.with_extension("db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);
    let mut non_zero = Vec::new();
    for t in &tables {
        let cnt: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM \"{t}\""), [], |r| r.get(0))
            .unwrap_or(0);
        let bytes = size_map.get(t).copied().unwrap_or(0);
        if cnt > 0 || bytes > 0 {
            non_zero.push(format!("{t}:{cnt}({:.1}K)", bytes as f64 / 1024.0));
        }
    }
    eprintln!(
        "[CHECKPOINT {tag}] schema=v{SCHEMA_VERSION}, tables={}, db_mb={:.2}, wal_mb={:.2}, rss_mb={:.1} | top_tables=[{}]",
        tables.len(),
        db_bytes as f64 / (1024.0 * 1024.0),
        wal_bytes as f64 / (1024.0 * 1024.0),
        read_rss_mb(),
        non_zero.join(", ")
    );
}

#[test]
#[ignore = "heavy 20-year 3.2M+ transaction lifecycle campaign"]
fn campaign_a_20_year_full_lifecycle_simulation() {
    run_lifecycle(false);
}

#[test]
#[ignore = "Windows x64 durability workload with 200 sales/payment operations per weekday"]
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn windows_workday_200_lifecycle() {
    run_lifecycle(true);
}

fn run_lifecycle(workdays: bool) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let t_start = Instant::now();
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let (root, desktop) = if workdays {
        let root = std::path::PathBuf::from(
            std::env::var_os("HISAB_WORKDAY_QA_ROOT").expect("Dedicated Windows QA directory"),
        ).canonicalize().unwrap();
        let desktop = windows_daily_restart::WindowsDesktop::from_env(&root);
        (Some(root), Some(desktop))
    } else {
        (None, None)
    };
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    let root: Option<std::path::PathBuf> = None;
    let temporary = (!workdays).then(|| TempDir::new().unwrap());
    let fixture = match root.as_ref() {
        Some(root) => {
            assert_eq!(std::env::var("HISAB_FAIL_CLOSED_ISOLATION").as_deref(), Ok("1"));
            let fixture = root.join("hisab-workday-resumed").canonicalize().unwrap();
            assert_eq!(fixture.parent(), Some(root.as_path()));
            assert!(root.join("interrupted-evidence/logs/startup.log").is_file());
            assert!(fixture.join("data/hisab.db").is_file());
            fixture
        }
        None => temporary.as_ref().unwrap().path().to_path_buf(),
    };
    let open = || AppState::initialize_with_secrets(fixture.clone(), Arc::new(MemorySecretStore::new())).unwrap();
    let state = open();
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let mut state = state;
    eprintln!("WORKDAY_FIXTURE path={}", fixture.display());

    let account_id: String = state
        .with_conn(|conn| {
            if workdays {
                return Ok(conn.query_row("SELECT id FROM auth_account LIMIT 1", [], |r| r.get(0))?);
            }
            conn.execute(
                "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED', entity_type = 'PROPRIETORSHIP' WHERE id = 1",
                [],
            )?;
            let id: String = conn.query_row("SELECT id FROM auth_account LIMIT 1", [], |r| r.get(0))?;
            let pin_hash = hash_password("OwnerPin@2026")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
                params![pin_hash, id],
            )?;
            Ok(id)
        })
        .unwrap();

    let mut oracle = CompactShadowOracle::default();

    // Create 1,250 parties (including one unique secret marker party & legal hold parties)
    let mut party_ids = Vec::with_capacity(1250);
    let marker_party_name = "ZEBRA_SYNTHETIC_20YR_SECRET_88421";
    let marker_ref = "INV-ZEBRA-20YR-88421";
    let mut marker_party_id = String::new();
    let mut att_ids = Vec::new();
    let sample_png_b64 = BASE64.encode(receipt_fixture::receipt_png(false, false));

    if !workdays {
    state
        .with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            for i in 0..1250 {
                let name = if i == 10 {
                    marker_party_name.to_string()
                } else {
                    format!("Party_{i:04}")
                };
                let opening = if i % 20 == 0 {
                    10_000
                } else if i % 20 == 1 {
                    -5_000
                } else {
                    0
                };
                let c = create_customer_in_tx(
                    &tx,
                    CreateCustomerInput {
                        name,
                        phone: Some(format!("98{:08}", 100000 + i)),
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(opening),
                        opening_date: Some("2007-04-01".into()),
                    },
                )?;
                if i == 10 {
                    marker_party_id = c.id.clone();
                }
                if i < 5 {
                    tx.execute("UPDATE customers SET legal_hold = 1, legal_hold_reason = 'QA Legal Hold' WHERE id = ?1", [&c.id])?;
                }
                oracle.customer_balances.insert(c.id.clone(), i128::from(opening));
                party_ids.push(c.id);
            }
            tx.commit()?;
            for a in 0..10 {
                let att = storage::store_attachment_from_base64(
                    conn,
                    &state.paths,
                    &format!("rcpt_{a}.png"),
                    &sample_png_b64,
                    false,
                )?;
                att_ids.push(att.id);
            }
            Ok(())
        })
        .unwrap();

    }

    // Simulate 20 full FYs: 2007-04-01 .. 2027-03-31 (7,305 calendar days), 450 tx/day = 3,287,250 tx!
    let start_day = NaiveDate::from_ymd_opt(2007, 4, 1).unwrap();
    let total_days = 7305usize;
    let tx_per_day = if workdays { 200usize } else { 450usize };
    let mut working_days = 0;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let mut desktop_restarts = 0;
    let mut total_posted_tx = 0i64;
    let mut total_deleted_tx = 0i64;
    let mut total_reversals_pairs = 0i64;

    let fiscal_checkpoints = [1, 5, 10, 15, 20].map(|year| {
        let end = NaiveDate::from_ymd_opt(2007 + year, 4, 1).unwrap();
        (
            end.signed_duration_since(start_day).num_days() as usize,
            year,
        )
    });
    // Cap batches at the exact fiscal checkpoints so no reporting window straddles a milestone.
    let mut day_start = 0;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let mut committed = 0;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    let mut finished_fiscal_day = 0;
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    if let Some(root) = &root {
        state.with_conn(|conn| {
            party_ids = (0..1250).map(|i| {
                if i == 10 {
                    // The permanent erasure intentionally removed the old UUID.
                    // Keep a test-only key that cannot appear in application rows.
                    "<independent permanently deleted marker>".into()
                } else {
                    conn.query_row("SELECT id FROM customers WHERE name=?1",
                                   [format!("Party_{i:04}")], |r| r.get(0)).unwrap()
                }
            }).collect();
            marker_party_id = party_ids[10].clone();
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get::<_, i64>(0))?, 1249);
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM customers WHERE name=?1", [marker_party_name], |r| r.get::<_, i64>(0))?, 0);
            committed = checkpoint::committed_day(conn);
            assert!((checkpoint::LEGACY_COMMITTED..=total_days).contains(&committed));
            checkpoint::setup(conn);
            let selected = checkpoint::position(conn);
            if let Some((seed, fiscal)) = selected {
                assert_eq!(seed, checkpoint::LEGACY_COMMITTED);
                finished_fiscal_day = fiscal;
            } else {
                assert_eq!(committed, checkpoint::LEGACY_COMMITTED);
                finished_fiscal_day = 1827;
            }
            let mut replay = checkpoint::Replay::from_schedule(&party_ids, committed, finished_fiscal_day);
            if selected.is_none() {
                let legacy_log_hash = checkpoint::verify_legacy_log(&root.join("interrupted-evidence/logs/startup.log"));
                let periodic = checkpoint::Replay::from_schedule(&party_ids, 2020, 1827);
                assert_eq!((periodic.weekdays, periodic.posted), (1443, 288_611));
                replay = replay.verify(conn, &party_ids, "LEGACY_COMMITTED_DAY_2039");
                verify_db_integrity(conn)?;
                assert!(verify_foreign_keys(conn)?);
                let tx = conn.unchecked_transaction()?;
                tx.execute(
                    "INSERT INTO qa_workday_position VALUES(1,?1,?2,?3,?4,?5,?6)",
                    params![committed as i64, checkpoint::LEGACY_RESTARTED as i64, legacy_log_hash, finished_fiscal_day as i64,
                        serde_json::to_string(&replay.oracle.customer_balances).unwrap(),
                        serde_json::to_string(&replay.oracle.days).unwrap()],
                )?;
                checkpoint::record_posting(&tx, committed, &checkpoint::Counters {
                    weekdays: replay.weekdays, posted: replay.posted,
                    deleted: replay.deleted, reversals: replay.reversals,
                }, &replay.oracle)?;
                tx.commit()?;
            }
            checkpoint::verify_posting(conn, committed, finished_fiscal_day, &replay);
            let (restarts, last): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COALESCE(MAX(day),2038) FROM qa_workday_daily WHERE restart_proof IS NOT NULL",
                [], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            desktop_restarts = checkpoint::LEGACY_RESTARTED + restarts as usize;
            assert_eq!(desktop_restarts, last as usize);
            assert!(matches!(committed - desktop_restarts, 0 | 1));
            working_days = replay.weekdays;
            total_posted_tx = replay.posted;
            total_deleted_tx = replay.deleted;
            total_reversals_pairs = replay.reversals;
            oracle = replay.oracle;
            let unfinished_fiscal = fiscal_checkpoints.iter()
                .any(|(day, _)| *day == committed && *day > finished_fiscal_day);
            day_start = if unfinished_fiscal || committed > desktop_restarts { committed - 1 } else { committed };
            eprintln!("WORKDAY_RESUME committed={committed} verified_restarts={desktop_restarts} fiscal_day={finished_fiscal_day} posted={total_posted_tx} deleted={total_deleted_tx}");
            Ok(())
        }).unwrap();
        if std::env::var_os("HISAB_WORKDAY_VERIFY_ONLY").is_some() {
            return;
        }
    }
    while day_start < total_days {
        let (next_milestone, _) = fiscal_checkpoints
            .iter()
            .find(|(days, _)| *days > day_start)
            .unwrap();
        let days_per_batch = if workdays { 1 } else { 15 };
        let day_end = (day_start + days_per_batch).min(*next_milestone);
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        let needs_posting = !workdays || day_end > committed;
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        let needs_posting = true;
        if needs_posting {
        state
            .with_conn(|conn| {
                if !workdays {
                    // Keep the legacy bulk fixture's benchmark settings.
                    conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
                }
                let tx = conn.unchecked_transaction()?;
                for d_off in day_start..day_end {
                    let cur_date = start_day + Duration::days(d_off as i64);
                    if workdays && cur_date.weekday().number_from_monday() > 5 {
                        continue;
                    }
                    working_days += 1;
                    let d_str = cur_date.format("%Y-%m-%d").to_string();
                    let day_bucket = oracle.days.entry(d_str.clone()).or_default();

                    let posts_before_day = total_posted_tx;
                    for k in 0..tx_per_day {
                        let global_idx = (d_off as i64) * (tx_per_day as i64) + (k as i64);
                        // Pick an active party (skip permanently deleted marker once removed)
                        let mut pidx = ((d_off * 17 + k) % 1245) + 5;
                        if pidx == 10 && oracle.deleted_customer_ids.contains_key(&party_ids[10]) {
                            pidx = 11;
                        }
                        let cid = &party_ids[pidx];
                        let op_mod = k % 20;

                        if op_mod < 11 {
                            // Credit/partial-paid SALE sent (Subtotal 20000, Cost 12000)
                            let qty_milli = 2_000i64;
                            let price_paise = 10_000i64;
                            let cost_paise = 6_000i64;
                            let freight = if k % 40 == 0 { 1_000 } else { 0 };
                            let paid = if op_mod % 3 == 0 { 10_000 } else { 0 };
                            let grand = 20_000 + freight;
                            let att = if d_off < 5 && k == 0 {
                                Some(att_ids[d_off].clone())
                            } else {
                                None
                            };
                            post_sale_in_tx(
                                &tx,
                                PostSaleInput {
                                    customer_id: cid.clone(),
                                    sale_type: "sent".into(),
                                    items: vec![SaleItemInput {
                                        product_id: None,
                                        name: "Standard Unit".into(),
                                        unit: "Pcs".into(),
                                        qty_milli,
                                        price_paise,
                                        discount_paise: 0,
                                        tax_bps: 0,
                                        hsn_code: String::new(),
                                        direct_cost_paise: Some(cost_paise),
                                    }],
                                    transportation_cost_paise: freight,
                                    bill_discount_paise: 0,
                                    cgst_paise: 0,
                                    sgst_paise: 0,
                                    igst_paise: 0,
                                    paid_amount_paise: paid,
                                    payment_method: if paid > 0 {
                                        Some("cash".into())
                                    } else {
                                        None
                                    },
                                    reference_no: String::new(),
                                    date: Some(d_str.clone()),
                                    receipt_attachment_id: att,
                                    idempotency_key: format!("c20-tx-{global_idx:09}"),
                                    notes: String::new(),
                                },
                            )?;
                            day_bucket.gross_sales += 20_000;
                            day_bucket.freight_recovered += i128::from(freight);
                            day_bucket.cogs += 12_000;
                            day_bucket.costed_lines += 1;
                            day_bucket.payments_received += i128::from(paid);
                            day_bucket.cash_inflows += i128::from(paid);
                            *oracle.customer_balances.get_mut(cid).unwrap() +=
                                i128::from(grand - paid);
                            total_posted_tx += 1;
                        } else if op_mod == 11 {
                            // PURCHASE receipt (never enters COGS or Net Sales!)
                            post_sale_in_tx(
                                &tx,
                                PostSaleInput {
                                    customer_id: cid.clone(),
                                    sale_type: "received".into(),
                                    items: vec![SaleItemInput {
                                        product_id: None,
                                        name: "Raw Material".into(),
                                        unit: "Kg".into(),
                                        qty_milli: 1_000,
                                        price_paise: 8_000,
                                        discount_paise: 0,
                                        tax_bps: 0,
                                        hsn_code: String::new(),
                                        direct_cost_paise: Some(8_000),
                                    }],
                                    transportation_cost_paise: 0,
                                    bill_discount_paise: 0,
                                    cgst_paise: 0,
                                    sgst_paise: 0,
                                    igst_paise: 0,
                                    paid_amount_paise: 0,
                                    payment_method: None,
                                    reference_no: String::new(),
                                    date: Some(d_str.clone()),
                                    receipt_attachment_id: None,
                                    idempotency_key: format!("c20-tx-{global_idx:09}"),
                                    notes: String::new(),
                                },
                            )?;
                            day_bucket.products_received_total += 8_000;
                            *oracle.customer_balances.get_mut(cid).unwrap() -= 8_000;
                            total_posted_tx += 1;
                        } else if op_mod == 12 {
                            // SALES_RETURN
                            post_sale_in_tx(
                                &tx,
                                PostSaleInput {
                                    customer_id: cid.clone(),
                                    sale_type: "sales_return".into(),
                                    items: vec![SaleItemInput {
                                        product_id: None,
                                        name: "Standard Unit".into(),
                                        unit: "Pcs".into(),
                                        qty_milli: 1_000,
                                        price_paise: 5_000,
                                        discount_paise: 0,
                                        tax_bps: 0,
                                        hsn_code: String::new(),
                                        direct_cost_paise: Some(3_000),
                                    }],
                                    transportation_cost_paise: 0,
                                    bill_discount_paise: 0,
                                    cgst_paise: 0,
                                    sgst_paise: 0,
                                    igst_paise: 0,
                                    paid_amount_paise: 0,
                                    payment_method: None,
                                    reference_no: String::new(),
                                    date: Some(d_str.clone()),
                                    receipt_attachment_id: None,
                                    idempotency_key: format!("c20-tx-{global_idx:09}"),
                                    notes: String::new(),
                                },
                            )?;
                            day_bucket.products_received_total += 5_000;
                            day_bucket.sales_returns += 5_000;
                            day_bucket.cogs -= 3_000;
                            day_bucket.costed_lines += 1;
                            *oracle.customer_balances.get_mut(cid).unwrap() -= 5_000;
                            total_posted_tx += 1;
                        } else if op_mod == 19 {
                            // Payment given (5000) or Adjustment (1000)
                            if k % 2 == 0 {
                                create_payment_in_tx(
                                    &tx,
                                    CreatePaymentInput {
                                        customer_id: cid.clone(),
                                        payment_type: "paid".into(),
                                        payment_method: "bank".into(),
                                        amount_paise: 5_000,
                                        reference_no: String::new(),
                                        date: Some(d_str.clone()),
                                        notes: None,
                                        receipt_attachment_id: None,
                                        idempotency_key: format!("c20-tx-{global_idx:09}"),
                                        allow_duplicate: true,
                                    },
                                )?;
                                day_bucket.payments_given += 5_000;
                                day_bucket.cash_outflows += 5_000;
                                *oracle.customer_balances.get_mut(cid).unwrap() += 5_000;
                            } else {
                                create_adjustment_in_tx(
                                    &tx,
                                    CreateAdjustmentInput {
                                        customer_id: cid.clone(),
                                        direction: "receivable".into(),
                                        amount_paise: 500,
                                        date: Some(d_str.clone()),
                                        notes: "Fee".into(),
                                        receipt_attachment_id: None,
                                        idempotency_key: format!("c20-tx-{global_idx:09}"),
                                    },
                                )?;
                                day_bucket.adjustments_income += 500;
                                *oracle.customer_balances.get_mut(cid).unwrap() += 500;
                            }
                            total_posted_tx += 1;
                        } else {
                            // Payment received (op_mod 13..18 -> 6/20 = 30% of volume)
                            let amt = 15_000i64;
                            create_payment_in_tx(
                                &tx,
                                CreatePaymentInput {
                                    customer_id: cid.clone(),
                                    payment_type: "received".into(),
                                    payment_method: if k % 2 == 0 { "upi" } else { "cash" }.into(),
                                    amount_paise: amt,
                                    reference_no: String::new(),
                                    date: Some(d_str.clone()),
                                    notes: None,
                                    receipt_attachment_id: None,
                                    idempotency_key: format!("c20-tx-{global_idx:09}"),
                                    allow_duplicate: true,
                                },
                            )?;
                            day_bucket.payments_received += i128::from(amt);
                            day_bucket.cash_inflows += i128::from(amt);
                            *oracle.customer_balances.get_mut(cid).unwrap() -= i128::from(amt);
                            total_posted_tx += 1;
                        }
                    }

                    // Periodic expense every 2 days (50% paid later, 50% immediate)
                    if d_off % 2 == 0 {
                        let e_amt = 2_500i64;
                        let paid_now = (d_off % 4) == 0;
                        create_expense_in_tx(
                            &tx,
                            CreateExpenseInput {
                                expense_date: Some(d_str.clone()),
                                category: "Operations".into(),
                                description: "Daily ops".into(),
                                amount_paise: e_amt,
                                payment_method: "cash".into(),
                                is_paid: paid_now,
                                vendor_name: None,
                                receipt_attachment_id: None,
                                notes: None,
                                idempotency_key: Some(format!("c20-exp-{d_off:05}")),
                            },
                        )?;
                        day_bucket.operating_expenses += i128::from(e_amt);
                        if paid_now {
                            day_bucket.expense_payments += i128::from(e_amt);
                            day_bucket.cash_outflows += i128::from(e_amt);
                        }
                    }

                    assert_eq!(total_posted_tx - posts_before_day, tx_per_day as i64);
                    // Periodic edit and reversal on an eligible party; parties 0–4 remain on legal hold.
                    if d_off > 0 && d_off % 365 == 0 {
                        let s_edit = post_sale_in_tx(
                            &tx,
                            PostSaleInput {
                                customer_id: party_ids[20].clone(),
                                sale_type: "sent".into(),
                                items: vec![SaleItemInput {
                                    product_id: None,
                                    name: "Annual Edit".into(),
                                    unit: "Pcs".into(),
                                    qty_milli: 1_000,
                                    price_paise: 5_000,
                                    discount_paise: 0,
                                    tax_bps: 0,
                                    hsn_code: String::new(),
                                    direct_cost_paise: Some(2_000),
                                }],
                                transportation_cost_paise: 0,
                                bill_discount_paise: 0,
                                cgst_paise: 0,
                                sgst_paise: 0,
                                igst_paise: 0,
                                paid_amount_paise: 0,
                                payment_method: None,
                                reference_no: String::new(),
                                date: Some(d_str.clone()),
                                receipt_attachment_id: None,
                                idempotency_key: format!("c20-ed-{d_off:05}"),
                                notes: String::new(),
                            },
                        )?;
                        update_sale_in_tx(
                            &tx,
                            UpdateSaleInput {
                                tx_id: s_edit.tx_id.clone(),
                                expected_revision: 1,
                                customer_id: party_ids[20].clone(),
                                sale_type: "sent".into(),
                                items: vec![SaleItemInput {
                                    product_id: None,
                                    name: "Annual Edit".into(),
                                    unit: "Pcs".into(),
                                    qty_milli: 1_000,
                                    price_paise: 6_000,
                                    discount_paise: 0,
                                    tax_bps: 0,
                                    hsn_code: String::new(),
                                    direct_cost_paise: Some(2_000),
                                }],
                                transportation_cost_paise: 0,
                                bill_discount_paise: 0,
                                cgst_paise: 0,
                                sgst_paise: 0,
                                igst_paise: 0,
                                reference_no: String::new(),
                                date: Some(d_str.clone()),
                                receipt_attachment_id: None,
                                notes: "Edited".into(),
                            },
                        )?;
                        reverse_transaction_in_tx(
                            &tx,
                            ReverseTransactionInput {
                                original_tx_id: s_edit.tx_id,
                                reason: "Yearly test reversal".into(),
                                date: Some(d_str.clone()),
                                idempotency_key: format!("c20-rev-{d_off:05}"),
                            },
                        )?;
                        total_posted_tx += 2; // orig + reversal tx row
                        total_reversals_pairs += 1;
                    }
                }
                if workdays {
                    tx.execute(
                        "INSERT INTO app_metadata (key,value) VALUES ('qa_last_calendar_day', ?1)
                         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        [day_end.to_string()],
                    )?;
                    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
                    checkpoint::record_posting(&tx, day_end, &checkpoint::Counters {
                        weekdays: working_days, posted: total_posted_tx,
                        deleted: total_deleted_tx, reversals: total_reversals_pairs,
                    }, &oracle)?;
                }
                tx.commit()?;
                // Simulate natural 7-day rolling Entry retention cleanup after each batch
                purge_expired_entry_activity_at(
                    conn,
                    if workdays {
                        start_day + Duration::days(day_end as i64 - 1)
                    } else {
                        NaiveDate::from_ymd_opt(2099, 1, 1).unwrap()
                    },
                )?;
                Ok(())
            })
            .unwrap();
        }

        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        if let Some(desktop) = desktop.as_ref().filter(|_| day_end > desktop_restarts) {
            if !needs_posting {
                state.with_conn(|conn| {
                    purge_expired_entry_activity_at(conn, start_day + Duration::days(day_end as i64 - 1))?;
                    Ok(())
                }).unwrap();
            }
            drop(state);
            let proof = desktop.restart(&fixture, day_end, checkpoint::FISCAL.iter().any(|(day, _)| *day == day_end));
            state = open();
            state.with_conn(|conn| {
                let marker: String = conn.query_row(
                    "SELECT value FROM app_metadata WHERE key='qa_last_calendar_day'", [], |row| row.get(0),
                )?;
                assert_eq!(marker, day_end.to_string());
                let lower = (day_start * tx_per_day) as i64;
                let upper = (day_end * tx_per_day) as i64;
                let daily: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM transactions WHERE idempotency_key >= ?1 AND idempotency_key < ?2",
                    params![format!("c20-tx-{lower:09}"), format!("c20-tx-{upper:09}")], |row| row.get(0),
                )?;
                let d = start_day + Duration::days(day_start as i64);
                let expected = if d.weekday().number_from_monday() <= 5 { tx_per_day as i64 } else { 0 };
                assert_eq!(daily, expected, "acknowledged business postings on {d}");
                assert_eq!(conn.execute(
                    "UPDATE qa_workday_daily SET restart_proof=?1 WHERE day=?2 AND restart_proof IS NULL",
                    params![serde_json::to_string(&proof).unwrap(), day_end as i64],
                )?, 1);
                Ok(())
            }).unwrap();
            desktop_restarts += 1;
            if day_end == 1 || day_end % 20 == 0 {
                eprintln!("WORKDAY_PROGRESS calendar_days={day_end} working_days={working_days} posted={total_posted_tx} desktop_restarts={desktop_restarts}");
            }
        }

        day_start = day_end;
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        let needs_fiscal = !workdays || day_end > finished_fiscal_day;
        #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
        let needs_fiscal = true;
        if let Some((_, year)) = fiscal_checkpoints.iter().find(|(days, _)| needs_fiscal && *days == day_end) {
            let tag = format!("Y{year}");
            let fy_tag = tag.as_str();
            eprintln!(
                "CAMPAIGN_A_MILESTONE_START year={year} days={day_end} posted={total_posted_tx}"
            );
            // On Y5: seed & permanently delete the marker customer ("ZEBRA_SYNTHETIC_20YR_SECRET_88421")
            if fy_tag == "Y5" {
                state
                    .with_conn(|conn| {
                        // Bring marker party balance to exact 0, create edit audit row, then permanently delete it!
                        let cur_bal = oracle.customer_balances[&marker_party_id];
                        if cur_bal > 0 {
                            create_payment_in_tx(
                                conn,
                                CreatePaymentInput {
                                    customer_id: marker_party_id.clone(),
                                    payment_type: "received".into(),
                                    payment_method: "bank".into(),
                                    amount_paise: cur_bal as i64,
                                    reference_no: marker_ref.into(),
                                    date: Some("2011-05-01".into()),
                                    notes: Some(marker_party_name.into()),
                                    receipt_attachment_id: None,
                                    idempotency_key: "c20-zebra-settle".into(),
                                    allow_duplicate: true,
                                },
                            )?;
                            let d = oracle.days.entry("2011-05-01".into()).or_default();
                            d.payments_received += cur_bal;
                            d.cash_inflows += cur_bal;
                            *oracle.customer_balances.get_mut(&marker_party_id).unwrap() = 0;
                            total_posted_tx += 1;
                        } else if cur_bal < 0 {
                            let pay_amt = -cur_bal;
                            create_payment_in_tx(
                                conn,
                                CreatePaymentInput {
                                    customer_id: marker_party_id.clone(),
                                    payment_type: "paid".into(),
                                    payment_method: "bank".into(),
                                    amount_paise: pay_amt as i64,
                                    reference_no: marker_ref.into(),
                                    date: Some("2011-05-01".into()),
                                    notes: Some(marker_party_name.into()),
                                    receipt_attachment_id: None,
                                    idempotency_key: "c20-zebra-settle2".into(),
                                    allow_duplicate: true,
                                },
                            )?;
                            let d = oracle.days.entry("2011-05-01".into()).or_default();
                            d.payments_given += pay_amt;
                            d.cash_outflows += pay_amt;
                            *oracle.customer_balances.get_mut(&marker_party_id).unwrap() = 0;
                            total_posted_tx += 1;
                        }
                        Ok(())
                    })
                    .unwrap();

                let mut guard = state.conn.lock().unwrap();
                let conn = guard.as_mut().unwrap();
                let p_del_cust = preview_cleanup(
                    conn,
                    CleanupPreviewRequest {
                        operation: "PERMANENT_DELETE_CUSTOMER".into(),
                        customer_id: Some(marker_party_id.clone()),
                        cutoff_date: None,
                        period_key: None,
                        period_label: None,
                        start_date: None,
                        end_date: None,
                        notes: None,
                    },
                )
                .unwrap();
                let ex = execute_cleanup(
                    conn,
                    &state.paths,
                    &account_id,
                    CleanupExecuteRequest {
                        preview_id: p_del_cust.preview_id,
                        pin: "OwnerPin@2026".into(),
                        confirmation_phrase: CONFIRMATION_PHRASE.into(),
                        acknowledge_backup_copies: true,
                    },
                )
                .unwrap();
                total_deleted_tx += ex.deleted_transactions;
                oracle
                    .deleted_customer_ids
                    .insert(marker_party_id.clone(), true);
                run_automatic_housekeeping(conn, &state.paths).unwrap();
            }

            // On Y5, Y10, Y15: archive/delete pre-cutoff unlocked records (simulating realistic 5-year business cleanups)
            if matches!(fy_tag, "Y5" | "Y10" | "Y15") {
                let cutoff = match fy_tag {
                    "Y5" => "2010-04-01",
                    "Y10" => "2015-04-01",
                    _ => "2020-04-01",
                };
                let mut guard = state.conn.lock().unwrap();
                let conn = guard.as_mut().unwrap();
                let cutoff_done = workdays && conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM data_cleanup_audit
                        WHERE operation='DELETE_RECORDS_BEFORE_DATE' AND cutoff_date=?1 AND status='COMMITTED')",
                    [cutoff], |r| r.get::<_, bool>(0),
                ).unwrap();
                if !cutoff_done {
                let prev = preview_cleanup(
                    conn,
                    CleanupPreviewRequest {
                        operation: "DELETE_RECORDS_BEFORE_DATE".into(),
                        customer_id: None,
                        cutoff_date: Some(cutoff.into()),
                        period_key: None,
                        period_label: None,
                        start_date: None,
                        end_date: None,
                        notes: None,
                    },
                )
                .unwrap();
                if prev.can_execute {
                    let ex = execute_cleanup(
                        conn,
                        &state.paths,
                        &account_id,
                        CleanupExecuteRequest {
                            preview_id: prev.preview_id,
                            pin: "OwnerPin@2026".into(),
                            confirmation_phrase: CONFIRMATION_PHRASE.into(),
                            acknowledge_backup_copies: true,
                        },
                    )
                    .unwrap();
                    total_deleted_tx += ex.deleted_transactions;
                }
                }
                // Carry forward on the same 5 parties after each cutoff.
                for cid in &party_ids[15..20] {
                    if workdays && conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM data_cleanup_audit
                           WHERE operation='RESET_CUSTOMER_WITH_BALANCE' AND status='COMMITTED'
                             AND target_party_id=?1 AND cleanup_generation > (
                                SELECT cleanup_generation FROM data_cleanup_audit
                                WHERE operation='DELETE_RECORDS_BEFORE_DATE' AND cutoff_date=?2
                             ))",
                        params![cid, cutoff], |r| r.get::<_, bool>(0),
                    ).unwrap() {
                        continue;
                    }
                    let p_cf = preview_cleanup(
                        conn,
                        CleanupPreviewRequest {
                            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                            customer_id: Some(cid.clone()),
                            cutoff_date: None,
                            period_key: None,
                            period_label: None,
                            start_date: None,
                            end_date: None,
                            notes: None,
                        },
                    )
                    .unwrap();
                    if p_cf.can_execute {
                        let ex = execute_cleanup(
                            conn,
                            &state.paths,
                            &account_id,
                            CleanupExecuteRequest {
                                preview_id: p_cf.preview_id,
                                pin: "OwnerPin@2026".into(),
                                confirmation_phrase: CARRY_FORWARD_CONFIRMATION_PHRASE.into(),
                                acknowledge_backup_copies: true,
                            },
                        )
                        .unwrap();
                        total_deleted_tx += ex.deleted_transactions;
                    }
                }
                let _ = run_automatic_housekeeping(conn, &state.paths).unwrap();
            }

            // At Y20: optimize DB, verify mutually exclusive counts, shadow oracle, marker zero-leak, backup + restore!
            state
                .with_conn(|conn| {
                    oracle.verify_checkpoint(conn, fy_tag);
                    verify_db_integrity(conn)?;
                    assert!(verify_foreign_keys(conn)?);
                    print_44_table_audit(conn, &state.paths.db_path, fy_tag);
                    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
                    if workdays {
                        let replay = checkpoint::Replay::from_schedule(&party_ids, day_end, day_end)
                            .verify(conn, &party_ids, fy_tag);
                        assert_eq!((working_days, total_posted_tx, total_reversals_pairs),
                            (replay.weekdays, replay.posted, replay.reversals));
                        assert_eq!(oracle.days, replay.oracle.days);
                        assert_eq!(oracle.customer_balances, replay.oracle.customer_balances);
                        total_deleted_tx = replay.deleted;
                        conn.execute("UPDATE qa_workday_position SET fiscal_day=?1 WHERE id=1", [day_end as i64])?;
                        finished_fiscal_day = day_end;
                    }
                    Ok(())
                })
                .unwrap();
        }
    }

    let expected_base = if workdays { working_days * tx_per_day } else { total_days * tx_per_day };
    assert!(total_posted_tx >= expected_base as i64);

    // Final Y20 checks: database optimization + marker leak scan + local backup + encrypted .hisab.enc + restore verification
    let opt = optimize_database(&state).unwrap();
    let enc_tmp = TempDir::new().unwrap();
    let bkp = state
        .with_conn(|conn| {
            // Scan zero leakage of marker party across key tables
            let cust_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM customers WHERE name LIKE ?1",
                [format!("%{marker_party_name}%")],
                |r| r.get(0),
            )?;
            let tx_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM transactions WHERE notes LIKE ?1 OR reference_no LIKE ?2",
                params![format!("%{marker_party_name}%"), format!("%{marker_ref}%")],
                |r| r.get(0),
            )?;
            let je_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM journal_entries WHERE narration LIKE ?1",
                [format!("%{marker_party_name}%")],
                |r| r.get(0),
            )?;
            let party_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM historical_party_daily_summaries WHERE customer_id = ?1 OR customer_name LIKE ?2",
                params![&marker_party_id, format!("%{marker_party_name}%")],
                |r| r.get(0),
            )?;
            let au_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM audit_log WHERE details_json LIKE ?1 OR details_json LIKE ?2",
                params![format!("%{marker_party_name}%"), format!("%{marker_ref}%")],
                |r| r.get(0),
            )?;
            let ca_leaks: i64 = conn.query_row(
                "SELECT COUNT(*) FROM data_cleanup_audit WHERE target_party_id = ?1 OR scope_label LIKE ?2",
                params![&marker_party_id, format!("%{marker_party_name}%")],
                |r| r.get(0),
            )?;
            assert_eq!(
                cust_leaks + tx_leaks + je_leaks + party_leaks + au_leaks + ca_leaks,
                0,
                "Deleted party marker leaked across DB tables!"
            );

            // Mutually exclusive record count check: active non-opening + deleted == total_posted
            let active_non_opening: i64 = conn.query_row(
                "SELECT COUNT(*) FROM transactions WHERE category != 'OPENING'",
                [],
                |r| r.get(0),
            )?;
            let archived_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM statutory_archived_transactions",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(
                active_non_opening + total_deleted_tx + archived_cnt,
                total_posted_tx,
                "Record accounting mismatch: active({active_non_opening}) + deleted({total_deleted_tx}) + archived({archived_cnt}) != posted({total_posted_tx})"
            );

            // Check Sales Trends across last 10 FYs (ending 2027-03-31) matches ShadowOracle!
            let as_of = NaiveDate::from_ymd_opt(2027, 3, 31).unwrap();
            let tr = get_sales_trends_as_of(conn, "yearly", as_of)?;
            let sum_net: i64 = tr.buckets.iter().map(|b| b.net_sales_paise).sum();
            assert_eq!(tr.total_net_sales_paise, sum_net);
            let exp_win = oracle.totals_in(Some(&tr.start_date), Some(&tr.end_date));
            assert_eq!(
                i128::from(tr.total_net_sales_paise),
                exp_win.gross_sales - exp_win.sales_returns
            );

            backup::create_backup(conn, &state.paths, None, "y20_final")
        })
        .unwrap();

    let enc_path = enc_tmp.path().join("y20_final.hisab.enc");
    let enc_sum = encrypt_backup_folder_to_file_with_options(
        std::path::Path::new(&bkp.path),
        &enc_path,
        "Y20Recovery#2026",
        "biz20",
        "20Yr Enterprise",
        &bkp.backup_id,
        &bkp.created_at,
        "fp20",
        false,
    )
    .unwrap();

    let decrypted = enc_tmp.path().join("verified");
    decrypt_backup_file_to_folder(&enc_path, "Y20Recovery#2026", &decrypted).unwrap();
    let restore_dir = TempDir::new().unwrap();
    let restored = AppState::initialize_with_secrets(
        restore_dir.path().to_path_buf(),
        Arc::new(MemorySecretStore::new()),
    )
    .unwrap();
    restored.restore_from_backup_folder(&decrypted).unwrap();
    restored
        .with_conn(|conn| {
            oracle.verify_checkpoint(conn, "RESTORED");
            verify_db_integrity(conn)?;
            assert!(verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();

    // Verify the original fixture separately after reopening its dataset.
    drop(state);
    let restarted = AppState::initialize_with_secrets(
        fixture,
        Arc::new(MemorySecretStore::new()),
    )
    .unwrap();
    restarted
        .with_conn(|conn| {
            oracle.verify_checkpoint(conn, "POST_RESTART");
            Ok(())
        })
        .unwrap();

    if workdays {
        let expected_days = (0..total_days).filter(|offset| {
            (start_day + Duration::days(*offset as i64)).weekday().number_from_monday() <= 5
        }).count();
        assert_eq!(working_days, expected_days);
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            assert_eq!(desktop_restarts, total_days);
            assert_eq!((working_days, working_days * tx_per_day), (5_218, 1_043_600));
            let proof = checkpoint::Replay::from_schedule(&party_ids, total_days, total_days);
            restored.with_conn(|conn| {
                proof.verify(conn, &party_ids, "ENCRYPTED_RESTORE");
                let restarts: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM qa_workday_daily WHERE restart_proof IS NOT NULL", [], |r| r.get(0),
                )?;
                assert_eq!(restarts as usize + checkpoint::LEGACY_RESTARTED, total_days);
                Ok(())
            }).unwrap();
            let artifacts = root.as_ref().unwrap().join("completed-artifacts");
            std::fs::create_dir_all(&artifacts).unwrap();
            let artifact = artifacts.join("y20_final.hisab.enc");
            assert!(!artifact.exists());
            std::fs::rename(&enc_path, &artifact).unwrap();
            eprintln!("WORKDAY_ENCRYPTED_RESTORE path={}", artifact.display());
            eprintln!("WORKDAY_COMPLETE calendar_days={total_days} working_days={working_days} planned_postings={} desktop_restarts={desktop_restarts}", working_days*tx_per_day);
        }
    }

    eprintln!(
        "CAMPAIGN_A_COMPLETE: elapsed_s={:.1}, posted_tx={total_posted_tx}, deleted_tx={total_deleted_tx}, reversal_pairs={total_reversals_pairs}, db_before_opt_mb={:.1}, db_after_opt_mb={:.1}, enc_plaintext_mb={:.1}, enc_cipher_mb={:.1}, rss_mb={:.1}",
        t_start.elapsed().as_secs_f64(),
        opt.before_db_bytes as f64 / (1024.0 * 1024.0),
        opt.after_db_bytes as f64 / (1024.0 * 1024.0),
        enc_sum.header.plaintext_size_bytes as f64 / (1024.0 * 1024.0),
        enc_sum.ciphertext_size_bytes as f64 / (1024.0 * 1024.0),
        read_rss_mb()
    );
}

#[test]
#[ignore = "spawns and terminates a disposable fixture writer before SQLite commits"]
fn interrupted_payment_transaction_rolls_back_on_process_death() {
    use std::{fs, process::Command, thread, time::Duration};

    const CHILD_DATASET: &str = "HISAB_QA_INTERRUPTED_PAYMENT_DATASET";
    let open = |path| {
        AppState::initialize_with_secrets(path, Arc::new(MemorySecretStore::new())).unwrap()
    };
    let post = |conn: &Connection, party_id: &str, key: &str, amount_paise| {
        create_payment_in_tx(conn, CreatePaymentInput {
            customer_id: party_id.to_owned(),
            payment_type: "received".into(),
            payment_method: "cash".into(),
            amount_paise,
            reference_no: key.into(),
            date: Some("2026-12-10".into()),
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: key.into(),
            allow_duplicate: false,
        })
    };

    if let Some(path) = std::env::var_os(CHILD_DATASET) {
        let path = std::path::PathBuf::from(path);
        assert!(path.join("interrupted-payment-fixture").is_file());
        let state = open(path.clone());
        state.with_conn::<_, ()>(|conn| {
            let id: String = conn.query_row(
                "SELECT id FROM customers WHERE name='Interrupted Payment QA'", [], |row| row.get(0)
            )?;
            let tx = conn.unchecked_transaction()?;
            post(&tx, &id, "pending-crashed-payment", 567)?;
            tx.cache_flush()?;
            fs::write(path.join("writer-ready"), "uncommitted payment pages flushed").unwrap();
            loop {
                thread::park();
            }
        }).unwrap();
        unreachable!();
    }

    let fixture = TempDir::new().unwrap();
    fs::write(fixture.path().join("interrupted-payment-fixture"), "synthetic QA").unwrap();
    let state = open(fixture.path().to_path_buf());
    let id = state.with_conn(|conn| {
        let party = create_customer_in_tx(conn, CreateCustomerInput {
            name: "Interrupted Payment QA".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: None,
            opening_date: None,
        })?;
        let tx = conn.unchecked_transaction()?;
        post(&tx, &party.id, "committed-qa-payment", 123)?;
        tx.commit()?;
        Ok(party.id)
    }).unwrap();
    drop(state);

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["interrupted_payment_transaction_rolls_back_on_process_death", "--ignored", "--exact"])
        .env(CHILD_DATASET, fixture.path())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let reached_write = loop {
        if fixture.path().join("writer-ready").exists() {
            break true;
        }
        if child.try_wait().unwrap().is_some() || Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(25));
    };
    if child.try_wait().unwrap().is_none() {
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
    }
    assert!(reached_write, "child did not flush the uncommitted payment before interruption");

    let recovered = open(fixture.path().to_path_buf());
    recovered.with_conn(|conn| {
        let actual = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(amount_paise),0), MIN(idempotency_key)
             FROM transactions WHERE customer_id=?1 AND category='PAYMENT'",
            [&id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
        )?;
        assert_eq!(actual, (1, 123, "committed-qa-payment".into()));
        let due: i64 = conn.query_row(
            "SELECT current_due_paise FROM customers WHERE id=?1", [&id], |r| r.get(0),
        )?;
        assert_eq!(due, -123);
        let journal = conn.query_row(
            "SELECT COUNT(*), SUM(debit_paise), SUM(credit_paise)
             FROM journal_lines WHERE entry_id IN
               (SELECT id FROM journal_entries WHERE source_type='PAYMENT')",
            [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        )?;
        assert_eq!(journal, (2, 123, 123));
        verify_db_integrity(conn)?;
        assert!(verify_foreign_keys(conn)?);
        Ok(())
    }).unwrap();
}
