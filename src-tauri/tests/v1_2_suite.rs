use aquasync_business_desktop_lib::auth::{
    login, require_owner_approval_session, DEFAULT_BOOTSTRAP_ARGON2_HASH,
};
use aquasync_business_desktop_lib::db::{open_connection, run_migrations, seed_defaults, DbPaths};
use aquasync_business_desktop_lib::error::AppError;
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::services::{
    analytics, business, customers, engine, expenses, exports, inventory, labour, ledger,
};
use rusqlite::Connection;
use tempfile::TempDir;

fn setup_v1_2_env() -> (TempDir, DbPaths, Connection, String) {
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    let ver = run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    assert_eq!(ver, 9);    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    let owner_sess = login(&conn, "business", "6250".into()).unwrap();
    let owner_acc_id = require_owner_approval_session(&conn, &owner_sess.token).unwrap();
    (dir, paths, conn, owner_acc_id)
}

#[test]
fn test_v1_2_purchase_landed_cost_mwa_sale_cogs_and_balance_reconciliation() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();

    let dealer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Apex Dealers".into(),
            phone: Some("9876543210".into()),
            business_name: Some("Apex Fans".into()),
            gst_number: None,
            address: Some("Hyderabad".into()),
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();

    let supplier = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Motor Coil Suppliers".into(),
            phone: Some("9123456789".into()),
            business_name: None,
            gst_number: None,
            address: Some("Delhi".into()),
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();

    let fan = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Ceiling Fan 1200mm".into(),
            sku: "FAN-1200".into(),
            category: Some("Fans".into()),
            unit: "Pcs".into(),
            minimum_stock_milli: 10_000,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: Some("84145120".into()),
            default_gst_bps: Some(1800),
            default_sell_price_paise: Some(100_000), // ₹1,000
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();

    // Purchase 100 fans @ ₹680 + ₹2,000 inward freight -> landed cost = ₹700/fan (70,000 paise)
    // Total supplier bill = ₹70,000 (7,000,000 paise); Pay ₹20,000 inline -> ₹50,000 AP
    let pur = engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: supplier.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: fan.id.clone(),
                name: fan.name.clone(),
                qty_milli: 100_000,
                unit_cost_paise: 68_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            inward_freight_paise: 200_000, // ₹2,000
            paid_amount_paise: 2_000_000,  // ₹20,000
            payment_method: Some("bank".into()),
            date: Some("2026-11-28".into()),
            receipt_attachment_id: None,
            idempotency_key: "pur_v12_001".into(),
            notes: "Initial batch".into(),
        },
    )
    .unwrap();
    assert_eq!(pur.total_paise, 7_000_000);

    let fan_after_pur = inventory::get_inventory_item(&conn, &fan.id).unwrap();
    assert_eq!(fan_after_pur.current_stock_milli, 100_000);
    assert_eq!(fan_after_pur.avg_cost_paise, 70_000);
    assert_eq!(fan_after_pur.total_stock_value_paise, 7_000_000);

    // Sell 10 fans @ ₹1,000 (₹10,000 subtotal) + ₹500 outward freight = ₹10,500 grand total
    // Paid ₹4,000 UPI -> customer balance due = ₹6,500
    // COGS = 10 * ₹700 = ₹7,000 -> Gross profit = ₹10,000 - ₹7,000 = ₹3,000
    let sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: dealer.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: fan.name.clone(),
                qty_milli: 10_000,
                price_paise: 100_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 50_000, // ₹500
            paid_amount_paise: 400_000,     // ₹4,000
            payment_method: Some("upi".into()),
            date: Some("2026-11-29".into()),
            receipt_attachment_id: None,
            idempotency_key: "sale_v12_001".into(),
            notes: "First dealer dispatch".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    assert_eq!(sale.total_paise, 1_050_000);
    assert_eq!(sale.total_cogs_paise, 700_000);
    assert_eq!(sale.gross_profit_paise, 300_000);
    let sale_rec = ledger::get_transaction_by_id(&conn, &sale.tx_id).unwrap();
    assert_eq!(sale_rec.cost_status, "COSTED");

    let fan_after_sale = inventory::get_inventory_item(&conn, &fan.id).unwrap();
    assert_eq!(fan_after_sale.current_stock_milli, 90_000);
    assert_eq!(fan_after_sale.total_stock_value_paise, 6_300_000);

    let dealer_fin = customers::compute_customer_financials(&conn, &dealer.id).unwrap();
    assert_eq!(dealer_fin.current_balance_paise, 650_000);
    assert_eq!(dealer_fin.supplier_payable_paise, 0);

    let sup_fin = customers::compute_customer_financials(&conn, &supplier.id).unwrap();
    assert_eq!(sup_fin.supplier_payable_paise, 5_000_000);
    assert_eq!(sup_fin.current_balance_paise, 0);

    // Record operating expense ₹1,200 electricity
    expenses::create_expense(
        &mut conn,
        expenses::CreateExpenseInput {
            expense_date: "2026-11-29".into(),
            expense_date_epoch_ms: 0,
            category: "ELECTRICITY".into(),
            description: "Workshop power".into(),
            amount_paise: 120_000,
            payment_method: "cash".into(),
            vendor_name: "DISCOM".into(),
            receipt_attachment_id: None,
            notes: "".into(),
        },
    )
    .unwrap();

    // Pay supplier ₹15,000 -> remaining AP = ₹35,000
    engine::pay_supplier(
        &mut conn,
        PaySupplierInput {
            supplier_id: supplier.id.clone(),
            payment_method: "bank".into(),
            amount_paise: 1_500_000,
            date: Some("2026-11-30".into()),
            notes: Some("Part settlement".into()),
            receipt_attachment_id: None,
            idempotency_key: "sup_pay_001".into(),
        },
    )
    .unwrap();

    let sup_fin_after = customers::compute_customer_financials(&conn, &supplier.id).unwrap();
    assert_eq!(sup_fin_after.supplier_payable_paise, 3_500_000);

    let adv = analytics::get_advanced_analytics(&conn, "fy").unwrap();
    assert_eq!(adv.total_cogs_paise, 700_000);
    assert_eq!(adv.gross_profit_paise, 300_000);
    // total_expenses_paise includes COGS (₹7,000) + workshop power (₹1,200) = ₹8,200
    assert_eq!(adv.total_expenses_paise, 820_000);
    assert_eq!(adv.net_profit_paise, 180_000);
    assert_eq!(adv.total_receivables_paise, 650_000);
    assert_eq!(adv.total_payables_paise, 3_500_000);

    assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);
}

#[test]
fn test_v1_2_fifo_lot_costing_and_zero_drift_full_sellout() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();

    business::update_business_profile(
        &mut conn,
        UpdateBusinessProfileInput {
            inventory_valuation_method: Some("FIFO".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let customer = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "FIFO Buyer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let supplier = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "FIFO Supplier".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();

    let sku = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Pedestal Fan".into(),
            sku: "PF-01".into(),
            category: Some("Fans".into()),
            unit: "Pcs".into(),
            minimum_stock_milli: 2_000,
            item_type: Some("FINISHED_GOOD".into()),
            hsn_code: None,
            default_gst_bps: None,
            default_sell_price_paise: Some(150_000),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();

    // Lot 1: 10 @ ₹700
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: supplier.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: sku.id.clone(),
                name: sku.name.clone(),
                qty_milli: 10_000,
                unit_cost_paise: 70_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-10".into()),
            receipt_attachment_id: None,
            idempotency_key: "fifo_purchase_001".into(),
            notes: "".into(),
        },
    )
    .unwrap();

    // Lot 2: 10 @ ₹900
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: supplier.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: sku.id.clone(),
                name: sku.name.clone(),
                qty_milli: 10_000,
                unit_cost_paise: 90_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-12".into()),
            receipt_attachment_id: None,
            idempotency_key: "fifo_purchase_002".into(),
            notes: "".into(),
        },
    )
    .unwrap();

    // Sell 15 -> consumes 10*700 + 5*900 = ₹11,500 (1,150,000 paise)
    let sale1 = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: customer.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(sku.id.clone()),
                name: sku.name.clone(),
                qty_milli: 15_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-15".into()),
            receipt_attachment_id: None,
            idempotency_key: "fifo_sale_001".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    assert_eq!(sale1.total_cogs_paise, 1_150_000);

    // Sell remaining 5 -> consumes remaining 5*900 = ₹4,500; residual value MUST equal 0
    let sale2 = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: customer.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(sku.id.clone()),
                name: sku.name.clone(),
                qty_milli: 5_000,
                price_paise: 150_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-16".into()),
            receipt_attachment_id: None,
            idempotency_key: "fifo_sale_002".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    assert_eq!(sale2.total_cogs_paise, 450_000);

    let after = inventory::get_inventory_item(&conn, &sku.id).unwrap();
    assert_eq!(after.current_stock_milli, 0);
    assert_eq!(after.total_stock_value_paise, 0);
}

#[test]
fn test_v1_2_negative_stock_blocked_and_gst_mutual_exclusion() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();
    let cust = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Strict Stock Buyer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();

    let sku = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Exhaust Fan".into(),
            sku: "EX-1".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 1_000,
            item_type: None,
            hsn_code: None,
            default_gst_bps: None,
            default_sell_price_paise: Some(80_000),
            opening_stock_milli: Some(3_000),
            opening_unit_cost_paise: Some(50_000),
        },
    )
    .unwrap();

    // Selling 5 when only 3 in stock MUST fail
    let err = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(sku.id.clone()),
                name: sku.name.clone(),
                qty_milli: 5_000,
                price_paise: 80_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "neg_stock_sale_001".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err, AppError::InsufficientStock(_) | AppError::Validation(_)));

    // Mutual exclusion of CGST+SGST and IGST
    let gst_err = business::update_business_profile(
        &mut conn,
        UpdateBusinessProfileInput {
            cgst_bps: Some(900),
            sgst_bps: Some(900),
            igst_bps: Some(1800),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(gst_err, AppError::Validation(_)));
}

#[test]
fn test_v1_2_sales_return_usable_damaged_and_purchase_return() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();

    let cust = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Return Dealer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("CUSTOMER".into()),
        },
    )
    .unwrap();
    let sup = customers::create_party(
        &mut conn,
        CreatePartyInput {
            name: "Return Supplier".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            party_role: Some("SUPPLIER".into()),
        },
    )
    .unwrap();
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Table Fan".into(),
            sku: "TF-1".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 1_000,
            item_type: None,
            hsn_code: None,
            default_gst_bps: None,
            default_sell_price_paise: Some(120_000),
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap();

    // Purchase 10 @ ₹700
    engine::post_purchase(
        &mut conn,
        CreatePurchaseInput {
            supplier_id: sup.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: item.id.clone(),
                name: item.name.clone(),
                qty_milli: 10_000,
                unit_cost_paise: 70_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            inward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-20".into()),
            receipt_attachment_id: None,
            idempotency_key: "return_purchase_001".into(),
            notes: "".into(),
        },
    )
    .unwrap();

    // Sell 6 @ ₹1,200 (on credit)
    let sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 6_000,
                price_paise: 120_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: Some("2026-11-21".into()),
            receipt_attachment_id: None,
            idempotency_key: "return_sale_001".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    // Return 2 usable -> stock becomes 4 + 2 = 6, AR reduces by ₹2,400 -> ₹4,800
    engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: sale.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 2_000,
                price_paise: 120_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }.into()],
            is_damaged: false,
            date: Some("2026-11-22".into()),
            notes: "Sealed boxes returned".into(),
            idempotency_key: "sales_return_usable_001".into(),
        },
    )
    .unwrap();
    let inv1 = inventory::get_inventory_item(&conn, &item.id).unwrap();
    assert_eq!(inv1.current_stock_milli, 6_000);
    assert_eq!(
        customers::compute_customer_financials(&conn, &cust.id)
            .unwrap()
            .current_balance_paise,
        480_000
    );

    // Return 1 damaged -> AR reduces to ₹3,600, sellable stock stays 6!
    engine::post_sales_return(
        &mut conn,
        CreateSalesReturnInput {
            original_tx_id: sale.tx_id.clone(),
            return_items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 1_000,
                price_paise: 120_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }.into()],
            is_damaged: true,
            date: Some("2026-11-23".into()),
            notes: "Broken blade".into(),
            idempotency_key: "sales_return_damaged_001".into(),
        },
    )
    .unwrap();
    let inv2 = inventory::get_inventory_item(&conn, &item.id).unwrap();
    assert_eq!(inv2.current_stock_milli, 6_000);
    assert_eq!(
        customers::compute_customer_financials(&conn, &cust.id)
            .unwrap()
            .current_balance_paise,
        360_000
    );

    // Purchase return 2 units @ ₹700 back to supplier -> stock 4, payable ₹7,000 - ₹1,400 = ₹5,600
    engine::post_purchase_return(
        &mut conn,
        CreatePurchaseReturnInput {
            supplier_id: sup.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: item.id.clone(),
                name: item.name.clone(),
                qty_milli: 2_000,
                unit_cost_paise: 70_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            original_purchase_tx_id: None,
            date: Some("2026-11-24".into()),
            notes: "Motor defect return".into(),
            idempotency_key: "purchase_return_001".into(),
        },
    )
    .unwrap();

    let inv3 = inventory::get_inventory_item(&conn, &item.id).unwrap();
    assert_eq!(inv3.current_stock_milli, 4_000);
    assert_eq!(
        customers::compute_customer_financials(&conn, &sup.id)
            .unwrap()
            .supplier_payable_paise,
        560_000
    );
    assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);
}

#[test]
fn test_v1_2_reversal_blocks_double_reversal_and_excludes_from_analytics() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();
    let cust = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Reversal Customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
        },
    )
    .unwrap();
    let item = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Wall Fan".into(),
            sku: "WF-1".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 1_000,
            item_type: None,
            hsn_code: None,
            default_gst_bps: None,
            default_sell_price_paise: Some(100_000),
            opening_stock_milli: Some(10_000),
            opening_unit_cost_paise: Some(60_000),
        },
    )
    .unwrap();

    let sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: cust.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(item.id.clone()),
                name: item.name.clone(),
                qty_milli: 4_000,
                price_paise: 100_000,
                discount_paise: 0,
                hsn_code: "".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "rev_sale_001".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();
    assert_eq!(inventory::get_inventory_item(&conn, &item.id).unwrap().current_stock_milli, 6_000);

    // Reverse sale
    engine::reverse_transaction(
        &mut conn,
        &sale.tx_id,
        "Mistaken entry",
        None,
        "rev_exec_001",
    )
    .unwrap();

    assert_eq!(inventory::get_inventory_item(&conn, &item.id).unwrap().current_stock_milli, 10_000);
    assert_eq!(
        customers::compute_customer_financials(&conn, &cust.id)
            .unwrap()
            .current_balance_paise,
        0
    );

    // Second reversal MUST be rejected
    let dup = engine::reverse_transaction(
        &mut conn,
        &sale.tx_id,
        "Double reverse",
        None,
        "rev_exec_2",
    )
    .unwrap_err();
    assert!(matches!(dup, AppError::Conflict(_) | AppError::Validation(_)));

    // Analytics MUST exclude reversed transaction
    let adv = analytics::get_advanced_analytics(&conn, "fy").unwrap();
    assert_eq!(adv.total_revenue_paise, 0);
    assert_eq!(adv.total_cogs_paise, 0);
    assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);
}

#[test]
fn test_v1_2_labour_rate_snapshot_and_append_only_advances() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();

    let staff_id = labour::create_labour_staff(
        &conn,
        CreateLabourInput {
            name: "Raju Winder".into(),
            role: "Operator".into(),
            salary_paise: 50_000, // ₹500/day
            phone: None,
        },
    )
    .unwrap();

    // Day 1 @ ₹500
    labour::mark_attendance(
        &mut conn,
        MarkAttendanceInput {
            date: "2026-11-01".into(),
            records: vec![AttendanceItemInput {
                labour_id: staff_id.clone(),
                status: "present".into(),
            }],
        },
    )
    .unwrap();

    // Raise wage to ₹700/day
    labour::update_labour_staff(
        &conn,
        UpdateLabourInput {
            id: staff_id.clone(),
            name: Some("Raju Winder".into()),
            role: Some("Operator".into()),
            salary_paise: Some(70_000),
            phone: None,
        },
    )
    .unwrap();

    // Day 2 @ ₹700
    labour::mark_attendance(
        &mut conn,
        MarkAttendanceInput {
            date: "2026-11-02".into(),
            records: vec![AttendanceItemInput {
                labour_id: staff_id.clone(),
                status: "present".into(),
            }],
        },
    )
    .unwrap();

    // Total earned MUST be ₹500 + ₹700 = ₹1,200 (120,000 paise)
    let summary = labour::get_labour_three_month_summary(&conn, &staff_id).unwrap();
    let nov = summary
        .months
        .iter()
        .find(|m| m.month == "November" && m.year == 2026)
        .unwrap();
    assert_eq!(nov.earned_paise, 120_000);

    // Append-only advances
    labour::add_labour_advance_entry(
        &mut conn,
        AddLabourAdvanceEntryInput {
            labour_id: staff_id.clone(),
            amount_paise: 20_000,
            entry_date: Some("2026-11-05".into()),
            payment_method: Some("cash".into()),
            notes: Some("Festival advance".into()),
        },
    )
    .unwrap();
    labour::add_labour_advance_entry(
        &mut conn,
        AddLabourAdvanceEntryInput {
            labour_id: staff_id.clone(),
            amount_paise: 30_000,
            entry_date: Some("2026-11-12".into()),
            payment_method: Some("upi".into()),
            notes: Some("Medical".into()),
        },
    )
    .unwrap();

    let entries = labour::list_labour_advance_entries(&conn, Some(&staff_id), Some("2026-11")).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries.iter().map(|e| e.amount_paise).sum::<i64>(), 50_000);

    // Archived staff cannot receive payments
    labour::archive_labour_staff(&conn, &staff_id).unwrap();
    let arch_err = labour::pay_labour(
        &mut conn,
        PayLabourInput {
            labour_id: staff_id,
            amount_paise: 10_000,
            notes: None,
            paid_at: None,
        },
    )
    .unwrap_err();
    assert!(matches!(arch_err, AppError::Validation(_) | AppError::NotFound(_)));
}

#[test]
fn test_v1_2_linked_1to1_gst_invoice_prevents_duplication_and_policy_gate() {
    let (_dir, _paths, mut conn, _owner) = setup_v1_2_env();

    // Default GST accounting policy MUST start as PENDING_CONFIRMATION
    let prof = business::get_business_profile(&conn).unwrap();
    assert_eq!(prof.gst_registration_type, "PENDING_CONFIRMATION");
    assert_eq!(prof.gst_price_mode, "PENDING_CONFIRMATION");

    let dealer = customers::create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Invoice Buyer".into(),
            phone: None,
            business_name: Some("Buyer Enterprises".into()),
            gst_number: Some("29AAAAA0000A1Z5".into()),
            address: Some("Bengaluru".into()),
        },
    )
    .unwrap();
    let fan = inventory::create_inventory_item_v2(
        &mut conn,
        CreateStockItemV2Input {
            name: "Designer Fan".into(),
            sku: "DF-1".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 1_000,
            item_type: None,
            hsn_code: Some("84145120".into()),
            default_gst_bps: Some(1800),
            default_sell_price_paise: Some(200_000),
            opening_stock_milli: Some(10_000),
            opening_unit_cost_paise: Some(120_000),
        },
    )
    .unwrap();

    let sale = engine::post_sale_v2(
        &mut conn,
        PostSaleV2Input {
            customer_id: dealer.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemV2Input {
                item_id: Some(fan.id.clone()),
                name: fan.name.clone(),
                qty_milli: 2_000,
                price_paise: 200_000,
                discount_paise: 0,
                hsn_code: "84145120".into(),
            }],
            outward_freight_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            date: None,
            receipt_attachment_id: None,
            idempotency_key: "inv_sale_001".into(),
            notes: "".into(),
            doc_kind: None,
        },
    )
    .unwrap();

    let stock_before = inventory::get_inventory_item(&conn, &fan.id).unwrap().current_stock_milli;
    let bal_before = customers::compute_customer_financials(&conn, &dealer.id)
        .unwrap()
        .current_balance_paise;

    let (_export, inv) = exports::generate_linked_invoice_pdf(
        &mut conn,
        GenerateLinkedInvoiceInput {
            invoice_number: None,
            sale_transaction_id: sale.tx_id.clone(),
            dc_number: "DC-1".into(),
            order_number: "ORD-1".into(),
            vehicle_number: "".into(),
            waybill_number: "".into(),
            cgst_bps: 900,
            sgst_bps: 900,
            igst_bps: 0,
        },
    )
    .unwrap();
    assert_eq!(inv.sale_transaction_id.as_deref(), Some(sale.tx_id.as_str()));
    assert!(inv.stock_handled_by_sale);

    // Generating a linked invoice MUST NOT alter stock or customer receivables
    assert_eq!(
        inventory::get_inventory_item(&conn, &fan.id).unwrap().current_stock_milli,
        stock_before
    );
    assert_eq!(
        customers::compute_customer_financials(&conn, &dealer.id)
            .unwrap()
            .current_balance_paise,
        bal_before
    );

    // Second linked invoice for the SAME sale MUST be rejected
    let dup_inv = exports::generate_linked_invoice_pdf(
        &mut conn,
        GenerateLinkedInvoiceInput {
            invoice_number: None,
            sale_transaction_id: sale.tx_id.clone(),
            dc_number: "".into(),
            order_number: "".into(),
            vehicle_number: "".into(),
            waybill_number: "".into(),
            cgst_bps: 900,
            sgst_bps: 900,
            igst_bps: 0,
        },
    )
    .unwrap_err();
    assert!(matches!(dup_inv, AppError::Conflict(_)));

    // Legacy cost assignment & chronology helper sanity
    let legacy_sku = inventory::create_inventory_item(
        &mut conn,
        CreateStockItemInput {
            name: "Legacy Capacitor".into(),
            sku: "LEG-CAP".into(),
            category: None,
            unit: "Pcs".into(),
            minimum_stock_milli: 5_000,
        },
    )
    .unwrap();
    let _ = inventory::stock_in(
        &mut conn,
        StockMovementInput {
            item_id: legacy_sku.id.clone(),
            quantity_milli: 20_000,
            reason: "OPENING_STOCK".into(),
            notes: None,
            expected_version: None,
        },
    )
    .unwrap();
    let recosted = inventory::assign_legacy_opening_cost(
        &mut conn,
        AssignLegacyCostInput {
            item_id: legacy_sku.id.clone(),
            unit_cost_paise: 4_500,
            date: Some("2026-11-01".into()),
        },
    )
    .unwrap();
    assert_eq!(recosted.avg_cost_paise, 4_500);
    assert_eq!(recosted.total_stock_value_paise, 90_000);

    // Confirm legacy tx count check via raw ledger helper
    let tx_list = ledger::list_transactions(
        &conn,
        &TransactionFilter {
            customer_id: Some(dealer.id),
            start_date: None,
            end_date: None,
            only_payments: None,
            category: Some("SALE".into()),
            page: Some(1),
            limit: Some(25),
        },
    )
    .unwrap();
    assert_eq!(tx_list.data.len(), 1);
}
