//! Multi-scale benchmark harness (10K -> 50K -> 100K -> 1M -> 3M transactions)
//! Measures startup, page loading, deep pagination, search, diagnostics, exports, query plans,
//! storage size, CPU/wall time, and RSS cleanly against an isolated synthetic DB.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{Duration, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use hisab_desktop_lib::{
    cloud::secrets::{MemorySecretStore, SecretStore},
    models::{
        CustomerHistoryExportFilter, CustomerListFilter, DateRangeFilter, EntryActivityFilter,
        TransactionFilter,
    },
    services::{analytics, customer_export, customers, ledger, report_exports, system_health},
    state::AppState,
};
use rusqlite::params;
use std::time::Instant;
use std::{fs, path::Path, sync::Arc};
use tempfile::TempDir;

fn read_process_rss_kb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
        {
            return String::from_utf8_lossy(&out.stdout)
                .trim()
                .parse::<u64>()
                .unwrap_or(0);
        }
    }
    0
}

fn seed_up_to(
    conn: &rusqlite::Connection,
    cust_ids: &[String],
    from_idx: i64,
    to_idx: i64,
    sales_only: bool,
    entry_day: NaiveDate,
) {
    let base_date = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    conn.execute_batch("PRAGMA synchronous = OFF; PRAGMA wal_autocheckpoint = 0;")
        .unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    {
        let mut st_tx = tx
            .prepare_cached(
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
                    ?1, ?2, ?3, ?4,
                    ?5, ?6, ?7, 0,
                    0, 0, 0,
                    0, 0, 0, ?8,
                    ?9, ?10, ?11, NULL,
                    ?12, ?13, NULL, 0, NULL,
                    ?14, ?15, ?16,
                    ?17, ?17
                )",
            )
            .unwrap();
        let mut st_item = tx
            .prepare_cached(
                "INSERT INTO transaction_items (
                    transaction_id, line_order, product_id, name, unit,
                    qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
                ) VALUES (?1, 0, NULL, ?2, 'Pcs', 2000, 25000, 0, 0, '8414', 15000)",
            )
            .unwrap();

        let mut journal = tx.prepare_cached(
            "INSERT INTO journal_entries
             (id, entry_no, entry_date, entry_date_epoch_ms, source_type, source_id, narration, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?1, 'Synthetic scale entry', ?6)"
        ).unwrap();
        let mut lines = tx.prepare_cached(
            "INSERT INTO journal_lines (id, entry_id, account_id, party_id, debit_paise, credit_paise)
             VALUES (?1 || '-d', ?1, ?2, ?4, ?5, 0), (?1 || '-c', ?1, ?3, ?4, 0, ?5)"
        ).unwrap();
        let mut entry = tx.prepare_cached(
            "INSERT INTO entry_activity_log (tx_id, entry_date_ist, entered_at) VALUES (?1, ?2, ?3)"
        ).unwrap();
        let num_cust = cust_ids.len() as i64;
        for idx in from_idx..to_idx {
            let cid = &cust_ids[(idx % num_cust) as usize];
            let day_off = idx % 3650; // spread across 10 years
            let d = base_date - Duration::days(day_off);
            let date_str = d.format("%Y-%m-%d").to_string();
            let epoch_ms = d
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_local_timezone(Kolkata)
                .unwrap()
                .timestamp_millis()
                + idx % 1000;
            let is_sale = sales_only || (idx % 3) != 0;
            let tid = format!("sc-{idx:08}");
            let ts = format!("{date_str}T12:00:00+05:30");

            if is_sale {
                st_tx
                    .execute(params![
                        tid,
                        cid,
                        date_str,
                        epoch_ms,
                        "SALE",
                        "sent",
                        50_000i64,
                        50_000i64,
                        Option::<String>::None,
                        "",
                        if idx % 50 == 0 {
                            "Special Ceiling Fan Batch"
                        } else {
                            "Standard dispatch"
                        },
                        format!("ik-{idx:08}"),
                        "SALE",
                        30_000i64,
                        20_000i64,
                        "COSTED",
                        ts,
                    ])
                    .unwrap();
                st_item
                    .execute(params![
                        tid,
                        if idx % 20 == 0 {
                            "Copper Ceiling Fan"
                        } else {
                            "LED Switch Unit"
                        }
                    ])
                    .unwrap();
            } else {
                st_tx
                    .execute(params![
                        tid,
                        cid,
                        date_str,
                        epoch_ms,
                        "PAYMENT",
                        "received",
                        25_000i64,
                        0i64,
                        Some("upi"),
                        format!("UTR-{idx:08}"),
                        "UPI settlement",
                        format!("ik-{idx:08}"),
                        "PAYMENT",
                        0i64,
                        0i64,
                        "NOT_APPLICABLE",
                        ts,
                    ])
                    .unwrap();
            }
            let (source, debit, credit, amount) = if is_sale {
                ("SALE", "acc_ar", "acc_sales", 50_000)
            } else {
                ("PAYMENT", "acc_bank", "acc_ar", 25_000)
            };
            journal
                .execute(params![tid, idx + 1, date_str, epoch_ms, source, ts])
                .unwrap();
            lines
                .execute(params![tid, debit, credit, cid, amount])
                .unwrap();
            if !sales_only && idx < 70_000 {
                let day = entry_day - Duration::days(idx % 7);
                entry
                    .execute(params![
                        tid,
                        day.to_string(),
                        format!("{day}T12:00:00+05:30")
                    ])
                    .unwrap();
            }
        }
    }
    tx.commit().unwrap();
    conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA wal_autocheckpoint = 1000; PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
}

fn refresh_scale_aggregates(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM sales_daily_summaries;
         INSERT INTO sales_daily_summaries
           (summary_date, gross_sales_paise, sales_returns_paise, net_sales_paise, sales_count, returns_count, updated_at)
         SELECT tx_date, SUM(subtotal_paise), 0, SUM(subtotal_paise), COUNT(*), 0, MAX(updated_at)
           FROM transactions WHERE category='SALE' GROUP BY tx_date;
         UPDATE customers
         SET (total_purchase_paise, total_paid_paise, current_due_paise) = (
           SELECT COALESCE(SUM(CASE WHEN category='SALE' THEN amount_paise ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN category='PAYMENT' THEN amount_paise ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN category='SALE' THEN amount_paise ELSE -amount_paise END), 0)
             FROM transactions WHERE customer_id=customers.id
         );"
    )
}

fn measure<T, E>(
    target: i64,
    operation: &str,
    samples: usize,
    run: impl FnMut() -> Result<T, E>,
) -> Result<(), E> {
    measure_after_setup(target, operation, samples, || Ok(()), run)
}

fn measure_after_setup<T, E>(
    target: i64,
    operation: &str,
    samples: usize,
    mut setup: impl FnMut() -> Result<(), E>,
    mut run: impl FnMut() -> Result<T, E>,
) -> Result<(), E> {
    let mut times = Vec::with_capacity(samples);
    for _ in 0..samples {
        setup()?;
        let start = Instant::now();
        let value = run()?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        drop(value);
    }
    times.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| times[(p * times.len()).div_ceil(100) - 1];
    eprintln!("MEASUREMENT tier={target} op={operation} n={samples} p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
        percentile(50), percentile(95), times[samples - 1]);
    Ok(())
}

#[test]
#[ignore]
fn benchmark_scale_10k_100k_1m_3m() {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
    let t_boot0 = Instant::now();
    let mut state_opt =
        Some(AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets.clone()).unwrap());
    let fresh_boot_ms = t_boot0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "HOST: os={} arch={} fresh_boot_ms={fresh_boot_ms:.2}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    let cust_ids: Vec<String> = state_opt
        .as_ref()
        .unwrap()
        .with_conn(|conn| {
            let mut ids = Vec::with_capacity(1250);
            let tx = conn.unchecked_transaction()?;
            {
                let mut st = tx.prepare_cached(
                    "INSERT INTO customers (
                        id, name, name_lower, phone, business_name, business_name_lower,
                        gst_number, address, notes, opening_balance_paise,
                        total_purchase_paise, total_paid_paise, current_due_paise,
                        created_at, created_at_epoch_ms, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 'India', '', 0, 100000, 25000, 75000, '2026-01-01T00:00:00Z', 1767225600000, '2026-01-01T00:00:00Z')",
                )?;
                for c in 0..1250usize {
                    let cid = format!("cust-{c:04}");
                    let name = if c == 0 {
                        "Alpha Fan Distributors".to_string()
                    } else {
                        format!("Party Merchant {c:04}")
                    };
                    let biz = format!("Enterprise {c:04}");
                    st.execute(params![
                        cid,
                        name,
                        name.to_lowercase(),
                        format!("98000{c:05}"),
                        biz,
                        biz.to_lowercase()
                    ])?;
                    ids.push(cid);
                }
            }
            tx.commit()?;
            Ok(ids)
        })
        .unwrap();

    let mut entry_day = Utc::now().with_timezone(&Kolkata).date_naive();
    let mut current_rows = 0i64;
    let target_tiers = [10_000i64, 50_000, 100_000, 1_000_000, 3_000_000];
    let focus_cust = cust_ids[0].clone();
    let max_tier = std::env::var("HISAB_SCALE_MAX_TIER")
        .ok()
        .map(|raw| raw.parse::<i64>().expect("benchmark tier must be an integer"))
        .unwrap_or(3_000_000);
    assert!(target_tiers.contains(&max_tier));

    for &target in target_tiers.iter().take_while(|&&tier| tier <= max_tier) {
        let t_seed = Instant::now();
        state_opt
            .as_ref()
            .unwrap()
            .with_conn(|conn| {
                for start in (current_rows..target).step_by(50_000) {
                    seed_up_to(
                        conn,
                        &cust_ids,
                        start,
                        (start + 50_000).min(target),
                        false,
                        entry_day,
                    );
                }
                refresh_scale_aggregates(conn)?;
                conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
                Ok(())
            })
            .unwrap();
        current_rows = target;
        let seed_s = t_seed.elapsed().as_secs_f64();

        // Drop & reopen to measure real cold startup time at this scale
        drop(state_opt.take());
        let t_startup = Instant::now();
        let reopened =
            AppState::initialize_with_secrets(dir.path().to_path_buf(), secrets.clone()).unwrap();
        let startup_ms = t_startup.elapsed().as_secs_f64() * 1000.0;
        state_opt = Some(reopened);

        // If wall-clock IST crossed midnight during a long seed, AppState::initialize purged the oldest
        // day of the 7-day entry_activity_log window. Re-align the 70k fixture dates to current IST today
        // so the 7-day week assertion remains exact without weakening the 70,000-row invariant.
        let now_ist = Utc::now().with_timezone(&Kolkata).date_naive();
        if now_ist != entry_day {
            state_opt
                .as_ref()
                .unwrap()
                .with_conn(|conn| {
                    conn.execute("DELETE FROM entry_activity_log", [])?;
                    let mut stmt = conn.prepare_cached(
                        "INSERT INTO entry_activity_log (tx_id, entry_date_ist, entered_at) VALUES (?1, ?2, ?3)",
                    )?;
                    for idx in 0..70_000i64 {
                        let d = now_ist - Duration::days(idx % 7);
                        stmt.execute(params![
                            format!("sc-{idx:08}"),
                            d.to_string(),
                            format!("{d}T12:00:00+05:30")
                        ])?;
                    }
                    Ok(())
                })
                .unwrap();
            entry_day = now_ist;
        }

        state_opt
            .as_ref()
            .unwrap()
            .with_conn(|conn| {
                let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
                let month = DateRangeFilter {
                    start_date: Some("2026-11-11".into()),
                    end_date: Some("2026-12-10".into()),
                };
                let fy = DateRangeFilter {
                    start_date: Some("2026-04-01".into()),
                    end_date: Some("2027-03-31".into()),
                };
                let page1 = TransactionFilter { include_reversed: Some(false), page: Some(1), limit: Some(50), ..Default::default() };
                let customer = TransactionFilter { customer_id: Some(focus_cust.clone()), ..page1.clone() };
                let search = TransactionFilter { search: Some("Ceiling Fan".into()), ..page1.clone() };
                let paths = &state_opt.as_ref().unwrap().paths;
                for (label, filter) in [("dashboard30d", &month), ("dashboard-fy", &fy)] {
                    measure(target, label, 11, || analytics::get_dashboard_stats(conn, filter))?;
                }
                measure(target, "sales-page", 11, || ledger::list_sales_register(conn, &page1))?;
                measure(target, "payments-page", 11, || ledger::list_payments_with_summary(conn, &page1))?;
                measure(target, "customer-ledger", 11, || ledger::list_transactions(conn, &customer))?;
                measure(target, "sales-search", 11, || ledger::list_sales_register(conn, &search))?;
                measure(target, "health", 11, || system_health::get_system_health_summary(conn, paths))?;
                for granularity in ["daily", "weekly", "monthly", "yearly"] {
                    measure(target, granularity, 11, || analytics::get_sales_trends_as_of(conn, granularity, day))?;
                }
                for mode in ["day", "week"] {
                    let filter = EntryActivityFilter { mode: Some(mode.into()), limit: Some(50), ..Default::default() };
                    measure(target, mode, 11, || ledger::get_entry_activity_as_of(conn, &filter, entry_day))?;
                    if mode == "week" {
                        assert_eq!(ledger::get_entry_activity_as_of(conn, &filter, entry_day)?.total, target.min(70_000));
                    }
                }
                let sale_count = target - (target + 2) / 3;
                let counts = conn.query_row(
                    "SELECT (SELECT COUNT(*) FROM transactions),
                            (SELECT COUNT(*) FROM transaction_items),
                            (SELECT COUNT(*) FROM journal_entries),
                            (SELECT COUNT(*) FROM journal_lines),
                            (SELECT COUNT(*) FROM entry_activity_log),
                            (SELECT COALESCE(SUM(current_due_paise), 0) FROM customers)",
                    [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?,
                                   row.get::<_, i64>(3)?, row.get::<_, i64>(4)?, row.get::<_, i64>(5)?)),
                )?;
                assert_eq!(counts, (target, sale_count, target, 2 * target, target.min(70_000),
                    sale_count * 50_000 - (target - sale_count) * 25_000));
                let index_bytes: i64 = conn.query_row(
                    "SELECT COALESCE(SUM(pgsize),0) FROM dbstat WHERE name IN (SELECT name FROM sqlite_schema WHERE type='index')",
                    [], |row| row.get(0),
                )?;
                let wal_bytes = fs::metadata(paths.db_path.with_extension("db-wal")).map_or(0, |file| file.len());
                eprintln!("STORAGE tier={target} indexes_bytes={index_bytes} wal_bytes={wal_bytes} fixture_counts={counts:?}");

                // 1. Sales Register Page 1 (limit 50 & limit 200)
                let t_sales50 = Instant::now();
                let s50 = ledger::list_sales_register(
                    conn,
                    &TransactionFilter {
                        include_reversed: Some(false),
                        page: Some(1),
                        limit: Some(50),
                        ..Default::default()
                    },
                )?;
                let sales50_ms = t_sales50.elapsed().as_secs_f64() * 1000.0;

                let t_sales200 = Instant::now();
                let _s200 = ledger::list_sales_register(
                    conn,
                    &TransactionFilter {
                        include_reversed: Some(false),
                        page: Some(1),
                        limit: Some(200),
                        ..Default::default()
                    },
                )?;
                let sales200_ms = t_sales200.elapsed().as_secs_f64() * 1000.0;

                // 2. Customer Detail Page 1 (200 limit)
                let t_cust_det = Instant::now();
                let cd = ledger::list_transactions(
                    conn,
                    &TransactionFilter {
                        customer_id: Some(focus_cust.clone()),
                        include_reversed: Some(false),
                        page: Some(1),
                        limit: Some(200),
                        ..Default::default()
                    },
                )?;
                let cust_det_ms = t_cust_det.elapsed().as_secs_f64() * 1000.0;

                // 3. Deep pagination on full ledger (offset fallback + O(log N) keyset cursor seek)
                let mid_page = (s50.total_pages / 2).max(1);
                let t_deep = Instant::now();
                let mid_res = ledger::list_sales_register(
                    conn,
                    &TransactionFilter {
                        include_reversed: Some(false),
                        page: Some(mid_page),
                        limit: Some(50),
                        ..Default::default()
                    },
                )?;
                let deep_page_ms = t_deep.elapsed().as_secs_f64() * 1000.0;

                measure(target, "sales-deep-offset", 11, || ledger::list_sales_register(
                    conn, &TransactionFilter { page: Some(mid_page), ..page1.clone() },
                ))?;
                let cur_ms = if let Some(ref next_c) = mid_res.next_cursor {
                    let cursor = TransactionFilter {
                        page: Some(mid_page + 1),
                        cursor_epoch_ms: Some(next_c.epoch_ms),
                        cursor_created_at: Some(next_c.created_at.clone()),
                        cursor_id: Some(next_c.id.clone()),
                        cursor_dir: Some("next".into()),
                        ..page1.clone()
                    };
                    measure(target, "sales-deep-keyset", 11, || ledger::list_sales_register(conn, &cursor))?;
                    let t_cur = Instant::now();
                    let _cur_page = ledger::list_sales_register(
                        conn,
                        &TransactionFilter {
                            include_reversed: Some(false),
                            page: Some(mid_page + 1),
                            limit: Some(50),
                            cursor_epoch_ms: Some(next_c.epoch_ms),
                            cursor_created_at: Some(next_c.created_at.clone()),
                            cursor_id: Some(next_c.id.clone()),
                            cursor_dir: Some("next".to_string()),
                            ..Default::default()
                        },
                    )?;
                    t_cur.elapsed().as_secs_f64() * 1000.0
                } else {
                    0.0
                };

                // 4. Customers list (limit 50)
                let t_custs = Instant::now();
                let _cl = customers::list_customers(
                    conn,
                    &CustomerListFilter {
                        page: Some(1),
                        limit: Some(50),
                        ..Default::default()
                    },
                )?;
                let cust_list_ms = t_custs.elapsed().as_secs_f64() * 1000.0;

                // 5. Search query ('Ceiling Fan') on Sales Register + Customer Search ('Alpha Fan')
                let t_search_tx = Instant::now();
                let _stx = ledger::list_sales_register(
                    conn,
                    &TransactionFilter {
                        search: Some("Ceiling Fan".into()),
                        include_reversed: Some(false),
                        page: Some(1),
                        limit: Some(50),
                        ..Default::default()
                    },
                )?;
                let search_tx_ms = t_search_tx.elapsed().as_secs_f64() * 1000.0;

                let t_search_cust = Instant::now();
                let _sc = customers::list_customers(
                    conn,
                    &CustomerListFilter {
                        search: Some("Alpha Fan".into()),
                        page: Some(1),
                        limit: Some(50),
                        ..Default::default()
                    },
                )?;
                let search_cust_ms = t_search_cust.elapsed().as_secs_f64() * 1000.0;

                // 6. Dashboard Stats (30-day window)
                let t_dash = Instant::now();
                let _dash = analytics::get_dashboard_stats(
                    conn,
                    &DateRangeFilter {
                        start_date: Some("2026-11-10".into()),
                        end_date: Some("2026-12-10".into()),
                    },
                )?;
                let dash_30d_ms = t_dash.elapsed().as_secs_f64() * 1000.0;

                // 7. Export single customer full statement PDF (representative realistic heavy export)
                let t_exp = Instant::now();
                let exp = customer_export::export_customer_history_pdf(
                    conn,
                    &CustomerHistoryExportFilter {
                        customer_id: focus_cust.clone(),
                        ..Default::default()
                    },
                )?;
                let export_pdf_ms = t_exp.elapsed().as_secs_f64() * 1000.0;

                // 8. Lightweight Settings System Health summary (on-demand) vs explicit Integrity Check
                let t_hs = Instant::now();
                let _hs = system_health::get_system_health_summary(conn, &state_opt.as_ref().unwrap().paths)?;
                let health_sum_ms = t_hs.elapsed().as_secs_f64() * 1000.0;

                let t_diag = Instant::now();
                let _diag = system_health::run_system_integrity_check(conn, &state_opt.as_ref().unwrap().paths)?;
                let diag_ms = t_diag.elapsed().as_secs_f64() * 1000.0;

                let db_bytes = std::fs::metadata(&state_opt.as_ref().unwrap().paths.db_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                let rss_kb = read_process_rss_kb();
                let plan_sales: String = conn.query_row(
                    "EXPLAIN QUERY PLAN SELECT t.id FROM transactions t WHERE t.category = 'SALE' AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC LIMIT 50",
                    [],
                    |r| r.get(3),
                )?;

                if target == 3_000_000 {
                    let started = Instant::now();
                    let backup = hisab_desktop_lib::backup::create_backup(conn, paths, None, "scale")?;
                    let backup_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let archive = dir.path().join("scale.hisab.enc");
                    let started = Instant::now();
                    let encrypted = hisab_desktop_lib::cloud::crypto::encrypt_backup_folder_to_file_with_options(
                        Path::new(&backup.path), &archive, "ScaleFixtureRecovery#15",
                        "scale-fixture", "Scale Fixture", &backup.backup_id, &backup.created_at, "scale-fingerprint",
                        false,
                    );
                    let encrypt_ms = started.elapsed().as_secs_f64() * 1000.0;
                    match encrypted {
                        Ok(result) => {
                            assert_eq!(fs::metadata(&archive).unwrap().len(), result.ciphertext_size_bytes);
                            eprintln!("SCALE_ARCHIVE status=verified local_db_bytes={} backup_ms={backup_ms:.1} encrypt_ms={encrypt_ms:.1} compressed_bytes={} ciphertext_bytes={}",
                                backup.db_size_bytes, result.header.plaintext_size_bytes, result.ciphertext_size_bytes);
                        }
                        Err(error) if error.to_string().contains("1 GiB cloud archive limit") => {
                            assert!(!archive.exists());
                            assert!(hisab_desktop_lib::backup::list_backups(paths, None)?.iter()
                                .any(|candidate| candidate.backup_id == backup.backup_id && candidate.manifest_valid));
                            eprintln!("SCALE_ARCHIVE status=over_ceiling local_db_bytes={} backup_ms={backup_ms:.1} encrypt_ms={encrypt_ms:.1}", backup.db_size_bytes);
                        }
                        Err(error) => return Err(error),
                    }
                }

                eprintln!(
                    "AFTER TIER={target} (cust_tx={}, pdf_bytes={}, db_mb={:.1}, rss_mb={:.1}, seed_s={seed_s:.2}): \
                     startup_ms={startup_ms:.1}, sales50_ms={sales50_ms:.2}, \
                     sales200_ms={sales200_ms:.2}, custDet_ms={cust_det_ms:.2}, \
                     deep_p{mid_page}_ms={deep_page_ms:.2}, cursor_ms={cur_ms:.2}, custList_ms={cust_list_ms:.2}, \
                     searchTx_ms={search_tx_ms:.2}, searchCust_ms={search_cust_ms:.2}, dash30d_ms={dash_30d_ms:.2}, \
                     custPdf_ms={export_pdf_ms:.2}, healthSum_ms={health_sum_ms:.2}, integrity_ms={diag_ms:.2}, plan='{plan_sales}'",
                    cd.total,
                    exp.data_b64.len() * 3 / 4,
                    db_bytes as f64 / (1024.0 * 1024.0),
                    rss_kb as f64 / 1024.0
                );
                Ok(())
            })
            .unwrap();
    }
}

#[test]
#[ignore = "standalone export scale benchmark"]
fn sales_register_exports_1k_10k_50k() {
    let output = std::env::var_os("HISAB_SCALE_EVIDENCE").map(std::path::PathBuf::from);
    let dir = TempDir::new().unwrap();
    let state = AppState::initialize_with_secrets(
        dir.path().to_path_buf(),
        Arc::new(MemorySecretStore::new()),
    )
    .unwrap();
    state.with_conn(|conn| {
        let customer = vec![customers::create_customer(
            conn,
            hisab_desktop_lib::models::CreateCustomerInput {
                name: "Export Scale Fixture".into(),
                phone: None,
                business_name: None,
                gst_number: None,
                address: None,
                notes: None,
                opening_balance_paise: None,
                opening_date: None,
            },
        )?.id];
        let format = std::env::var("HISAB_SCALE_EXPORT_FORMAT").unwrap_or_else(|_| "both".into());
        assert!(["xlsx", "pdf", "both"].contains(&format.as_str()));
        let chosen = std::env::var("HISAB_SCALE_EXPORT_ROWS").ok().map(|raw| raw.parse::<i64>().unwrap());
        assert!(chosen.is_none_or(|rows| [1_000, 10_000, 50_000].contains(&rows)));
        let mut previous = 0;
        for rows in [1_000, 10_000, 50_000] {
            if chosen.is_some_and(|wanted| wanted != rows) {
                continue;
            }
            seed_up_to(conn, &customer, previous, rows, true, Utc::now().with_timezone(&Kolkata).date_naive());
            previous = rows;
            let filter = TransactionFilter { include_reversed: Some(false), ..Default::default() };
            for extension in ["xlsx", "pdf"] {
                if format != "both" && format != extension {
                    continue;
                }
                let start = Instant::now();
                let result = if extension == "xlsx" {
                    report_exports::export_sales_register_xlsx(conn, &filter)?
                } else {
                    report_exports::export_sales_register_pdf(conn, &filter)?
                };
                let elapsed = start.elapsed();
                let payload = BASE64.decode(result.data_b64).unwrap();
                let signature: &[u8] = if extension == "pdf" { b"%PDF-" } else { b"PK" };
                assert!(payload.starts_with(signature));
                assert_eq!(payload.len(), result.size_bytes);
                if let Some(path) = output.as_deref() {
                    fs::write(Path::new(path).join(format!("sales-{rows}.{extension}")), &payload).unwrap();
                }
                eprintln!("EXPORT rows={rows} type={extension} elapsed_s={:.3} bytes={} rss_end_kib={}",
                    elapsed.as_secs_f64(), payload.len(), read_process_rss_kb());
            }
        }
        Ok(())
    }).unwrap();
}


#[test]
#[ignore = "targeted register query profiling"]
fn targeted_register_query_profile() {
    let dir = TempDir::new().unwrap();
    let state = AppState::initialize_with_secrets(
        dir.path().to_path_buf(), Arc::new(MemorySecretStore::new()),
    ).unwrap();
    let rows = std::env::var("HISAB_QUERY_PROFILE_ROWS").unwrap_or_else(|_| "300000".into()).parse::<i64>().unwrap();
    let day = Utc::now().with_timezone(&Kolkata).date_naive();
    state.with_conn(|conn| {
        let customer = customers::create_customer(conn, hisab_desktop_lib::models::CreateCustomerInput {
            name: "Profile Customer".into(), phone:None,business_name:None,gst_number:None,address:None,notes:None,
            opening_balance_paise:None,opening_date:None,
        })?;
        for start in (0..rows).step_by(50_000) {
            seed_up_to(conn, &[customer.id.clone()], start, (start+50_000).min(rows), false, day);
        }
        let filter = TransactionFilter { include_reversed:Some(false),limit:Some(50),..Default::default() };
        measure(rows, "payments", 5, || ledger::list_payments_with_summary(conn,&filter))?;
        let search = TransactionFilter { search:Some("Ceiling Fan".into()),..filter.clone() };
        measure(rows, "search", 5, || ledger::list_sales_register(conn,&search))?;
        let payments=ledger::list_payments_with_summary(conn,&filter)?;
        assert_eq!(payments.total,(rows+2)/3);
        assert_eq!(payments.summary.total_receipts_paise,((rows+2)/3)*25_000);
        let candidates="t.id IN (
            SELECT id FROM transactions WHERE LOWER(notes) LIKE '%ceiling fan%' OR LOWER(reference_no) LIKE '%ceiling fan%'
            UNION SELECT t.id FROM customers c JOIN transactions t ON t.customer_id=c.id WHERE c.name_lower LIKE '%ceiling fan%'
            UNION SELECT transaction_id FROM transaction_items WHERE LOWER(name) LIKE '%ceiling fan%'
        )";
        measure(rows,"search-candidate-union",5, || conn.query_row(
            &format!("SELECT COUNT(*),SUM(amount_paise) FROM transactions t WHERE t.is_reversed=0 AND t.doc_kind!='REVERSAL' AND t.category='SALE' AND {candidates}"),
            [],|row|Ok::<_,rusqlite::Error>((row.get::<_,i64>(0)?,row.get::<_,i64>(1)?)),
        ))?;
        let result=ledger::list_sales_register(conn,&search)?;
        let expected=(0..rows).filter(|i| i%3!=0 && (i%20==0 || i%50==0)).count() as i64;
        assert_eq!(result.total,expected);
        assert_eq!(result.sent_total_paise,expected*50_000);
        let (where_sql,binds)=ledger::build_transaction_where_clause(&TransactionFilter {
            category:Some("PAYMENT_OR_INLINE".into()),..filter
        })?;
        for hint in ["", " INDEXED BY idx_tx_active_payments_view"] {
            let sql=format!("EXPLAIN QUERY PLAN SELECT COUNT(*),SUM(amount_paise) FROM transactions t{hint} {where_sql}");
            let mut stmt=conn.prepare(&sql)?;
            let plans=stmt.query_map(rusqlite::params_from_iter(binds.iter()),|row|row.get::<_,String>(3))?.collect::<Result<Vec<_>,_>>()?;
            eprintln!("QUERY_PLAN {hint:?} {plans:?}");
        }
        Ok(())
    }).unwrap();
}

#[test]
fn register_search_and_payment_queries_preserve_legacy_results() {
    let dir=TempDir::new().unwrap();
    let state=AppState::initialize_with_secrets(dir.path().to_path_buf(),Arc::new(MemorySecretStore::new())).unwrap();
    state.with_conn(|conn| {
        let party=customers::create_customer(conn,hisab_desktop_lib::models::CreateCustomerInput {
            name:"Mixed CASE ceiling customer".into(),phone:None,business_name:None,gst_number:None,address:None,notes:None,
            opening_balance_paise:None,opening_date:None,
        })?;
        let other=customers::create_customer(conn,hisab_desktop_lib::models::CreateCustomerInput {
            name:"Other Query Party".into(),phone:None,business_name:None,gst_number:None,address:None,notes:None,
            opening_balance_paise:None,opening_date:None,
        })?;
        seed_up_to(conn,&[party.id.clone(),other.id.clone()],0,180,false,Utc::now().with_timezone(&Kolkata).date_naive());
        conn.execute("UPDATE transactions SET transaction_type='paid' WHERE id IN ('sc-00000006','sc-00000009')",[])?;
        conn.execute("UPDATE transactions SET transaction_type='received' WHERE id='sc-00000002'",[])?;
        conn.execute("UPDATE transactions SET paid_amount_paise=1234 WHERE category='SALE' AND id IN ('sc-00000001','sc-00000002')",[])?;
        conn.execute("UPDATE transactions SET is_reversed=1 WHERE id IN ('sc-00000003','sc-00000004')",[])?;
        conn.execute("INSERT INTO transaction_items (transaction_id,line_order,name,unit,qty_milli,price_paise) VALUES ('sc-00000020',1,'Copper Ceiling Fan','Pcs',1000,25000)",[])?;
        let legacy_search="(c.name_lower LIKE ?1 OR LOWER(t.notes) LIKE ?1 OR LOWER(t.reference_no) LIKE ?1 OR EXISTS (SELECT 1 FROM transaction_items ti WHERE ti.transaction_id=t.id AND LOWER(ti.name) LIKE ?1))";
        conn.execute("UPDATE transactions SET notes='हिसाब café' WHERE id='sc-00000001'",[])?;
        conn.execute(
            "UPDATE transactions SET notes=?1 WHERE id='sc-00000002'",
            [format!("{} long note only token", "x".repeat(70))],
        )?;
        conn.execute(
            "UPDATE transactions SET reference_no='Unique Spaced Ref' WHERE id IN ('sc-00000002','sc-00000006')",
            [],
        )?;
        for term in ["ceiling","CEILING","Copper","UTR","dispatch","not present","%","_", "  ceiling  ", "CAfé", "सा", "é", "long note only token", "Spaced Ref", "Unique"] {
            for include_reversed in [false,true] {
                for category in ["SALE","PAYMENT_OR_INLINE"] {
                    let filter=TransactionFilter { search:Some(term.into()), category:Some(category.into()),include_reversed:Some(include_reversed),limit:Some(200),..Default::default() };
                    let mut expected_stmt=conn.prepare(&format!(
                        "SELECT t.id FROM transactions t JOIN customers c ON c.id=t.customer_id WHERE {legacy_search}
                         AND (?2 OR (t.is_reversed=0 AND t.doc_kind!='REVERSAL'))
                         AND ((?3='SALE' AND t.category='SALE') OR (?3='PAYMENT_OR_INLINE' AND (t.category='PAYMENT' OR (t.category='SALE' AND t.paid_amount_paise>0))))
                         ORDER BY t.tx_date_epoch_ms DESC,t.created_at DESC,t.id DESC"
                    ))?;
                    let expected=expected_stmt.query_map(params![format!("%{}%",term.trim().to_lowercase()),include_reversed,category],|row|row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
                    let actual=ledger::list_transactions(conn,&filter)?;
                    assert_eq!(actual.total,expected.len() as i64,"{term} {include_reversed} {category}");
                    assert_eq!(actual.data.iter().map(|row|row.id.clone()).collect::<Vec<_>>(),expected);
                    if category == "SALE" {
                        let sales = ledger::list_sales_register(conn, &filter)?;
                        assert_eq!(sales.total, expected.len() as i64);
                        assert_eq!(sales.data.iter().map(|row| row.id.clone()).collect::<Vec<_>>(), expected);
                        let active_sales = actual.data.iter().filter(|row| !row.is_reversed && row.doc_kind != "REVERSAL");
                        let (sent, received) = active_sales.fold((0, 0), |(sent, received), row| {
                            if row.transaction_type == "sent" {
                                (sent + row.amount_paise, received)
                            } else {
                                (sent, received + row.amount_paise)
                            }
                        });
                        assert_eq!((sales.sent_total_paise, sales.received_total_paise), (sent, received));
                    }
                    if category=="PAYMENT_OR_INLINE" {
                        let pay=ledger::list_payments_with_summary(conn,&filter)?;
                        assert_eq!(pay.total,expected.len() as i64);
                        assert_eq!(pay.data.iter().map(|row| row.id.clone()).collect::<Vec<_>>(), expected);
                        let pat=format!("%{}%",term.trim().to_lowercase());
                        let sums:(i64,i64)=conn.query_row(&format!(
                            "SELECT
                             COALESCE(SUM(CASE WHEN t.category='PAYMENT' AND t.transaction_type='received' THEN t.amount_paise WHEN t.category='SALE' AND t.transaction_type='sent' THEN t.paid_amount_paise ELSE 0 END),0),
                             COALESCE(SUM(CASE WHEN t.category='PAYMENT' AND t.transaction_type='paid' THEN t.amount_paise WHEN t.category='SALE' AND t.transaction_type='received' THEN t.paid_amount_paise ELSE 0 END),0)
                             FROM transactions t JOIN customers c ON c.id=t.customer_id WHERE {legacy_search}
                             AND t.is_reversed=0 AND t.doc_kind!='REVERSAL'
                             AND (t.category='PAYMENT' OR (t.category='SALE' AND t.paid_amount_paise>0))"
                        ),[pat],|row|Ok((row.get(0)?,row.get(1)?)))?;
                        assert_eq!(pay.summary.total_receipts_paise,sums.0);
                        assert_eq!(pay.summary.total_disbursements_paise,sums.1);
                        assert_eq!(pay.summary.net_cashflow_paise,sums.0-sums.1);
                    }
                }
            }
        }
        // Method changes must constrain both the indexed page and its totals.
        // Alternate values on the same connection to cover cache isolation.
        conn.execute("UPDATE transactions SET notes='unique receipt marker', payment_method='cash' WHERE id='sc-00000006'", [])?;
        for method in ["bank", "cash", " CASH ", "all", "bank"] {
            let filter = TransactionFilter {
                search: Some("unique receipt marker".into()),
                payment_method: Some(method.into()),
                include_reversed: Some(false),
                ..Default::default()
            };
            let result = ledger::list_payments_with_summary(conn, &filter)?;
            let expected = ledger::list_transactions(conn, &TransactionFilter {
                category: Some("PAYMENT_OR_INLINE".into()), ..filter.clone()
            })?;
            assert_eq!(result.total, expected.total, "method {method}");
            assert_eq!(result.data.iter().map(|row| &row.id).collect::<Vec<_>>(),
                       expected.data.iter().map(|row| &row.id).collect::<Vec<_>>());
            let (receipts, disbursements) = expected.data.iter().fold((0, 0), |(receipts, disbursements), row| {
                let amount = if row.category == "PAYMENT" { row.amount_paise } else { row.paid_amount_paise };
                if (row.category == "PAYMENT" && row.transaction_type == "received")
                    || (row.category == "SALE" && row.transaction_type == "sent") {
                    (receipts + amount, disbursements)
                } else {
                    (receipts, disbursements + amount)
                }
            });
            assert_eq!(result.summary.total_receipts_paise, receipts);
            assert_eq!(result.summary.total_disbursements_paise, disbursements);
            assert_eq!(result.total, if method == "bank" { 0 } else { 1 });
        }
        let filter=TransactionFilter {include_reversed:Some(false),limit:Some(15),..Default::default()};
        let first=ledger::list_payments_with_summary(conn,&filter)?;
        assert_eq!(first.total,61);
        let cursor=first.next_cursor.unwrap();
        let next=ledger::list_payments_with_summary(conn,&TransactionFilter {
            page:Some(2),cursor_epoch_ms:Some(cursor.epoch_ms),cursor_created_at:Some(cursor.created_at),cursor_id:Some(cursor.id),cursor_dir:Some("next".into()),..filter.clone()
        })?;
        let offset=ledger::list_payments_with_summary(conn,&TransactionFilter {page:Some(2),..filter})?;
        assert_eq!(next.data.iter().map(|row|&row.id).collect::<Vec<_>>(),offset.data.iter().map(|row|&row.id).collect::<Vec<_>>());
        conn.execute(
            "INSERT INTO transaction_items (transaction_id,line_order,name,unit,qty_milli,price_paise)
             VALUES ('sc-00000001',1,'QA inline product','Pcs',1000,100),
                    ('sc-00000001',2,'qa inline product','Pcs',1000,100),
                    ('sc-00000002',1,'QA inline product','Pcs',1000,100)",
            [],
        )?;
        let inline = ledger::list_payments_with_summary(conn, &TransactionFilter {
            product_name: Some(" QA INLINE product ".into()),
            include_reversed: Some(false),
            ..Default::default()
        })?;
        assert_eq!(inline.total, 2);
        assert_eq!(inline.summary.total_receipts_paise, 1234);
        assert_eq!(inline.summary.total_disbursements_paise, 1234);
        assert_eq!(inline.summary.net_cashflow_paise, 0);

        // Force both distinct-value probes to use their covering-index fallbacks.
        conn.execute("UPDATE transactions SET notes = 'independent notes ' || id", [])?;
        conn.execute("UPDATE transaction_items SET name = 'specific catalog text ' || id", [])?;
        conn.execute(
            "INSERT INTO transaction_items (transaction_id,line_order,name,unit,qty_milli,price_paise)
             SELECT id, 3, 'specific catalog line ' || id, 'Pcs', 1000, 0
             FROM transactions WHERE category='SALE' LIMIT 15",
            [],
        )?;
        for sql in [
            "SELECT COUNT(DISTINCT LOWER(notes)) FROM transactions WHERE is_reversed=0",
            "SELECT COUNT(DISTINCT LOWER(name)) FROM transaction_items",
        ] {
            assert!(conn.query_row(sql, [], |r| r.get::<_,i64>(0))? > 128);
        }
        for (term, category) in [("catalog", "SALE"), ("independent", "PAYMENT_OR_INLINE")] {
            let filter = TransactionFilter {
                search: Some(term.into()), category: Some(category.into()),
                include_reversed: Some(false), limit: Some(9), sort_dir: Some("asc".into()),
                ..Default::default()
            };
            let exact = ledger::list_transactions(conn, &filter)?;
            if category == "SALE" {
                let first = ledger::list_sales_register(conn, &filter)?;
                assert_eq!(first.total, exact.total);
                assert_eq!(first.data.iter().map(|r| &r.id).collect::<Vec<_>>(), exact.data.iter().map(|r| &r.id).collect::<Vec<_>>());
                let cursor = first.next_cursor.unwrap();
                let cursor_filter = TransactionFilter {
                    page: Some(2), cursor_epoch_ms: Some(cursor.epoch_ms),
                    cursor_created_at: Some(cursor.created_at), cursor_id: Some(cursor.id),
                    cursor_dir: Some("next".into()), ..filter.clone()
                };
                let next = ledger::list_sales_register(conn, &cursor_filter)?;
                let offset = ledger::list_transactions(conn, &TransactionFilter {page: Some(2), ..filter})?;
                assert_eq!(next.data.iter().map(|r| &r.id).collect::<Vec<_>>(), offset.data.iter().map(|r| &r.id).collect::<Vec<_>>());
            } else {
                let first = ledger::list_payments_with_summary(conn, &filter)?;
                assert_eq!(first.total, exact.total);
                assert_eq!(first.data.iter().map(|r| &r.id).collect::<Vec<_>>(), exact.data.iter().map(|r| &r.id).collect::<Vec<_>>());
            }
        }

        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "isolated before/after optimization profile"]
fn optimization_profile() {
    let root = TempDir::new().unwrap();
    let saved = std::env::var_os("HISAB_OPTIMIZATION_SNAPSHOT").map(std::path::PathBuf::from);
    if let Some(snapshot) = &saved {
        // A captured baseline contains only synthetic benchmark records. The
        // test opens its own copy and does not initialize the source directory.
        let source = rusqlite::Connection::open_with_flags(
            snapshot, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ).unwrap();
        let check: (i64, i64) = source.query_row(
            "SELECT (SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'),
                    (SELECT COUNT(*) FROM transactions WHERE id GLOB 'sc-????????')",
            [], |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(check, (1250, 3_000_000));
        let data = root.path().join("data");
        fs::create_dir(&data).unwrap();
        drop(source);
        fs::copy(snapshot, data.join("hisab.db")).unwrap();
        let wal = snapshot.with_file_name("hisab.db-wal");
        if wal.is_file() {
            fs::copy(wal, data.join("hisab.db-wal")).unwrap();
        }
    }
    let state = AppState::initialize_with_secrets(
        root.path().to_path_buf(),
        Arc::new(MemorySecretStore::new()),
    ).unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let max_rows = std::env::var("HISAB_OPTIMIZATION_ROWS")
        .map(|x| x.parse::<i64>().unwrap()).unwrap_or(3_000_000);
    let token = "isolated-optimization-profile-token";
    let parties = state.with_conn(|conn| {
        conn.execute("UPDATE auth_account SET must_change_password=0", [])?;
        conn.execute(
            "INSERT INTO auth_sessions (token_hash,account_id,created_at,expires_at,last_seen_at)
             SELECT ?1,id,'2026-01-01T00:00:00+00:00','2099-01-01T00:00:00+00:00','2026-01-01T00:00:00+00:00' FROM auth_account",
            [hisab_desktop_lib::auth::hash_session_token(token)],
        )?;
        if saved.is_some() {
            return Ok(Vec::new());
        }
        (0..1250).map(|i| customers::create_customer(conn, hisab_desktop_lib::models::CreateCustomerInput {
            name: format!("Optimization party {i:04}"),
            phone: None, business_name: None, gst_number: None, address: None, notes: None,
            opening_balance_paise: None, opening_date: None,
        }).map(|party| party.id)).collect::<Result<Vec<_>, _>>()
    }).unwrap();
    let page = TransactionFilter { include_reversed: Some(false), limit: Some(50), ..Default::default() };
    let second = TransactionFilter { page: Some(2), ..page.clone() };
    let search = TransactionFilter { search: Some("Ceiling Fan".into()), ..page.clone() };
    let selective = TransactionFilter { search: Some("scarcely-occurring-term".into()), ..page.clone() };
    let product_fallback = TransactionFilter { product_name: Some("Ceiling Fan".into()), ..page.clone() };
    let month = DateRangeFilter { start_date: Some("2026-11-11".into()), end_date: Some("2026-12-10".into()) };
    let mut previous = 0;
    let tiers = if saved.is_some() { &[3_000_000][..] } else { &[10_000, 100_000, 1_000_000, 3_000_000][..] };
    for &rows in tiers.iter().filter(|&&n| n <= max_rows) {
        state.with_conn(|conn| {
            if saved.is_none() {
                for start in (previous..rows).step_by(50_000) {
                    seed_up_to(conn, &parties, start, (start + 50_000).min(rows), false, day);
                }
                conn.execute("UPDATE transactions SET reference_no='scarcely-occurring-term' WHERE id='sc-00000001'", [])?;
            }
            let ops: [(&str, &dyn Fn() -> Result<(), hisab_desktop_lib::error::AppError>); 6] = [
                ("payments", &|| ledger::list_payments_with_summary(conn, &second).map(drop)),
                ("payments-product-filter", &|| ledger::list_payments_with_summary(conn, &product_fallback).map(drop)),
                ("search", &|| ledger::list_sales_register(conn, &search).map(drop)),
                ("search-selective", &|| ledger::list_sales_register(conn, &selective).map(drop)),
                ("dashboard30d", &|| analytics::get_dashboard_stats(conn, &month).map(drop)),
                ("health", &|| system_health::get_system_health_summary(conn, &state.paths).map(drop)),
            ];
            for (name, run) in ops {
                measure(rows, &format!("{name}-sqlite-cache-cleared"), 5, || {
                    conn.execute_batch("PRAGMA shrink_memory")?;
                    run()
                })?;
                measure(rows, &format!("{name}-warm"), 7, run)?;
            }
            let p = ledger::list_payments_with_summary(conn, &page)?;
            assert_eq!(p.total, (rows + 2) / 3);
            assert_eq!(p.summary.total_receipts_paise, p.total * 25_000);
            assert_eq!(ledger::list_payments_with_summary(conn, &product_fallback)?.total, 0);
            let s = ledger::list_sales_register(conn, &search)?;
            let expected = (0..rows).filter(|i| i%3!=0 && (i%20==0 || i%50==0)).count() as i64;
            assert_eq!((s.total,s.sent_total_paise), (expected,expected*50_000));
            assert_eq!(ledger::list_sales_register(conn, &selective)?.total, 1);
            let mut indexes = conn.prepare("SELECT d.name, SUM(d.pgsize) FROM dbstat d JOIN sqlite_schema s ON s.name=d.name WHERE s.type='index' GROUP BY d.name ORDER BY d.name")?;
            let allocations = indexes.query_map([], |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?)))?.collect::<Result<Vec<_>,_>>()?;
            eprintln!("OPTIMIZATION_STORAGE rows={rows} db_bytes={} rss_kib={} indexes={allocations:?}",
                fs::metadata(&state.paths.db_path)?.len(), read_process_rss_kb());
            Ok(())
        }).unwrap();
        measure(rows, "payments-cached", 7, || {
            state.read_payments(token, &second).map(|result| {
                assert_eq!(result.total, (rows + 2) / 3);
                assert_eq!(result.summary.total_receipts_paise, result.total * 25_000);
            })
        }).unwrap();
        let dashboard_expected = state.with_conn(|conn| analytics::get_dashboard_stats(conn, &month))
            .map(|value| serde_json::to_value(value).unwrap()).unwrap();
        state.read_dashboard(token, &month).unwrap();
        measure(rows, "dashboard30d-cached", 7, || {
            state.read_dashboard(token, &month).map(|result| {
                assert_eq!(serde_json::to_value(result).unwrap(), dashboard_expected);
            })
        }).unwrap();
        state.read_system_health(token).unwrap();
        measure(rows, "health-cached", 7, || {
            state.read_system_health(token).map(|result| assert_eq!(result.transaction_count, rows))
        }).unwrap();
        previous=rows;
    }
}

#[test]
#[ignore = "requires the captured synthetic register snapshot"]
fn targeted_snapshot_fallback_profile() {
    let snapshot = std::path::PathBuf::from(
        std::env::var_os("HISAB_OPTIMIZATION_SNAPSHOT").expect("synthetic snapshot path"),
    );
    let source = rusqlite::Connection::open_with_flags(
        &snapshot, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ).unwrap();
    assert_eq!(source.query_row(
        "SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'",
        [], |r| r.get::<_, i64>(0),
    ).unwrap(), 1250);
    assert_eq!(source.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get::<_, i64>(0)).unwrap(), 3_000_000);
    let wal = snapshot.with_file_name("hisab.db-wal");
    assert!(!wal.exists() || fs::metadata(wal).unwrap().len() == 0, "Use a settled synthetic snapshot");
    drop(source);

    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    fs::copy(&snapshot, data.join("hisab.db")).unwrap();
    let migration_started = Instant::now();
    let state = AppState::initialize_with_secrets(
        root.path().to_owned(), Arc::new(MemorySecretStore::new()),
    ).unwrap();
    eprintln!("PERFORMANCE_MIGRATION elapsed_ms={}", migration_started.elapsed().as_millis());

    let filter = TransactionFilter {
        include_reversed: Some(false), limit: Some(50), ..Default::default()
    };
    let product = TransactionFilter { product_name: Some("Ceiling Fan".into()), ..filter.clone() };
    let broad = TransactionFilter { search: Some("Ceiling Fan".into()), ..filter.clone() };
    let payment_search = TransactionFilter {
        search: Some("Optimization party 001".into()), ..filter.clone()
    };
    let month = DateRangeFilter { start_date: Some("2026-11-11".into()), end_date: Some("2026-12-10".into()) };

    state.with_conn(|conn| {
        let conn = &*conn;
        // Test an uncached application computation on every Dashboard/Health sample.
        measure_after_setup(3_000_000, "dashboard-first-computation", 7,
            || Ok(conn.execute_batch("PRAGMA shrink_memory")?), || {
            let result = analytics::get_dashboard_stats(conn, &month)?;
            assert_eq!(result.total_sales_sent_paise, 822_000_000);
            assert_eq!(result.payments_received_paise, 205_500_000);
            assert_eq!(result.recent_transactions.len(), 10);
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        measure_after_setup(3_000_000, "system-health-first-read", 7,
            || Ok(conn.execute_batch("PRAGMA shrink_memory")?), || {
            let result = system_health::get_system_health_summary(conn, &state.paths)?;
            assert_eq!(result.transaction_count, 3_000_000);
            assert_eq!(result.customer_count, 1250);
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        measure(3_000_000, "payments-product-fallback", 7, || {
            let result = ledger::list_payments_with_summary(conn, &product)?;
            assert_eq!(result.total, 0);
            assert!(result.data.is_empty());
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        measure(3_000_000, "sales-broad-substring", 7, || {
            let result = ledger::list_sales_register(conn, &broad)?;
            assert_eq!((result.total, result.sent_total_paise), (120_000, 6_000_000_000));
            assert_eq!(result.data.len(), 50);
            assert_eq!(result.data[0].id,"sc-02930950");
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        measure(3_000_000, "payments-party-substring-fallback", 7, || {
            let result = ledger::list_payments_with_summary(conn, &payment_search)?;
            assert_eq!((result.total, result.summary.total_receipts_paise), (8_000, 200_000_000));
            assert_eq!(result.data.len(), 50);
            assert_eq!(result.data[0].id,"sc-02828760");
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        measure(3_000_000, "payments-unfiltered-first", 7, || {
            let result = ledger::list_payments_with_summary(conn, &filter)?;
            assert_eq!((result.total, result.summary.total_receipts_paise), (1_000_000, 25_000_000_000));
            Ok::<_, hisab_desktop_lib::error::AppError>(())
        })?;
        let mut stmt = conn.prepare(
            "SELECT name, SUM(pgsize) FROM dbstat WHERE name IN (
                'dashboard_daily_totals', 'idx_tx_items_name_tx', 'idx_tx_short_search_notes',
                'idx_tx_long_search_notes', 'idx_tx_active_sale_search_total'
            ) GROUP BY name ORDER BY name",
        )?;
        let allocations = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?, r.get::<_,i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        eprintln!("PERFORMANCE_STORAGE indexes={allocations:?} rss_kib={}", read_process_rss_kb());
        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "isolated write-amplification profile for release performance indexes"]
fn targeted_performance_write_cost() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    for (round, optimized) in [false, true, true, false, false, true].into_iter().enumerate() {
        let root = TempDir::new().unwrap();
        let state = AppState::initialize_with_secrets(
            root.path().to_owned(), Arc::new(MemorySecretStore::new()),
        ).unwrap();
        state.with_conn(|conn| {
            let party = customers::create_customer(conn, hisab_desktop_lib::models::CreateCustomerInput {
                name: "Release write profile party".into(),
                phone: None, business_name: None, gst_number: None, address: None, notes: None,
                opening_balance_paise: None, opening_date: None,
            })?;
            if !optimized {
                conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))?;
            }
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
            let starting_size = fs::metadata(&state.paths.db_path)?.len();
            let start = Instant::now();
            seed_up_to(conn, &[party.id], 0, 20_000, false, day);
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            let db_growth_bytes = fs::metadata(&state.paths.db_path)?.len() - starting_size;
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get::<_, i64>(0))?, 20_000);
            eprintln!("PERFORMANCE_WRITES round={round} optimized={optimized} rows=20000 elapsed_ms={elapsed:.3} db_growth_bytes={db_growth_bytes}");
            Ok(())
        }).unwrap();
    }
}

#[test]
#[ignore = "attachment-heavy encrypted backup capacity profile"]
fn optimization_backup_capacity() {
    use hisab_desktop_lib::{backup, cloud::crypto, models::CreateCustomerInput, storage};
    let photos = std::path::PathBuf::from(std::env::var_os("HISAB_QA_RECEIPT_DIR").expect("synthetic receipt directory"));
    let mut images = fs::read_dir(&photos).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("qa-receipt-"))
        .collect::<Vec<_>>();
    images.sort();
    assert_eq!(images.len(), 320);
    let scratch = TempDir::new().unwrap();
    let state = AppState::initialize_with_secrets(
        scratch.path().join("source"), Arc::new(MemorySecretStore::new()),
    ).unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let party = state.with_conn(|conn| {
        let party = customers::create_customer(conn, CreateCustomerInput {
            name: "Synthetic capacity party".into(), phone: None, business_name: None,
            gst_number: None, address: None, notes: None, opening_balance_paise: None,
            opening_date: None,
        })?;
        for start in [0, 50_000] {
            seed_up_to(conn, &[party.id.clone()], start, start+50_000, false, day);
        }
        refresh_scale_aggregates(conn)?;
        conn.execute(
            "INSERT INTO statutory_archived_transactions
             (id,customer_id,tx_date,tx_date_epoch_ms,category,transaction_type,doc_kind,
              amount_paise,subtotal_paise,retention_reason,retention_until_date,original_created_at,archived_at)
             SELECT 'stat-'||id,customer_id,'2018-04-01',1522521000000,category,transaction_type,
                    doc_kind,amount_paise,subtotal_paise,'QA statutory archive','2030-03-31',created_at,updated_at
             FROM transactions WHERE category='SALE' LIMIT 5000", [],
        )?;
        conn.execute(
            "INSERT INTO statutory_archived_transaction_items (id,archived_tx_id,name,unit,qty_milli,price_paise)
             SELECT 'stat-item-'||a.id,a.id,'Synthetic retained item','Pcs',2000,25000
             FROM statutory_archived_transactions a", [],
        )?;
        let tx = conn.transaction()?;
        let mut row = tx.prepare_cached(
            "INSERT INTO historical_party_daily_summaries
             (customer_id,customer_name,summary_date,summary_date_epoch_ms,
              sales_sent_amount_paise,products_received_amount_paise,payments_received_paise,payments_given_paise,created_at,updated_at)
             VALUES (?1,'Synthetic capacity party',?2,?3,50000,10000,25000,5000,?2,?2)"
        )?;
        for days in 0..3650 {
            let date = (day - Duration::days(days+3651)).to_string();
            row.execute(params![party.id, date,
                hisab_desktop_lib::services::ist_start_of_day_epoch_ms(&date)?])?;
        }
        drop(row);
        tx.commit()?;
        Ok(party.id)
    }).unwrap();

    let backup = |label: &str| {
        let entry = state.with_conn(|conn| backup::create_backup(conn, &state.paths, None, label)).unwrap();
        let encrypted = scratch.path().join(format!("{label}.hisab"));
        let summary = crypto::encrypt_backup_folder_to_file(
            Path::new(&entry.path), &encrypted, "synthetic-capacity-password",
            "isolated-business", "Synthetic capacity QA", &entry.backup_id, &entry.created_at, "capacity-qa",
        ).unwrap();
        (entry, encrypted, summary)
    };
    let (without, _, without_archive) = backup("capacity-without-receipts");
    assert_eq!(without.attachment_count, 0);
    let mut stored_bytes = 0;
    for (i, path) in images.iter().enumerate() {
        state.with_conn(|conn| {
            let image = storage::store_attachment_from_path(conn, &state.paths, path)?;
            stored_bytes += image.size_bytes as u64;
            ledger::attach_receipt_to_transaction(conn, &format!("sc-{:08}", i*3), &image.id)?;
            Ok(())
        }).unwrap();
    }
    let (with, archive, with_archive) = backup("capacity-with-receipts");
    assert_eq!(with.attachment_count, images.len());
    let empty = AppState::initialize_with_secrets(
        scratch.path().join("restore"), Arc::new(MemorySecretStore::new()),
    ).unwrap();
    let decrypted = scratch.path().join("decrypted");
    let header = crypto::decrypt_backup_file_to_folder(&archive, "synthetic-capacity-password", &decrypted).unwrap();
    assert!(header.attachments_included);
    empty.restore_from_backup_folder(&decrypted).unwrap();
    let fingerprint = |state: &AppState| state.with_conn(|conn| {
        Ok(conn.query_row(
            "SELECT (SELECT COUNT(*) FROM transactions),
             (SELECT COUNT(*) FROM statutory_archived_transactions),
             (SELECT COUNT(*) FROM historical_party_daily_summaries),
             (SELECT COUNT(*) FROM attachments WHERE status='COMMITTED'),
             (SELECT current_due_paise FROM customers WHERE id=?),
             (SELECT SUM(debit_paise) - SUM(credit_paise) FROM journal_lines)",
            [&party], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?, row.get::<_, i64>(4)?, row.get::<_, i64>(5)?)),
        )?)
    }).unwrap();
    let due = 66_666 * 50_000 - 33_334 * 25_000;
    assert_eq!(fingerprint(&state), (100_000,5_000,3_650,320,due,0));
    assert_eq!(fingerprint(&empty), fingerprint(&state));
    eprintln!("CAPACITY receipts={} stored_receipt_bytes={stored_bytes} no_receipt_archive_bytes={} receipt_archive_bytes={} source_db_bytes={} restored_exact=true",
        with.attachment_count, without_archive.ciphertext_size_bytes, with_archive.ciphertext_size_bytes, with.db_size_bytes);
}

#[test]
fn daily_sales_register_reconciles_dates_deep_pages_and_one_transaction_snapshot() {
    let root = TempDir::new().unwrap();
    let state = AppState::initialize_with_secrets(
        root.path().to_owned(), Arc::new(MemorySecretStore::new()),
    ).unwrap();
    state.with_conn(|conn| {
        let party = customers::create_customer(conn, hisab_desktop_lib::models::CreateCustomerInput {
            name: "Calendar migration QA".into(), phone: None, business_name: None, gst_number: None,
            address: None, notes: None, opening_balance_paise: None, opening_date: None,
        })?;
        seed_up_to(conn, &[party.id], 0, 4_500, true, NaiveDate::from_ymd_opt(1970, 1, 2).unwrap());
        // Include several active sales on the same day, either side of IST midnight.
        let midnight = hisab_desktop_lib::services::ist_start_of_day_epoch_ms("1970-01-01")?;
        conn.execute("UPDATE transactions SET tx_date_epoch_ms=?1, tx_date='1969-12-31' WHERE id='sc-00000000'",[midnight-1])?;
        conn.execute("UPDATE transactions SET tx_date_epoch_ms=?1, tx_date='1970-01-01',transaction_type='received',amount_paise=2003 WHERE id='sc-00000001'",[midnight])?;
        conn.execute("UPDATE transactions SET tx_date_epoch_ms=?1,tx_date='1970-01-01' WHERE id='sc-00000002'",[midnight+1])?;
        let filter = TransactionFilter {
            include_reversed: Some(false), limit: Some(5), category: Some("SALE".into()),
            ..Default::default()
        };
        let check = |read: &rusqlite::Connection, expected_count:i64, expected_sent:i64| -> Result<(),hisab_desktop_lib::error::AppError> {
            let register = ledger::list_sales_register(read,&filter)?;
            assert_eq!((register.total, register.sent_total_paise, register.received_total_paise), (expected_count, expected_sent, 2003));
            for direction in [("sent",expected_count-1,expected_sent,0),("product_received",1,0,2003)] {
                let r=ledger::list_sales_register(read,&TransactionFilter {
                    transaction_type: Some(direction.0.into()), ..filter.clone()
                })?;
                assert_eq!((r.total,r.sent_total_paise,r.received_total_paise), (direction.1,direction.2,direction.3));
            }
            Ok(())
        };
        check(conn,4_500,4_499*50_000)?;
        let dated=ledger::list_sales_register(conn,&TransactionFilter {
            start_date:Some("1970-01-01".into()), end_date:Some("1970-01-01".into()), ..filter.clone()
        })?;
        assert_eq!((dated.total,dated.sent_total_paise,dated.received_total_paise),(2,50_000,2003));
        for (page, direction) in [(44, "asc"), (44, "desc"), (755, "asc"), (755, "desc")] {
            let deep = ledger::list_sales_register(conn, &TransactionFilter {
                page: Some(page), sort_dir: Some(direction.into()), ..filter.clone()
            })?;
            let order = if direction == "asc" {
                "tx_date_epoch_ms ASC, created_at ASC, id ASC"
            } else {
                "tx_date_epoch_ms DESC, created_at DESC, id DESC"
            };
            let raw_ids = conn.prepare(&format!(
                "SELECT id FROM transactions
                 WHERE category='SALE' AND is_reversed=0 AND doc_kind!='REVERSAL'
                 ORDER BY {order} LIMIT 5 OFFSET ?1"
            ))?.query_map([(page - 1) * 5], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            assert_eq!(deep.data.iter().map(|r| r.id.clone()).collect::<Vec<_>>(), raw_ids);
        }
        let tx=conn.transaction()?;
        tx.execute("UPDATE transactions SET amount_paise=40000 WHERE id='sc-00000002'",[])?;
        tx.execute("UPDATE transactions SET is_reversed=1 WHERE id='sc-00000003'",[])?;
        tx.execute("DELETE FROM transactions WHERE id='sc-00000179'",[])?;
        check(&tx,4_498,4_497*50_000-10_000)?;
        tx.rollback()?;
        check(conn,4_500,4_499*50_000)?;

        // A different WAL reader sees a consistent earlier register while a
        // posting update changes both the source row and the daily aggregate.
        let mut reader=hisab_desktop_lib::db::open_existing_connection(&state.paths.db_path)?;
        let read_snapshot=reader.transaction()?;
        check(&read_snapshot,4_500,4_499*50_000)?;
        conn.execute("UPDATE transactions SET amount_paise=40000 WHERE id='sc-00000002'",[])?;
        check(&read_snapshot,4_500,4_499*50_000)?;
        read_snapshot.commit()?;
        check(&reader,4_500,4_499*50_000-10_000)?;
        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "release benchmark on an isolated synthetic snapshot or generated tiers"]
fn release_gate_profile() {
    let anchor = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let requested_tier = std::env::var("HISAB_RELEASE_QA_TIER")
        .ok()
        .map(|value| value.parse::<i64>().expect("numeric scale tier"));
    let connection_cold = std::env::var("HISAB_RELEASE_QA_COLD").as_deref() == Ok("1");
    let root = TempDir::new().unwrap();
    let existing = std::env::var_os("HISAB_RELEASE_QA_DATA").map(std::path::PathBuf::from);
    let data = existing.as_deref().unwrap_or(root.path());
    if let Some(snapshot) = std::env::var_os("HISAB_RELEASE_QA_SOURCE") {
        let snapshot = std::path::PathBuf::from(snapshot);
        let source = rusqlite::Connection::open_with_flags(&snapshot, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(source.query_row(
            "SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'",
            [], |r| r.get::<_, i64>(0),
        ).unwrap(), 1250);
        assert_eq!(source.query_row("SELECT COUNT(*) FROM transactions WHERE id GLOB 'sc-????????'", [], |r| r.get::<_, i64>(0)).unwrap(), 3_000_000);
        let wal = snapshot.with_file_name("hisab.db-wal");
        assert!(!wal.exists() || fs::metadata(wal).unwrap().len() == 0);
        drop(source);
        fs::create_dir_all(data.join("data")).unwrap();
        assert!(!data.join("data/hisab.db").exists());
        fs::copy(snapshot, data.join("data/hisab.db")).unwrap();
    }
    if existing.is_some() {
        let probe=rusqlite::Connection::open_with_flags(
            data.join("data/hisab.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ).unwrap();
        assert_eq!(probe.query_row(
            "SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'",
            [], |r| r.get::<_, i64>(0),
        ).unwrap(), 1250);
        assert_eq!(probe.query_row(
            "SELECT COUNT(*) FROM transactions WHERE id GLOB 'sc-????????'",
            [], |r| r.get::<_, i64>(0),
        ).unwrap(), 3_000_000);
    }
    let migrated = Instant::now();
    let state = AppState::initialize_with_secrets(data.to_owned(), Arc::new(MemorySecretStore::new())).unwrap();
    eprintln!("RELEASE_PROFILE_OPEN elapsed_ms={}", migrated.elapsed().as_millis());
    state.with_conn(|conn| {
        let mut parties = Vec::new();
        let tiers = if existing.is_some() {
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM transactions WHERE id GLOB 'sc-????????'", [], |r| r.get::<_, i64>(0))?, 3_000_000);
            assert_eq!(conn.query_row("SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'", [], |r| r.get::<_, i64>(0))?,1250);
            vec![3_000_000]
        } else {
            for i in 0..1250 {
                parties.push(customers::create_customer(conn, hisab_desktop_lib::models::CreateCustomerInput {
                    name: format!("Optimization party {i:04}"), phone: None, business_name: None, gst_number: None,
                    address: None, notes: None, opening_balance_paise: None, opening_date: None,
                })?.id);
            }
            match requested_tier {
                Some(rows @ (10_000 | 100_000 | 1_000_000 | 3_000_000)) => vec![rows],
                None => vec![10_000, 100_000, 1_000_000],
                Some(rows) => panic!("unsupported generated scale tier {rows}"),
            }
        };
        let party = conn.query_row("SELECT id FROM customers WHERE name='Optimization party 0010'", [], |r| r.get::<_,String>(0))?;
        let mut previous = 0;
        let samples = 11;
        let only = std::env::var("HISAB_RELEASE_QA_ONLY").ok();
        for rows in tiers {
            if !parties.is_empty() {
                for start in (previous..rows).step_by(50_000) {
                    seed_up_to(conn, &parties, start, (start + 50_000).min(rows), false, anchor);
                }
                refresh_scale_aggregates(conn)?;
            }
            previous = rows;
            let page = TransactionFilter { include_reversed: Some(false), limit: Some(50), ..Default::default() };
            let broad = TransactionFilter { search: Some("Ceiling Fan".into()), ..page.clone() };
            let selective = TransactionFilter { search: Some("scarcely-occurring-term".into()), ..page.clone() };
            let party_find = TransactionFilter { search: Some("Optimization party 001".into()), ..page.clone() };
            let product_empty = TransactionFilter { product_name: Some("Ceiling Fan".into()), ..page.clone() };
            let product_match = TransactionFilter { product_name: Some("Copper Ceiling Fan".into()), ..page.clone() };
            let wild = TransactionFilter { search: Some("UTR-9999999_".into()), ..page.clone() };
            let ledger_page = TransactionFilter { customer_id: Some(party.clone()), ..page.clone() };
            let deep_sale = TransactionFilter { page: Some((rows / 150).max(2)), ..page.clone() };
            let month = DateRangeFilter { start_date: Some("2026-11-11".into()), end_date: Some("2026-12-10".into()) };
            let entry = hisab_desktop_lib::models::EntryActivityFilter { mode: Some("week".into()), limit: Some(50), ..Default::default() };
            let broad_expected = (0..rows).filter(|i| i % 3 != 0 && (i % 20 == 0 || i % 50 == 0)).count() as i64;
            let party_expected = (0..rows).filter(|i| i % 3 == 0 && (10..20).contains(&(i % 1250))).count() as i64;
            let payment_expected = (rows + 2) / 3;
            let sale_expected = rows - payment_expected;
            use hisab_desktop_lib::error::AppError;
            // Explicit opt-in. The generated fixture has two products, no returns
            // and no disbursements. Independent counts follow the seed sequence.
            if only.as_deref().is_some_and(|x| x.split(',').any(|s| matches!(s, "daily-review" | "analysis-review"))) {
                assert!(existing.is_none() || std::env::var_os("HISAB_RELEASE_QA_SOURCE").is_some());
                for section in ["balances", "cashflow", "sales"] {
                    conn.execute_batch("PRAGMA shrink_memory")?;
                    for sample in 0..2 {
                        let start = Instant::now();
                        let result = analytics::analysis_section(conn, &DateRangeFilter::default(), section)?;
                        eprintln!("REVIEW tier={rows} op={section} sample={sample} ms={}", start.elapsed().as_millis());
                        let sum = |list: &str, field: &str| result[list].as_array().unwrap().iter()
                            .map(|v| v[field].as_i64().unwrap()).sum::<i64>();
                        match section {
                            "balances" => {
                                assert_eq!(sum("customerBalances","productSentPaise"), sale_expected*50_000);
                                assert_eq!(sum("customerBalances","paymentReceivedPaise"), payment_expected*25_000);
                            }
                            "cashflow" => assert_eq!(result["cashFlow"]["totalCashInPaise"],payment_expected*25_000),
                            _ => {
                                assert_eq!(sum("topProducts","totalRevenuePaise"),sale_expected*50_000);
                                assert_eq!(sum("topProducts","totalSoldMilli"),sale_expected*2000);
                            }
                        }
                    }
                }
                if only.as_deref().is_some_and(|x| x.split(',').any(|s| s == "daily-review")) {
                    assert!(existing.is_none());
                    let start = Instant::now();
                    let published = hisab_desktop_lib::backup::replace_local_backups_with_sanitized(conn, &state.paths)?;
                    eprintln!("REVIEW tier={rows} op=sanitized ms={}",start.elapsed().as_millis());
                    let copies = hisab_desktop_lib::backup::list_backups(&state.paths,None)?;
                    assert_eq!(copies.len(),1);
                    assert_eq!(copies[0].backup_id,published.new_backup_id);
                    assert!(copies[0].manifest_valid);
                }
            }
            let operations: [(&str, &dyn Fn() -> Result<(), AppError>); 12] = [
                ("sales-broad", &|| {
                    let v=ledger::list_sales_register(conn,&broad)?;
                    assert_eq!((v.total,v.sent_total_paise), (broad_expected,broad_expected*50_000));
                    Ok(())
                }),
                ("sales-selective", &|| ledger::list_sales_register(conn,&selective).map(drop)),
                ("sales-deep-page", &|| {
                    let v=ledger::list_sales_register(conn,&deep_sale)?;
                    assert_eq!((v.total,v.sent_total_paise,v.data.len()), (sale_expected,sale_expected*50_000,50));
                    Ok(())
                }),
                ("payments-normal", &|| {
                    let r=ledger::list_payments_with_summary(conn,&page)?;
                    assert_eq!((r.total,r.summary.total_receipts_paise), (payment_expected,payment_expected*25_000));
                    Ok(())
                }),
                ("payments-party", &|| {
                    let r=ledger::list_payments_with_summary(conn,&party_find)?;
                    assert_eq!((r.total,r.summary.total_receipts_paise), (party_expected,party_expected*25_000));
                    Ok(())
                }),
                ("payments-zero-product", &|| {
                    assert_eq!(ledger::list_payments_with_summary(conn,&product_empty)?.total,0);
                    Ok(())
                }),
                ("sales-actual-product", &|| {
                    let r=ledger::list_sales_register(conn,&product_match)?;
                    let expected=(0..rows).filter(|i| i%3!=0 && i%20==0).count() as i64;
                    assert_eq!((r.total,r.sent_total_paise), (expected,expected*50_000));
                    Ok(())
                }),
                ("payments-wildcard", &|| {
                    assert_eq!(ledger::list_payments_with_summary(conn,&wild)?.total,0);
                    Ok(())
                }),
                ("customer-ledger", &|| {
                    let detail=customers::get_customer_detail(conn,&party)?;
                    let result=ledger::list_transactions(conn,&ledger_page)?;
                    assert_eq!(result.total,(rows+1239)/1250);
                    assert_eq!(detail.customer.id,party);
                    Ok(())
                }),
                ("dashboard", &|| analytics::get_dashboard_stats(conn,&month).map(drop)),
                ("health", &|| {
                    assert_eq!(system_health::get_system_health_summary(conn,&state.paths)?.transaction_count,rows);
                    Ok(())
                }),
                ("trends", &|| analytics::get_sales_trends_as_of(conn,"daily",anchor).map(drop)),
            ];
            for (label, run) in operations {
                if only.as_deref().is_none_or(|x| x.split(',').any(|s| s==label)) {
                    conn.execute_batch("PRAGMA shrink_memory")?;
                    let start=Instant::now();
                    run()?;
                    eprintln!("RELEASE_FIRST tier={rows} op={label} ms={:.3}",start.elapsed().as_secs_f64()*1_000.0);
                    if connection_cold {
                        measure_after_setup(
                            rows, &format!("{label}-connection-cold"), samples,
                            || Ok(conn.execute_batch("PRAGMA shrink_memory")?),
                            run,
                        )?;
                    } else {
                        measure(rows, label, samples, run)?;
                    }
                }
            }
            if only.as_deref().is_none_or(|x|x.split(',').any(|s|s=="entry")) {
                // A cloned scale fixture may outlive the seven-day activity
                // window. Recreate only the synthetic activity rows after
                // startup, never on an existing dataset or in a live profile.
                let anchor = if std::env::var("HISAB_RELEASE_QA_NEW_ENTRY_WEEK").as_deref() == Ok("1") {
                    assert!(std::env::var_os("HISAB_RELEASE_QA_SOURCE").is_some());
                    assert_eq!(conn.query_row("SELECT COUNT(*) FROM entry_activity_log", [], |r| r.get::<_,i64>(0))?,0);
                    let today = Utc::now().with_timezone(&Kolkata).date_naive();
                    let tx = conn.transaction()?;
                    let inserted = tx.execute(
                        "INSERT INTO entry_activity_log(tx_id,entry_date_ist,entered_at)
                         SELECT id,day,day||'T12:00:00+05:30' FROM (
                            SELECT id,date(?1,printf('-%d days',CAST(substr(id,4) AS INTEGER)%7)) AS day
                            FROM transactions WHERE id BETWEEN 'sc-00000000' AND 'sc-00069999' ORDER BY id
                         )", [today.to_string()])?;
                    assert_eq!(inserted,70000);
                    tx.commit()?;
                    today
                } else { anchor };
                let cutoff=(anchor - Duration::days(6)).format("%Y-%m-%d").to_string();
                let date=anchor.format("%Y-%m-%d").to_string();
                // Application startup may have expired metadata relative to the
                // host's current date. Count the surviving fixture rows independently.
                let expected=conn.query_row(
                    "SELECT COUNT(*) FROM entry_activity_log WHERE entry_date_ist BETWEEN ?1 AND ?2",
                    params![cutoff,date], |r| r.get::<_,i64>(0),
                )?;
                assert!(expected>0 && expected<=rows.min(70_000));
                let run=|| -> Result<(),AppError> {
                    let result=ledger::get_entry_activity_as_of(conn,&entry,anchor)?;
                    assert_eq!(result.total,expected);
                    assert_eq!(result.available_days.iter().map(|day| day.count).sum::<i64>(),expected);
                    Ok(())
                };
                conn.execute_batch("PRAGMA shrink_memory")?;
                let start=Instant::now();
                run()?;
                eprintln!("RELEASE_FIRST tier={rows} op=entry ms={:.3}",start.elapsed().as_secs_f64()*1_000.0);
                if connection_cold {
                    measure_after_setup(
                        rows, "entry-connection-cold", samples,
                        || Ok(conn.execute_batch("PRAGMA shrink_memory")?),
                        run,
                    )?;
                } else {
                    measure(rows, "entry", samples, run)?;
                }
            }
            if only.as_deref().is_none_or(|x|x.split(',').any(|s|s=="payments-actual-product")) {
                let tx=conn.transaction()?;
                // Isolated filter fixture. Posting accounting itself is covered
                // through production services in the accounting suites.
                assert_eq!(tx.execute("UPDATE transactions SET paid_amount_paise=1700 WHERE id='sc-00000020'",[])? ,1);
                tx.execute("INSERT INTO transaction_items
                    (transaction_id,line_order,name,unit,qty_milli,price_paise)
                    VALUES ('sc-00000020',5,'copper ceiling fan','Pcs',1000,0)",[])?;
                let run=|| -> Result<(),AppError> {
                    let result=ledger::list_payments_with_summary(&tx,&product_match)?;
                    assert_eq!((result.total,result.summary.total_receipts_paise,result.data.len()),(1,1700,1));
                    Ok(())
                };
                tx.execute_batch("PRAGMA shrink_memory")?;
                let start=Instant::now();
                run()?;
                eprintln!("RELEASE_FIRST tier={rows} op=payments-actual-product ms={:.3}",start.elapsed().as_secs_f64()*1_000.0);
                measure(rows,"payments-actual-product",samples,run)?;
                tx.rollback()?;
            }
            eprintln!("RELEASE_RESOURCES tier={rows} db_bytes={} rss_kib={}",
                fs::metadata(&state.paths.db_path)?.len(),read_process_rss_kb());
        }
        Ok(())
    }).unwrap();
}
