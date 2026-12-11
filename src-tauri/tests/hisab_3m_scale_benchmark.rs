//! Multi-scale benchmark harness (10K -> 100K -> 1M -> 3M transactions)
//! Measures startup, page loading, deep pagination, search, diagnostics, exports, query plans,
//! storage size, CPU/wall time, and RSS cleanly against an isolated synthetic DB.

use chrono::{Duration, NaiveDate};
use hisab_desktop_lib::{
    cloud::secrets::{MemorySecretStore, SecretStore},
    models::{CustomerHistoryExportFilter, CustomerListFilter, DateRangeFilter, TransactionFilter},
    services::{analytics, customer_export, customers, ledger, system_health},
    state::AppState,
};
use rusqlite::params;
use std::sync::Arc;
use std::time::Instant;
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

        let num_cust = cust_ids.len() as i64;
        for idx in from_idx..to_idx {
            let cid = &cust_ids[(idx % num_cust) as usize];
            let day_off = idx % 3650; // spread across 10 years
            let d = base_date - Duration::days(day_off);
            let date_str = d.format("%Y-%m-%d").to_string();
            let epoch_ms = 1765305000000i64 - day_off * 86_400_000i64 + (idx % 1000);
            let is_sale = (idx % 3) != 0;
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
                        if idx % 50 == 0 { "Special Ceiling Fan Batch" } else { "Standard dispatch" },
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
        }
    }
    tx.commit().unwrap();
    conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA wal_autocheckpoint = 1000; PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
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
            let mut ids = Vec::with_capacity(1000);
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
                for c in 0..1000usize {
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

    let mut current_rows = 0i64;
    let target_tiers = [10_000i64, 100_000, 1_000_000, 3_000_000];
    let focus_cust = cust_ids[0].clone();

    for &target in &target_tiers {
        let t_seed = Instant::now();
        state_opt
            .as_ref()
            .unwrap()
            .with_conn(|conn| {
                seed_up_to(conn, &cust_ids, current_rows, target);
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

        state_opt
            .as_ref()
            .unwrap()
            .with_conn(|conn| {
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

                let cur_ms = if let Some(ref next_c) = mid_res.next_cursor {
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
