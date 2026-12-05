//! Phase 6 realistic scale, stress & performance benchmark tests:
//! Seeds thousands of records across customers, products, sales, payments, expenses, and payroll,
//! verifying exact accounting reconciliation and fast response times.

use hisab_desktop_lib::{
    models::*,
    services::{
        accounting, analytics, customer_export, customers, engine, expenses, health, labour,
        ledger, product_catalog, report_exports,
    },
    state::AppState,
};
use std::time::Instant;

#[test]
fn realistic_multi_year_business_volume_reconciles_and_performs_fast() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    let t_seed = Instant::now();
    let (sample_cust_id, customer_count, tx_target) = state
        .with_conn(|conn| {
            // Seed 30 products
            let mut prods = Vec::new();
            for p in 0..30 {
                let prod = product_catalog::upsert_product(
                    conn,
                    UpsertProductCatalogInput {
                        id: None,
                        name: format!("Product Item {p:02}"),
                        unit: Some("Pcs".into()),
                        default_sell_price_paise: Some(15_000 + p * 500),
                        default_direct_cost_paise: Some(Some(10_000 + p * 300)),
                        hsn_code: Some("8414".into()),
                        default_gst_bps: Some(1800),
                        is_active: Some(true),
                    },
                )?;
                prods.push(prod);
            }

            // Seed 120 customers
            let mut cust_ids = Vec::new();
            for c in 0..120 {
                let cust = customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Customer Party {c:03}"),
                        phone: Some(format!("98000{:05}", c)),
                        business_name: Some(format!("Business {c:03} Pvt Ltd")),
                        gst_number: None,
                        address: Some("India".into()),
                        notes: None,
                        opening_balance_paise: Some(if c % 5 == 0 { -25_000 } else { 10_000 }),
                        opening_date: Some("2025-04-01".into()),
                    },
                )?;
                cust_ids.push(cust.id);
            }

            // Seed 1,200 transactions (sales sent, sales received, payments received, payments given)
            for idx in 0..1200 {
                let cid = &cust_ids[idx % cust_ids.len()];
                let prod = &prods[idx % prods.len()];
                let day = 1 + (idx % 28);
                let month = 1 + (idx / 100) % 12;
                let date = format!("2025-{month:02}-{day:02}");

                if idx % 3 == 0 {
                    ledger::create_payment(
                        conn,
                        CreatePaymentInput {
                            customer_id: cid.clone(),
                            payment_type: if idx % 6 == 0 { "paid".into() } else { "received".into() },
                            payment_method: match idx % 4 {
                                0 => "cash".into(),
                                1 => "upi".into(),
                                2 => "bank".into(),
                                _ => "cheque".into(),
                            },
                            amount_paise: 12_500 + (idx as i64 % 7) * 2_500,
                            reference_no: format!("REF-{idx:04}"),
                            date: Some(date),
                            notes: None,
                            receipt_attachment_id: None,
                            idempotency_key: format!("scale-pay-{idx:05}"),
                            allow_duplicate: true,
                        },
                    )?;
                } else {
                    engine::post_sale(
                        conn,
                        PostSaleInput {
                            customer_id: cid.clone(),
                            sale_type: if idx % 10 == 1 { "received".into() } else { "sent".into() },
                            items: vec![SaleItemInput {
                                product_id: Some(prod.id.clone()),
                                name: prod.name.clone(),
                                unit: "Pcs".into(),
                                qty_milli: ((idx as i64 % 5) + 1) * 1_000,
                                price_paise: prod.default_sell_price_paise,
                                discount_paise: 0,
                                tax_bps: 0,
                                hsn_code: prod.hsn_code.clone(),
                                direct_cost_paise: prod.default_direct_cost_paise,
                            }],
                            transportation_cost_paise: if idx % 4 == 0 { 5_000 } else { 0 },
                            bill_discount_paise: 0,
                            cgst_paise: 0,
                            sgst_paise: 0,
                            igst_paise: 0,
                            paid_amount_paise: if idx % 5 == 0 { 10_000 } else { 0 },
                            payment_method: if idx % 5 == 0 { Some("upi".into()) } else { None },
                            reference_no: String::new(),
                            date: Some(date),
                            receipt_attachment_id: None,
                            idempotency_key: format!("scale-sale-{idx:05}"),
                            notes: String::new(),
                        },
                    )?;
                }
            }

            // Seed 150 expenses
            for e in 0..150 {
                expenses::create_expense(
                    conn,
                    CreateExpenseInput {
                        expense_date: Some(format!("2025-{:02}-{:02}", 1 + (e % 12), 1 + (e % 28))),
                        category: if e % 2 == 0 { "Transport".into() } else { "Rent".into() },
                        description: format!("Expense #{e}"),
                        amount_paise: 25_000 + (e as i64) * 100,
                        payment_method: "bank".into(),
                        is_paid: e % 4 != 0,
                        vendor_name: None,
                        receipt_attachment_id: None,
                        notes: None,
                        idempotency_key: Some(format!("scale-exp-{e:04}")),
                    },
                )?;
            }

            // Seed 15 workers with attendance
            for w in 0..15 {
                let wid = labour::create_labour_staff(
                    conn,
                    CreateLabourInput {
                        name: format!("Worker {w:02}"),
                        role: Some("Staff".into()),
                        phone: None,
                        wage_type: Some(if w % 3 == 0 { "MONTHLY".into() } else { "DAILY".into() }),
                        salary_paise: if w % 3 == 0 { 1_800_000 } else { 60_000 },
                        notes: None,
                    },
                )?;
                labour::mark_attendance(
                    conn,
                    MarkAttendanceInput {
                        date: "2025-12-01".into(),
                        records: vec![AttendanceItemInput {
                            labour_id: wid,
                            status: "present".into(),
                            overtime_paise: 0,
                        }],
                    },
                )?;
            }

            Ok((cust_ids[0].clone(), cust_ids.len(), 1200usize))
        })
        .unwrap();
    let seed_ms = t_seed.elapsed().as_millis();

    state
        .with_conn(|conn| {
            let t_dash = Instant::now();
            let dash = analytics::get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let dash_ms = t_dash.elapsed().as_millis();
            assert!(dash.total_sales_sent_paise > 0);
            assert_eq!(dash.recent_transactions.len(), 10);

            let t_ana = Instant::now();
            let ana = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            let ana_ms = t_ana.elapsed().as_millis();
            assert_eq!(ana.customer_balances.len(), customer_count);

            let t_bal = Instant::now();
            let mismatches = health::count_balance_mismatches(conn)?;
            let tb = accounting::get_trial_balance(conn, None)?;
            let recon_ms = t_bal.elapsed().as_millis();
            assert_eq!(mismatches, 0, "Zero customer balance drift allowed");
            assert!(tb.is_balanced, "Trial balance must always stay balanced");

            let t_exp = Instant::now();
            let pdf = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: sample_cust_id,
                    ..Default::default()
                },
            )?;
            let sales_xlsx =
                report_exports::export_sales_register_xlsx(conn, &TransactionFilter::default())?;
            let export_ms = t_exp.elapsed().as_millis();
            assert!(pdf.size_bytes > 500);
            assert!(sales_xlsx.size_bytes > 500);

            println!(
                "BENCHMARK OK ({} customers, {} txns): seed={}ms dash={}ms analysis={}ms recon={}ms exports={}ms",
                customer_count, tx_target, seed_ms, dash_ms, ana_ms, recon_ms, export_ms
            );
            assert!(dash_ms < 500, "Dashboard too slow: {dash_ms}ms");
            assert!(ana_ms < 1000, "Analysis too slow: {ana_ms}ms");
            Ok(())
        })
        .unwrap();
}
