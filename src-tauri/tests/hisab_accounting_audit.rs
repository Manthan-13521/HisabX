//! Independent Expected-Value Accounting Audit Suite for Hisab Desktop.
//!
//! Independently computes expected double-entry GL, accrual P&L, cash flow,
//! receivables/payables, GST exclusion, sales returns vs purchases, partial/missing
//! unit cost completeness, and cross-financial-year / carry-forward consistency.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use hisab_desktop_lib::{
    auth::hash_password,
    models::{
        AnalysisExportInput, CreateAdjustmentInput, CreateCustomerInput, CreateExpenseInput,
        CreateLabourInput, CreatePaymentInput, DateRangeFilter, PayLabourInput, PostSaleInput,
        ReverseTransactionInput, SaleItemInput, TransactionFilter,
    },
    services::{
        accounting::{get_cash_flow, get_profit_and_loss, get_trial_balance},
        analytics::{get_analysis, get_dashboard_stats},
        customers::{create_customer, get_customer_detail},
        data_management::{
            execute_cleanup, preview_cleanup, CARRY_FORWARD_CONFIRMATION_PHRASE,
            CleanupExecuteRequest, CleanupPreviewRequest,
        },
        engine::{create_adjustment, post_sale, reverse_transaction},
        expenses::{create_expense, mark_expense_paid},
        health::count_balance_mismatches,
        labour::{create_labour_staff, pay_labour},
        ledger::{create_payment, list_payments_with_summary},
        report_exports::{
            export_analysis_pdf, export_analysis_xlsx, export_payments_register_pdf,
            export_sales_register_pdf,
        },
    },
    state::AppState,
};
use tempfile::TempDir;

fn setup_audit_state() -> (TempDir, AppState, String) {
    let dir = TempDir::new().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    let account_id = state
        .with_conn(|conn| {
            let hash = hash_password("OwnerPin@2026")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [hash],
            )?;
            let id: String =
                conn.query_row("SELECT id FROM auth_account WHERE username = 'business'", [], |r| r.get(0))?;
            Ok(id)
        })
        .unwrap();
    (dir, state, account_id)
}

#[test]
fn audit_real_world_1000_fans_accrual_vs_cashflow_and_recovery_invariance() {
    let (_dir, state, _account_id) = setup_audit_state();

    state
        .with_conn(|conn| {
            let buyer = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Fan Distributor".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: None,
                },
            )?;

            // Sell 1,000 fans on credit @ Rs 550, manufacturing unit cost @ Rs 500
            let sale = post_sale(
                conn,
                PostSaleInput {
                    customer_id: buyer.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Ceiling Fan".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000_000,      // 1,000 units
                        price_paise: 55_000,       // Rs 550
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: Some(50_000), // Rs 500
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-06-10".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "fan-sale-1000".into(),
                },
            )?;
            assert_eq!(sale.total_paise, 55_000_000);
            assert_eq!(sale.total_direct_cost_paise, 50_000_000);
            assert_eq!(sale.gross_profit_paise, 5_000_000);

            // Customer payment received: Rs 3,00,000
            create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: buyer.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise: 30_000_000,
                    reference_no: "NEFT-01".into(),
                    date: Some("2026-06-10".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "fan-pay-1".into(),
                    allow_duplicate: false,
                },
            )?;

            // Business expenses paid: Rs 20,000
            create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-06-10".into()),
                    category: "Electricity".into(),
                    description: "Factory power".into(),
                    amount_paise: 2_000_000,
                    payment_method: "bank".into(),
                    is_paid: true,
                    vendor_name: None,
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("fan-exp-1".into()),
                },
            )?;

            // Payroll paid (not in manufacturing cost): Rs 10,000
            let worker_id = create_labour_staff(
                conn,
                CreateLabourInput {
                    name: "Dispatch Staff".into(),
                    role: Some("Dispatch".into()),
                    phone: None,
                    wage_type: Some("MONTHLY".into()),
                    salary_paise: 1_000_000,
                    notes: None,
                },
            )?;
            pay_labour(
                conn,
                PayLabourInput {
                    labour_id: worker_id,
                    month: Some("2026-06".into()),
                    amount_paise: 1_000_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-06-10".into()),
                    notes: None,
                    idempotency_key: Some("fan-payroll-1".into()),
                },
            )?;

            // Independent Expected Values (paise):
            // Net revenue = 5,50,000 = 55,000,000
            // Gross profit = 5,50,000 - 5,00,000 = 50,000 = 5,000,000
            // Net profit before tax = 50,000 - 20,000 - 10,000 = 20,000 = 2,000,000
            // Customer receivable = 5,50,000 - 3,00,000 = 2,50,000 = 25,000,000
            // Net cash flow = 3,00,000 - 20,000 - 10,000 = 2,70,000 = 27,000,000
            let pnl = get_profit_and_loss(conn, None, None)?;
            let cf = get_cash_flow(conn, None, None)?;
            let dash = get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let det = get_customer_detail(conn, &buyer.id)?;
            let tb = get_trial_balance(conn, None)?;

            assert_eq!(pnl.net_revenue_paise, 55_000_000);
            assert!(pnl.has_complete_cost_data);
            assert_eq!(pnl.gross_profit_paise, 5_000_000);
            assert_eq!(pnl.net_profit_paise, 2_000_000);
            assert_eq!(det.financials.current_balance_paise, 25_000_000);
            assert_eq!(dash.total_sales_sent_paise, 55_000_000);
            assert_eq!(dash.total_receivables_paise, 25_000_000);
            assert_eq!(cf.net_cash_flow_paise, 27_000_000);
            assert_eq!(dash.net_cash_movement_paise, 27_000_000);
            assert!(tb.is_balanced);
            assert_eq!(count_balance_mismatches(conn)?, 0);

            // Tomorrow: customer pays remaining Rs 2,50,000
            create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: buyer.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 25_000_000,
                    reference_no: "UPI-02".into(),
                    date: Some("2026-06-11".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "fan-pay-2".into(),
                    allow_duplicate: false,
                },
            )?;

            let pnl2 = get_profit_and_loss(conn, None, None)?;
            let cf2 = get_cash_flow(conn, None, None)?;
            let dash2 = get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let det2 = get_customer_detail(conn, &buyer.id)?;
            let tb2 = get_trial_balance(conn, None)?;

            assert_eq!(pnl2.net_revenue_paise, 55_000_000, "Recovery must not create new revenue");
            assert_eq!(pnl2.gross_profit_paise, 5_000_000, "Recovery must not change gross profit");
            assert_eq!(pnl2.net_profit_paise, 2_000_000, "Recovery must not change net profit");
            assert_eq!(det2.financials.current_balance_paise, 0);
            assert_eq!(dash2.total_receivables_paise, 0);
            assert_eq!(cf2.net_cash_flow_paise, 52_000_000);
            assert_eq!(dash2.net_cash_movement_paise, 52_000_000);
            assert!(tb2.is_balanced);
            Ok(())
        })
        .unwrap();
}

#[test]
fn audit_gst_discounts_openings_and_sales_returns_vs_purchases() {
    let (_dir, state, _account_id) = setup_audit_state();

    state
        .with_conn(|conn| {
            // 1. Opening balances must affect ledger balance only, NEVER revenue/profit/cashflow
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Metro Retail".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(5_000_000), // Rs 50,000 receivable
                    opening_date: Some("2026-04-01".into()),
                },
            )?;
            let supplier = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Coil Supplier".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(-3_000_000), // Rs 30,000 payable
                    opening_date: Some("2026-04-01".into()),
                },
            )?;

            let pnl0 = get_profit_and_loss(conn, None, None)?;
            let cf0 = get_cash_flow(conn, None, None)?;
            let dash0 = get_dashboard_stats(conn, &DateRangeFilter::default())?;
            assert_eq!(pnl0.net_revenue_paise, 0);
            assert_eq!(pnl0.net_profit_paise, 0);
            assert_eq!(cf0.net_cash_flow_paise, 0);
            assert_eq!(dash0.total_sales_sent_paise, 0);
            assert_eq!(dash0.total_receivables_paise, 5_000_000);
            assert_eq!(dash0.total_payables_paise, 3_000_000);

            // 2. Sale with line discount, bill discount, transport, and 18% GST:
            // Line 1: 100 x Rs 1,000 = Rs 1,00,000 - line disc Rs 5,000 = Rs 95,000 (cost Rs 600 x 100 = Rs 60,000)
            // Bill discount = Rs 5,000 -> Net product sales (ex-GST) = Rs 90,000 (9,000,000p)
            // Transport = Rs 2,000 (200,000p); CGST 9% + SGST 9% on 92,000 = 8,28,000p + 8,28,000p = 1,656,000p
            // Grand total billed to customer = 10,856,000p (Rs 1,08,560)
            post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Motor Unit".into(),
                        unit: "Pcs".into(),
                        qty_milli: 100_000,
                        price_paise: 100_000,
                        discount_paise: 500_000,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(60_000),
                    }],
                    transportation_cost_paise: 200_000,
                    bill_discount_paise: 500_000,
                    cgst_paise: 828_000,
                    sgst_paise: 828_000,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-10".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "gst-sale-1".into(),
                },
            )?;

            // 3. Purchase from supplier (Rs 40,000): must NOT enter COGS or reduce sales
            post_sale(
                conn,
                PostSaleInput {
                    customer_id: supplier.id.clone(),
                    sale_type: "received".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Copper Wire".into(),
                        unit: "Kg".into(),
                        qty_milli: 40_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: None,
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 1_000_000, // Rs 10,000 inline cash out
                    payment_method: Some("cash".into()),
                    reference_no: "".into(),
                    date: Some("2026-04-11".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "purchase-1".into(),
                },
            )?;

            // 4. Sales return from customer: 10 x Rs 900 net = Rs 9,000 ex-GST + 18% GST Rs 1,620 = Rs 10,620
            // Returned COGS = 10 x Rs 600 = Rs 6,000 (600,000p)
            post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sales_return".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Motor Unit".into(),
                        unit: "Pcs".into(),
                        qty_milli: 10_000,
                        price_paise: 90_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(60_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 81_000,
                    sgst_paise: 81_000,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-12".into()),
                    notes: "Defective batch".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "sales-ret-1".into(),
                },
            )?;

            // Independent Expected Values:
            // Gross Sales (after discounts, ex-GST) = 9,000,000
            // Sales Returns (ex-GST) = 900,000
            // Net Sales = 8,100,000 (Rs 81,000)
            // Freight = 200,000 (Rs 2,000) -> Net Revenue = 8,300,000 (Rs 83,000)
            // COGS = 6,000,000 - 600,000 = 5,400,000 (Rs 54,000) -> Gross Profit = 2,900,000 (Rs 29,000)
            // Customer receivable = 5,000,000 + 10,856,000 - 1,062,000 = 14,794,000
            // Supplier payable = 3,000,000 + (4,000,000 - 1,000,000) = 6,000,000
            // Net Cash Flow = -1,000,000 (inline paid on purchase)
            let ana = get_analysis(conn, &DateRangeFilter::default())?;
            let dash = get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let cust_det = get_customer_detail(conn, &cust.id)?;
            let sup_det = get_customer_detail(conn, &supplier.id)?;
            let tb = get_trial_balance(conn, None)?;

            assert_eq!(ana.profit_and_loss.gross_sales_paise, 9_000_000);
            assert_eq!(ana.profit_and_loss.sales_returns_paise, 900_000);
            assert_eq!(ana.profit_and_loss.sales_revenue_paise, 8_100_000);
            assert_eq!(dash.total_sales_sent_paise, 8_100_000, "Dashboard Total Sales must exclude GST & returns");
            assert_eq!(ana.profit_and_loss.net_revenue_paise, 8_300_000);
            assert_eq!(ana.profit_and_loss.recorded_direct_cost_paise, 5_400_000);
            assert!(ana.profit_and_loss.has_complete_cost_data);
            assert_eq!(ana.profit_and_loss.gross_profit_paise, 2_900_000);
            assert_eq!(ana.profit_and_loss.net_profit_paise, 2_900_000);
            assert_eq!(cust_det.financials.current_balance_paise, 14_794_000);
            assert_eq!(sup_det.financials.current_balance_paise, -6_000_000);
            assert_eq!(ana.cash_flow.net_cash_flow_paise, -1_000_000);

            // Top Products must reflect bill discount & sales returns cleanly (8,100,000 paise, 90 units)
            assert_eq!(ana.top_products.len(), 1);
            assert_eq!(ana.top_products[0].total_revenue_paise, 8_100_000);
            assert_eq!(ana.top_products[0].total_sold_milli, 90_000);
            // Trend data excludes GST and subtracts COGS
            let total_trend_sales: i64 = ana.trend_data.iter().map(|t| t.sales_paise).sum();
            assert_eq!(total_trend_sales, 8_100_000);

            assert!(tb.is_balanced);
            assert_eq!(count_balance_mismatches(conn)?, 0);
            Ok(())
        })
        .unwrap();
}

#[test]
fn audit_partial_and_missing_unit_costs_flag_incomplete_profit_and_exports() {
    let (_dir, state, _account_id) = setup_audit_state();

    state
        .with_conn(|conn| {
            let cust = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Partial Cost Party".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            let tx = post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: None,
                            name: "Costed Motor".into(),
                            unit: "Pcs".into(),
                            qty_milli: 2_000,
                            price_paise: 100_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "".into(),
                            direct_cost_paise: Some(60_000),
                        },
                        SaleItemInput {
                            product_id: None,
                            name: "Uncosted Stand".into(),
                            unit: "Pcs".into(),
                            qty_milli: 1_000,
                            price_paise: 50_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "".into(),
                            direct_cost_paise: None,
                        },
                    ],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-05-01".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "partial-cost-1".into(),
                },
            )?;
            // Partial-cost transaction must NOT persist fabricated per-tx gross_profit
            assert_eq!(tx.gross_profit_paise, 0);
            let status: String = conn.query_row(
                "SELECT cost_status FROM transactions WHERE id = ?1",
                [&tx.tx_id],
                |r| r.get(0),
            )?;
            assert_eq!(status, "PARTIAL_COST");

            let pnl = get_profit_and_loss(conn, None, None)?;
            assert!(!pnl.has_complete_cost_data);
            assert_eq!(pnl.costed_lines_count, 1);
            assert_eq!(pnl.uncosted_lines_count, 1);

            let pdf = export_analysis_pdf(
                conn,
                &AnalysisExportInput {
                    section: "pnl".into(),
                    start_date: None,
                    end_date: None,
                },
            )?;
            let pdf_txt = String::from_utf8_lossy(&BASE64.decode(&pdf.data_b64).unwrap()).to_string();
            assert!(pdf_txt.contains("Incomplete - Missing Unit Cost"));

            let xlsx = export_analysis_xlsx(
                conn,
                &AnalysisExportInput {
                    section: "overview".into(),
                    start_date: None,
                    end_date: None,
                },
            )?;
            assert!(BASE64.decode(&xlsx.data_b64).unwrap().starts_with(b"PK\x03\x04"));
            Ok(())
        })
        .unwrap();
}

#[test]
fn audit_cross_fy_reconciliation_carry_forward_cutoff_and_register_parity() {
    let (_dir, state, account_id) = setup_audit_state();

    state
        .with_conn(|conn| {
            let party = create_customer(
                conn,
                CreateCustomerInput {
                    name: "Cross FY Party".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(1_000_000), // Rs 10,000
                    opening_date: Some("2026-03-01".into()),
                },
            )?;

            // FY 2025-26: 2026-03-20 sale Rs 2,00,000 (cost Rs 1,40,000) + GST 18% (Rs 36,000 -> total Rs 2,36,000)
            // Paid Rs 1,00,000
            let s1 = post_sale(
                conn,
                PostSaleInput {
                    customer_id: party.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Pump A".into(),
                        unit: "Pcs".into(),
                        qty_milli: 20_000,
                        price_paise: 1_000_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(700_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 1_800_000,
                    sgst_paise: 1_800_000,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-03-20".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "xfy-sale-01".into(),
                },
            )?;
            create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: party.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise: 10_000_000,
                    reference_no: "UTR-X1".into(),
                    date: Some("2026-03-25".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "xfy-pay-001".into(),
                    allow_duplicate: false,
                },
            )?;

            // Unpaid expense in FY 25-26 (2026-03-31 Rs 15,000), settled in FY 26-27 (2026-04-02)
            let exp = create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-03-31".into()),
                    category: "Rent".into(),
                    description: "March godown rent".into(),
                    amount_paise: 1_500_000,
                    payment_method: "bank".into(),
                    is_paid: false,
                    vendor_name: None,
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("xfy-exp-001".into()),
                },
            )?;
            mark_expense_paid(conn, &exp.id, Some("bank"), Some("2026-04-02"))?;

            // FY 2026-27: 2026-04-05 Sales Return Rs 50,000 ex-GST + Rs 9,000 GST = Rs 59,000, cost Rs 35,000
            // Plus 2026-04-10 Adjustment Payable (write-off) Rs 5,000
            let sr = post_sale(
                conn,
                PostSaleInput {
                    customer_id: party.id.clone(),
                    sale_type: "sales_return".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Pump A".into(),
                        unit: "Pcs".into(),
                        qty_milli: 5_000,
                        price_paise: 1_000_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(700_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 450_000,
                    sgst_paise: 450_000,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-05".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "xfy-sret-01".into(),
                },
            )?;
            let adj = create_adjustment(
                conn,
                CreateAdjustmentInput {
                    customer_id: party.id.clone(),
                    direction: "payable".into(),
                    amount_paise: 500_000,
                    date: Some("2026-04-10".into()),
                    notes: "Rebate".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "xfy-adj-001".into(),
                },
            )?;
            // Reverse a mistaken sale then verify it nets to zero
            let mistaken = post_sale(
                conn,
                PostSaleInput {
                    customer_id: party.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Temp".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 100_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: Some(50_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-11".into()),
                    notes: "".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "xfy-mistake".into(),
                },
            )?;
            reverse_transaction(
                conn,
                ReverseTransactionInput {
                    original_tx_id: mistaken.tx_id,
                    reason: "Duplicate entry".into(),
                    date: Some("2026-04-11".into()),
                    idempotency_key: "xfy-rev-mistake".into(),
                },
            )?;
            let _ = (s1, sr, adj);

            // Capture baseline cross-FY figures BEFORE Carry Forward Balance
            let fy25_before = get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2025-04-01".into()),
                    end_date: Some("2026-03-31".into()),
                },
            )?;
            let fy26_before = get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-04-01".into()),
                    end_date: Some("2027-03-31".into()),
                },
            )?;
            let all_before = get_analysis(conn, &DateRangeFilter::default())?;
            let dash_before = get_dashboard_stats(conn, &DateRangeFilter::default())?;
            let expected_bal = 1_000_000 + 23_600_000 - 10_000_000 - 5_900_000 - 500_000;
            assert_eq!(get_customer_detail(conn, &party.id)?.financials.current_balance_paise, expected_bal);

            // FY 25-26 expected: Net sales 20,000,000; COGS 14,000,000; Gross 6,000,000; OpEx 1,500,000; Net Profit 4,500,000; Cash Flow 10,000,000
            assert_eq!(fy25_before.profit_and_loss.sales_revenue_paise, 20_000_000);
            assert_eq!(fy25_before.profit_and_loss.gross_profit_paise, 6_000_000);
            assert_eq!(fy25_before.profit_and_loss.net_profit_paise, 4_500_000);
            assert_eq!(fy25_before.cash_flow.net_cash_flow_paise, 10_000_000);

            // FY 26-27 expected: Sales returns 5,000,000 -> sales_revenue -5,000,000; COGS -3,500,000; Gross -1,500,000; Adj -500,000 -> Net Profit -2,000,000; Cash Flow -1,500,000
            assert_eq!(fy26_before.profit_and_loss.sales_returns_paise, 5_000_000);
            assert_eq!(fy26_before.profit_and_loss.sales_revenue_paise, -5_000_000);
            assert_eq!(fy26_before.profit_and_loss.net_profit_paise, -2_000_000);
            assert_eq!(fy26_before.cash_flow.net_cash_flow_paise, -1_500_000);

            let sr_pdf_before = export_sales_register_pdf(conn, &TransactionFilter::default())?;
            let sr_before_text = String::from_utf8_lossy(&BASE64.decode(&sr_pdf_before.data_b64).unwrap()).to_string();
            assert!(sr_before_text.contains("TOTALS"));
            assert!(sr_before_text.contains("Sales Return"));

            // Execute Carry Forward Balance on party (archives GST-protected records & resets active counters)
            let prev = preview_cleanup(
                conn,
                CleanupPreviewRequest {
                    operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
                    customer_id: Some(party.id.clone()),
                    cutoff_date: None,
                    period_key: None,
                    period_label: None,
                    start_date: None,
                    end_date: None,
                    notes: None,
                },
            )?;
            assert!(prev.can_execute);
            execute_cleanup(
                conn,
                &state.paths,
                &account_id,
                CleanupExecuteRequest {
                    preview_id: prev.preview_id,
                    pin: "OwnerPin@2026".into(),
                    confirmation_phrase: CARRY_FORWARD_CONFIRMATION_PHRASE.into(),
                    acknowledge_backup_copies: true,
                },
            )?;

            // Verify Carry Forward preserved balance, zeroed active party counters, and changed ZERO FY/CY/All-Time numbers
            let det_after = get_customer_detail(conn, &party.id)?;
            assert_eq!(det_after.financials.current_balance_paise, expected_bal);
            assert_eq!(det_after.financials.product_sent_paise, 0);

            let fy25_after = get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2025-04-01".into()),
                    end_date: Some("2026-03-31".into()),
                },
            )?;
            let fy26_after = get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-04-01".into()),
                    end_date: Some("2027-03-31".into()),
                },
            )?;
            let all_after = get_analysis(conn, &DateRangeFilter::default())?;
            let dash_after = get_dashboard_stats(conn, &DateRangeFilter::default())?;

            assert_eq!(fy25_after.profit_and_loss.sales_revenue_paise, fy25_before.profit_and_loss.sales_revenue_paise);
            assert_eq!(fy25_after.profit_and_loss.net_profit_paise, fy25_before.profit_and_loss.net_profit_paise);
            assert_eq!(fy25_after.cash_flow.net_cash_flow_paise, fy25_before.cash_flow.net_cash_flow_paise);
            assert_eq!(fy26_after.profit_and_loss.sales_revenue_paise, fy26_before.profit_and_loss.sales_revenue_paise);
            assert_eq!(fy26_after.profit_and_loss.net_profit_paise, fy26_before.profit_and_loss.net_profit_paise);
            assert_eq!(fy26_after.cash_flow.net_cash_flow_paise, fy26_before.cash_flow.net_cash_flow_paise);
            assert_eq!(all_after.profit_and_loss.net_profit_paise, all_before.profit_and_loss.net_profit_paise);
            assert_eq!(dash_after.total_sales_sent_paise, dash_before.total_sales_sent_paise);
            assert_eq!(dash_after.payments_received_paise, dash_before.payments_received_paise);
            assert!(get_trial_balance(conn, None)?.is_balanced);

            // Payments register Net Cashflow must include historical totals cleanly
            let pay_reg = list_payments_with_summary(conn, &TransactionFilter::default())?;
            assert_eq!(
                pay_reg.summary.net_cashflow_paise,
                (pay_reg.summary.total_receipts_paise + pay_reg.summary.historical_receipts_paise)
                    - (pay_reg.summary.total_disbursements_paise + pay_reg.summary.historical_disbursements_paise)
            );
            let sr_pdf = export_sales_register_pdf(conn, &TransactionFilter::default())?;
            let pr_pdf = export_payments_register_pdf(conn, &TransactionFilter::default())?;
            let sr_after_text = String::from_utf8_lossy(&BASE64.decode(&sr_pdf.data_b64).unwrap()).to_string();
            let pr_after_text = String::from_utf8_lossy(&BASE64.decode(&pr_pdf.data_b64).unwrap()).to_string();
            assert!(sr_after_text.contains("Product Sent"));
            assert!(sr_after_text.contains("2,36,000.00"));
            assert!(pr_after_text.contains("1,00,000.00"));
            Ok(())
        })
        .unwrap();
}
