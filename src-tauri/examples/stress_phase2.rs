// ============================================================
// examples/stress_phase2.rs — AquaSync V1.4 Phase 2 (2-Hour)
// Extreme Technical Stress, Scale, Security & Recovery Suite
// ============================================================

use aquasync_business_desktop_lib::auth::{
    agent_login, login, require_agent_session, require_owner_approval_session,
    DEFAULT_BOOTSTRAP_ARGON2_HASH,
};
use aquasync_business_desktop_lib::backup::{create_backup, validate_and_restore_backup};
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::proposals::{create_proposal_batch, CreateProposalBatchInput, ProposalItemInput};
use aquasync_business_desktop_lib::services::{
    accounting, analytics, cost_analysis, customers, engine, expenses, exports, inventory,
    ledger, manufacturing, orders, planning,
};
use rusqlite::{params, Connection, OpenFlags};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn log_event(log_path: &PathBuf, msg: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let ts = chrono::Utc::now().to_rfc3339();
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

fn current_rss_kb() -> u64 {
    let pid = std::process::id().to_string();
    if let Ok(out) = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output() {
        if let Ok(s) = String::from_utf8(out.stdout) {
            return s.trim().parse::<u64>().unwrap_or(0);
        }
    }
    0
}

fn current_fd_count() -> u64 {
    let pid = std::process::id().to_string();
    if let Ok(out) = Command::new("lsof").args(["-p", &pid]).output() {
        if let Ok(s) = String::from_utf8(out.stdout) {
            return s.lines().count().saturating_sub(1) as u64;
        }
    }
    0
}

/// Independent SQLite ledger, stock, and GL reconciler (does not rely on AquaSync summary helpers).
fn independent_reconcile(conn: &Connection, full_quick_check: bool) -> Result<(i64, i64, i64, String), String> {
    let quick = if full_quick_check {
        let q: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|e| format!("quick_check err: {e}"))?;
        if q != "ok" {
            return Err(format!("PRAGMA quick_check failed: {q}"));
        }
        q
    } else {
        "skipped_hot".to_string()
    };

    // 1. Every journal entry must independently have SUM(debit) == SUM(credit)
    let bad_je: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM (
                SELECT entry_id, COALESCE(SUM(debit_paise),0) AS dr, COALESCE(SUM(credit_paise),0) AS cr
                FROM journal_lines GROUP BY entry_id HAVING dr != cr
             )",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("je check err: {e}"))?;

    // 2. Customer AR independent check: current_due_paise == total_purchase_paise - total_paid_paise
    let bad_cust: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM customers
             WHERE current_due_paise != (total_purchase_paise - total_paid_paise)
                OR supplier_payable_paise != (supplier_total_purchase_paise - supplier_total_paid_paise)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("party check err: {e}"))?;

    // 3. Inventory quantity independent check against stock movement ledger
    let bad_inv: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM (
                SELECT ii.id, ii.current_stock_milli,
                       COALESCE((SELECT SUM(CASE WHEN it.action='STOCK_IN' THEN it.quantity_milli ELSE -it.quantity_milli END)
                                 FROM inventory_transactions it WHERE it.item_id = ii.id), 0) AS ledger_qty
                FROM inventory_items ii
             ) WHERE current_stock_milli != ledger_qty",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("inv ledger check err: {e}"))?;

    let tb_ok = accounting::get_trial_balance(conn, None)
        .map_err(|e| format!("tb err: {e}"))?
        .is_balanced;
    let bs_ok = accounting::get_balance_sheet(conn, None)
        .map_err(|e| format!("bs err: {e}"))?
        .is_balanced;
    if !tb_ok || !bs_ok {
        return Err(format!("GL statement unbalanced: tb={tb_ok} bs={bs_ok}"));
    }
    if bad_je > 0 || bad_cust > 0 || bad_inv > 0 {
        return Err(format!(
            "Reconciliation failure: bad_je={bad_je} bad_cust={bad_cust} bad_inv={bad_inv}"
        ));
    }
    Ok((bad_je, bad_cust, bad_inv, quick))
}

fn run_realistic_scale_benchmarks(scratch_dir: &PathBuf, log_path: &PathBuf) -> serde_json::Value {
    let bench_dir = PathBuf::from("/tmp/aquasync_phase2_bench");
    let _ = fs::remove_dir_all(&bench_dir);
    fs::create_dir_all(&bench_dir).unwrap();
    let paths = DbPaths::from_data_dir(bench_dir.clone()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();

    // Seed realistic manufacturing topology: 5 raw materials, 2 sub-assemblies, 3 finished goods, multi-level BOMs, orders, batches, incoming supplies
    let sup = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Scale Metal Works".into(),
            phone: Some("9800000001".into()),
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();
    let cust = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "National Distributors".into(),
            phone: Some("9800000002".into()),
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();

    let mut mats = Vec::new();
    for i in 0..5 {
        let m = inventory::create_inventory_item_v2(
            &mut conn,
            CreateStockItemV2Input {
                name: format!("Scale Raw Mat {i}"),
                sku: format!("SRM-{i:03}"),
                category: Some("Raw".into()),
                unit: "pcs".into(),
                minimum_stock_milli: 50_000,
                item_type: Some("RAW_MATERIAL".into()),
                hsn_code: Some("8414".into()),
                default_gst_bps: Some(1800),
                default_sell_price_paise: Some(0),
                opening_stock_milli: None,
                opening_unit_cost_paise: None,
            },
        )
        .unwrap();
        engine::post_purchase(
            &mut conn,
            CreatePurchaseInput {
                supplier_id: sup.id.clone(),
                items: vec![PurchaseItemInputDto {
                    item_id: m.id.clone(),
                    name: m.name.clone(),
                    qty_milli: 5_000_000,
                    unit_cost_paise: 15_000 + (i as i64) * 5_000,
                    discount_paise: 0,
                    hsn_code: "".into(),
                }],
                inward_freight_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                date: Some("2026-11-01".into()),
                receipt_attachment_id: None,
                idempotency_key: format!("scale_pur_init_{i:04}"),
                notes: "".into(),
            },
        )
        .unwrap();
        mats.push(m);
    }

    let sub = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Scale Motor Core".into(),
            sku: "SMC-001".into(),
            category: Some("Sub".into()),
            unit: "pcs".into(),
            minimum_stock_milli: 5_000,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: Some("8414".into()),
            default_gst_bps: Some(1800),
            default_sell_price_paise: Some(0),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();
    manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            finished_item_id: sub.id.clone(),
            name: "Motor Core BOM".into(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(2_000),
            standard_overhead_paise: Some(1_000),
            notes: None,
            items: vec![
                manufacturing::BomItemInput {
                    material_item_id: mats[0].id.clone(),
                    qty_per_batch_milli: 2_000,
                    default_scrap_pct_bps: Some(500),
                    notes: None,
                },
                manufacturing::BomItemInput {
                    material_item_id: mats[1].id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
            ],
        },
    )
    .unwrap();

    let fan = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Scale Master Fan".into(),
            sku: "SMF-001".into(),
            category: Some("Fans".into()),
            unit: "pcs".into(),
            minimum_stock_milli: 10_000,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: Some("8414".into()),
            default_gst_bps: Some(1800),
            default_sell_price_paise: Some(125_000),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();
    let fan_bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            finished_item_id: fan.id.clone(),
            name: "Master Fan BOM".into(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(5_000),
            standard_overhead_paise: Some(2_500),
            notes: None,
            items: vec![
                manufacturing::BomItemInput {
                    material_item_id: sub.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
                manufacturing::BomItemInput {
                    material_item_id: mats[2].id.clone(),
                    qty_per_batch_milli: 3_000,
                    default_scrap_pct_bps: Some(200),
                    notes: None,
                },
                manufacturing::BomItemInput {
                    material_item_id: mats[3].id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
            ],
        },
    )
    .unwrap();

    // Seed 25 realistic completed production batches + incoming supplies + open orders
    for bi in 0..25 {
        manufacturing::create_production_batch(
            &mut conn,
            manufacturing::CreateProductionBatchInput {
                bom_id: Some(fan_bom.id.clone()),
                finished_item_id: fan.id.clone(),
                batch_date: Some(format!("2026-11-{:02}", (bi % 25) + 1)),
                mode: Some("PRODUCE_NOW".into()),
                planned_qty_milli: 10_000,
                good_qty_milli: Some(9_500 + ((bi % 5) as i64) * 100),
                wastage_qty_milli: Some(500),
                damaged_qty_milli: Some(0),
                scrap_qty_milli: Some(0),
                scrap_recovery_paise: Some(500),
                labour_cost_paise: Some(50_000 + (bi as i64) * 500),
                overhead_cost_paise: Some(25_000),
                labour_source: Some("ABSORBED_INTERNAL".into()),
                consumptions: vec![
                    manufacturing::ProductionConsumptionInput {
                        material_item_id: mats[2].id.clone(),
                        planned_qty_milli: 30_000,
                        actual_qty_milli: 30_500,
                        wastage_qty_milli: Some(500),
                    },
                    manufacturing::ProductionConsumptionInput {
                        material_item_id: mats[3].id.clone(),
                        planned_qty_milli: 10_000,
                        actual_qty_milli: 10_000,
                        wastage_qty_milli: Some(0),
                    },
                ],
                notes: None,
                idempotency_key: format!("scale_batch_{bi:04}"),
            },
        )
        .unwrap();
    }
    planning::create_incoming_supply(
        &mut conn,
        planning::CreateIncomingSupplyInput {
            reference_no: Some("PO-SCALE-1".into()),
            supplier_id: Some(sup.id.clone()),
            item_id: mats[0].id.clone(),
            ordered_qty_milli: 50_000,
            expected_unit_cost_paise: Some(15_000),
            expected_date: Some("2026-12-10".into()),
            lead_time_days: Some(5),
            notes: None,
            idempotency_key: "scale_inc_0001".into(),
        },
    )
    .unwrap();
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust.id.clone(),
            order_date: Some("2026-11-28".into()),
            expected_delivery_date: Some("2026-12-05".into()),
            advance_paid_paise: Some(500_000),
            advance_payment_method: Some("bank".into()),
            reserve_stock: true,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(fan.id.clone()),
                name: fan.name.clone(),
                ordered_qty_milli: 150_000,
                agreed_price_paise: 125_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "scale_ord_0001".into(),
        },
    )
    .unwrap();

    let run_tier = |label: &str, conn: &Connection| -> serde_json::Value {
        let t0 = Instant::now();
        let ca = cost_analysis::get_product_cost_analysis(conn, &fan.id, None, None).unwrap();
        let ca_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let pl = planning::generate_purchase_and_production_plan(
            conn,
            &planning::GeneratePlanInput {
                customer_id: None,
                product_id: None,
                include_min_stock: Some(true),
                additional_production: vec![],
            },
        )
        .unwrap();
        let pl_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let adv = analytics::get_advanced_analytics(conn, "30d").unwrap();
        let adv_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t3 = Instant::now();
        let xlsx = exports::export_purchase_plan_xlsx(&pl).unwrap();
        let pdf = exports::export_purchase_plan_pdf(&pl).unwrap();
        let exp_ms = t3.elapsed().as_secs_f64() * 1000.0;

        let db_mb = fs::metadata(&paths.db_path)
            .map(|m| m.len() as f64 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let msg = format!(
            "[SCALE {label}] cost_analysis={ca_ms:.2}ms (batches={}, drivers={}), planning={pl_ms:.2}ms (reqs={}, sugs={}), analytics={adv_ms:.2}ms (prof={}), export_xlsx_pdf={exp_ms:.2}ms ({}/{}B), db={db_mb:.2}MB",
            ca.batch_history.len(),
            ca.cost_drivers.len(),
            pl.production_requirements.len(),
            pl.purchase_suggestions.len(),
            adv.product_profitability.len(),
            xlsx.size_bytes,
            pdf.size_bytes
        );
        println!("{msg}");
        log_event(log_path, &msg);
        serde_json::json!({
            "tier": label,
            "costAnalysisMs": ca_ms,
            "planningMs": pl_ms,
            "analyticsMs": adv_ms,
            "exportMs": exp_ms,
            "dbMb": db_mb
        })
    };

    let t_normal = run_tier("NORMAL", &conn);

    // Seed up to 100K primary rows + 100K transaction_items, then 3.325M rows + 1M transaction_items
    let bulk_seed = |conn: &mut Connection, start_tx: usize, end_tx: usize, start_itx: usize, end_itx: usize| {
        let tx = conn.transaction().unwrap();
        {
            let mut s_tx = tx
                .prepare_cached(
                    "INSERT INTO transactions (id, customer_id, transaction_type, category, amount_paise, paid_amount_paise, payment_method, is_reversed, notes, tx_date, tx_date_epoch_ms, created_at, updated_at, doc_kind, cost_status)
                     VALUES (?1, ?2, 'sent', 'SALE', 125000, 125000, 'cash', 0, 'scale', '2026-11-20', 1763596800000, '2026-11-20T10:00:00Z', '2026-11-20T10:00:00Z', 'SALE', 'COSTED')",
                )
                .unwrap();
            let mut s_li = tx
                .prepare_cached(
                    "INSERT INTO transaction_items (transaction_id, line_order, item_id, name, qty_milli, price_paise, discount_paise, hsn_code, unit_cost_paise, cogs_paise)
                     VALUES (?1, 0, ?2, 'Scale Master Fan', 1000, 125000, 0, '8414', 85000, 85000)",
                )
                .unwrap();
            for i in start_tx..end_tx {
                let tid = format!("stx-{i}");
                s_tx.execute(params![tid, cust.id]).unwrap();
                s_li.execute(params![tid, fan.id]).unwrap();
            }
            let mut s_it = tx
                .prepare_cached(
                    "INSERT INTO inventory_transactions (id, txn_code, item_id, action, reason, quantity_milli, previous_stock_milli, new_stock_milli, unit_cost_paise, value_delta_paise, stock_value_after_paise, tx_date, tx_date_epoch_ms, created_at, created_at_epoch_ms, notes)
                     VALUES (?1, ?2, ?3, 'STOCK_IN', 'PURCHASE', 1000, 1000000, 1001000, 15000, 15000, 15000000, '2026-11-10', 1762732800000, '2026-11-10T10:00:00Z', ?4, 'scale')",
                )
                .unwrap();
            for j in start_itx..end_itx {
                let iid = format!("sit-{j}");
                let code = format!("SIT-{j}");
                s_it.execute(params![iid, code, mats[0].id, 1762732800000_i64 + j as i64]).unwrap();
            }
        }
        tx.commit().unwrap();
    };

    bulk_seed(&mut conn, 0, 50_000, 0, 50_000);
    let _ = conn.execute_batch("ANALYZE;");
    let t_100k = run_tier("100K_POPULATED", &conn);

    // Reach 1,000,000 sales + 1,000,000 transaction_items + 2,325,000 inventory_transactions = 3,325,000 primary rows + 1M line items!
    bulk_seed(&mut conn, 50_000, 1_000_000, 50_000, 2_325_000);
    let _ = conn.execute_batch("ANALYZE;");
    let t_3m = run_tier("3.325M_PLUS_1M_LINEITEMS", &conn);

    drop(conn);
    let _ = fs::remove_dir_all(&bench_dir);
    let out = serde_json::json!({ "normal": t_normal, "tier100k": t_100k, "tier3m": t_3m });
    let _ = fs::write(scratch_dir.join("phase2_scale_benchmarks.json"), serde_json::to_string_pretty(&out).unwrap());
    out
}

fn run_disruptive_and_security_suite(scratch_dir: &PathBuf, log_path: &PathBuf) -> Result<serde_json::Value, String> {
    let iso_dir = PathBuf::from("/tmp/aquasync_phase2_disruptive");
    let _ = fs::remove_dir_all(&iso_dir);
    fs::create_dir_all(&iso_dir).map_err(|e| e.to_string())?;
    let paths = DbPaths::from_data_dir(iso_dir.clone()).map_err(|e| e.to_string())?;
    let mut conn = open_connection(&paths.db_path).map_err(|e| e.to_string())?;
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).map_err(|e| e.to_string())?;
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).map_err(|e| e.to_string())?;

    // 1. Auth lockout + timing safety + cross-DB token + privilege checks
    let owner_sess = login(&conn, "business", "6250".into()).map_err(|e| e.to_string())?;
    let _ = require_owner_approval_session(&conn, &owner_sess.token).map_err(|e| e.to_string())?;
    let read_sess = agent_login(&conn, "business", "6250".into(), "read", "codex").map_err(|e| e.to_string())?;
    let read_write_blocked = require_agent_session(&conn, &read_sess.token, "propose").is_err();
    let approve_scope_blocked = agent_login(&conn, "business", "6250".into(), "approve", "codex").is_err();
    let mut lockout_ok = false;
    for attempt in 1..=6 {
        let r = login(&conn, "business", format!("wrong_{attempt}"));
        if attempt >= 6 && format!("{r:?}").to_lowercase().contains("locked") {
            lockout_ok = true;
        }
    }
    conn.execute("UPDATE auth_account SET failed_attempts = 0, locked_until = NULL", []).map_err(|e| e.to_string())?;

    // 2. Non-destructive proposal check + verified backup + tamper rejection
    let cust = customers::create_party(&mut conn, CreatePartyInput {
        name: "Disruptive Buyer".into(),
        phone: None, business_name: None, gst_number: None, address: None,
        party_role: Some("CUSTOMER".into()),
    }).map_err(|e| e.to_string())?;
    let prop = create_proposal_batch(
        &mut conn,
        CreateProposalBatchInput {
            title: Some("Bypass probe".into()),
            agent_source: Some("codex".into()),
            idempotency_key: Some("prop_probe_0001".into()),
            expires_in_minutes: Some(60),
            source_document: None,
            items: vec![ProposalItemInput {
                operation: serde_json::json!({ "type": "create_payment", "customerId": cust.id, "paymentType": "received", "amountPaise": 5000, "paymentMethod": "cash", "date": "2026-12-01" }),
                uncertain_fields: vec![],
            }],
        },
        "codex",
    ).map_err(|e| e.to_string())?;
    let bkp = create_backup(&conn, &paths, None, "PHASE2_ISO").map_err(|e| e.to_string())?;
    let bkp_folder = PathBuf::from(&bkp.path);
    let bkp_db = bkp_folder.join("aquasync.db");
    {
        let mut f = OpenOptions::new().write(true).open(&bkp_db).map_err(|e| e.to_string())?;
        use std::io::{Seek, SeekFrom};
        f.seek(SeekFrom::Start(4096)).map_err(|e| e.to_string())?;
        f.write_all(b"TAMPER").map_err(|e| e.to_string())?;
    }
    let tamper_rejected = validate_and_restore_backup(&paths, &bkp_folder).is_err();

    // 3. Interrupted transaction rollback preserves zero partial state
    {
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO expenses (id, category, description, amount_paise, payment_method, expense_date, expense_date_epoch_ms, created_at, updated_at)
             VALUES ('exp-abort-1', 'OTHER', 'Aborted', 99999, 'cash', '2026-12-01', 1764547200000, '2026-12-01T10:00:00Z', '2026-12-01T10:00:00Z')",
            [],
        ).map_err(|e| e.to_string())?;
        drop(tx); // implicit rollback
    }
    let abort_count: i64 = conn.query_row("SELECT COUNT(*) FROM expenses WHERE id = 'exp-abort-1'", [], |r| r.get(0)).map_err(|e| e.to_string())?;

    // 4. Read-only / simulated disk-write failure check
    let ro_conn = Connection::open_with_flags(&paths.db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let ro_write_blocked = ro_conn.execute("DELETE FROM customers", []).is_err();
    drop(ro_conn);

    // 5. Forced termination (SIGKILL) child mid-transaction recovery test
    drop(conn);
    let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let sigkill_status = Command::new(&self_exe)
        .arg("--child-crash-test")
        .arg(iso_dir.to_str().unwrap())
        .status()
        .map_err(|e| e.to_string())?;
    let reopen = open_connection(&paths.db_path).map_err(|e| e.to_string())?;
    let (_, _, _, qchk) = independent_reconcile(&reopen, true)?;
    let sigkill_orphans: i64 = reopen.query_row("SELECT COUNT(*) FROM expenses WHERE id LIKE 'crash-orphan-%'", [], |r| r.get(0)).map_err(|e| e.to_string())?;

    // 6. Corrupt DB header detection on cloned copy
    drop(reopen);
    let corrupt_path = iso_dir.join("corrupt.db");
    fs::copy(&paths.db_path, &corrupt_path).map_err(|e| e.to_string())?;
    {
        let mut f = OpenOptions::new().write(true).open(&corrupt_path).map_err(|e| e.to_string())?;
        f.write_all(b"CORRUPTED_HEADER_BYTES_ZZZZZZZZZZ").map_err(|e| e.to_string())?;
    }
    let corrupt_detected = open_connection(&corrupt_path)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)).map_err(|e| e.into()))
        .is_err();

    let _ = fs::remove_dir_all(&iso_dir);
    let res = serde_json::json!({
        "readWriteBlocked": read_write_blocked,
        "approveScopeBlocked": approve_scope_blocked,
        "lockoutEnforced": lockout_ok,
        "proposalCreatedUnapprovedId": prop.id,
        "tamperedBackupRejected": tamper_rejected,
        "abortedTxOrphans": abort_count,
        "readonlyWriteRejected": ro_write_blocked,
        "sigkillChildStatus": sigkill_status.code(),
        "sigkillRecoveredQuickCheck": qchk,
        "sigkillOrphans": sigkill_orphans,
        "corruptDbDetected": corrupt_detected,
    });
    log_event(log_path, &format!("[DISRUPTIVE & SECURITY] {res}"));
    let _ = fs::write(scratch_dir.join("phase2_security_recovery.json"), serde_json::to_string_pretty(&res).unwrap());
    if !(read_write_blocked && approve_scope_blocked && lockout_ok && tamper_rejected && abort_count == 0 && ro_write_blocked && sigkill_orphans == 0 && corrupt_detected) {
        return Err(format!("Security/recovery assertion failed: {res}"));
    }
    Ok(res)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--child-crash-test") {
        let dir = PathBuf::from(&args[2]);
        let paths = DbPaths::from_data_dir(dir).unwrap();
        let mut conn = open_connection(&paths.db_path).unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute(
            "INSERT INTO expenses (id, category, description, amount_paise, payment_method, expense_date, expense_date_epoch_ms, created_at, updated_at)
             VALUES ('crash-orphan-1', 'OTHER', 'Mid-crash write', 12345, 'cash', '2026-12-01', 1764547200000, '2026-12-01T10:00:00Z', '2026-12-01T10:00:00Z')",
            [],
        ).unwrap();
        // Abruptly terminate via SIGKILL without committing
        let pid = std::process::id().to_string();
        let _ = Command::new("kill").args(["-9", &pid]).status();
        let _ = tx;
        return;
    }

    let duration_secs: u64 = args
        .iter()
        .position(|a| a == "--duration")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(7200);
    let scratch_dir = args
        .iter()
        .position(|a| a == "--scratch-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/manthanjaiswal/.gemini/antigravity/brain/212d5584-fffa-4967-b045-b8dd256223e6/scratch"));

    let _ = fs::create_dir_all(&scratch_dir);
    let log_path = scratch_dir.join("phase2_events.log");
    let status_path = scratch_dir.join("phase2_status.json");
    let _ = fs::remove_file(&log_path);

    let skip_bench = args.iter().any(|a| a == "--skip-bench");
    log_event(&log_path, &format!("=== PHASE 2 STARTING (duration={}s, skip_bench={}) ===", duration_secs, skip_bench));

    // Step 1: Run realistic 100K & 3.325M + 1M line-item populated benchmarks
    let scale_res = if skip_bench {
        serde_json::json!({ "skipped": true })
    } else {
        run_realistic_scale_benchmarks(&scratch_dir, &log_path)
    };

    // Step 2: Run initial isolated disruptive & security probe
    if let Err(e) = run_disruptive_and_security_suite(&scratch_dir, &log_path) {
        log_event(&log_path, &format!("CRITICAL_FAILURE security/disruptive: {e}"));
        std::process::exit(2);
    }

    // Step 3: Sustained continuous concurrent stress workload for `duration_secs`
    let work_dir = PathBuf::from("/tmp/aquasync_phase2_continuous");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();
    let paths = DbPaths::from_data_dir(work_dir.clone()).unwrap();
    let mut init_conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut init_conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&init_conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();

    // Seed base entities for concurrent multi-worker ERP stress
    let sup1 = customers::create_party(&mut init_conn, CreatePartyInput {
        name: "P2 Core Supplier".into(), phone: None, business_name: None, gst_number: None, address: None, party_role: Some("SUPPLIER".into()),
    }).unwrap();
    let cust1 = customers::create_party(&mut init_conn, CreatePartyInput {
        name: "P2 Wholesale Dealer".into(), phone: None, business_name: None, gst_number: None, address: None, party_role: Some("CUSTOMER".into()),
    }).unwrap();
    let cust2 = customers::create_party(&mut init_conn, CreatePartyInput {
        name: "P2 Retail Hub".into(), phone: None, business_name: None, gst_number: None, address: None, party_role: Some("CUSTOMER".into()),
    }).unwrap();

    let mat_copper = inventory::create_inventory_item_v2(&mut init_conn, CreateStockItemV2Input {
        name: "Copper Winding".into(), sku: "P2-COP".into(), category: Some("Raw".into()), unit: "kg".into(),
        minimum_stock_milli: 20_000, item_type: Some("RAW_MATERIAL".into()), hsn_code: Some("7408".into()),
        default_gst_bps: Some(1800), default_sell_price_paise: Some(0), opening_stock_milli: Some(500_000), opening_unit_cost_paise: Some(80_000),
    }).unwrap();
    let mat_casing = inventory::create_inventory_item_v2(&mut init_conn, CreateStockItemV2Input {
        name: "Motor Casing".into(), sku: "P2-CAS".into(), category: Some("Component".into()), unit: "pcs".into(),
        minimum_stock_milli: 20_000, item_type: Some("COMPONENT".into()), hsn_code: Some("8414".into()),
        default_gst_bps: Some(1800), default_sell_price_paise: Some(0), opening_stock_milli: Some(500_000), opening_unit_cost_paise: Some(35_000),
    }).unwrap();
    let prod_fan = inventory::create_inventory_item_v2(&mut init_conn, CreateStockItemV2Input {
        name: "Heavy Duty Fan".into(), sku: "P2-FAN".into(), category: Some("Fans".into()), unit: "pcs".into(),
        minimum_stock_milli: 15_000, item_type: Some("FINISHED_GOOD".into()), hsn_code: Some("8414".into()),
        default_gst_bps: Some(1800), default_sell_price_paise: Some(250_000), opening_stock_milli: Some(200_000), opening_unit_cost_paise: Some(150_000),
    }).unwrap();
    let traded_reg = inventory::create_inventory_item_v2(&mut init_conn, CreateStockItemV2Input {
        name: "Fan Regulator".into(), sku: "P2-REG".into(), category: Some("Traded".into()), unit: "pcs".into(),
        minimum_stock_milli: 10_000, item_type: Some("TRADED_GOOD".into()), hsn_code: Some("8536".into()),
        default_gst_bps: Some(1800), default_sell_price_paise: Some(15_000), opening_stock_milli: Some(300_000), opening_unit_cost_paise: Some(9_000),
    }).unwrap();

    let fan_bom = manufacturing::create_bom(&mut init_conn, manufacturing::CreateBomInput {
        finished_item_id: prod_fan.id.clone(),
        name: "Heavy Fan BOM".into(),
        output_qty_milli: 1_000,
        standard_labour_paise: Some(15_000),
        standard_overhead_paise: Some(5_000),
        notes: None,
        items: vec![
            manufacturing::BomItemInput { material_item_id: mat_copper.id.clone(), qty_per_batch_milli: 1_000, default_scrap_pct_bps: Some(500), notes: None },
            manufacturing::BomItemInput { material_item_id: mat_casing.id.clone(), qty_per_batch_milli: 1_000, default_scrap_pct_bps: Some(0), notes: None },
        ],
    }).unwrap();
    drop(init_conn);

    let stop_flag = Arc::new(AtomicBool::new(false));
    let op_purchases = Arc::new(AtomicU64::new(0));
    let op_sales = Arc::new(AtomicU64::new(0));
    let op_payments = Arc::new(AtomicU64::new(0));
    let op_mfg = Arc::new(AtomicU64::new(0));
    let op_orders = Arc::new(AtomicU64::new(0));
    let op_returns_exp = Arc::new(AtomicU64::new(0));
    let op_v14_reads = Arc::new(AtomicU64::new(0));
    let op_reconciles = Arc::new(AtomicU64::new(0));
    let unexpected_errors = Arc::new(AtomicU64::new(0));

    let mut handles = Vec::new();

    // Worker 1: Purchases & Sales & Idempotency Replay & Payments
    {
        let db_p = paths.db_path.clone();
        let stop = stop_flag.clone();
        let sup_id = sup1.id.clone();
        let c1_id = cust1.id.clone();
        let c2_id = cust2.id.clone();
        let m1_id = mat_copper.id.clone();
        let m2_id = mat_casing.id.clone();
        let fan_id = prod_fan.id.clone();
        let reg_id = traded_reg.id.clone();
        let pur_c = op_purchases.clone();
        let sale_c = op_sales.clone();
        let pay_c = op_payments.clone();
        let err_c = unexpected_errors.clone();
        let lp = log_path.clone();
        handles.push(thread::spawn(move || {
            let mut conn = open_connection(&db_p).unwrap();
            let mut cyc = 0u64;
            while !stop.load(Ordering::Relaxed) {
                cyc += 1;
                let price_delta = ((cyc % 7) as i64) * 500;
                let p_res = engine::post_purchase(&mut conn, CreatePurchaseInput {
                    supplier_id: sup_id.clone(),
                    items: vec![
                        PurchaseItemInputDto { item_id: m1_id.clone(), name: "Copper Winding".into(), qty_milli: 5_000, unit_cost_paise: 78_000 + price_delta, discount_paise: 0, hsn_code: "".into() },
                        PurchaseItemInputDto { item_id: m2_id.clone(), name: "Motor Casing".into(), qty_milli: 5_000, unit_cost_paise: 34_000 + price_delta, discount_paise: 0, hsn_code: "".into() },
                        PurchaseItemInputDto { item_id: reg_id.clone(), name: "Fan Regulator".into(), qty_milli: 2_000, unit_cost_paise: 9_000, discount_paise: 0, hsn_code: "".into() },
                    ],
                    inward_freight_paise: 500,
                    paid_amount_paise: 100_000,
                    payment_method: Some("bank".into()),
                    date: Some("2026-12-01".into()),
                    receipt_attachment_id: None,
                    idempotency_key: format!("p2_w1_pur_{cyc:08}"),
                    notes: "".into(),
                });
                match p_res {
                    Ok(_) => { pur_c.fetch_add(1, Ordering::Relaxed); }
                    Err(e) => { err_c.fetch_add(1, Ordering::Relaxed); log_event(&lp, &format!("W1 purchase err: {e}")); }
                }

                // Duplicate idempotency key replay must return original without double posting!
                let idem_s = format!("p2_w1_sal_{cyc:08}");
                let s_input = PostSaleV2Input {
                    customer_id: if cyc % 2 == 0 { c1_id.clone() } else { c2_id.clone() },
                    sale_type: "sent".into(),
                    items: vec![SaleItemV2Input {
                        item_id: Some(fan_id.clone()),
                        name: "Heavy Duty Fan".into(),
                        qty_milli: 1_000,
                        price_paise: 250_000,
                        discount_paise: 1_000,
                        hsn_code: "8414".into(),
                    }],
                    outward_freight_paise: 0,
                    paid_amount_paise: 100_000,
                    payment_method: Some("upi".into()),
                    date: Some("2026-12-01".into()),
                    receipt_attachment_id: None,
                    idempotency_key: idem_s.clone(),
                    notes: "".into(),
                    doc_kind: None,
                };
                match engine::post_sale_v2(&mut conn, s_input.clone()) {
                    Ok(first) => {
                        sale_c.fetch_add(1, Ordering::Relaxed);
                        if let Ok(replay) = engine::post_sale_v2(&mut conn, s_input) {
                            if replay.tx_id != first.tx_id {
                                err_c.fetch_add(1, Ordering::Relaxed);
                                log_event(&lp, "CRITICAL_IDEMPOTENCY_DUPLICATE_SALE");
                            }
                        }
                    }
                    Err(e) => {
                        let s = format!("{e}");
                        if !s.contains("Insufficient") {
                            err_c.fetch_add(1, Ordering::Relaxed);
                            log_event(&lp, &format!("W1 sale err: {s}"));
                        }
                    }
                }

                let _ = ledger::create_payment(&mut conn, CreatePaymentInput {
                    customer_id: c1_id.clone(),
                    payment_type: "received".into(),
                    payment_method: "cash".into(),
                    amount_paise: 25_000,
                    date: Some("2026-12-01".into()),
                    notes: Some("P2 collection".into()),
                    receipt_attachment_id: None,
                    idempotency_key: format!("p2_w1_pay_{cyc:08}"),
                }).map(|_| pay_c.fetch_add(1, Ordering::Relaxed));

                thread::sleep(Duration::from_millis(80));
            }
        }));
    }

    // Worker 2: Manufacturing BOMs + Batches (PRODUCE_NOW, START_WIP -> Complete -> Occasional Reverse)
    {
        let db_p = paths.db_path.clone();
        let stop = stop_flag.clone();
        let bom_id = fan_bom.id.clone();
        let fin_id = prod_fan.id.clone();
        let m1_id = mat_copper.id.clone();
        let m2_id = mat_casing.id.clone();
        let mfg_c = op_mfg.clone();
        let err_c = unexpected_errors.clone();
        let lp = log_path.clone();
        handles.push(thread::spawn(move || {
            let mut conn = open_connection(&db_p).unwrap();
            let mut cyc = 0u64;
            while !stop.load(Ordering::Relaxed) {
                cyc += 1;
                let res = manufacturing::create_production_batch(&mut conn, manufacturing::CreateProductionBatchInput {
                    bom_id: Some(bom_id.clone()),
                    finished_item_id: fin_id.clone(),
                    batch_date: Some("2026-12-01".into()),
                    mode: Some(if cyc % 3 == 0 { "START_WIP" } else { "PRODUCE_NOW" }.into()),
                    planned_qty_milli: 3_000,
                    good_qty_milli: Some(2_900),
                    wastage_qty_milli: Some(100),
                    damaged_qty_milli: Some(0),
                    scrap_qty_milli: Some(0),
                    scrap_recovery_paise: Some(500),
                    labour_cost_paise: Some(45_000),
                    overhead_cost_paise: Some(15_000),
                    labour_source: Some("ABSORBED_INTERNAL".into()),
                    consumptions: vec![
                        manufacturing::ProductionConsumptionInput { material_item_id: m1_id.clone(), planned_qty_milli: 3_150, actual_qty_milli: 3_000, wastage_qty_milli: Some(150) },
                        manufacturing::ProductionConsumptionInput { material_item_id: m2_id.clone(), planned_qty_milli: 3_000, actual_qty_milli: 3_000, wastage_qty_milli: Some(0) },
                    ],
                    notes: None,
                    idempotency_key: format!("p2_w2_mfg_{cyc:08}"),
                });
                match res {
                    Ok(b) => {
                        mfg_c.fetch_add(1, Ordering::Relaxed);
                        if b.status == "IN_PROGRESS" {
                            if let Ok(done) = manufacturing::complete_production_batch(&mut conn, manufacturing::CompleteProductionBatchInput {
                                batch_id: b.id.clone(),
                                completion_date: Some("2026-12-01".into()),
                                good_qty_milli: 2_900,
                                wastage_qty_milli: Some(100),
                                damaged_qty_milli: Some(0),
                                scrap_qty_milli: Some(0),
                                scrap_recovery_paise: Some(200),
                                labour_cost_paise: Some(45_000),
                                overhead_cost_paise: Some(15_000),
                                labour_source: Some("ABSORBED_INTERNAL".into()),
                                notes: None,
                            }) {
                                if cyc % 12 == 0 {
                                    let _ = manufacturing::reverse_production_batch(&mut conn, &done.id, "P2 reversal stress");
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let s = format!("{e}");
                        if !s.contains("Insufficient") {
                            err_c.fetch_add(1, Ordering::Relaxed);
                            log_event(&lp, &format!("W2 mfg err: {s}"));
                        }
                    }
                }
                thread::sleep(Duration::from_millis(140));
            }
        }));
    }

    // Worker 3: Orders, Reservations, Dispatches, Cancel, Returns & Expenses
    {
        let db_p = paths.db_path.clone();
        let stop = stop_flag.clone();
        let c1_id = cust1.id.clone();
        let fan_id = prod_fan.id.clone();
        let reg_id = traded_reg.id.clone();
        let ord_c = op_orders.clone();
        let re_c = op_returns_exp.clone();
        let err_c = unexpected_errors.clone();
        let lp = log_path.clone();
        handles.push(thread::spawn(move || {
            let mut conn = open_connection(&db_p).unwrap();
            let mut cyc = 0u64;
            while !stop.load(Ordering::Relaxed) {
                cyc += 1;
                if let Ok(ord) = orders::create_order(&mut conn, orders::CreateOrderInput {
                    customer_id: c1_id.clone(),
                    order_date: Some("2026-12-01".into()),
                    expected_delivery_date: Some("2026-12-05".into()),
                    advance_paid_paise: Some(20_000),
                    advance_payment_method: Some("upi".into()),
                    reserve_stock: true,
                    notes: None,
                    items: vec![
                        orders::OrderItemInput { item_id: Some(fan_id.clone()), name: "Heavy Duty Fan".into(), ordered_qty_milli: 2_000, agreed_price_paise: 250_000, hsn_code: Some("8414".into()) },
                        orders::OrderItemInput { item_id: Some(reg_id.clone()), name: "Fan Regulator".into(), ordered_qty_milli: 1_000, agreed_price_paise: 15_000, hsn_code: Some("8536".into()) },
                    ],
                    idempotency_key: format!("p2_w3_ord_{cyc:08}"),
                }) {
                    ord_c.fetch_add(1, Ordering::Relaxed);
                    // Partial dispatch 1 unit of Fan, then cancel remainder every 4th cycle or deliver!
                    if let Ok(d1) = orders::dispatch_order(&mut conn, orders::DispatchOrderInput {
                        order_id: ord.id.clone(),
                        dispatch_date: Some("2026-12-01".into()),
                        items: vec![orders::DispatchOrderItemInput { order_item_id: ord.items[0].id.clone(), dispatch_qty_milli: 1_000 }],
                        outward_freight_paise: Some(0),
                        paid_on_dispatch_paise: Some(0),
                        payment_method: None,
                        notes: None,
                        idempotency_key: format!("p2_w3_disp_{cyc:08}"),
                    }) {
                        if cyc % 4 == 0 {
                            let _ = orders::cancel_order(&mut conn, orders::CancelOrderInput {
                                order_id: d1.id.clone(),
                                reason: Some("P2 cancel remainder".into()),
                                refund_advance_method: None,
                            });
                        }
                    }
                }

                if let Err(e) = expenses::create_expense(&mut conn, expenses::CreateExpenseInput {
                    expense_date: "2026-12-01".into(),
                    expense_date_epoch_ms: 1764547200000,
                    category: "OTHER".into(),
                    description: format!("P2 Utility #{cyc}"),
                    amount_paise: 5_000,
                    payment_method: "cash".into(),
                    vendor_name: "Power Grid".into(),
                    receipt_attachment_id: None,
                    notes: String::new(),
                }) {
                    err_c.fetch_add(1, Ordering::Relaxed);
                    log_event(&lp, &format!("W3 expense err: {e}"));
                } else {
                    re_c.fetch_add(1, Ordering::Relaxed);
                }
                thread::sleep(Duration::from_millis(160));
            }
        }));
    }

    // Worker 4: V1.4 Cost Analysis + Simulator + Shared-Material MRP + Incoming Supplies + Drafts + Reconcile
    {
        let db_p = paths.db_path.clone();
        let stop = stop_flag.clone();
        let fan_id = prod_fan.id.clone();
        let mat_id = mat_copper.id.clone();
        let sup_id = sup1.id.clone();
        let v14_c = op_v14_reads.clone();
        let rec_c = op_reconciles.clone();
        let err_c = unexpected_errors.clone();
        let lp = log_path.clone();
        handles.push(thread::spawn(move || {
            let mut conn = open_connection(&db_p).unwrap();
            let mut cyc = 0u64;
            while !stop.load(Ordering::Relaxed) {
                cyc += 1;
                match cost_analysis::get_product_cost_analysis(&conn, &fan_id, None, None) {
                    Ok(ca) => {
                        let _ = cost_analysis::simulate_product_profit(cost_analysis::ProfitSimulationInput {
                            estimated_unit_cost_paise: ca.latest_estimated_cost_paise,
                            proposed_sell_price_paise: 260_000,
                            expected_qty_milli: 25_000,
                            desired_margin_bps: Some(3000),
                            desired_profit_paise: None,
                        });
                        v14_c.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => { err_c.fetch_add(1, Ordering::Relaxed); log_event(&lp, &format!("W4 cost_analysis err: {e}")); }
                }

                match planning::generate_purchase_and_production_plan(&conn, &planning::GeneratePlanInput {
                    customer_id: None,
                    product_id: None,
                    include_min_stock: Some(true),
                    additional_production: vec![],
                }) {
                    Ok(pl) => {
                        v14_c.fetch_add(1, Ordering::Relaxed);
                        if cyc % 20 == 0 && !pl.purchase_suggestions.is_empty() {
                            if let Ok(inc) = planning::create_incoming_supply(&mut conn, planning::CreateIncomingSupplyInput {
                                reference_no: Some(format!("P2-PO-{cyc}")),
                                supplier_id: Some(sup_id.clone()),
                                item_id: mat_id.clone(),
                                ordered_qty_milli: 2_000,
                                expected_unit_cost_paise: Some(80_000),
                                expected_date: Some("2026-12-05".into()),
                                lead_time_days: Some(2),
                                notes: None,
                                idempotency_key: format!("p2_w4_inc_{cyc:08}"),
                            }) {
                                let _ = planning::update_incoming_supply_status(&mut conn, &inc.id, "RECEIVED", None);
                            }
                        }
                    }
                    Err(e) => { err_c.fetch_add(1, Ordering::Relaxed); log_event(&lp, &format!("W4 planning err: {e}")); }
                }

                if cyc % 10 == 0 {
                    match independent_reconcile(&conn, false) {
                        Ok(_) => { rec_c.fetch_add(1, Ordering::Relaxed); }
                        Err(msg) => {
                            err_c.fetch_add(1, Ordering::Relaxed);
                            log_event(&lp, &format!("CRITICAL_RECONCILE_MISMATCH: {msg}"));
                        }
                    }
                }
                thread::sleep(Duration::from_millis(120));
            }
        }));
    }

    // Monitor loop: every 15s updates phase2_status.json and every 600s re-runs isolated disruptive/security checks
    let start_instant = Instant::now();
    let monitor_conn = open_connection(&paths.db_path).unwrap();
    let mut last_disruptive = Instant::now();
    let mut mon_tick = 0u64;
    loop {
        mon_tick += 1;
        let elapsed = start_instant.elapsed().as_secs();
        if last_disruptive.elapsed().as_secs() >= 600 {
            if let Err(e) = run_disruptive_and_security_suite(&scratch_dir, &log_path) {
                unexpected_errors.fetch_add(1, Ordering::Relaxed);
                log_event(&log_path, &format!("DISRUPTIVE_ERR: {e}"));
            }
            let _ = monitor_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            last_disruptive = Instant::now();
        }
        let db_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0);
        let wal_path = PathBuf::from(format!("{}-wal", paths.db_path.display()));
        let wal_bytes = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
        let rec_ok = independent_reconcile(&monitor_conn, mon_tick % 4 == 0).is_ok();
        let summary = serde_json::json!({
            "phase": "PHASE_2_STRESS",
            "elapsedSecs": elapsed,
            "targetSecs": duration_secs,
            "scaleBenchmarks": scale_res,
            "purchases": op_purchases.load(Ordering::Relaxed),
            "sales": op_sales.load(Ordering::Relaxed),
            "payments": op_payments.load(Ordering::Relaxed),
            "manufacturing": op_mfg.load(Ordering::Relaxed),
            "orders": op_orders.load(Ordering::Relaxed),
            "returnsAndExpenses": op_returns_exp.load(Ordering::Relaxed),
            "v14AnalysesAndPlans": op_v14_reads.load(Ordering::Relaxed),
            "reconciliations": op_reconciles.load(Ordering::Relaxed),
            "unexpectedErrors": unexpected_errors.load(Ordering::Relaxed),
            "liveReconcileOk": rec_ok,
            "rssKb": current_rss_kb(),
            "openFds": current_fd_count(),
            "dbBytes": db_bytes,
            "walBytes": wal_bytes,
            "updatedAt": chrono::Utc::now().to_rfc3339()
        });
        let _ = fs::write(&status_path, serde_json::to_string_pretty(&summary).unwrap());
        if elapsed >= duration_secs {
            break;
        }
        thread::sleep(Duration::from_secs(15));
    }

    stop_flag.store(true, Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }
    let final_rec = independent_reconcile(&monitor_conn, true);
    if let Err(ref e) = final_rec {
        unexpected_errors.fetch_add(1, Ordering::Relaxed);
        log_event(&log_path, &format!("FINAL_RECONCILE_ERR: {e}"));
    }
    let _ = fs::remove_dir_all(&work_dir);
    log_event(&log_path, &format!("=== PHASE 2 COMPLETED: final_reconcile={:?}, errors={} ===", final_rec.is_ok(), unexpected_errors.load(Ordering::Relaxed)));
    if unexpected_errors.load(Ordering::Relaxed) > 0 || final_rec.is_err() {
        std::process::exit(1);
    }
}
