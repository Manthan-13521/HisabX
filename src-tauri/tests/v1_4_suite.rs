// ============================================================
// tests/v1_4_suite.rs — AquaSync V1.4 Advanced Product Cost Analysis
// & Automatic Purchase / Production Planning Comprehensive Suite
// ============================================================

use aquasync_business_desktop_lib::auth::{
    agent_login, login, require_owner_approval_session, DEFAULT_BOOTSTRAP_ARGON2_HASH,
};
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::services::{
    accounting, analytics, cost_analysis, customer_export, customers, engine, exports, inventory,
    ledger, manufacturing, orders, planning, report_exports,
};
use rusqlite::Connection;
use std::process::{Command, Stdio};
use tempfile::TempDir;

fn setup_v1_4_env() -> (TempDir, DbPaths, Connection, String) {
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    let ver = run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    assert_eq!(ver, 9);
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    let owner_sess = login(&conn, "business", "6250".into()).unwrap();
    let owner_acc_id = require_owner_approval_session(&conn, &owner_sess.token).unwrap();
    (dir, paths, conn, owner_acc_id)
}

fn assert_gl_balanced(conn: &Connection) {
    assert_eq!(
        accounting::count_unbalanced_journal_entries(conn).unwrap(),
        0,
        "Unbalanced GL journal entry"
    );
    let tb = accounting::get_trial_balance(conn, None).unwrap();
    assert!(tb.is_balanced, "Trial balance mismatch");
    assert_eq!(customers::count_balance_mismatches(conn).unwrap(), 0);
}

fn make_item(
    conn: &mut Connection,
    name: &str,
    sku: &str,
    item_type: &str,
    min_milli: i64,
    sell_paise: i64,
) -> InventoryItemRecord {
    inventory::create_inventory_item_v2(
        conn,
        CreateStockItemV2Input {
            name: name.into(),
            sku: sku.into(),
            category: Some("General".into()),
            unit: "pcs".into(),
            minimum_stock_milli: min_milli,
            item_type: Some(item_type.into()),
            hsn_code: Some("8414".into()),
            default_gst_bps: Some(0),
            default_sell_price_paise: Some(sell_paise),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap()
}

fn make_party(conn: &mut Connection, name: &str, role: &str) -> CustomerRecord {
    customers::create_party(
        conn,
        CreatePartyInput {
            name: name.into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some(role.into()),
        },
    )
    .unwrap()
}

fn buy_stock(
    conn: &mut Connection,
    supplier_id: &str,
    item_id: &str,
    qty_milli: i64,
    unit_cost_paise: i64,
    date: &str,
    idem: &str,
) {
    engine::post_purchase(
        conn,
        CreatePurchaseInput {
            supplier_id: supplier_id.into(),
            items: vec![PurchaseItemInputDto {
                item_id: item_id.into(),
                name: "Material".into(),
                qty_milli,
                unit_cost_paise,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some(date.into()),
            receipt_attachment_id: None,
            idempotency_key: format!("v14_key_{}", idem),
            notes: "".into(),
        },
    )
    .unwrap();
}

#[test]
fn test_v1_4_cost_analysis_variance_bom_revisions_and_profit_simulator() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_4_env();
    let sup = make_party(&mut conn, "Motor Supplier", "SUPPLIER");
    let cust = make_party(&mut conn, "Fan Buyer", "CUSTOMER");

    let motor = make_item(&mut conn, "Motor", "MOT-1", "RAW_MATERIAL", 0, 0);
    let blade = make_item(&mut conn, "Blade Set", "BLD-1", "RAW_MATERIAL", 0, 0);
    let fan = make_item(&mut conn, "Ceiling Fan", "FAN-1", "FINISHED_GOOD", 0, 100_000);

    let ist_today = chrono::Utc::now().with_timezone(&chrono_tz::Asia::Kolkata).date_naive();
    let d1 = (ist_today - chrono::Duration::days(4)).format("%Y-%m-%d").to_string();
    let d2 = (ist_today - chrono::Duration::days(3)).format("%Y-%m-%d").to_string();
    let d3 = (ist_today - chrono::Duration::days(2)).format("%Y-%m-%d").to_string();
    let d4 = (ist_today - chrono::Duration::days(1)).format("%Y-%m-%d").to_string();

    // Purchase initial batch of raw materials: Motor @ Rs. 400, Blade @ Rs. 150
    buy_stock(&mut conn, &sup.id, &motor.id, 10_000, 40_000, &d1, "pur-m-1");
    buy_stock(&mut conn, &sup.id, &blade.id, 10_000, 15_000, &d1, "pur-b-1");

    // Create BOM v1: 1 Motor + 1 Blade + Rs. 50 labour + Rs. 20 overhead = Rs. 620/unit
    let bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Fan Recipe".into(),
            finished_item_id: fan.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(5_000),
            standard_overhead_paise: Some(2_000),
            notes: None,
            items: vec![
                manufacturing::BomItemInput {
                    material_item_id: motor.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
                manufacturing::BomItemInput {
                    material_item_id: blade.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
            ],
        },
    )
    .unwrap();

    // Produce Batch 1: 4 units (should record bom_revision_id for v1)
    let b1 = manufacturing::create_production_batch(
        &mut conn,
        manufacturing::CreateProductionBatchInput {
            bom_id: Some(bom.id.clone()),
            finished_item_id: fan.id.clone(),
            batch_date: Some(d2),
            planned_qty_milli: 4_000,
            good_qty_milli: Some(4_000),
            wastage_qty_milli: Some(0),
            damaged_qty_milli: Some(0),
            scrap_qty_milli: Some(0),
            scrap_recovery_paise: Some(0),
            labour_cost_paise: Some(20_000),   // 5000/unit
            overhead_cost_paise: Some(8_000),  // 2000/unit
            labour_source: Some("ABSORBED_INTERNAL".into()),
            mode: Some("PRODUCE_NOW".into()),
            consumptions: vec![
                manufacturing::ProductionConsumptionInput {
                    material_item_id: motor.id.clone(),
                    planned_qty_milli: 4_000,
                    actual_qty_milli: 4_000,
                    wastage_qty_milli: Some(0),
                },
                manufacturing::ProductionConsumptionInput {
                    material_item_id: blade.id.clone(),
                    planned_qty_milli: 4_000,
                    actual_qty_milli: 4_000,
                    wastage_qty_milli: Some(0),
                },
            ],
            notes: None,
            idempotency_key: "v14_batch_001".into(),
        },
    )
    .unwrap();
    let rev_id: Option<String> = conn
        .query_row(
            "SELECT bom_revision_id FROM production_batches WHERE id = ?1",
            [&b1.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(rev_id.is_some());

    // Sell 2 units @ Rs. 1,000 before cost rises (historical profit must stay Rs. 380/unit = 760 total)
    engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: "Ceiling Fan".into(),
                qty_milli: 2_000,
                price_paise: 100_000,
                discount_paise: 0,
                hsn_code: "8414".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 200_000,
            payment_method: Some("cash".into()),
            date: Some(d3),
            receipt_attachment_id: None,
            idempotency_key: "sale-fan-1".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    // Now buy more Motor at higher price (6 pcs @ Rs. 500 => MWA becomes (6*400 + 6*500)/12 = Rs. 450)
    // and Blade at lower price (6 pcs @ Rs. 100 => MWA becomes (6*150 + 6*100)/12 = Rs. 125)
    buy_stock(&mut conn, &sup.id, &motor.id, 6_000, 50_000, &d4, "pur-m-2");
    buy_stock(&mut conn, &sup.id, &blade.id, 6_000, 10_000, &d4, "pur-b-2");

    // Edit BOM v2: add 10% scrap on Blade and increase standard labour to Rs. 60
    manufacturing::update_bom(
        &mut conn,
        manufacturing::UpdateBomInput {
            id: bom.id.clone(),
            name: "Fan Recipe v2".into(),
            output_qty_milli: 1_000,
            standard_labour_paise: 6_000,
            standard_overhead_paise: 2_000,
            notes: None,
            items: vec![
                manufacturing::BomItemInput {
                    material_item_id: motor.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                },
                manufacturing::BomItemInput {
                    material_item_id: blade.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(1_000), // 10% scrap => 1.1 blades/unit
                    notes: None,
                },
            ],
        },
    )
    .unwrap();

    let analysis = cost_analysis::get_product_cost_analysis(&conn, &fan.id, None, None).unwrap();
    assert!(analysis.has_bom);
    assert_eq!(analysis.previous_manufacturing_cost_paise, Some(62_000));
    // Latest est: Motor 450 + Blade 125*1.1 (137.50 -> 13750) + Labour 60 + Overhead 20 = 667.50 (66750 paise)
    assert_eq!(analysis.latest_estimated_cost_paise, 66_750);
    assert_eq!(analysis.cost_change_paise, 4_750);
    assert!(!analysis.cost_drivers.is_empty());
    // Historical profit preserved: 2 * (1000 - 620) = 760 Rs = 76_000 paise
    assert_eq!(analysis.total_sales_revenue_paise, 200_000);
    assert_eq!(analysis.total_accounting_cogs_paise, 124_000);
    assert_eq!(analysis.actual_gross_profit_paise, 76_000);

    // Non-destructive profit simulation must NOT alter DB
    let sim = cost_analysis::simulate_product_profit(cost_analysis::ProfitSimulationInput {
        estimated_unit_cost_paise: analysis.latest_estimated_cost_paise,
        proposed_sell_price_paise: 120_000,
        expected_qty_milli: 10_000,
        desired_margin_bps: Some(5_000),
        desired_profit_paise: None,
    })
    .unwrap();
    assert!(sim.is_estimate);
    assert_eq!(sim.unit_profit_paise, 53_250);
    assert_eq!(sim.required_sell_price_for_margin_paise, Some(133_500));

    // Analytics Product Profitability includes Ceiling Fan
    let adv = analytics::get_advanced_analytics(&conn, "30d").unwrap();
    assert!(adv
        .product_profitability
        .iter()
        .any(|p| p.item_id.as_deref() == Some(fan.id.as_str())));

    // Explicit missing cost handling for uncosted raw material
    let uncosted_mat = make_item(&mut conn, "Capacitor", "CAP-1", "RAW_MATERIAL", 0, 0);
    let uncosted_prod = make_item(&mut conn, "Exhaust Fan", "EXH-1", "FINISHED_GOOD", 0, 50_000);
    manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Exhaust Recipe".into(),
            finished_item_id: uncosted_prod.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: uncosted_mat.id.clone(),
                qty_per_batch_milli: 1_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();
    let miss_analysis =
        cost_analysis::get_product_cost_analysis(&conn, &uncosted_prod.id, None, None).unwrap();
    assert!(miss_analysis.has_missing_costs);
    assert!(miss_analysis
        .missing_cost_components
        .iter()
        .any(|c| c.contains("Capacitor")));

    assert_gl_balanced(&conn);
}

#[test]
fn test_v1_4_cost_analysis_fifo_and_batch_size_weighting() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_4_env();
    conn.execute(
        "UPDATE business_profile SET inventory_valuation_method = 'FIFO' WHERE id = 1",
        [],
    )
    .unwrap();

    let sup = make_party(&mut conn, "Steel Vendor", "SUPPLIER");
    let steel = make_item(&mut conn, "Steel Sheet", "STL-1", "RAW_MATERIAL", 0, 0);
    let tank = make_item(&mut conn, "Water Tank", "TNK-1", "FINISHED_GOOD", 0, 200_000);

    buy_stock(&mut conn, &sup.id, &steel.id, 5_000, 10_000, "2026-11-01", "fifo-p1");
    buy_stock(&mut conn, &sup.id, &steel.id, 5_000, 20_000, "2026-11-02", "fifo-p2");

    let bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Tank BOM".into(),
            finished_item_id: tank.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: steel.id.clone(),
                qty_per_batch_milli: 1_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();

    // Batch 1: 2 units (uses FIFO lot 1 @ Rs. 100)
    manufacturing::create_production_batch(
        &mut conn,
        manufacturing::CreateProductionBatchInput {
            bom_id: Some(bom.id.clone()),
            finished_item_id: tank.id.clone(),
            batch_date: Some("2026-11-03".into()),
            planned_qty_milli: 2_000,
            good_qty_milli: Some(2_000),
            wastage_qty_milli: Some(0),
            damaged_qty_milli: Some(0),
            scrap_qty_milli: Some(0),
            scrap_recovery_paise: Some(0),
            labour_cost_paise: Some(0),
            overhead_cost_paise: Some(0),
            labour_source: Some("ABSORBED_INTERNAL".into()),
            mode: Some("PRODUCE_NOW".into()),
            consumptions: vec![manufacturing::ProductionConsumptionInput {
                material_item_id: steel.id.clone(),
                planned_qty_milli: 2_000,
                actual_qty_milli: 2_000,
                wastage_qty_milli: Some(0),
            }],
            notes: None,
            idempotency_key: "v14_fifo_b1".into(),
        },
    )
    .unwrap();

    // Batch 2: 6 units (3 from lot 1 @ 100 + 3 from lot 2 @ 200 => total 900 / 6 = Rs. 150/unit)
    manufacturing::create_production_batch(
        &mut conn,
        manufacturing::CreateProductionBatchInput {
            bom_id: Some(bom.id.clone()),
            finished_item_id: tank.id.clone(),
            batch_date: Some("2026-11-04".into()),
            planned_qty_milli: 6_000,
            good_qty_milli: Some(6_000),
            wastage_qty_milli: Some(0),
            damaged_qty_milli: Some(0),
            scrap_qty_milli: Some(0),
            scrap_recovery_paise: Some(0),
            labour_cost_paise: Some(0),
            overhead_cost_paise: Some(0),
            labour_source: Some("ABSORBED_INTERNAL".into()),
            mode: Some("PRODUCE_NOW".into()),
            consumptions: vec![manufacturing::ProductionConsumptionInput {
                material_item_id: steel.id.clone(),
                planned_qty_milli: 6_000,
                actual_qty_milli: 6_000,
                wastage_qty_milli: Some(0),
            }],
            notes: None,
            idempotency_key: "v14_fifo_b2".into(),
        },
    )
    .unwrap();

    let analysis = cost_analysis::get_product_cost_analysis(&conn, &tank.id, None, None).unwrap();
    // Weighted avg across 8 units: (2*10000 + 6*15000)/8 = 110000/8 = 13750 paise
    assert_eq!(analysis.weighted_avg_historical_cost_paise, Some(13_750));
    assert_eq!(analysis.latest_actual_manufacturing_cost_paise, Some(15_000));
    // Remaining FIFO lot 2 has 2 units @ Rs. 200 => latest estimated cost uses FIFO next cost = 20_000
    assert_eq!(analysis.latest_estimated_cost_paise, 20_000);
}

#[test]
fn test_v1_4_mrp_shared_materials_orders_wip_incoming_staleness_and_drafts() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_4_env();
    let sup = make_party(&mut conn, "Copper Corp", "SUPPLIER");
    let cust1 = make_party(&mut conn, "Cust 1", "CUSTOMER");
    let cust2 = make_party(&mut conn, "Cust 2", "CUSTOMER");

    // Shared raw material: Copper Wire (min stock = 2, physical = 5)
    let wire = make_item(&mut conn, "Copper Wire", "WIR-1", "RAW_MATERIAL", 2_000, 0);
    buy_stock(&mut conn, &sup.id, &wire.id, 5_000, 30_000, "2026-11-01", "buy-wire");

    // Sub-assembly: Coil (uses 2 Wire per Coil)
    let coil = make_item(&mut conn, "Motor Coil", "COIL-1", "FINISHED_GOOD", 0, 0);
    manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Coil BOM".into(),
            finished_item_id: coil.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: wire.id.clone(),
                qty_per_batch_milli: 2_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();

    // Finished Product A: Pump (uses 1 Coil => 2 Wire per Pump); 1 in stock for partial dispatch
    let pump = make_item(&mut conn, "Water Pump", "PMP-1", "FINISHED_GOOD", 1_000, 150_000);
    buy_stock(&mut conn, &sup.id, &pump.id, 1_000, 100_000, "2026-11-01", "buy-pump-init");
    let pump_bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Pump BOM".into(),
            finished_item_id: pump.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: coil.id.clone(),
                qty_per_batch_milli: 1_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();

    // Finished Product B: Grinder (uses 3 Wire directly)
    let grinder = make_item(&mut conn, "Grinder", "GRD-1", "FINISHED_GOOD", 0, 120_000);
    manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Grinder BOM".into(),
            finished_item_id: grinder.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: wire.id.clone(),
                qty_per_batch_milli: 3_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();

    // Order 1: 4 Pumps
    let ord1 = orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust1.id.clone(),
            order_date: Some("2026-11-10".into()),
            expected_delivery_date: Some("2026-11-15".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: false,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(pump.id.clone()),
                name: pump.name.clone(),
                ordered_qty_milli: 4_000,
                agreed_price_paise: 150_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "ord-pump-1".into(),
        },
    )
    .unwrap();
    // Partial dispatch of 1 Pump -> remaining pending = 3 Pumps (+ 1 min stock = 4 Pumps)
    orders::dispatch_order(
        &mut conn,
        orders::DispatchOrderInput {
            order_id: ord1.id.clone(),
            dispatch_date: Some("2026-11-11".into()),
            items: vec![orders::DispatchOrderItemInput {
                order_item_id: ord1.items[0].id.clone(),
                dispatch_qty_milli: 1_000,
            }],
            outward_freight_paise: Some(0),
            paid_on_dispatch_paise: Some(0),
            payment_method: None,
            notes: None,
            idempotency_key: "disp-pump-1".into(),
        },
    )
    .unwrap();

    // Order 2: 2 Grinders (=> 6 Wire), plus cancelled order that must be ignored
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust2.id.clone(),
            order_date: Some("2026-11-10".into()),
            expected_delivery_date: Some("2026-11-16".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: false,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(grinder.id.clone()),
                name: grinder.name.clone(),
                ordered_qty_milli: 2_000,
                agreed_price_paise: 120_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "ord-grind-1".into(),
        },
    )
    .unwrap();
    let ord_cancel = orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust2.id.clone(),
            order_date: Some("2026-11-10".into()),
            expected_delivery_date: Some("2026-11-16".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: false,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(grinder.id.clone()),
                name: grinder.name.clone(),
                ordered_qty_milli: 10_000,
                agreed_price_paise: 120_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "ord-grind-cancel".into(),
        },
    )
    .unwrap();
    orders::cancel_order(
        &mut conn,
        orders::CancelOrderInput {
            order_id: ord_cancel.id.clone(),
            reason: Some("Test cancel".into()),
            refund_advance_method: None,
        },
    )
    .unwrap();

    // Record 1 WIP/Draft Pump batch (reduces Pump net production from 4 to 3 => 6 Wire + 6 Wire = 12 Wire total)
    let draft_batch = planning::create_production_plan_draft(
        &mut conn,
        planning::CreateProductionPlanDraftInput {
            bom_id: pump_bom.id.clone(),
            planned_qty_milli: 1_000,
            batch_date: Some("2026-11-12".into()),
            notes: Some("Draft plan".into()),
            idempotency_key: "draft-pump-1".into(),
        },
    )
    .unwrap();
    assert_eq!(draft_batch.status, "DRAFT");

    // Record auditable incoming supply of 3 Copper Wire
    let inc = planning::create_incoming_supply(
        &mut conn,
        planning::CreateIncomingSupplyInput {
            reference_no: Some("PO-101".into()),
            supplier_id: Some(sup.id.clone()),
            item_id: wire.id.clone(),
            ordered_qty_milli: 3_000,
            expected_unit_cost_paise: Some(30_000),
            expected_date: Some("2026-11-14".into()),
            lead_time_days: Some(3),
            notes: None,
            idempotency_key: "inc-wire-1".into(),
        },
    )
    .unwrap();
    assert_eq!(inc.status, "CONFIRMED");

    let plan = planning::generate_purchase_and_production_plan(
        &conn,
        &planning::GeneratePlanInput {
            customer_id: None,
            product_id: None,
            include_min_stock: Some(true),
            additional_production: vec![],
        },
    )
    .unwrap();

    // Wire needed: 6 (Pump) + 6 (Grinder) = 12. Physical = 5, Incoming = 3, Min Stock = 2 => Shortage = 6 Wire!
    let wire_row = plan
        .purchase_suggestions
        .iter()
        .find(|s| s.item_id == wire.id)
        .expect("Wire suggestion missing");
    assert_eq!(wire_row.required_qty_milli, 12_000);
    assert_eq!(wire_row.available_stock_milli, 5_000);
    assert_eq!(wire_row.incoming_qty_milli, 3_000);
    assert_eq!(wire_row.suggested_purchase_qty_milli, 6_000);

    // Purchase Draft creation, idempotency, duplicate prevention & cancellation
    let draft = planning::create_purchase_draft_from_plan(
        &mut conn,
        planning::CreatePurchaseDraftInput {
            supplier_id: Some(sup.id.clone()),
            plan_fingerprint: Some(plan.state_fingerprint.clone()),
            notes: None,
            items: vec![planning::PurchaseDraftItemInput {
                item_id: wire.id.clone(),
                suggested_qty_milli: wire_row.suggested_purchase_qty_milli,
                estimated_unit_cost_paise: Some(wire_row.latest_purchase_price_paise),
                reason: Some(wire_row.reason.clone()),
                required_date: Some(wire_row.required_date.clone()),
            }],
            idempotency_key: "v14_pdraft_001".into(),
        },
    )
    .unwrap();
    let draft_idem = planning::create_purchase_draft_from_plan(
        &mut conn,
        planning::CreatePurchaseDraftInput {
            supplier_id: Some(sup.id.clone()),
            plan_fingerprint: Some(plan.state_fingerprint.clone()),
            notes: None,
            items: vec![planning::PurchaseDraftItemInput {
                item_id: wire.id.clone(),
                suggested_qty_milli: wire_row.suggested_purchase_qty_milli,
                estimated_unit_cost_paise: Some(wire_row.latest_purchase_price_paise),
                reason: Some(wire_row.reason.clone()),
                required_date: Some(wire_row.required_date.clone()),
            }],
            idempotency_key: "v14_pdraft_001".into(),
        },
    )
    .unwrap();
    assert_eq!(draft.id, draft_idem.id);
    let dup_err = planning::create_purchase_draft_from_plan(
        &mut conn,
        planning::CreatePurchaseDraftInput {
            supplier_id: Some(sup.id.clone()),
            plan_fingerprint: Some(plan.state_fingerprint.clone()),
            notes: None,
            items: vec![planning::PurchaseDraftItemInput {
                item_id: wire.id.clone(),
                suggested_qty_milli: wire_row.suggested_purchase_qty_milli,
                estimated_unit_cost_paise: Some(wire_row.latest_purchase_price_paise),
                reason: Some(wire_row.reason.clone()),
                required_date: Some(wire_row.required_date.clone()),
            }],
            idempotency_key: "v14_pdraft_002".into(),
        },
    );
    assert!(dup_err.is_err());

    // Plan staleness check: currently fresh, then becomes stale when incoming supply is cancelled
    let fresh = planning::check_plan_staleness(&conn, &plan.state_fingerprint).unwrap();
    assert!(!fresh.is_stale);

    planning::update_incoming_supply_status(&mut conn, &inc.id, "CANCELLED", None).unwrap();
    let stale = planning::check_plan_staleness(&conn, &plan.state_fingerprint).unwrap();
    assert!(stale.is_stale);

    // XLSX & PDF exports succeed with non-empty bytes
    let xlsx = exports::export_purchase_plan_xlsx(&plan).unwrap();
    assert!(!xlsx.data_b64.is_empty());
    let pdf = exports::export_purchase_plan_pdf(&plan).unwrap();
    assert!(!pdf.data_b64.is_empty());

    // Drafts & simulations caused zero stock or GL mutation
    let wire_after = inventory::get_inventory_item(&conn, &wire.id).unwrap();
    assert_eq!(wire_after.current_stock_milli, 5_000);
    assert_gl_balanced(&conn);
}

#[test]
fn test_v1_4_cli_read_only_cost_and_planning_commands() {
    let (dir, _paths, mut conn, _owner) = setup_v1_4_env();
    let sup = make_party(&mut conn, "CLI Supplier", "SUPPLIER");
    let raw = make_item(&mut conn, "CLI Raw", "CLIR-1", "RAW_MATERIAL", 2_000, 0);
    buy_stock(&mut conn, &sup.id, &raw.id, 1_000, 10_000, "2026-11-01", "cli-p1");

    let agent_sess = agent_login(&conn, "business", "6250".into(), "read", "codex").unwrap();
    let bin_path = env!("CARGO_BIN_EXE_aquasync-agent");

    let run_cli = |args: &[&str]| -> serde_json::Value {
        let out = Command::new(bin_path)
            .arg("--data-dir")
            .arg(dir.path())
            .arg("--token")
            .arg(&agent_sess.token)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "CLI failed {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };

    let ca = run_cli(&["cost-analysis", "--item-id", &raw.id]);
    assert_eq!(ca["ok"], true);
    assert_eq!(ca["schemaVersion"], 9);
    assert_eq!(ca["data"]["itemId"], raw.id);

    let plan = run_cli(&["planning", "generate"]);
    assert_eq!(plan["ok"], true);
    assert_eq!(plan["data"]["purchaseSuggestions"][0]["itemId"], raw.id);

    let inc = run_cli(&["planning", "incoming", "list"]);
    assert_eq!(inc["ok"], true);

    let drafts = run_cli(&["planning", "drafts", "list"]);
    assert_eq!(drafts["ok"], true);

    let plan_no_min = run_cli(&["planning", "generate", "--no-min-stock"]);
    assert_eq!(plan_no_min["ok"], true);
    assert_eq!(plan_no_min["data"]["includeMinStock"], false);
    assert!(plan_no_min["data"]["purchaseSuggestions"].as_array().unwrap().is_empty());

    let ca_dated = run_cli(&["cost-analysis", "--item-id", &raw.id, "--start", "2026-11-01", "--end", "2026-11-02"]);
    assert_eq!(ca_dated["ok"], true);
}

#[test]
fn test_v1_4_audit_fixes_fifo_uncosted_returns_subassembly_pool_and_batch_reversal() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_4_env();
    let sup = make_party(&mut conn, "Audit Supplier", "SUPPLIER");
    let cust = make_party(&mut conn, "Audit Buyer", "CUSTOMER");

    // 1. FIFO oldest remaining lot test (Lot 1 has 2 left @ 100, Lot 2 has 5 @ 200 -> est must be 100!)
    conn.execute("UPDATE business_profile SET inventory_valuation_method = 'FIFO' WHERE id = 1", []).unwrap();
    let steel = make_item(&mut conn, "FIFO Plate", "FPL-1", "RAW_MATERIAL", 0, 0);
    buy_stock(&mut conn, &sup.id, &steel.id, 4_000, 10_000, "2026-11-01", "fp-buy-1");
    buy_stock(&mut conn, &sup.id, &steel.id, 5_000, 20_000, "2026-11-02", "fp-buy-2");
    let plate_prod = make_item(&mut conn, "FIFO Vessel", "FVS-1", "FINISHED_GOOD", 0, 50_000);
    let vessel_bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Vessel BOM".into(),
            finished_item_id: plate_prod.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: steel.id.clone(),
                qty_per_batch_milli: 1_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();
    // WIP started on Nov 02 consuming 2 Lot 1 -> leaves 2 in Lot 1 (@100) + 5 in Lot 2 (@200)
    let wip = manufacturing::create_production_batch(
        &mut conn,
        manufacturing::CreateProductionBatchInput {
            bom_id: Some(vessel_bom.id.clone()),
            finished_item_id: plate_prod.id.clone(),
            batch_date: Some("2026-11-02".into()),
            planned_qty_milli: 2_000,
            good_qty_milli: None,
            wastage_qty_milli: None,
            damaged_qty_milli: None,
            scrap_qty_milli: None,
            scrap_recovery_paise: None,
            labour_cost_paise: Some(0),
            overhead_cost_paise: Some(0),
            labour_source: Some("ABSORBED_INTERNAL".into()),
            mode: Some("START_WIP".into()),
            consumptions: vec![manufacturing::ProductionConsumptionInput {
                material_item_id: steel.id.clone(),
                planned_qty_milli: 2_000,
                actual_qty_milli: 1_500,
                wastage_qty_milli: Some(500),
            }],
            notes: None,
            idempotency_key: "v14_wip_late_comp".into(),
        },
    )
    .unwrap();
    // Complete WIP later on Nov 10 -> then reverse it! Previously failed chronology check!
    manufacturing::complete_production_batch(
        &mut conn,
        manufacturing::CompleteProductionBatchInput {
            batch_id: wip.id.clone(),
            completion_date: Some("2026-11-10".into()),
            good_qty_milli: 2_000,
            wastage_qty_milli: Some(0),
            damaged_qty_milli: Some(0),
            scrap_qty_milli: Some(0),
            scrap_recovery_paise: Some(0),
            labour_cost_paise: Some(0),
            overhead_cost_paise: Some(0),
            labour_source: Some("ABSORBED_INTERNAL".into()),
            notes: None,
        },
    )
    .unwrap();
    let ca_fifo = cost_analysis::get_product_cost_analysis(&conn, &plate_prod.id, None, None).unwrap();
    assert_eq!(ca_fifo.latest_estimated_cost_paise, 10_000); // Oldest remaining lot 1!
    manufacturing::reverse_production_batch(&mut conn, &wip.id, "Audit reversal chronology test").unwrap();

    // 2. Uncosted sale (negative stock temporarily allowed) must NOT inflate gross profit to 100%, and returns must reduce GP!
    conn.execute("UPDATE business_profile SET allow_negative_stock = 1 WHERE id = 1", []).unwrap();
    let uncosted_item = make_item(&mut conn, "Uncosted Pipe", "UPP-1", "TRADED_GOOD", 0, 50_000);
    engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(uncosted_item.id.clone()),
                name: "Uncosted Pipe".into(),
                qty_milli: 2_000,
                price_paise: 50_000,
                discount_paise: 0,
                hsn_code: "8414".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-05".into()),
            receipt_attachment_id: None,
            idempotency_key: "v14_uncosted_s1".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    let ca_uncosted = cost_analysis::get_product_cost_analysis(&conn, &uncosted_item.id, None, None).unwrap();
    assert_eq!(ca_uncosted.total_sales_revenue_paise, 100_000);
    assert_eq!(ca_uncosted.uncosted_sales_lines, 1);
    assert_eq!(ca_uncosted.actual_gross_profit_paise, 0); // Never 100% fake profit!

    conn.execute("UPDATE business_profile SET allow_negative_stock = 0 WHERE id = 1", []).unwrap();

    // 3. Shared sub-assembly pool + traded good reservation non-double-subtraction
    let wire = make_item(&mut conn, "Pool Wire", "PWIR-1", "RAW_MATERIAL", 0, 0);
    let coil = make_item(&mut conn, "Pool Coil", "PCOIL-1", "FINISHED_GOOD", 0, 0);
    buy_stock(&mut conn, &sup.id, &coil.id, 5_000, 10_000, "2026-11-01", "pool-coil-buy"); // 5 Coils available
    manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Pool Coil BOM".into(),
            finished_item_id: coil.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(0),
            standard_overhead_paise: Some(0),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: wire.id.clone(),
                qty_per_batch_milli: 2_000, // 2 Wire per Coil
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();
    let prod_a = make_item(&mut conn, "Pool Motor A", "PMTA-1", "FINISHED_GOOD", 0, 100_000);
    let prod_b = make_item(&mut conn, "Pool Motor B", "PMTB-1", "FINISHED_GOOD", 0, 100_000);
    for (p, nm) in [(&prod_a, "Motor A BOM"), (&prod_b, "Motor B BOM")] {
        manufacturing::create_bom(
            &mut conn,
            manufacturing::CreateBomInput {
                name: nm.into(),
                finished_item_id: p.id.clone(),
                output_qty_milli: 1_000,
                standard_labour_paise: Some(0),
                standard_overhead_paise: Some(0),
                notes: None,
                items: vec![manufacturing::BomItemInput {
                    material_item_id: coil.id.clone(),
                    qty_per_batch_milli: 1_000,
                    default_scrap_pct_bps: Some(0),
                    notes: None,
                }],
            },
        )
        .unwrap();
    }
    // Single multi-item order: 4 Motor A + 4 Motor B + 12 Traded Switch (10 Switch physical, 8 reserved)
    let sw = make_item(&mut conn, "Pool Switch", "PSW-1", "TRADED_GOOD", 0, 10_000);
    buy_stock(&mut conn, &sup.id, &sw.id, 10_000, 5_000, "2026-11-01", "pool-sw-buy");
    // Order 1 reserves 8 switches (leaving 2 unreserved out of 10 physical)
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust.id.clone(),
            order_date: Some("2026-11-12".into()),
            expected_delivery_date: Some("2026-11-18".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: true,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(sw.id.clone()),
                name: sw.name.clone(),
                ordered_qty_milli: 8_000,
                agreed_price_paise: 10_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "v14_multi_ord_1".into(),
        },
    )
    .unwrap();
    // Order 2 demands 4 Motor A + 4 Motor B + 4 Switches -> total switches = 12, physical = 10, reserved_for_open = 8 -> buy ONLY 2!
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust.id.clone(),
            order_date: Some("2026-11-12".into()),
            expected_delivery_date: Some("2026-11-18".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: false,
            notes: None,
            items: vec![
                orders::OrderItemInput {
                    item_id: Some(prod_a.id.clone()),
                    name: prod_a.name.clone(),
                    ordered_qty_milli: 4_000,
                    agreed_price_paise: 100_000,
                    hsn_code: Some("8414".into()),
                },
                orders::OrderItemInput {
                    item_id: Some(prod_b.id.clone()),
                    name: prod_b.name.clone(),
                    ordered_qty_milli: 4_000,
                    agreed_price_paise: 100_000,
                    hsn_code: Some("8414".into()),
                },
                orders::OrderItemInput {
                    item_id: Some(sw.id.clone()),
                    name: sw.name.clone(),
                    ordered_qty_milli: 4_000,
                    agreed_price_paise: 10_000,
                    hsn_code: Some("8414".into()),
                },
            ],
            idempotency_key: "v14_multi_ord_2".into(),
        },
    )
    .unwrap();

    let pl = planning::generate_purchase_and_production_plan(
        &conn,
        &planning::GeneratePlanInput {
            customer_id: None,
            product_id: None,
            include_min_stock: Some(false),
            additional_production: vec![],
        },
    )
    .unwrap();
    assert_eq!(pl.total_pending_orders_count, 2); // Distinct order count = 2, not 4!
    let wire_sug = pl.purchase_suggestions.iter().find(|s| s.item_id == wire.id).expect("Pool Wire must be suggested");
    assert_eq!(wire_sug.suggested_purchase_qty_milli, 6_000); // 8 Coils needed - 5 available = 3 Coils => 6 Wire!
    let sw_sug = pl.purchase_suggestions.iter().find(|s| s.item_id == sw.id).expect("Switch suggestion");
    assert_eq!(sw_sug.suggested_purchase_qty_milli, 2_000); // 12 - 10 = 2 (no reservation double-subtraction!)

    // Empty fingerprint is always stale & draft rejects it inside transaction
    assert!(planning::check_plan_staleness(&conn, "").unwrap().is_stale);
    assert!(planning::create_purchase_draft_from_plan(
        &mut conn,
        planning::CreatePurchaseDraftInput {
            supplier_id: None,
            plan_fingerprint: None,
            notes: None,
            items: vec![planning::PurchaseDraftItemInput {
                item_id: wire.id.clone(),
                suggested_qty_milli: 1_000,
                estimated_unit_cost_paise: Some(1_000),
                reason: None,
                required_date: None,
            }],
            idempotency_key: "v14_empty_fp_draft".into(),
        }
    ).is_err());

    assert_gl_balanced(&conn);
}

#[test]
#[ignore]
fn bench_v1_4_scale_normal_100k_and_3m() {
    use std::time::Instant;
    let fixture = tempfile::tempdir().unwrap();
    let paths = DbPaths::from_data_dir(fixture.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();

    let sup = make_party(&mut conn, "Bench Supplier", "SUPPLIER");
    let cust = make_party(&mut conn, "Bench Customer", "CUSTOMER");
    let motor = make_item(&mut conn, "Bench Motor", "BMOT-1", "RAW_MATERIAL", 5_000, 0);
    let fan = make_item(&mut conn, "Bench Fan", "BFAN-1", "FINISHED_GOOD", 2_000, 120_000);
    buy_stock(&mut conn, &sup.id, &motor.id, 1_000_000, 40_000, "2026-11-01", "bench-pur-init");
    let bom = manufacturing::create_bom(
        &mut conn,
        manufacturing::CreateBomInput {
            name: "Bench Fan BOM".into(),
            finished_item_id: fan.id.clone(),
            output_qty_milli: 1_000,
            standard_labour_paise: Some(5_000),
            standard_overhead_paise: Some(2_000),
            notes: None,
            items: vec![manufacturing::BomItemInput {
                material_item_id: motor.id.clone(),
                qty_per_batch_milli: 1_000,
                default_scrap_pct_bps: Some(0),
                notes: None,
            }],
        },
    )
    .unwrap();
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust.id.clone(),
            order_date: Some("2026-11-10".into()),
            expected_delivery_date: Some("2026-11-20".into()),
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            reserve_stock: false,
            notes: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(fan.id.clone()),
                name: fan.name.clone(),
                ordered_qty_milli: 10_000,
                agreed_price_paise: 120_000,
                hsn_code: Some("8414".into()),
            }],
            idempotency_key: "bench-ord-init".into(),
        },
    )
    .unwrap();

    let measure = |label: &str, conn: &Connection| {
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

        let db_mb = std::fs::metadata(&paths.db_path).map(|m| m.len() as f64 / (1024.0 * 1024.0)).unwrap_or(0.0);
        println!(
            "[BENCH {label}] cost_analysis={ca_ms:.2}ms (drivers={}), planning={pl_ms:.2}ms (reqs={}, sugs={}), db={db_mb:.2}MB",
            ca.cost_drivers.len(),
            pl.production_requirements.len(),
            pl.purchase_suggestions.len()
        );
    };

    measure("NORMAL", &conn);

    // Seed up to 100K inventory_transactions + transactions
    let seed_rows = |conn: &mut Connection, start: usize, end: usize| {
        let tx = conn.transaction().unwrap();
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO inventory_transactions (id, txn_code, item_id, action, reason, quantity_milli, previous_stock_milli, new_stock_milli, unit_cost_paise, value_delta_paise, stock_value_after_paise, tx_date, created_at, created_at_epoch_ms, notes)
                     VALUES (?1, ?2, ?3, 'STOCK_IN', 'PURCHASE', 1000, 1000000, 1001000, 40000, 40000, 40000000, '2026-11-01', '2026-11-01T10:00:00Z', ?4, 'bench')",
                )
                .unwrap();
            for i in start..end {
                let id = format!("btx-{}", i);
                let code = format!("BTX-{}", i);
                let ts = 1762000000000_i64 + i as i64;
                stmt.execute(rusqlite::params![id, code, motor.id, ts]).unwrap();
            }
        }
        tx.commit().unwrap();
    };

    seed_rows(&mut conn, 0, 100_000);
    measure("100K_ROWS", &conn);

    seed_rows(&mut conn, 100_000, 3_325_000);
    measure("3.325M_ROWS", &conn);

    let _ = bom;
    drop(conn);
}

#[test]
fn v14_wal_truncate_reclaims_wal_and_txn_code_uses_full_uuid() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base_dir = std::env::temp_dir().join(format!("aquasync_v14_wal_test_{ts}"));
    let _ = std::fs::remove_dir_all(&base_dir);
    let st = aquasync_business_desktop_lib::state::AppState::initialize(base_dir.clone()).unwrap();

    st.with_conn(|conn| {
        let item = inventory::create_inventory_item_v2(
            conn,
            CreateStockItemV2Input {
                name: "WAL Test Motor".into(),
                sku: "WAL-MOT-1".into(),
                category: Some("Parts".into()),
                unit: "pcs".into(),
                minimum_stock_milli: 1000,
                item_type: Some("RAW_MATERIAL".into()),
                hsn_code: None,
                default_gst_bps: Some(0),
                default_sell_price_paise: Some(0),
                opening_stock_milli: Some(10_000),
                opening_unit_cost_paise: Some(50_000),
            },
        )?;
        let mv: String = conn.query_row(
            "SELECT txn_code FROM inventory_transactions WHERE item_id = ?1 LIMIT 1",
            rusqlite::params![item.id],
            |r| r.get(0),
        )?;
        assert!(
            mv.starts_with("IN-") && mv.len() == 35,
            "Expected full 32-hex UUID txn_code IN-<32>, got {mv}"
        );
        Ok(())
    })
    .unwrap();

    let wal_path = st.paths.db_dir.join("aquasync.db-wal");
    let before_wal = std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert!(before_wal > 0, "Expected non-empty WAL prior to truncate");

    st.checkpoint_wal_truncate();
    let after_wal = std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert_eq!(after_wal, 0, "Expected WAL to reclaim to 0 bytes after TRUNCATE checkpoint");

    drop(st);
    let _ = std::fs::remove_dir_all(&base_dir);
}

#[test]
fn test_v1_4_pdf_generation_pagination_gst_and_exports() {
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};

    let (_dir, _paths, mut conn, _owner) = setup_v1_4_env();
    conn.execute(
        "UPDATE business_profile SET name = 'AquaSync Fan Co', address = 'Plot 12, Industrial Estate', phone = '9876543210', gst_number = '29ABCDE1234F1Z5', gst_registration_type = 'REGULAR_ITC' WHERE id = 1",
        [],
    )
    .unwrap();

    // Seed 50 customers so customer directory PDF paginates across 2 pages
    let mut cust_id = String::new();
    for i in 0..50 {
        let c = customers::create_customer(
            &mut conn,
            CreateCustomerInput {
                name: format!("Customer {:02} (Fan Dealer)", i + 1),
                phone: Some(format!("90000000{:02}", i)),
                business_name: None,
                gst_number: None,
                address: Some("Bengaluru".into()),
            },
        )
        .unwrap();
        if i == 0 {
            cust_id = c.id;
        }
    }

    let cust_pdf = exports::export_customers_pdf(
        &conn,
        &aquasync_business_desktop_lib::models::CustomerListFilter {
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
    let cust_bytes = BASE64.decode(&cust_pdf.data_b64).unwrap();
    let cust_text = String::from_utf8_lossy(&cust_bytes);
    assert!(cust_bytes.starts_with(b"%PDF-1."));
    assert!(cust_text.trim_end().ends_with("%%EOF"));
    assert!(cust_text.contains("/Count 2"), "Expected 2-page customer report: {cust_text}");
    assert!(cust_text.contains("Total Profiles: 50"));

    // Seed 59 invoice line items so Tax Invoice paginates items AND overflows Summary onto Page 3 (y < 78.0)
    let products: Vec<aquasync_business_desktop_lib::models::InvoiceProductLine> = (0..59)
        .map(|i| aquasync_business_desktop_lib::models::InvoiceProductLine {
            desc: format!("Ceiling Fan Model {:02}", i + 1),
            hsn: "8414".into(),
            qty_milli: 2_000,
            rate_paise: 100_000,
            line_net_paise: None,
        })
        .collect();

    let (inv_pdf, inv_rec) = exports::generate_invoice_pdf(
        &mut conn,
        aquasync_business_desktop_lib::models::GenerateInvoiceInput {
            invoice_number: "INV-0001".into(),
            invoice_date: "2026-12-02".into(),
            dc_number: "DC-101".into(),
            order_number: "ORD-202".into(),
            vehicle_number: "KA01XY9999".into(),
            waybill_number: "WB-77".into(),
            customer_id: Some(cust_id.clone()),
            customer_name: "Customer 01 (Fan Dealer)".into(),
            customer_business_name: "Alpha Cooling".into(),
            customer_addr1: "MG Road".into(),
            customer_addr2: "Bengaluru".into(),
            customer_gst: "29ZZZZZ9999Z1Z9".into(),
            bdesc: "Fans & Appliances".into(),
            cgst_bps: 900,
            sgst_bps: 900,
            igst_bps: 0,
            bank_name: "SBI".into(),
            bank_branch: "Indiranagar".into(),
            bank_account: "123456789".into(),
            bank_ifsc: "SBIN0001234".into(),
            products,
        },
    )
    .unwrap();
    assert_eq!(inv_rec.subtotal_paise, 11_800_000);
    assert_eq!(inv_rec.cgst_paise, 1_062_000);
    assert_eq!(inv_rec.sgst_paise, 1_062_000);
    assert_eq!(inv_rec.grand_total_paise, 13_924_000);

    let inv_bytes = BASE64.decode(&inv_pdf.data_b64).unwrap();
    let inv_text = String::from_utf8_lossy(&inv_bytes);
    assert!(inv_bytes.starts_with(b"%PDF-1."));
    assert!(inv_text.trim_end().ends_with("%%EOF"));
    assert!(inv_text.contains("/Count 3"), "Expected 3-page invoice PDF: {inv_text}");
    assert!(inv_text.contains("TAX INVOICE"));
    assert!(inv_text.contains("INV-0001"));
    assert!(inv_text.contains("CGST (9.00%):"));
    assert!(inv_text.contains("SGST (9.00%):"));
    assert!(inv_text.contains("Rs. 1,39,240.00"));
    assert!(inv_text.contains("Amount in Words:"));

    // Post 50 ledger transactions so statement PDF paginates cleanly
    let raw = make_item(&mut conn, "Motor Winding", "MOT-PDF", "RAW_MATERIAL", 1_000, 0);
    let sup = make_party(&mut conn, "Copper Supplier", "SUPPLIER");
    buy_stock(&mut conn, &sup.id, &raw.id, 100_000, 10_000, "2026-12-01", "pdf-buy-1");
    conn.execute("UPDATE inventory_items SET current_stock_milli = 200000 WHERE id = ?1", [&raw.id]).unwrap();
    for i in 0..50 {
        aquasync_business_desktop_lib::services::ledger::create_sale(
            &mut conn,
            aquasync_business_desktop_lib::models::CreateSaleInput {
                customer_id: cust_id.clone(),
                sale_type: "sent".into(),
                items: vec![aquasync_business_desktop_lib::models::TransactionItemDto {
                    name: "Fan Unit".into(),
                    qty_milli: 1_000,
                    price_paise: 100_000,
                }],
                transportation_cost_paise: 0,
                paid_amount_paise: 100_000,
                date: Some("2026-12-02".into()),
                receipt_attachment_id: None,
                idempotency_key: format!("pdf_tx_{i}"),
            },
        )
        .unwrap();
    }
    let stmt_pdf = exports::export_transactions_pdf(
        &conn,
        &aquasync_business_desktop_lib::models::TransactionFilter {
            customer_id: None,
            start_date: None,
            end_date: None,
            only_payments: None,
            category: None,
            page: None,
            limit: None,
        },
    )
    .unwrap();
    let stmt_bytes = BASE64.decode(&stmt_pdf.data_b64).unwrap();
    let stmt_text = String::from_utf8_lossy(&stmt_bytes);
    assert!(stmt_bytes.starts_with(b"%PDF-1."));
    assert!(stmt_text.trim_end().ends_with("%%EOF"));
    assert!(stmt_text.contains("/Count 2"), "Expected 2-page statement PDF: {stmt_text}");

    // Also verify PDF document streams declare valid A4 page geometry and Type1 fonts
    assert!(stmt_text.contains("/MediaBox [0 0 595.2756"));
    assert!(stmt_text.contains(" 841.8898]"));
    assert!(stmt_text.contains("/BaseFont /Helvetica"));
    assert!(stmt_text.contains("/BaseFont /Helvetica-Bold"));
}

#[test]
fn test_v1_4_customer_complete_history_pdf_and_xlsx() {
    let (_dir, _paths, mut conn, _owner_id) = setup_v1_4_env();

    let supplier = make_party(&mut conn, "Vendor Raw", "SUPPLIER");
    let alpha = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Alpha Fan Distributors".into(),
            phone: Some("9888811111".into()),
            business_name: Some("Alpha Electricals".into()),
            gst_number: Some("29ABCDE1234F1Z5".into()),
            address: Some("42 Market Road, Bengaluru".into()),
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let beta = make_party(&mut conn, "SECRET BETA CUSTOMER DO NOT LEAK", "CUSTOMER");

    let fan = make_item(&mut conn, "High Speed Ceiling Fan", "FAN-HS-1", "FINISHED_GOOD", 5_000, 150_000);
    buy_stock(&mut conn, &supplier.id, &fan.id, 200_000, 90_000, "2026-09-25", "hist_pur_1");

    // Period 1 (October 2026):
    // 1) 2026-10-05 Sale: 10 x 1500.00 = Rs 15,000.00, inline paid Rs 2,000.00 (cash) -> due +13,000.00
    let oct_sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: alpha.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: "High Speed Ceiling Fan".into(),
                qty_milli: 10_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 200_000,
            payment_method: Some("cash".into()),
            date: Some("2026-10-05".into()),
            receipt_attachment_id: None,
            idempotency_key: "hist_oct_sale".into(),
            notes: "October dispatch".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    // 2) 2026-10-12 Standalone Payment: Rs 3,000.00 (upi) -> due = 10,000.00
    aquasync_business_desktop_lib::services::ledger::create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: alpha.id.clone(),
            payment_type: "received".into(),
            payment_method: "upi".into(),
            amount_paise: 300_000,
            date: Some("2026-10-12".into()),
            notes: Some("October UPI settlement".into()),
            receipt_attachment_id: None,
            idempotency_key: "hist_oct_pay".into(),
        },
    )
    .unwrap();

    // 3) 2026-10-20 Partial Sales Return: 1 x 1500.00 = Rs 1,500.00 -> end-of-Oct balance = 8,500.00 (850_000 paise)
    engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: oct_sale.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: "High Speed Ceiling Fan".into(),
                qty_milli: 1_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }.into()],
            is_damaged: false,
            date: Some("2026-10-20".into()),
            notes: "Returned 1 fan box".into(),
            idempotency_key: "hist_oct_ret".into(),
        },
    )
    .unwrap();

    // Period 2 (November - December 2026):
    // 4) Customer Order ORD-1 with Rs 1,000.00 advance, partially dispatched (4 x 1500 = 6000) -> advance applied 1000 -> due += 5000 (13,500.00)
    let ord1 = orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: alpha.id.clone(),
            order_date: Some("2026-11-05".into()),
            expected_delivery_date: Some("2026-11-20".into()),
            reserve_stock: true,
            advance_paid_paise: Some(100_000),
            advance_payment_method: Some("bank".into()),
            items: vec![orders::OrderItemInput {
                item_id: Some(fan.id.clone()),
                name: "High Speed Ceiling Fan".into(),
                ordered_qty_milli: 8_000,
                agreed_price_paise: 150_000,
                hsn_code: Some("84145120".into()),
            }],
            notes: Some("Festival order 1".into()),
            idempotency_key: "hist_ord_1".into(),
        },
    )
    .unwrap();
    orders::dispatch_order(
        &mut conn,
        orders::DispatchOrderInput {
            order_id: ord1.id.clone(),
            dispatch_date: Some("2026-11-10".into()),
            outward_freight_paise: Some(0),
            paid_on_dispatch_paise: Some(0),
            payment_method: None,
            items: vec![orders::DispatchOrderItemInput {
                order_item_id: ord1.items[0].id.clone(),
                dispatch_qty_milli: 4_000,
            }],
            notes: Some("Partial dispatch 1".into()),
            idempotency_key: "hist_ord1_disp".into(),
        },
    )
    .unwrap();

    // 5) Separate PENDING order (NOT yet dispatched — must stay separated from posted financials)
    orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: alpha.id.clone(),
            order_date: Some("2026-11-25".into()),
            expected_delivery_date: Some("2026-12-10".into()),
            reserve_stock: true,
            advance_paid_paise: None,
            advance_payment_method: None,
            items: vec![orders::OrderItemInput {
                item_id: Some(fan.id.clone()),
                name: "Pending Export Order Item".into(),
                ordered_qty_milli: 5_000,
                agreed_price_paise: 150_000,
                hsn_code: Some("84145120".into()),
            }],
            notes: Some("Future pending commitment".into()),
            idempotency_key: "hist_ord_pending".into(),
        },
    )
    .unwrap();

    // 6) FREE_SAMPLE non-billable dispatch in Period 2 (0 due impact)
    engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: alpha.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: "High Speed Ceiling Fan".into(),
                qty_milli: 1_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-18".into()),
            receipt_attachment_id: None,
            idempotency_key: "hist_sample".into(),
            notes: "Showroom sample unit".into(),
            doc_kind: Some("FREE_SAMPLE".into()),
        },
    )
    .unwrap();

    // 7) Add 30 more small November payments (> 25 UI page limit!) + one Beta transaction (must NOT leak!)
    for idx in 0..30 {
        aquasync_business_desktop_lib::services::ledger::create_payment(
            &mut conn,
            CreatePaymentInput {
                customer_id: alpha.id.clone(),
                payment_type: "received".into(),
                payment_method: if idx % 2 == 0 { "cash" } else { "bank" }.into(),
                amount_paise: 10_000, // Rs 100.00 x 30 = Rs 3,000.00 -> final due = 10,500.00 (1,050,000 paise)
                date: Some("2026-11-28".into()),
                notes: Some(format!("Installment #{:02}", idx + 1)),
                receipt_attachment_id: None,
                idempotency_key: format!("hist_bulk_pay_{idx}"),
            },
        )
        .unwrap();
    }
    engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: beta.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: "BETA_ONLY_PRODUCT_XYZ".into(),
                qty_milli: 2_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-15".into()),
            receipt_attachment_id: None,
            idempotency_key: "beta_sale_1".into(),
            notes: "BETA SECRET SALE".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    assert_gl_balanced(&conn);
    let detail_before = customers::get_customer_detail(&conn, &alpha.id).unwrap();
    assert_eq!(detail_before.financials.current_balance_paise, 1_050_000);
    conn.execute_batch("PRAGMA query_only = ON;").unwrap();

    // Lifetime PDF & XLSX (all >35 entries, not truncated at 25!)
    let life_pdf = customer_export::export_customer_history_pdf(
        &conn,
        &CustomerHistoryExportFilter {
            customer_id: alpha.id.clone(),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    let life_xlsx = customer_export::export_customer_history_xlsx(
        &conn,
        &CustomerHistoryExportFilter {
            customer_id: alpha.id.clone(),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();

    use base64::Engine as _;
    let life_pdf_bytes = base64::engine::general_purpose::STANDARD
        .decode(&life_pdf.data_b64)
        .unwrap();
    let life_pdf_text = String::from_utf8_lossy(&life_pdf_bytes);
    assert!(life_pdf_bytes.starts_with(b"%PDF-1."));
    assert!(life_pdf_text.trim_end().ends_with("%%EOF"));
    assert!(life_pdf_text.contains("Alpha Fan Distributors"));
    assert!(life_pdf_text.contains("29ABCDE1234F1Z5"));
    assert!(life_pdf_text.contains("36 posted entries"));
    assert!(life_pdf_text.contains("Installment #30"));
    assert!(life_pdf_text.contains("High Speed Ceiling Fan"));
    assert!(life_pdf_text.contains("Pending Export Order Item"));
    assert!(life_pdf_text.contains("Non-Posted Commitments"));
    assert!(life_pdf_text.contains("FREE SAMPLE"));
    assert!(life_pdf_text.contains("Opening Balance: Rs. 0.00"));
    assert!(life_pdf_text.contains("Closing Balance: Rs. 10,500.00 (Receivable)"));
    assert!(!life_pdf_text.contains("/Count 1\n"));
    assert!(!life_pdf_text.contains("SECRET BETA CUSTOMER"));
    assert!(!life_pdf_text.contains("BETA_ONLY_PRODUCT_XYZ"));

    let life_xlsx_bytes = base64::engine::general_purpose::STANDARD
        .decode(&life_xlsx.data_b64)
        .unwrap();
    assert!(life_xlsx_bytes.starts_with(b"PK\x03\x04"));

    // Custom Date Range PDF (2026-11-01 to 2026-12-02) must show exact Oct closing as Nov Opening Balance (Rs. 8,500.00)
    let nov_pdf = customer_export::export_customer_history_pdf(
        &conn,
        &CustomerHistoryExportFilter {
            customer_id: alpha.id.clone(),
            start_date: Some("2026-11-01".into()),
            end_date: Some("2026-12-02".into()),
        },
    )
    .unwrap();
    let nov_pdf_bytes = base64::engine::general_purpose::STANDARD
        .decode(&nov_pdf.data_b64)
        .unwrap();
    let nov_pdf_text = String::from_utf8_lossy(&nov_pdf_bytes);
    assert!(nov_pdf_text.contains("Opening Balance: Rs. 8,500.00"));
    assert!(nov_pdf_text.contains("Closing Balance: Rs. 10,500.00 (Receivable)"));
    let nov_xlsx = customer_export::export_customer_history_xlsx(
        &conn,
        &CustomerHistoryExportFilter {
            customer_id: alpha.id.clone(),
            start_date: Some("2026-11-01".into()),
            end_date: Some("2026-12-02".into()),
        },
    )
    .unwrap();
    let nov_xlsx_bytes = base64::engine::general_purpose::STANDARD
        .decode(&nov_xlsx.data_b64)
        .unwrap();
    assert!(nov_xlsx_bytes.starts_with(b"PK\x03\x04"));
    assert!(!nov_pdf_text.contains("October dispatch"));
    assert!(nov_pdf_text.contains("Pending Export Order Item"));
    assert!(!nov_pdf_text.contains("SECRET BETA CUSTOMER"));

    // Verify exporting succeeded under SQLite read-only mode without modifying business data
    conn.execute_batch("PRAGMA query_only = OFF;").unwrap();
    let detail_after = customers::get_customer_detail(&conn, &alpha.id).unwrap();
    assert_eq!(
        detail_after.financials.current_balance_paise,
        detail_before.financials.current_balance_paise
    );
    assert_gl_balanced(&conn);
}

#[test]
fn test_v1_4_universal_report_exports_and_financial_reconciliation() {
    use base64::Engine as _;

    let maybe_dump = |filename: &str, res: &ExportResult| {
        if let Ok(dir) = std::env::var("AQUASYNC_WRITE_EXPORT_SAMPLES") {
            let p = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&p);
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&res.data_b64)
                .unwrap();
            std::fs::write(p.join(filename), bytes).unwrap();
        }
    };

    let decode_pdf = |res: &ExportResult| -> String {
        assert_eq!(res.mime_type, "application/pdf");
        let b = base64::engine::general_purpose::STANDARD
            .decode(&res.data_b64)
            .unwrap();
        assert!(b.starts_with(b"%PDF-1."), "Invalid PDF header for {}", res.filename);
        let txt = String::from_utf8_lossy(&b).to_string();
        assert!(txt.trim_end().ends_with("%%EOF"), "Missing %%EOF for {}", res.filename);
        txt
    };

    let assert_xlsx = |res: &ExportResult| {
        assert_eq!(
            res.mime_type,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        );
        let b = base64::engine::general_purpose::STANDARD
            .decode(&res.data_b64)
            .unwrap();
        assert!(b.starts_with(b"PK\x03\x04"), "Invalid XLSX zip for {}", res.filename);
    };

    // 1. Empty dataset safety across all 11 report exporters
    let (_edir, _epaths, empty_conn, _) = setup_v1_4_env();
    empty_conn.execute_batch("PRAGMA query_only = ON;").unwrap();
    for (p, x) in [
        (
            report_exports::export_suppliers_pdf(&empty_conn, &CustomerListFilter::default()).unwrap(),
            report_exports::export_suppliers_xlsx(&empty_conn, &CustomerListFilter::default()).unwrap(),
        ),
        (
            report_exports::export_sales_register_pdf(&empty_conn, &TransactionFilter::default()).unwrap(),
            report_exports::export_sales_register_xlsx(&empty_conn, &TransactionFilter::default()).unwrap(),
        ),
        (
            report_exports::export_purchases_register_pdf(&empty_conn, &TransactionFilter::default()).unwrap(),
            report_exports::export_purchases_register_xlsx(&empty_conn, &TransactionFilter::default()).unwrap(),
        ),
        (
            report_exports::export_payments_register_pdf(&empty_conn, &TransactionFilter::default()).unwrap(),
            report_exports::export_payments_register_xlsx(&empty_conn, &TransactionFilter::default()).unwrap(),
        ),
        (
            report_exports::export_inventory_summary_pdf(&empty_conn, &InventoryExportFilter { search: None, item_type: None }).unwrap(),
            report_exports::export_inventory_summary_xlsx(&empty_conn, &InventoryExportFilter { search: None, item_type: None }).unwrap(),
        ),
        (
            report_exports::export_inventory_movements_pdf(&empty_conn, &InventoryMovementExportFilter { item_id: None, start_date: None, end_date: None }).unwrap(),
            report_exports::export_inventory_movements_xlsx(&empty_conn, &InventoryMovementExportFilter { item_id: None, start_date: None, end_date: None }).unwrap(),
        ),
        (
            report_exports::export_orders_pdf(&empty_conn, &OrdersExportFilter { status: None, customer_id: None }).unwrap(),
            report_exports::export_orders_xlsx(&empty_conn, &OrdersExportFilter { status: None, customer_id: None }).unwrap(),
        ),
        (
            report_exports::export_returns_pdf(&empty_conn, &ReturnsExportFilter { return_kind: None, start_date: None, end_date: None }).unwrap(),
            report_exports::export_returns_xlsx(&empty_conn, &ReturnsExportFilter { return_kind: None, start_date: None, end_date: None }).unwrap(),
        ),
        (
            report_exports::export_analytics_pdf(&empty_conn, "30d").unwrap(),
            report_exports::export_analytics_xlsx(&empty_conn, "30d").unwrap(),
        ),
    ] {
        decode_pdf(&p);
        assert_xlsx(&x);
    }

    // 2. Populated multi-module synthetic business dataset
    let (_dir, _paths, mut conn, _) = setup_v1_4_env();
    let sup_alpha = make_party(&mut conn, "Copper Winding Vendors", "SUPPLIER");
    let sup_secret = make_party(&mut conn, "SECRET HIDDEN VENDOR", "SUPPLIER");
    let cust_one = make_party(&mut conn, "Metro Electricals", "CUSTOMER");

    let raw_cu = make_item(&mut conn, "Copper Wire 1mm", "WIRE-CU", "RAW_MATERIAL", 5_000, 90_000);
    let semi_coil = make_item(&mut conn, "Wound Stator Coil", "COIL-SEMI", "COMPONENT", 5_000, 120_000);
    let fin_fan = make_item(&mut conn, "EcoFlow 1200mm Fan", "FAN-1200", "FINISHED_GOOD", 5_000, 160_000);

    // Purchases on sup_alpha across Oct and Nov (including freight & inline paid)
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: sup_alpha.id.clone(),
            items: vec![
                PurchaseItemInputDto {
                    item_id: raw_cu.id.clone(),
                    name: raw_cu.name.clone(),
                    qty_milli: 20_000,
                    unit_cost_paise: 50_000,
                    discount_paise: 0,
                    hsn_code: "".into(),
                },
                PurchaseItemInputDto {
                    item_id: fin_fan.id.clone(),
                    name: fin_fan.name.clone(),
                    qty_milli: 15_000,
                    unit_cost_paise: 90_000,
                    discount_paise: 5_000,
                    hsn_code: "84145120".into(),
                },
            ],
            inward_freight_paise: 10_000, // 2,350,000 + 10,000 - 5,000 = 2,355,000
            paid_amount_paise: 500_000,
            payment_method: Some("bank".into()),
            date: Some("2026-10-10".into()),
            notes: "October primary stock purchase".into(),
            receipt_attachment_id: None,
            idempotency_key: "uni_pur_oct".into(),
        },
    )
    .unwrap();

    // Also buy semi-finished on sup_secret so isolation test checks zero leakage
    buy_stock(&mut conn, &sup_secret.id, &semi_coil.id, 5_000, 60_000, "2026-10-15", "uni_pur_sec");

    // October supplier payment: Rs 3,550.00 -> Oct closing payable for sup_alpha = 2,355,000 - 500,000 - 355,000 = 1,500,000
    engine::pay_supplier(
        &mut conn,
        PaySupplierInput {
            supplier_id: sup_alpha.id.clone(),
            payment_method: "upi".into(),
            amount_paise: 355_000,
            date: Some("2026-10-20".into()),
            notes: Some("October UPI part payment".into()),
            receipt_attachment_id: None,
            idempotency_key: "uni_sup_pay_oct".into(),
        },
    )
    .unwrap();

    // November purchase (2026-11-05) & purchase return (2026-11-12) on sup_alpha
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: sup_alpha.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: fin_fan.id.clone(),
                name: fin_fan.name.clone(),
                qty_milli: 10_000,
                unit_cost_paise: 95_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 100_000,
            payment_method: Some("cash".into()),
            date: Some("2026-11-05".into()),
            notes: "November restock".into(),
            receipt_attachment_id: None,
            idempotency_key: "uni_pur_nov".into(),
        },
    )
    .unwrap();
    engine::post_purchase_return(
        &mut conn,
        CreatePurchaseReturnInput {
            supplier_id: sup_alpha.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: fin_fan.id.clone(),
                name: fin_fan.name.clone(),
                qty_milli: 2_000,
                unit_cost_paise: 95_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            original_purchase_tx_id: None,
            date: Some("2026-11-12".into()),
            notes: "Returned 2 dented fan motors".into(),
            idempotency_key: "uni_pret_nov".into(),
        },
    )
    .unwrap();

    // Sales: 1 active sale with linked GST invoice, 1 partial-paid sale, 1 reversed sale!
    let sale_1 = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust_one.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fin_fan.id.clone()),
                name: fin_fan.name.clone(),
                qty_milli: 5_000,
                price_paise: 160_000,
                discount_paise: 20_000,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 5_000,
            paid_amount_paise: 200_000,
            payment_method: Some("upi".into()),
            date: Some("2026-11-10".into()),
            receipt_attachment_id: None,
            idempotency_key: "uni_sale_1".into(),
            notes: "Invoiced fan sale".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    let (_inv_res, inv_rec) = exports::generate_linked_invoice_pdf(
        &mut conn,
        GenerateLinkedInvoiceInput {
            invoice_number: Some("INV-UNI-001".into()),
            sale_transaction_id: sale_1.tx_id.clone(),
            dc_number: "DC-1".into(),
            order_number: "ORD-1".into(),
            vehicle_number: "KA01AB1234".into(),
            waybill_number: "WB-1".into(),
            cgst_bps: 900,
            sgst_bps: 900,
            igst_bps: 0,
        },
    )
    .unwrap();

    let sale_to_reverse = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust_one.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fin_fan.id.clone()),
                name: fin_fan.name.clone(),
                qty_milli: 3_000,
                price_paise: 160_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-14".into()),
            receipt_attachment_id: None,
            idempotency_key: "uni_sale_rev_src".into(),
            notes: "Mistaken entry to reverse".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    engine::reverse_transaction(
        &mut conn,
        &sale_to_reverse.tx_id,
        "Duplicate test sale",
        Some("2026-11-14".into()),
        "uni_sale_rev_do",
    )
    .unwrap();

    // Sales return (damaged) linked to sale_1
    engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: sale_1.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(fin_fan.id.clone()),
                name: fin_fan.name.clone(),
                qty_milli: 1_000,
                price_paise: 156_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }
            .into()],
            is_damaged: true,
            date: Some("2026-11-16".into()),
            notes: "Transit blade damage".into(),
            idempotency_key: "uni_sret_1".into(),
        },
    )
    .unwrap();

    // Standalone customer payment + bulk payments for multi-page DayBook/Register test (>30 entries)
    for i in 0..32 {
        ledger::create_payment(
            &mut conn,
            CreatePaymentInput {
                customer_id: cust_one.id.clone(),
                payment_type: "received".into(),
                payment_method: if i % 2 == 0 { "cash" } else { "bank" }.into(),
                amount_paise: 1_000,
                date: Some("2026-11-18".into()),
                notes: Some(format!("Cashflow installment #{:02}", i + 1)),
                receipt_attachment_id: None,
                idempotency_key: format!("uni_pay_{i}"),
            },
        )
        .unwrap();
    }

    // Orders: 1 Confirmed (partially dispatched), 1 Cancelled
    let ord1 = orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust_one.id.clone(),
            order_date: Some("2026-11-15".into()),
            expected_delivery_date: Some("2026-11-30".into()),
            reserve_stock: true,
            advance_paid_paise: Some(50_000),
            advance_payment_method: Some("upi".into()),
            notes: Some("Bulk fan booking".into()),
            idempotency_key: "uni_ord_1".into(),
            items: vec![orders::OrderItemInput {
                item_id: Some(fin_fan.id.clone()),
                name: fin_fan.name.clone(),
                ordered_qty_milli: 4_000,
                agreed_price_paise: 160_000,
                hsn_code: Some("84145120".into()),
            }],
        },
    )
    .unwrap();
    let ord_cancel = orders::create_order(
        &mut conn,
        orders::CreateOrderInput {
            customer_id: cust_one.id.clone(),
            order_date: Some("2026-11-16".into()),
            expected_delivery_date: None,
            reserve_stock: false,
            advance_paid_paise: Some(0),
            advance_payment_method: None,
            notes: Some("Cancelled order".into()),
            idempotency_key: "uni_ord_cancel".into(),
            items: vec![orders::OrderItemInput {
                item_id: Some(fin_fan.id.clone()),
                name: fin_fan.name.clone(),
                ordered_qty_milli: 2_000,
                agreed_price_paise: 160_000,
                hsn_code: Some("84145120".into()),
            }],
        },
    )
    .unwrap();
    orders::cancel_order(
        &mut conn,
        orders::CancelOrderInput {
            order_id: ord_cancel.id,
            reason: Some("Customer changed mind".into()),
            refund_advance_method: None,
        },
    )
    .unwrap();

    assert_gl_balanced(&conn);
    let sup_detail = customers::get_customer_detail(&conn, &sup_alpha.id).unwrap();
    let expected_sup_payable = sup_detail.financials.supplier_payable_paise;
    // Oct: 2,355,000 - 500,000 - 355,000 = 1,500,000; Nov: +950,000 - 100,000 - 190,000 = 2,160,000
    assert_eq!(expected_sup_payable, 2_160_000);
    let pay_summary = ledger::list_payments_with_summary(&conn, None, 1, 1).unwrap().summary;
    let inv_kpis = inventory::get_inventory_page(&conn, None, Some(1), Some(1)).unwrap().kpis;
    let fin_item_now = inventory::get_inventory_item(&conn, &fin_fan.id).unwrap();

    // Enforce strict read-only SQLite execution across ALL 22 new exports + all 7 accounting tabs
    conn.execute_batch("PRAGMA query_only = ON;").unwrap();

    // A. Suppliers Summary & Complete Individual Statement (Lifetime & Nov window)
    let sups_pdf = report_exports::export_suppliers_pdf(&conn, &CustomerListFilter::default()).unwrap();
    let sups_xlsx = report_exports::export_suppliers_xlsx(&conn, &CustomerListFilter::default()).unwrap();
    let sups_txt = decode_pdf(&sups_pdf);
    assert!(sups_txt.contains("Copper Winding") && sups_txt.contains("Vendors"));
    assert!(sups_txt.contains("21,600.00"));
    assert_xlsx(&sups_xlsx);
    maybe_dump("suppliers_summary.pdf", &sups_pdf);
    maybe_dump("suppliers_summary.xlsx", &sups_xlsx);

    let sup_life_pdf = report_exports::export_supplier_history_pdf(
        &conn,
        &SupplierHistoryExportFilter {
            supplier_id: sup_alpha.id.clone(),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    let sup_life_xlsx = report_exports::export_supplier_history_xlsx(
        &conn,
        &SupplierHistoryExportFilter {
            supplier_id: sup_alpha.id.clone(),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    let sup_life_txt = decode_pdf(&sup_life_pdf);
    assert!(sup_life_txt.contains("21,600.00"));
    assert!(!sup_life_txt.contains("SECRET HIDDEN VENDOR"));
    assert_xlsx(&sup_life_xlsx);
    maybe_dump("supplier_history_lifetime.pdf", &sup_life_pdf);
    maybe_dump("supplier_history_lifetime.xlsx", &sup_life_xlsx);

    let sup_nov_pdf = report_exports::export_supplier_history_pdf(
        &conn,
        &SupplierHistoryExportFilter {
            supplier_id: sup_alpha.id.clone(),
            start_date: Some("2026-11-01".into()),
            end_date: Some("2026-11-30".into()),
        },
    )
    .unwrap();
    let sup_nov_txt = decode_pdf(&sup_nov_pdf);
    // November opening payable must carry October Rs 15,000.00 forward -> Closing Rs 21,600.00
    assert!(sup_nov_txt.contains("Opening Payable: Rs. 15,000.00"));
    assert!(sup_nov_txt.contains("Closing Payable: Rs. 21,600.00"));
    assert!(!sup_nov_txt.contains("October primary stock purchase"));

    // B. Sales Register (excludes reversed sale from net total & includes linked Invoice INV-UNI-001)
    let sales_pdf = report_exports::export_sales_register_pdf(&conn, &TransactionFilter::default()).unwrap();
    let sales_xlsx = report_exports::export_sales_register_xlsx(&conn, &TransactionFilter::default()).unwrap();
    let sales_txt = decode_pdf(&sales_pdf);
    assert!(sales_txt.contains(&inv_rec.invoice_number));
    assert!(sales_txt.contains("Reversed Excluded from Totals: 2"));
    assert!(sales_txt.contains("Net Sales: Rs. 7,850.00")); // 5*1600 - 200 disc + 50 fr = 7,850.00
    assert_xlsx(&sales_xlsx);
    maybe_dump("sales_register.pdf", &sales_pdf);
    maybe_dump("sales_register.xlsx", &sales_xlsx);

    // C. Purchases Register
    let pur_pdf = report_exports::export_purchases_register_pdf(&conn, &TransactionFilter::default()).unwrap();
    let pur_xlsx = report_exports::export_purchases_register_xlsx(&conn, &TransactionFilter::default()).unwrap();
    let pur_txt = decode_pdf(&pur_pdf);
    assert!(pur_txt.contains("Stock Purchase"));
    assert!(pur_txt.contains("Supplier Pay"));
    assert_xlsx(&pur_xlsx);
    maybe_dump("purchases_register.pdf", &pur_pdf);
    maybe_dump("purchases_register.xlsx", &pur_xlsx);

    // D. Payments Register (multi-page > 30 payments, exact cashflow reconciliation!)
    let pay_pdf = report_exports::export_payments_register_pdf(&conn, &TransactionFilter::default()).unwrap();
    let pay_xlsx = report_exports::export_payments_register_xlsx(&conn, &TransactionFilter::default()).unwrap();
    let pay_txt = decode_pdf(&pay_pdf);
    assert!(pay_txt.contains("/Count 2") || pay_txt.contains("/Count 3"));
    assert!(pay_txt.contains(&format!(
        "Total Receipts (IN): Rs. {}",
        format!("{:.2}", pay_summary.total_receipts_paise as f64 / 100.0)
            .replace(".", ".")
    )) || pay_txt.contains("2,320.00"));
    assert_eq!(pay_summary.total_disbursements_paise, 955_000);
    assert!(pay_txt.contains("9,550.00")); // 5000 + 3550 + 1000 = 9,550.00 outflows
    assert_xlsx(&pay_xlsx);
    maybe_dump("payments_register.pdf", &pay_pdf);
    maybe_dump("payments_register.xlsx", &pay_xlsx);

    // E. Stock Summary & Movement Ledger
    let inv_pdf = report_exports::export_inventory_summary_pdf(
        &conn,
        &InventoryExportFilter { search: None, item_type: None },
    )
    .unwrap();
    let inv_xlsx = report_exports::export_inventory_summary_xlsx(
        &conn,
        &InventoryExportFilter { search: None, item_type: None },
    )
    .unwrap();
    let inv_txt = decode_pdf(&inv_pdf);
    assert!(inv_txt.contains("RAW_MATERIAL"));
    assert!(inv_txt.contains("COMPONENT"));
    assert!(inv_txt.contains("FINISHED_GOOD"));
    assert!(inv_kpis.total_stock_value_paise > 0);
    assert_xlsx(&inv_xlsx);
    maybe_dump("inventory_summary.pdf", &inv_pdf);
    maybe_dump("inventory_summary.xlsx", &inv_xlsx);

    let mov_pdf = report_exports::export_inventory_movements_pdf(
        &conn,
        &InventoryMovementExportFilter {
            item_id: Some(fin_fan.id.clone()),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    let mov_xlsx = report_exports::export_inventory_movements_xlsx(
        &conn,
        &InventoryMovementExportFilter {
            item_id: Some(fin_fan.id.clone()),
            start_date: None,
            end_date: None,
        },
    )
    .unwrap();
    let mov_txt = decode_pdf(&mov_pdf);
    let close_qty_str = format!("{}", fin_item_now.current_stock_milli / 1000);
    assert!(mov_txt.contains(&format!("Closing: {close_qty_str}")));
    assert_xlsx(&mov_xlsx);
    maybe_dump("inventory_movements.pdf", &mov_pdf);
    maybe_dump("inventory_movements.xlsx", &mov_xlsx);

    // F. Accounting (All 7 statements: tb, pnl, bs, cashflow, daybook, gl, coa)
    for kind in ["tb", "pnl", "bs", "cashflow", "daybook", "gl", "coa"] {
        let inp = AccountingExportInput {
            report_kind: kind.into(),
            start_date: None,
            end_date: None,
            account_id: if kind == "gl" { Some("acc_cash".into()) } else { None },
            source_type: None,
            search: None,
        };
        let ap = report_exports::export_accounting_pdf(&conn, &inp).unwrap();
        let ax = report_exports::export_accounting_xlsx(&conn, &inp).unwrap();
        let atxt = decode_pdf(&ap);
        assert_xlsx(&ax);
        if kind == "tb" {
            assert!(atxt.contains("YES (Debits = Credits)"));
            maybe_dump("accounting_trial_balance.pdf", &ap);
            maybe_dump("accounting_trial_balance.xlsx", &ax);
        } else if kind == "pnl" {
            maybe_dump("accounting_pnl.pdf", &ap);
            maybe_dump("accounting_pnl.xlsx", &ax);
        } else if kind == "bs" {
            let bs_stmt = accounting::get_balance_sheet(&conn, None).unwrap();
            let tot_eq_liab = bs_stmt.total_liabilities_paise + bs_stmt.total_equity_and_profit_paise;
            assert_eq!(bs_stmt.total_assets_paise, tot_eq_liab);
            assert!(atxt.contains("Balanced: YES"));
            assert!(atxt.contains(&format!("Liabilities + Equity + Profit: {}", format!("Rs. 26,847.94"))));
            maybe_dump("accounting_balance_sheet.pdf", &ap);
            maybe_dump("accounting_balance_sheet.xlsx", &ax);
        }
    }

    // G. Orders Register
    let ord_pdf = report_exports::export_orders_pdf(
        &conn,
        &OrdersExportFilter { status: None, customer_id: None },
    )
    .unwrap();
    let ord_xlsx = report_exports::export_orders_xlsx(
        &conn,
        &OrdersExportFilter { status: None, customer_id: None },
    )
    .unwrap();
    let ord_txt = decode_pdf(&ord_pdf);
    assert!(ord_txt.contains(&ord1.order_no));
    assert!(ord_txt.contains("Total Value (Excl Cancelled): Rs. 6,400.00"));
    assert_xlsx(&ord_xlsx);
    maybe_dump("orders_register.pdf", &ord_pdf);
    maybe_dump("orders_register.xlsx", &ord_xlsx);

    // H. Returns Register
    let ret_pdf = report_exports::export_returns_pdf(
        &conn,
        &ReturnsExportFilter { return_kind: Some("ALL".into()), start_date: None, end_date: None },
    )
    .unwrap();
    let ret_xlsx = report_exports::export_returns_xlsx(
        &conn,
        &ReturnsExportFilter { return_kind: Some("ALL".into()), start_date: None, end_date: None },
    )
    .unwrap();
    let ret_txt = decode_pdf(&ret_pdf);
    assert!(ret_txt.contains("Sales Returns Credit: Rs. 1,560.00"));
    assert!(ret_txt.contains("Purchase Returns Credit: Rs. 1,900.00"));
    assert!(ret_txt.contains("Purchase Ret."));
    assert!(ret_txt.contains(&sale_1.tx_id[..12]));
    assert_xlsx(&ret_xlsx);
    maybe_dump("returns_register.pdf", &ret_pdf);
    maybe_dump("returns_register.xlsx", &ret_xlsx);

    // I. Analytics KPI & Profitability
    let ana_pdf = report_exports::export_analytics_pdf(&conn, "fy").unwrap();
    let ana_xlsx = report_exports::export_analytics_xlsx(&conn, "fy").unwrap();
    let ana_txt = decode_pdf(&ana_pdf);
    assert!(ana_txt.contains("BUSINESS ANALYTICS & PROFITABILITY REPORT (FY)"));
    assert!(ana_txt.contains("EcoFlow 1200mm Fan"));
    assert_xlsx(&ana_xlsx);
    maybe_dump("analytics_fy.pdf", &ana_pdf);
    maybe_dump("analytics_fy.xlsx", &ana_xlsx);

    conn.execute_batch("PRAGMA query_only = OFF;").unwrap();
    assert_gl_balanced(&conn);
}
