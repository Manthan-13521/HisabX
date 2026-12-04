use aquasync_business_desktop_lib::auth::DEFAULT_BOOTSTRAP_ARGON2_HASH;
use aquasync_business_desktop_lib::db::{
    open_connection, run_migrations, seed_defaults, verify_db_integrity, verify_foreign_keys,
    DbPaths,
};
use aquasync_business_desktop_lib::error::AppError;
use aquasync_business_desktop_lib::models::*;
use aquasync_business_desktop_lib::services::{
    accounting::{self, ACC_AP, ACC_AR, ACC_COGS, ACC_INVENTORY, ACC_ORDER_ADVANCE, ACC_WIP},
    business, customers, engine, exports, inventory, ledger, manufacturing, orders,
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const SEED: u64 = 0xa5_14_1202;
const DEFAULT_CASES: usize = 256;
const CASES_PER_DATABASE: usize = 64;

fn create_party(conn: &mut Connection, name: &str, role: &str) -> CustomerRecord {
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

fn create_stock(conn: &mut Connection, label: &str, item_type: &str) -> InventoryItemRecord {
    inventory::create_inventory_item_v2(
        conn,
        CreateStockItemV2Input {
            name: label.into(),
            sku: label.into(),
            category: None,
            unit: "pcs".into(),
            minimum_stock_milli: 0,
            item_type: Some(item_type.into()),
            hsn_code: None,
            default_gst_bps: Some(0),
            default_sell_price_paise: None,
            opening_stock_milli: None,
            opening_unit_cost_paise: None,
        },
    )
    .unwrap()
}

fn assert_stock(conn: &Connection, item_id: &str, units: i64, reserved: i64, value: i64) {
    let item = inventory::get_inventory_item(conn, item_id).unwrap();
    assert_eq!(
        (
            item.current_stock_milli,
            item.reserved_stock_milli,
            item.available_stock_milli,
            item.total_stock_value_paise
        ),
        (
            units * 1_000,
            reserved * 1_000,
            (units - reserved) * 1_000,
            value
        ),
    );
}

fn account_balance(conn: &Connection, account: &str, party: Option<&str>) -> i64 {
    conn.query_row(
        "SELECT COALESCE(SUM(debit_paise - credit_paise), 0) FROM journal_lines
         WHERE account_id = ?1 AND (?2 IS NULL OR party_id = ?2)",
        params![account, party],
        |row| row.get(0),
    )
    .unwrap()
}

struct Scenario<'a> {
    case: usize,
    customer: &'a CustomerRecord,
    supplier: &'a CustomerRecord,
    raw: &'a InventoryItemRecord,
    finished: &'a InventoryItemRecord,
    expected_ar: &'a mut i64,
    expected_ap: &'a mut i64,
    expected_cogs: &'a mut i64,
    next_invoice: &'a mut i64,
}

impl Scenario<'_> {
    fn check_balances(&self, conn: &Connection) {
        let customer = customers::compute_customer_financials(conn, &self.customer.id).unwrap();
        let supplier = customers::compute_customer_financials(conn, &self.supplier.id).unwrap();
        assert_eq!(customer.current_balance_paise, *self.expected_ar);
        assert_eq!(supplier.supplier_payable_paise, *self.expected_ap);
        assert_eq!(
            account_balance(conn, ACC_AR, Some(&self.customer.id)),
            *self.expected_ar
        );
        assert_eq!(
            account_balance(conn, ACC_AP, Some(&self.supplier.id)),
            -*self.expected_ap
        );
        assert_eq!(account_balance(conn, ACC_COGS, None), *self.expected_cogs);
        assert_eq!(
            accounting::count_unbalanced_journal_entries(conn).unwrap(),
            0
        );
    }

    fn idempotency_key(&self, op: &str) -> String {
        format!("generated_{op}_{}", self.case)
    }

    fn run(&mut self, conn: &mut Connection, rng: &mut StdRng) {
        let units = rng.gen_range(2..=16);
        let raw_per_unit = rng.gen_range(1..=3);
        let raw_units = units * raw_per_unit;
        let raw_rate = rng.gen_range(100..=2000);
        let freight = units * rng.gen_range(0..=30);
        let paid_at_purchase = rng.gen_range(0..raw_units * raw_rate);
        let bill = raw_units * raw_rate + freight;
        let purchase = CreatePurchaseInput {
            supplier_id: self.supplier.id.clone(),
            items: vec![PurchaseItemInputDto {
                item_id: self.raw.id.clone(),
                name: self.raw.name.clone(),
                qty_milli: raw_units * 1_000,
                unit_cost_paise: raw_rate,
                discount_paise: 0,
                hsn_code: String::new(),
            }],
            inward_freight_paise: freight,
            paid_amount_paise: paid_at_purchase,
            payment_method: Some("cash".into()),
            date: None,
            receipt_attachment_id: None,
            idempotency_key: self.idempotency_key("purchase"),
            notes: String::new(),
        };
        let purchased = engine::post_purchase(conn, purchase.clone()).unwrap();
        assert_eq!(purchased.total_paise, bill);
        assert_eq!(
            engine::post_purchase(conn, purchase).unwrap().tx_id,
            purchased.tx_id
        );
        *self.expected_ap += bill - paid_at_purchase;
        self.check_balances(conn);
        assert_stock(conn, &self.raw.id, raw_units, 0, bill);
        assert_eq!(account_balance(conn, ACC_INVENTORY, None), bill);

        let supplier_paid = rng.gen_range(1..=bill - paid_at_purchase);
        let payment = PaySupplierInput {
            supplier_id: self.supplier.id.clone(),
            payment_method: "cash".into(),
            amount_paise: supplier_paid,
            date: None,
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: self.idempotency_key("supplier_payment"),
        };
        let paid = engine::pay_supplier(conn, payment.clone()).unwrap();
        assert_eq!(
            engine::pay_supplier(conn, payment).unwrap().tx_id,
            paid.tx_id
        );
        *self.expected_ap -= supplier_paid;
        self.check_balances(conn);

        let labour = units * rng.gen_range(0..=90);
        let overhead = units * rng.gen_range(0..=110);
        let product_cost = bill + labour + overhead;
        let batch = manufacturing::create_production_batch(
            conn,
            manufacturing::CreateProductionBatchInput {
                bom_id: None,
                finished_item_id: self.finished.id.clone(),
                batch_date: None,
                mode: Some("START_WIP".into()),
                planned_qty_milli: units * 1_000,
                good_qty_milli: None,
                wastage_qty_milli: None,
                damaged_qty_milli: None,
                scrap_qty_milli: None,
                scrap_recovery_paise: None,
                labour_cost_paise: Some(labour),
                overhead_cost_paise: Some(overhead),
                labour_source: Some("ABSORBED_INTERNAL".into()),
                consumptions: vec![manufacturing::ProductionConsumptionInput {
                    material_item_id: self.raw.id.clone(),
                    planned_qty_milli: raw_units * 1_000,
                    actual_qty_milli: raw_units * 1_000,
                    wastage_qty_milli: None,
                }],
                notes: None,
                idempotency_key: self.idempotency_key("batch"),
            },
        )
        .unwrap();
        assert_eq!(batch.status, "IN_PROGRESS");
        assert_stock(conn, &self.raw.id, 0, 0, 0);
        assert_eq!(account_balance(conn, ACC_WIP, None), bill);
        assert_eq!(account_balance(conn, ACC_INVENTORY, None), 0);
        self.check_balances(conn);
        let complete = manufacturing::complete_production_batch(
            conn,
            manufacturing::CompleteProductionBatchInput {
                batch_id: batch.id,
                good_qty_milli: units * 1_000,
                wastage_qty_milli: Some(0),
                damaged_qty_milli: Some(0),
                scrap_qty_milli: None,
                scrap_recovery_paise: None,
                labour_cost_paise: Some(labour),
                overhead_cost_paise: Some(overhead),
                labour_source: Some("ABSORBED_INTERNAL".into()),
                completion_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert_eq!(complete.total_actual_cost_paise, product_cost);
        assert_stock(conn, &self.finished.id, units, 0, product_cost);
        assert_eq!(account_balance(conn, ACC_WIP, None), 0);
        assert_eq!(account_balance(conn, ACC_INVENTORY, None), product_cost);
        self.check_balances(conn);

        let sale_rate = product_cost / units + rng.gen_range(1..=500);
        let advance = rng.gen_range(0..=units * sale_rate / 2);
        let order = orders::create_order(
            conn,
            orders::CreateOrderInput {
                customer_id: self.customer.id.clone(),
                order_date: None,
                expected_delivery_date: None,
                reserve_stock: true,
                advance_paid_paise: Some(advance),
                advance_payment_method: Some("cash".into()),
                items: vec![orders::OrderItemInput {
                    item_id: Some(self.finished.id.clone()),
                    name: self.finished.name.clone(),
                    ordered_qty_milli: units * 1_000,
                    agreed_price_paise: sale_rate,
                    hsn_code: None,
                }],
                notes: None,
                idempotency_key: self.idempotency_key("order"),
            },
        )
        .unwrap();
        assert_stock(conn, &self.finished.id, units, units, product_cost);
        assert_eq!(
            account_balance(conn, ACC_ORDER_ADVANCE, Some(&self.customer.id)),
            -advance
        );
        self.check_balances(conn);

        let first_dispatch = rng.gen_range(1..units);
        let mut remaining_advance = advance;
        let mut remaining_units = units;
        for (index, dispatched) in [first_dispatch, units - first_dispatch]
            .into_iter()
            .enumerate()
        {
            let input = orders::DispatchOrderInput {
                order_id: order.id.clone(),
                dispatch_date: None,
                outward_freight_paise: None,
                paid_on_dispatch_paise: None,
                payment_method: None,
                items: vec![orders::DispatchOrderItemInput {
                    order_item_id: order.items[0].id.clone(),
                    dispatch_qty_milli: dispatched * 1_000,
                }],
                notes: None,
                idempotency_key: self.idempotency_key(&format!("dispatch_{index}")),
            };
            let updated = orders::dispatch_order(conn, input.clone()).unwrap();
            assert_eq!(
                orders::dispatch_order(conn, input)
                    .unwrap()
                    .dispatches
                    .len(),
                index + 1
            );
            let billed = dispatched * sale_rate;
            let advance_used = remaining_advance.min(billed);
            remaining_advance -= advance_used;
            remaining_units -= dispatched;
            *self.expected_ar += billed - advance_used;
            *self.expected_cogs += dispatched * (product_cost / units);
            assert_stock(
                conn,
                &self.finished.id,
                remaining_units,
                remaining_units,
                remaining_units * (product_cost / units),
            );
            assert_eq!(
                account_balance(conn, ACC_INVENTORY, None),
                remaining_units * (product_cost / units)
            );
            assert_eq!(
                account_balance(conn, ACC_ORDER_ADVANCE, Some(&self.customer.id)),
                -remaining_advance
            );
            self.check_balances(conn);

            if index == 0 {
                let sale = updated.dispatches[0].sale_transaction_id.clone().unwrap();
                let automatic = rng.gen_bool(0.75);
                let expected = if automatic {
                    format!("INV-{:04}", *self.next_invoice)
                } else {
                    format!("CUSTOM-{}", self.case)
                };
                let explicit = if !automatic || rng.gen_bool(0.5) {
                    Some(expected.clone())
                } else {
                    None
                };
                let invoice = GenerateLinkedInvoiceInput {
                    invoice_number: explicit,
                    sale_transaction_id: sale.clone(),
                    dc_number: String::new(),
                    order_number: order.order_no.clone(),
                    vehicle_number: String::new(),
                    waybill_number: String::new(),
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                };
                let (_, record) =
                    exports::generate_linked_invoice_pdf(conn, invoice.clone()).unwrap();
                assert_eq!(record.invoice_number, expected);
                assert_eq!(record.sale_transaction_id.as_deref(), Some(sale.as_str()));
                assert_eq!(record.grand_total_paise, billed);
                assert!(matches!(
                    exports::generate_linked_invoice_pdf(conn, invoice),
                    Err(AppError::Conflict(_))
                ));
                if automatic {
                    *self.next_invoice += 1;
                }
                assert_eq!(
                    exports::get_next_invoice_number(conn).unwrap(),
                    format!("INV-{:04}", *self.next_invoice)
                );
                assert_eq!(
                    business::get_business_profile(conn)
                        .unwrap()
                        .invoice_next_seq,
                    *self.next_invoice
                );
                self.check_balances(conn);
            }
        }

        let customer_paid = rng.gen_range(1..=units * sale_rate - advance);
        let payment = CreatePaymentInput {
            customer_id: self.customer.id.clone(),
            payment_type: "received".into(),
            payment_method: "cash".into(),
            amount_paise: customer_paid,
            date: None,
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: self.idempotency_key("customer_payment"),
        };
        let (received, inserted) = ledger::create_payment(conn, payment.clone()).unwrap();
        assert!(inserted);
        let (duplicate, inserted) = ledger::create_payment(conn, payment).unwrap();
        assert!(!inserted);
        assert_eq!(received.id, duplicate.id);
        *self.expected_ar -= customer_paid;
        self.check_balances(conn);
    }
}

#[test]
fn generated_procure_manufacture_dispatch_and_settle_sequences() {
    let cases = match std::env::var("AQUASYNC_MIXED_CASES") {
        Ok(value) => value
            .parse::<usize>()
            .expect("AQUASYNC_MIXED_CASES must be a positive integer"),
        Err(std::env::VarError::NotPresent) => DEFAULT_CASES,
        Err(error) => panic!("Could not read AQUASYNC_MIXED_CASES: {error}"),
    };
    assert!(cases > 0, "AQUASYNC_MIXED_CASES must be positive");
    let mut rng = StdRng::seed_from_u64(SEED);
    for first in (0..cases).step_by(CASES_PER_DATABASE) {
        let dir = TempDir::new().unwrap();
        let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
        let mut conn = open_connection(&paths.db_path).unwrap();
        run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
        let customer = create_party(&mut conn, "Synthetic buyer", "CUSTOMER");
        let supplier = create_party(&mut conn, "Synthetic supplier", "SUPPLIER");
        let raw = create_stock(&mut conn, "SYN-RAW", "RAW_MATERIAL");
        let finished = create_stock(&mut conn, "SYN-FIN", "FINISHED_GOOD");
        let (mut ar, mut ap, mut cogs, mut invoice) = (0, 0, 0, 1);
        for case in first..first.saturating_add(CASES_PER_DATABASE).min(cases) {
            let mut scenario = Scenario {
                case,
                customer: &customer,
                supplier: &supplier,
                raw: &raw,
                finished: &finished,
                expected_ar: &mut ar,
                expected_ap: &mut ap,
                expected_cogs: &mut cogs,
                next_invoice: &mut invoice,
            };
            if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                scenario.run(&mut conn, &mut rng)
            })) {
                eprintln!("reproduce with seed {SEED:#x}, case {case}");
                std::panic::resume_unwind(error);
            }
            if case % 16 == 15 {
                drop(conn);
                conn = open_connection(&paths.db_path).unwrap();
                scenario.check_balances(&conn);
            }
        }
        verify_db_integrity(&conn).unwrap();
        assert!(verify_foreign_keys(&conn).unwrap());
        assert_eq!(customers::count_balance_mismatches(&conn).unwrap(), 0);
    }
    println!("verified {cases} procure-to-settlement sequences with seed {SEED:#x}");
}
