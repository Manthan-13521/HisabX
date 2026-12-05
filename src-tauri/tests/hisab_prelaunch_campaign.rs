//! Opt-in production-service scale QA. Run with `--ignored --nocapture`.
use chrono::{Datelike, Days, NaiveDate};
use hisab_desktop_lib::{
    auth::{change_password, login},
    backup::{create_backup, validate_and_restore_backup},
    db::{open_connection, DbPaths},
    models::*,
    services::{
        accounting::*, analytics, customers, data_management::*, engine, expenses, labour, ledger,
        product_catalog,
    },
    state::AppState,
};
use rusqlite::Connection;
use std::{collections::BTreeMap, path::Path, time::Instant};

const SEED: u64 = 0x510A_2026_1205;
const PARTIES: usize = 500;
const WORKERS: usize = 24;
const CLEANUP_CUTOFF: &str = "2018-04-01";
const REPORT_WINDOWS: [(&str, &str, &str); 3] = [
    ("leap_day", "2016-02-29", "2016-02-29"),
    ("seasonal_month", "2024-04-01", "2024-04-30"),
    ("cross_financial_year", "2018-03-26", "2018-04-07"),
];

#[derive(Default, Debug)]
struct Totals {
    revenue: i64,
    cost: i64,
    expenses: i64,
    gst: i64,
    cash_in: i64,
    cash_out: i64,
    accounts: BTreeMap<&'static str, (i64, i64)>,
}
impl Totals {
    fn post(&mut self, code: &'static str, debit: i64, credit: i64) {
        let entry = self.accounts.entry(code).or_default();
        entry.0 += debit;
        entry.1 += credit;
    }
    fn check_reports(&self, conn: &Connection, start: Option<&str>, end: Option<&str>) {
        let pnl = get_profit_and_loss(conn, start, end).unwrap();
        assert_eq!(
            pnl.sales_revenue_paise, self.revenue,
            "sales, {start:?} through {end:?}"
        );
        assert_eq!(pnl.recorded_direct_cost_paise, self.cost, "direct cost");
        assert_eq!(
            pnl.operating_expenses_paise, self.expenses,
            "operating expenses"
        );
        let cash = get_cash_flow(conn, start, end).unwrap();
        assert_eq!(cash.total_cash_in_paise, self.cash_in, "cash inflows");
        assert_eq!(cash.total_cash_out_paise, self.cash_out, "cash outflows");
        assert_eq!(
            cash.net_cash_flow_paise,
            self.cash_in - self.cash_out,
            "net cash"
        );
    }
}

fn counts(conn: &Connection) -> BTreeMap<String, i64> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap();
    stmt.query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|name| {
            let name = name.unwrap();
            let sql = format!("SELECT count(*) FROM \"{}\"", name.replace('"', "\"\""));
            let count = conn.query_row(&sql, [], |row| row.get(0)).unwrap();
            (name, count)
        })
        .collect()
}

fn assert_parties(conn: &Connection, parties: &[String], balances: &[i64]) {
    for (id, expected) in parties.iter().zip(balances) {
        let actual = customers::get_customer_by_id(conn, id).unwrap();
        assert_eq!(actual.current_due_paise, *expected, "party {}", actual.name);
    }
}

fn check_trial(conn: &Connection, expected: &Totals) {
    let trial = get_trial_balance(conn, None).unwrap();
    assert!(trial.is_balanced);
    for row in &trial.rows {
        assert_eq!(
            (row.debit_paise, row.credit_paise),
            expected
                .accounts
                .get(row.account_id.as_str())
                .copied()
                .unwrap_or_default(),
            "account {}",
            row.account_id
        );
    }
    for id in expected.accounts.keys() {
        assert!(
            trial.rows.iter().any(|row| row.account_id == *id),
            "missing account {id}"
        );
    }
}

fn benchmark_queries(conn: &Connection, party: &str, label: &str) {
    use hisab_desktop_lib::services::customer_export;
    let measure =
        |step, start: Instant| println!("{label}_{step}_ms={}", start.elapsed().as_millis());
    let start = Instant::now();
    let page = customers::list_customers(
        conn,
        &CustomerListFilter {
            search: Some("Fan Supplier".into()),
            page: Some(2),
            limit: Some(25),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.total, 100);
    assert_eq!(page.data.len(), 25);
    measure("party_search_page", start);
    let start = Instant::now();
    assert_eq!(
        product_catalog::list_products(conn, Some("Motor coil"), false)
            .unwrap()
            .len(),
        1
    );
    measure("catalog_search", start);
    let start = Instant::now();
    let ledger = ledger::list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(party.into()),
            page: Some(2),
            limit: Some(25),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(ledger.data.len() <= 25);
    measure("party_ledger_page", start);
    let export = CustomerHistoryExportFilter {
        customer_id: party.into(),
        ..Default::default()
    };
    let start = Instant::now();
    let pdf = customer_export::export_customer_history_pdf(conn, &export).unwrap();
    assert!(pdf.size_bytes > 500);
    measure("customer_pdf", start);
    let start = Instant::now();
    let xlsx = customer_export::export_customer_history_xlsx(conn, &export).unwrap();
    assert!(xlsx.size_bytes > 500);
    measure("customer_xlsx", start);
    println!(
        "{label}_export_bytes pdf={} xlsx={}",
        pdf.size_bytes, xlsx.size_bytes
    );
}

fn exercise_worker_ledger(
    conn: &mut Connection,
    paths: &DbPaths,
    workers: &[String],
    account: &str,
    pin: &str,
) {
    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Kolkata)
        .date_naive();
    let month = today.format("%Y-%m").to_string();
    let date = today.to_string();
    labour::mark_attendance_with_ref(
        conn,
        MarkAttendanceInput {
            date: date.clone(),
            records: workers
                .iter()
                .map(|id| AttendanceItemInput {
                    labour_id: id.clone(),
                    status: "present".into(),
                    overtime_paise: 0,
                })
                .collect(),
        },
        &month,
    )
    .unwrap();
    for (i, id) in workers.iter().enumerate() {
        let cash = if i % 2 == 0 {
            25_000
        } else {
            50_000 + i as i64 * 100
        };
        labour::pay_labour(
            conn,
            PayLabourInput {
                labour_id: id.clone(),
                month: Some(month.clone()),
                amount_paise: cash,
                overtime_paise: 0,
                bonus_paise: 0,
                deduction_paise: 0,
                advance_deducted_paise: 0,
                payment_method: Some("bank".into()),
                payment_date: Some(date.clone()),
                notes: None,
                idempotency_key: Some(format!("hisab-qa-payroll-{i:04}")),
            },
        )
        .unwrap();
        if i % 2 == 1 {
            labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: id.clone(),
                    amount_paise: 8_000,
                    entry_date: Some(date.clone()),
                    payment_method: Some("cash".into()),
                    notes: None,
                    idempotency_key: Some(format!("hisab-qa-advance-{i:04}")),
                },
            )
            .unwrap();
        }
    }
    let verify = |conn: &Connection| {
        let register =
            labour::get_payroll_register_with_ref(conn, Some(&month), None, Some(&date)).unwrap();
        assert_eq!(register.active_months.len(), 3);
        assert_eq!(register.workers.len(), workers.len());
        for (i, id) in workers.iter().enumerate() {
            let row = register.workers.iter().find(|row| row.id == *id).unwrap();
            let expected = if i % 2 == 0 {
                (25_000 + i as i64 * 100, 0)
            } else {
                (0, 8_000)
            };
            assert_eq!(
                (row.outstanding_wages_paise, row.available_advance_paise),
                expected,
                "worker {i}"
            );
        }
    };
    verify(conn);
    for id in workers.iter().take(2) {
        let preview = preview_cleanup(
            conn,
            CleanupPreviewRequest {
                operation: "RESET_WORKER_LEDGER".into(),
                customer_id: Some(id.clone()),
                cutoff_date: None,
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert!(
            preview.can_execute,
            "worker cleanup preview: {:?}",
            preview.blockers
        );
        execute_cleanup(
            conn,
            paths,
            account,
            CleanupExecuteRequest {
                preview_id: preview.preview_id,
                pin: pin.into(),
                confirmation_phrase: CONFIRMATION_PHRASE.into(),
                acknowledge_backup_copies: true,
            },
        )
        .unwrap();
        verify(conn);
    }
    println!("worker_oracle_reconciled={} workers_reset=2", workers.len());
}

fn bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

#[test]
#[ignore = "opt-in million-record pre-launch workload"]
fn production_services_million_record_campaign() {
    let max =
        std::env::var("HISAB_QA_OPERATIONS").map_or(1_000_000, |s| s.parse::<usize>().unwrap());
    assert!(max >= 1000);
    std::env::set_var("HISAB_FAIL_CLOSED_ISOLATION", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let temp = tempfile::tempdir().unwrap();
    let paths = DbPaths::from_data_dir(temp.path().to_owned()).unwrap();
    let clock = Instant::now();
    let state = AppState::initialize(temp.path().to_owned()).unwrap();
    println!(
        "startup_ms={} seed={SEED:#x} requested={max}",
        clock.elapsed().as_millis()
    );
    drop(state);
    let mut conn = open_connection(&paths.db_path).unwrap();
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
        [],
    )
    .unwrap();
    let account: String = conn
        .query_row(
            "SELECT id FROM auth_account WHERE username='business'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // Only the synthetic bootstrap credential is seeded directly. Financial data uses application services.
    let initial = "HisabSyntheticBootstrap#1";
    let pin = "HisabSyntheticQA#2";
    conn.execute(
        "UPDATE auth_account SET password_hash=?1 WHERE id=?2",
        rusqlite::params![
            hisab_desktop_lib::auth::hash_password(initial).unwrap(),
            account
        ],
    )
    .unwrap();
    let session = login(&conn, "business", initial.into()).unwrap();
    change_password(&conn, &session.token, initial.into(), pin.into()).unwrap();

    let parties: Vec<_> = (0..PARTIES)
        .map(|i| {
            customers::create_customer(
                &mut conn,
                CreateCustomerInput {
                    name: format!(
                        "{} {i:03}",
                        if i % 5 == 0 {
                            "Fan Supplier"
                        } else {
                            "Fan Retailer"
                        }
                    ),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )
            .unwrap()
            .id
        })
        .collect();
    let products: Vec<_> = [
        "Ceiling fan",
        "Motor coil",
        "Fan regulator",
        "Blade set",
        "Bearing assembly",
    ]
    .into_iter()
    .map(|name| {
        product_catalog::upsert_product(
            &mut conn,
            UpsertProductCatalogInput {
                id: None,
                name: name.into(),
                unit: Some("Pcs".into()),
                default_sell_price_paise: Some(20_000),
                default_direct_cost_paise: Some(Some(10_000)),
                hsn_code: Some("8414".into()),
                default_gst_bps: Some(1800),
                is_active: Some(true),
            },
        )
        .unwrap()
    })
    .collect();
    let workers: Vec<_> = (0..WORKERS)
        .map(|i| {
            labour::create_labour_staff(
                &mut conn,
                CreateLabourInput {
                    name: format!("Assembly Worker {i:02}"),
                    role: Some("Assembly".into()),
                    phone: None,
                    wage_type: Some("DAILY".into()),
                    salary_paise: 50_000 + i as i64 * 100,
                    notes: None,
                },
            )
            .unwrap()
        })
        .collect();
    let mut balances = vec![0i64; PARTIES];
    let mut totals = Totals::default();
    let mut by_fy: BTreeMap<i32, Totals> = BTreeMap::new();
    let mut windows: [Totals; 3] = std::array::from_fn(|_| Totals::default());
    let mut exact_eligible = (0i64, 0i64);
    let mut rng = SEED;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let first = NaiveDate::from_ymd_opt(2012, 4, 1).unwrap();
    let dates: Vec<String> = (0..5113)
        .map(|n| first.checked_add_days(Days::new(n)).unwrap().to_string())
        .collect();
    let clock = Instant::now();
    let mut kinds = [0usize; 5];
    let mut sample_pay = None;
    for base in (0..max).step_by(500) {
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        for n in base..(base + 500).min(max) {
            let day = n * dates.len() / max;
            let date = &dates[day];
            let calendar = first.checked_add_days(Days::new(day as u64)).unwrap();
            let fy = calendar.year() - i32::from(calendar.month() < 4);
            let fy_tot = by_fy.entry(fy).or_default();
            let supplier = next() % 5 == 0;
            let party = (next() as usize % (PARTIES / 5)) * 5
                + if supplier { 0 } else { 1 + next() as usize % 4 };
            let r = next() % 100;
            if date.as_str() < CLEANUP_CUTOFF {
                if r < 91 {
                    exact_eligible.0 += 1;
                } else {
                    exact_eligible.1 += 1;
                }
            }
            let window_totals =
                windows
                    .iter_mut()
                    .zip(REPORT_WINDOWS)
                    .filter_map(|(totals, (_, start, end))| {
                        (date.as_str() >= start && date.as_str() <= end).then_some(totals)
                    });
            let totals_for_post = [&mut totals, fy_tot].into_iter().chain(window_totals);
            let method = ["cash", "bank", "upi"][next() as usize % 3];
            let cash = if method == "cash" { ACC_CASH } else { ACC_BANK };
            let key = format!("qa-scale-{n:010}");
            if r < 60 {
                let p = &products[next() as usize % products.len()];
                let qty = 1
                    + (next()
                        % if matches!(calendar.month(), 3..=6) {
                            18
                        } else {
                            10
                        }) as i64;
                let unit = 20_005 + (next() % 50_000) as i64;
                let discount = (n % 200) as i64;
                let subtotal = qty * unit - discount;
                let gst = if !supplier && fy >= 2018 && n % 7 == 0 {
                    (subtotal * 18 + 50) / 100
                } else {
                    0
                };
                let total = subtotal + gst;
                let paid = if n % 3 == 0 { total / 4 } else { 0 };
                let due = total - paid;
                let result = engine::post_sale_in_tx(
                    &tx,
                    PostSaleInput {
                        customer_id: parties[party].clone(),
                        sale_type: if supplier { "received" } else { "sent" }.into(),
                        items: vec![SaleItemInput {
                            product_id: Some(p.id.clone()),
                            name: p.name.clone(),
                            unit: "Pcs".into(),
                            qty_milli: qty * 1000,
                            price_paise: unit,
                            discount_paise: discount,
                            tax_bps: if gst > 0 { 1800 } else { 0 },
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(10_000),
                        }],
                        transportation_cost_paise: 0,
                        bill_discount_paise: 0,
                        cgst_paise: 0,
                        sgst_paise: 0,
                        igst_paise: gst,
                        paid_amount_paise: paid,
                        payment_method: (paid > 0).then(|| method.into()),
                        reference_no: String::new(),
                        date: Some(date.clone()),
                        receipt_attachment_id: None,
                        idempotency_key: key,
                        notes: String::new(),
                    },
                )
                .unwrap_or_else(|e| panic!("sale {n}: {e}"));
                assert_eq!(result.total_paise, total, "invoice total differs at {n}");
                kinds[usize::from(supplier)] += 1;
                balances[party] += if supplier { -due } else { due };
                for t in totals_for_post {
                    if supplier {
                        t.cash_out += paid;
                        t.post(ACC_PRODUCTS_RECEIVED, total, 0);
                        t.post(cash, 0, paid);
                        t.post(ACC_AR, 0, due);
                    } else {
                        t.revenue += subtotal;
                        t.gst += gst;
                        t.cost += qty * 10_000;
                        t.cash_in += paid;
                        t.post(ACC_SALES, 0, subtotal);
                        if gst > 0 {
                            t.post(ACC_OUTPUT_IGST, 0, gst);
                        }
                        t.post(cash, paid, 0);
                        t.post(ACC_AR, due, 0);
                    }
                }
            } else if r < 91 {
                // Unique amounts within each day avoid accidental duplicate warnings in the seeded stream.
                let amount = 10_000 + n as i64;
                let input = CreatePaymentInput {
                    customer_id: parties[party].clone(),
                    payment_type: if supplier { "paid" } else { "received" }.into(),
                    payment_method: method.into(),
                    amount_paise: amount,
                    reference_no: if n % 4096 == 0 {
                        format!("UTR-QA-{n}")
                    } else {
                        String::new()
                    },
                    date: Some(date.clone()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: key,
                    allow_duplicate: false,
                };
                if !input.reference_no.is_empty() {
                    sample_pay = Some(input.clone());
                }
                let (_, inserted) = ledger::create_payment_in_tx(&tx, input)
                    .unwrap_or_else(|e| panic!("payment {n}: {e}"));
                assert!(inserted);
                kinds[2 + usize::from(supplier)] += 1;
                balances[party] += if supplier { amount } else { -amount };
                for t in totals_for_post {
                    if supplier {
                        t.cash_out += amount;
                        t.post(cash, 0, amount);
                        t.post(ACC_AR, amount, 0);
                    } else {
                        t.cash_in += amount;
                        t.post(cash, amount, 0);
                        t.post(ACC_AR, 0, amount);
                    }
                }
            } else {
                let amount = 1100 + (next() % 70_001) as i64;
                expenses::create_expense_in_tx(
                    &tx,
                    CreateExpenseInput {
                        expense_date: Some(date.clone()),
                        category: "Electricity".into(),
                        description: "Fan assembly electricity".into(),
                        amount_paise: amount,
                        payment_method: method.into(),
                        is_paid: true,
                        vendor_name: None,
                        receipt_attachment_id: None,
                        notes: None,
                        idempotency_key: Some(key),
                    },
                )
                .unwrap();
                kinds[4] += 1;
                for t in totals_for_post {
                    t.expenses += amount;
                    t.cash_out += amount;
                    t.post(ACC_OPEX_ELECTRICITY, amount, 0);
                    t.post(cash, 0, amount);
                }
            }
        }
        tx.commit().unwrap();
        let done = (base + 500).min(max);
        if done % 100_000 == 0 || done == max {
            println!(
                "checkpoint services_posted={done} elapsed_s={:.2} db_bytes={} wal_bytes={}",
                clock.elapsed().as_secs_f64(),
                bytes(&paths.db_path),
                bytes(&paths.db_dir.join("hisab.db-wal"))
            );
        }
    }
    let before = counts(&conn);
    assert_eq!(before["transactions"] + before["expenses"], max as i64);
    println!(
        "service_mix sales/purchases/received/given/expenses={kinds:?} before_cleanup={before:?}"
    );
    let clock = Instant::now();
    assert_parties(&conn, &parties, &balances);
    check_trial(&conn, &totals);
    totals.check_reports(&conn, None, None);
    println!(
        "all_time_reconciliation_ms={} totals={totals:?}",
        clock.elapsed().as_millis()
    );
    for (fy, expected) in &by_fy {
        let started = Instant::now();
        expected.check_reports(
            &conn,
            Some(&format!("{fy}-04-01")),
            Some(&format!("{}-03-31", fy + 1)),
        );
        println!(
            "fy={fy} reconciliation_ms={}",
            started.elapsed().as_millis()
        );
    }
    for (expected, (label, from, to)) in windows.iter().zip(REPORT_WINDOWS) {
        let started = Instant::now();
        expected.check_reports(&conn, Some(from), Some(to));
        println!(
            "window={label} elapsed_ms={}",
            started.elapsed().as_millis()
        );
    }
    if let Some(mut input) = sample_pay {
        input.idempotency_key = "qa-scale-confirm-duplicate".into();
        let now = Instant::now();
        assert!(matches!(
            ledger::create_payment(&mut conn, input),
            Err(hisab_desktop_lib::error::AppError::Conflict(_))
        ));
        println!("duplicate_detection_ms={}", now.elapsed().as_millis());
    }
    let now = Instant::now();
    let dashboard = analytics::get_dashboard_stats(
        &conn,
        &DateRangeFilter {
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    println!("dashboard_ms={}", now.elapsed().as_millis());
    drop(dashboard);
    benchmark_queries(&conn, &parties[1], "before_cleanup");
    let now = Instant::now();
    let backup = create_backup(&conn, &paths, None, "manual").unwrap();
    println!("backup_ms={}", now.elapsed().as_millis());
    let restore_directory = tempfile::tempdir().unwrap();
    let restore_state = AppState::initialize(restore_directory.path().to_owned()).unwrap();
    let restore_paths = restore_state.paths.clone();
    drop(restore_state);
    let now = Instant::now();
    let _preserved_original =
        validate_and_restore_backup(&restore_paths, Path::new(&backup.path)).unwrap();
    let restored = Connection::open(&restore_paths.db_path).unwrap();
    assert_eq!(counts(&restored)["transactions"], before["transactions"]);
    assert_parties(&restored, &parties, &balances);
    check_trial(&restored, &totals);
    println!("restore_and_verify_ms={}", now.elapsed().as_millis());
    let now = Instant::now();
    let preview = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "DELETE_RECORDS_BEFORE_DATE".into(),
            cutoff_date: Some(CLEANUP_CUTOFF.into()),
            customer_id: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    assert!(
        preview.can_execute,
        "cleanup blockers: {:?}",
        preview.blockers
    );
    assert_eq!(
        (preview.transactions_to_delete, preview.expenses_to_delete),
        exact_eligible
    );
    println!("cleanup_preview_ms={}", now.elapsed().as_millis());
    let now = Instant::now();
    let cleanup = execute_cleanup(
        &mut conn,
        &paths,
        &account,
        CleanupExecuteRequest {
            preview_id: preview.preview_id,
            pin: pin.into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    );
    println!(
        "cleanup_result={cleanup:?} elapsed_ms={}",
        now.elapsed().as_millis()
    );
    assert_parties(&conn, &parties, &balances);
    check_trial(&conn, &totals);
    totals.check_reports(&conn, None, None);
    let after = counts(&conn);
    println!("after_cleanup={after:?} db_bytes={}", bytes(&paths.db_path));
    let cleanup = cleanup.expect("eligible cleanup did not commit");
    assert_eq!(
        (cleanup.deleted_transactions, cleanup.deleted_expenses),
        exact_eligible
    );
    let again = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "DELETE_RECORDS_BEFORE_DATE".into(),
            cutoff_date: Some(CLEANUP_CUTOFF.into()),
            customer_id: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    assert_eq!(
        (again.transactions_to_delete, again.expenses_to_delete),
        (0, 0)
    );
    assert!(!again.can_execute);
    println!("repeated_cleanup_found_no_additional_eligible_records");
    assert!(after["transactions"] < before["transactions"]);
    for (fy, expected) in &by_fy {
        expected.check_reports(
            &conn,
            Some(&format!("{fy}-04-01")),
            Some(&format!("{}-03-31", fy + 1)),
        );
    }
    for (expected, (label, from, to)) in windows.iter().zip(REPORT_WINDOWS) {
        expected.check_reports(&conn, Some(from), Some(to));
        println!("window_after_cleanup={label} reconciled");
    }
    benchmark_queries(&conn, &parties[1], "after_cleanup");
    if std::env::var_os("HISAB_QA_VERIFY_COMPACTION").is_some() {
        let free_pages = |conn: &Connection| {
            conn.query_row("PRAGMA freelist_count", [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        let pages_before = free_pages(&conn);
        assert!(pages_before > 0);
        drop(conn);
        let workspace = AppState::initialize(temp.path().to_owned()).unwrap();
        let started = Instant::now();
        let result =
            hisab_desktop_lib::services::housekeeping::optimize_database(&workspace).unwrap();
        assert!(result.after_db_bytes < result.before_db_bytes);
        assert_eq!(result.wal_after_bytes, 0);
        assert!(result.reclaimed_bytes > 0);
        workspace.with_conn(|db| {
            assert_eq!(free_pages(db), 0);
            assert_eq!(counts(db)["transactions"], after["transactions"]);
            assert_eq!(counts(db)["expenses"], after["expenses"]);
            assert_parties(db, &parties, &balances);
            check_trial(db, &totals);
            totals.check_reports(db, None, None);
            hisab_desktop_lib::db::verify_db_integrity(db)?;
            assert!(hisab_desktop_lib::db::verify_foreign_keys(db)?);
            let packed_backup = create_backup(db, &workspace.paths, None, "qa_compacted")?;
            let archive = hisab_desktop_lib::cloud::crypto::encrypt_backup_folder_to_file(
                Path::new(&packed_backup.path), &temp.path().join("compacted.hisab.enc"),
                "SyntheticArchivePass#2026", "synthetic", "Synthetic QA", &packed_backup.backup_id,
                &packed_backup.created_at, "synthetic",
            )?;
            assert!(archive.header.plaintext_size_bytes > 0);
            println!("compaction: sqlite_before={} sqlite_after={} wal_before={} wal_after={} freelist_before={} freelist_after={} gzip_bytes={} encrypted_bytes={} verified_elapsed_ms={}",
                result.before_db_bytes, result.after_db_bytes, result.wal_before_bytes, result.wal_after_bytes,
                pages_before, free_pages(db), archive.header.plaintext_size_bytes, archive.ciphertext_size_bytes,
                started.elapsed().as_millis());
            Ok(())
        }).unwrap();
        drop(workspace);
        conn = open_connection(&paths.db_path).unwrap();
    }

    exercise_worker_ledger(&mut conn, &paths, &workers, &account, pin);
    println!("final_table_counts={:?}", counts(&conn));
}
