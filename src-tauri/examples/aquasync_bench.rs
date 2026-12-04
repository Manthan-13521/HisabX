//! AquaSync Business Desktop V1 — Progressive Scale & 3.325M Row Stress Benchmark
//!
//! Target extreme scale (3,325,000 primary records):
//!   - 25,000 customers
//!   - 50,000 inventory items
//!   - 1,000,000 sales transactions (+ 1,000,000 line items)
//!   - 1,000,000 payments
//!   - 1,000,000 inventory movements
//!   - 250,000 labour attendance/payroll records

use aquasync_business_desktop_lib::auth::DEFAULT_BOOTSTRAP_ARGON2_HASH;
use aquasync_business_desktop_lib::backup::{create_backup, validate_and_restore_backup};
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::models::{CustomerListFilter, TransactionFilter};
use aquasync_business_desktop_lib::services::{
    analytics, customers, exports, inventory, labour, ledger,
};
use chrono::Utc;
use rusqlite::{params, Connection};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct ScaleConfig {
    name: &'static str,
    customers: usize,
    products: usize,
    sales: usize,
    payments: usize,
    movements: usize,
    labour_records: usize,
}

fn config_for(arg: &str) -> ScaleConfig {
    match arg {
        "small" => ScaleConfig {
            name: "small (1k)",
            customers: 100,
            products: 100,
            sales: 300,
            payments: 250,
            movements: 200,
            labour_records: 50,
        },
        "medium" => ScaleConfig {
            name: "medium (100k)",
            customers: 2_000,
            products: 3_000,
            sales: 30_000,
            payments: 30_000,
            movements: 25_000,
            labour_records: 10_000,
        },
        "large" => ScaleConfig {
            name: "large (1M)",
            customers: 10_000,
            products: 15_000,
            sales: 300_000,
            payments: 300_000,
            movements: 300_000,
            labour_records: 75_000,
        },
        _ => ScaleConfig {
            name: "extreme (3.325M)",
            customers: 25_000,
            products: 50_000,
            sales: 1_000_000,
            payments: 1_000_000,
            movements: 1_000_000,
            labour_records: 250_000,
        },
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn bench_query<F: FnMut()>(label: &str, iters: usize, mut f: F) {
    let mut times = Vec::with_capacity(iters);
    let cold_t0 = Instant::now();
    f();
    let cold_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..iters {
        let t0 = Instant::now();
        f();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "  [{label}] cold={cold_ms:.2}ms | p50={:.2}ms | p95={:.2}ms | p99={:.2}ms",
        percentile(&times, 50.0),
        percentile(&times, 95.0),
        percentile(&times, 99.0)
    );
}

fn seed_dataset(conn: &mut Connection, cfg: &ScaleConfig) {
    let t0 = Instant::now();
    // Bulk load pragma tuning inside transaction (keep foreign_keys ON for integrity)
    let now_str = Utc::now().to_rfc3339();
    let base_epoch = Utc::now().timestamp_millis() - 180 * 86_400_000;

    // 1. Customers
    {
        let tx = conn.transaction().unwrap();
        let mut stmt = tx
            .prepare_cached(
                "INSERT INTO customers (id, name, name_lower, phone, business_name, business_name_lower,
                 gst_number, address, total_purchase_paise, total_paid_paise, current_due_paise,
                 created_at, created_at_epoch_ms, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 'Bengaluru', 100000, 50000, 50000, ?7, ?8, ?7)",
            )
            .unwrap();
        for i in 0..cfg.customers {
            let id = format!("cust_{i:06}");
            let name = format!("Customer {i:06}");
            let biz = format!("Aqua Mart {i:06}");
            let phone = format!("98{:08}", i);
            let ts = base_epoch + ((i % 180) as i64) * 86_400_000;
            stmt.execute(params![
                id,
                name,
                name.to_lowercase(),
                phone,
                biz,
                biz.to_lowercase(),
                now_str,
                ts
            ])
            .unwrap();
        }
        drop(stmt);
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} customers in {:.2}s",
        cfg.customers,
        t0.elapsed().as_secs_f64()
    );

    // 2. Inventory items
    let t1 = Instant::now();
    {
        let tx = conn.transaction().unwrap();
        let mut stmt = tx
            .prepare_cached(
                "INSERT INTO inventory_items (id, name, name_lower, sku, category, category_lower, unit,
                 current_stock_milli, minimum_stock_milli, version, is_archived, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'Bottles', 'bottles', 'Units', 500000, 100000, 1, 0, ?5, ?5)",
            )
            .unwrap();
        for i in 0..cfg.products {
            let id = format!("inv_{i:06}");
            let name = format!("Product Item {i:06}");
            let sku = format!("SKU-{i:06}");
            stmt.execute(params![id, name, name.to_lowercase(), sku, now_str])
                .unwrap();
        }
        drop(stmt);
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} inventory items in {:.2}s",
        cfg.products,
        t1.elapsed().as_secs_f64()
    );

    // 3. Sales (batches of 50k)
    let t2 = Instant::now();
    let batch_size = 50_000usize;
    for start in (0..cfg.sales).step_by(batch_size) {
        let end = (start + batch_size).min(cfg.sales);
        let tx = conn.transaction().unwrap();
        {
            let mut stmt_tx = tx
                .prepare_cached(
                    "INSERT INTO transactions (id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
                     amount_paise, paid_amount_paise, transportation_cost_paise, payment_method, notes,
                     receipt_attachment_id, idempotency_key, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 'SALE', 'sent', 50000, 25000, 0, NULL, '', NULL, NULL, ?5, ?5)",
                )
                .unwrap();
            let mut stmt_item = tx
                .prepare_cached(
                    "INSERT INTO transaction_items (transaction_id, line_order, name, qty_milli, price_paise)
                     VALUES (?1, 0, ?2, 5000, 10000)",
                )
                .unwrap();
            for i in start..end {
                let id = format!("sale_{i:07}");
                let cid = format!("cust_{:06}", i % cfg.customers);
                let day_off = (i % 180) as i64;
                let ms = base_epoch + day_off * 86_400_000;
                let date = format!("2026-06-{:02}", (day_off % 28) + 1);
                let item_name = format!("20L Jar Type {}", i % 20);
                stmt_tx
                    .execute(params![id, cid, date, ms, now_str])
                    .unwrap();
                stmt_item.execute(params![id, item_name]).unwrap();
            }
        }
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} sales (+items) in {:.2}s",
        cfg.sales,
        t2.elapsed().as_secs_f64()
    );

    // 4. Payments
    let t3 = Instant::now();
    for start in (0..cfg.payments).step_by(batch_size) {
        let end = (start + batch_size).min(cfg.payments);
        let tx = conn.transaction().unwrap();
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO transactions (id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
                     amount_paise, paid_amount_paise, transportation_cost_paise, payment_method, notes,
                     receipt_attachment_id, idempotency_key, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, 'PAYMENT', 'received', 25000, 0, 0, ?5, '', NULL, NULL, ?6, ?6)",
                )
                .unwrap();
            for i in start..end {
                let id = format!("pay_{i:07}");
                let cid = format!("cust_{:06}", i % cfg.customers);
                let day_off = (i % 180) as i64;
                let ms = base_epoch + day_off * 86_400_000;
                let date = format!("2026-06-{:02}", (day_off % 28) + 1);
                let method = if i % 2 == 0 { "cash" } else { "upi" };
                stmt.execute(params![id, cid, date, ms, method, now_str])
                    .unwrap();
            }
        }
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} payments in {:.2}s",
        cfg.payments,
        t3.elapsed().as_secs_f64()
    );

    // 5. Inventory movements
    let t4 = Instant::now();
    for start in (0..cfg.movements).step_by(batch_size) {
        let end = (start + batch_size).min(cfg.movements);
        let tx = conn.transaction().unwrap();
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO inventory_transactions (id, txn_code, item_id, action, reason, quantity_milli,
                     previous_stock_milli, new_stock_milli, notes, created_at, created_at_epoch_ms)
                     VALUES (?1, ?2, ?3, ?4, 'SALE', 1000, 500000, 499000, '', ?5, ?6)",
                )
                .unwrap();
            for i in start..end {
                let id = format!("mv_{i:07}");
                let code = format!("MV-{i:07}");
                let iid = format!("inv_{:06}", i % cfg.products);
                let act = if i % 2 == 0 { "STOCK_OUT" } else { "STOCK_IN" };
                let ms = base_epoch + ((i % 180) as i64) * 86_400_000;
                stmt.execute(params![id, code, iid, act, now_str, ms])
                    .unwrap();
            }
        }
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} stock movements in {:.2}s",
        cfg.movements,
        t4.elapsed().as_secs_f64()
    );

    // 6. Labour staff + attendance + payments = cfg.labour_records
    let t5 = Instant::now();
    let staff_count = (cfg.labour_records / 500).max(20).min(1000);
    {
        let tx = conn.transaction().unwrap();
        let mut s_stmt = tx
            .prepare_cached(
                "INSERT INTO labour_staff (id, name, name_lower, role, salary_paise, phone, is_active, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'Operator', 50000, '9000000000', 1, ?4, ?4)",
            )
            .unwrap();
        for i in 0..staff_count {
            let id = format!("lab_{i:04}");
            let name = format!("Worker {i:04}");
            s_stmt
                .execute(params![id, name, name.to_lowercase(), now_str])
                .unwrap();
        }
        drop(s_stmt);
        tx.commit().unwrap();
    }
    let att_count = cfg.labour_records.saturating_sub(staff_count);
    for start in (0..att_count).step_by(batch_size) {
        let end = (start + batch_size).min(att_count);
        let tx = conn.transaction().unwrap();
        {
            let mut a_stmt = tx
                .prepare_cached(
                    "INSERT OR IGNORE INTO labour_attendance (id, labour_id, att_date, status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 'present', ?4, ?4)",
                )
                .unwrap();
            for i in start..end {
                let id = format!("att_{i:07}");
                let lid = format!("lab_{:04}", i % staff_count);
                let day_num = i / staff_count;
                let y = 2024 + (day_num / 360);
                let m = ((day_num % 360) / 30) + 1;
                let d = (day_num % 30) + 1;
                let att_date = format!("{y:04}-{m:02}-{d:02}");
                a_stmt.execute(params![id, lid, att_date, now_str]).unwrap();
            }
        }
        tx.commit().unwrap();
    }
    println!(
        "  Seeded {} labour records in {:.2}s (total seed {:.2}s)",
        cfg.labour_records,
        t5.elapsed().as_secs_f64(),
        t0.elapsed().as_secs_f64()
    );
    let ta = Instant::now();
    conn.execute_batch("ANALYZE;").unwrap();
    println!("  ANALYZE completed in {:.2}s", ta.elapsed().as_secs_f64());
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let scale_arg = args
        .iter()
        .find_map(|a| a.strip_prefix("--scale="))
        .unwrap_or("extreme");
    let endurance_secs: u64 = args
        .iter()
        .find_map(|a| a.strip_prefix("--endurance-secs="))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let keep = args.iter().any(|a| a == "--keep");
    let skip_backup = args.iter().any(|a| a == "--skip-backup");

    let cfg = config_for(scale_arg);
    let total_records = cfg.customers
        + cfg.products
        + cfg.sales
        + cfg.payments
        + cfg.movements
        + cfg.labour_records;

    let bench_root = PathBuf::from(
        env::var("AQUASYNC_BENCH_DIR").unwrap_or_else(|_| "/tmp/aquasync_bench_run".into()),
    );
    if bench_root.exists() {
        let _ = fs::remove_dir_all(&bench_root);
    }

    println!("============================================================");
    println!("AquaSync Business Desktop Benchmark: {} ({total_records} records)", cfg.name);
    println!("Workspace: {}", bench_root.display());
    println!("============================================================");

    let paths = DbPaths::from_data_dir(bench_root.clone()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();

    seed_dataset(&mut conn, &cfg);

    let db_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0);
    let wal_bytes = fs::metadata(paths.db_dir.join("aquasync.db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);
    println!(
        "DB size: {:.2} MB (WAL: {:.2} MB)",
        db_bytes as f64 / (1024.0 * 1024.0),
        wal_bytes as f64 / (1024.0 * 1024.0)
    );

    println!("\nQuery Latency Benchmarks:");
    bench_query("Dashboard Stats", 15, || {
        let _ = analytics::get_dashboard_stats(&conn).unwrap();
    });
    bench_query("Advanced Analytics (30d)", 10, || {
        let _ = analytics::get_advanced_analytics(&conn, "30d").unwrap();
    });
    bench_query("Customers Page 1 Search", 30, || {
        let _ = customers::list_customers(
            &conn,
            &CustomerListFilter {
                has_due: Some(true),
                search: Some("Customer 0001".into()),
                start_date: None,
                end_date: None,
                selector: Some(false),
                page: Some(1),
                limit: Some(25),
            },
        )
        .unwrap();
    });
    bench_query("Transactions Ledger Page 1", 30, || {
        let _ = ledger::list_transactions(
            &conn,
            &TransactionFilter {
                customer_id: Some("cust_000001".into()),
                start_date: None,
                end_date: None,
                only_payments: Some(false),
                category: None,
                page: Some(1),
                limit: Some(25),
            },
        )
        .unwrap();
    });
    bench_query("Inventory Page 1", 30, || {
        let _ = inventory::get_inventory_page(&conn, Some("Product Item 0001"), Some(1), Some(50))
            .unwrap();
    });
    bench_query("Labour List Page 1", 20, || {
        let _ = labour::get_labour_list(&conn, None, None, None, Some(1), Some(50)).unwrap();
    });

    // Export benchmark
    let exp_t0 = Instant::now();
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
    println!(
        "\n  [Export {} Customers XLSX] time={:.2}s size={:.2} MB",
        cfg.customers,
        exp_t0.elapsed().as_secs_f64(),
        cust_xlsx.size_bytes as f64 / (1024.0 * 1024.0)
    );

    // Backup & Restore benchmark
    let conn = if !skip_backup {
        let bkp_t0 = Instant::now();
        let bkp = create_backup(&conn, &paths, None, "bench").unwrap();
        println!(
            "  [Backup] time={:.2}s valid={}",
            bkp_t0.elapsed().as_secs_f64(),
            bkp.manifest_valid
        );
        let rst_t0 = Instant::now();
        // Release SQLite file locks before atomic DB swap (required on Windows)
        drop(conn);
        let _ = validate_and_restore_backup(&paths, &PathBuf::from(&bkp.path)).unwrap();
        let reopened = open_connection(&paths.db_path).unwrap();
        println!("  [Verified Restore] time={:.2}s", rst_t0.elapsed().as_secs_f64());
        reopened
    } else {
        println!("  [Backup/Restore] skipped (--skip-backup)");
        conn
    };

    // Optional endurance loop
    if endurance_secs > 0 {
        println!("\nRunning Endurance Loop for {endurance_secs}s...");
        let start = Instant::now();
        let mut ops = 0usize;
        while start.elapsed() < Duration::from_secs(endurance_secs) {
            let _ = analytics::get_dashboard_stats(&conn).unwrap();
            let _ = customers::count_balance_mismatches(&conn).unwrap();
            ops += 1;
        }
        println!("  [Endurance] Completed {ops} full reconciliation+dashboard cycles in {endurance_secs}s cleanly!");
    }

    if !keep {
        drop(conn);
        let _ = fs::remove_dir_all(&bench_root);
        println!("\nCleaned up temporary benchmark directory.");
    }
}
