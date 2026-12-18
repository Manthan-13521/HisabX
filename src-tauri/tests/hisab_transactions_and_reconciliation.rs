//! Phase 2 & Phase 3 tests: Financial accounting, customer receivable/payable symmetry,
//! idempotency, reversals, expenses, payroll, GST/Non-GST & linked invoices, P&L vs Cash Flow,
//! Trial Balance reconciliation, and balance integrity checks.

use hisab_desktop_lib::{
    error::AppError,
    models::*,
    services::{
        accounting, analytics, customers, engine, expenses, exports, health, labour, ledger,
        product_catalog,
    },
    state::AppState,
};

#[test]
fn customer_opening_sales_received_payments_adjustments_and_reversals() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            // 1. Customer A starts with +1,000 receivable opening balance
            let ca = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Sharma Traders".into(),
                    phone: Some("9876543210".into()),
                    business_name: Some("Sharma Electricals".into()),
                    gst_number: Some("27AABCS1234F1Z5".into()),
                    address: Some("Pune".into()),
                    notes: None,
                    opening_balance_paise: Some(100_000),
                    opening_date: Some("2026-01-01".into()),
                },
            )?;
            assert_eq!(ca.current_due_paise, 100_000);

            // 2. Multi-item Product Sent with discount + transport + GST + partial inline payment
            // Item 1: 4 x 1250 = 5000 (500_000p) - disc 200 (20_000p) = 480_000p
            // Item 2: 2 x 600  = 1200 (120_000p) = 120_000p
            // Subtotal = 600_000p; bill discount = 50_000p; transport = 30_000p; tax = 10_000 + 10_000 = 20_000p
            // Total = 600_000 - 50_000 + 30_000 + 20_000 = 600_000p (Rs. 6,000)
            // Inline paid = 200_000p (Rs. 2,000) -> adds +400_000p to receivable -> 500_000p
            let p1 = product_catalog::upsert_product(
                conn,
                UpsertProductCatalogInput {
                    id: None,
                    name: "High Speed Fan 24in".into(),
                    unit: Some("Pcs".into()),
                    default_sell_price_paise: Some(125_000),
                    default_direct_cost_paise: Some(Some(90_000)),
                    hsn_code: Some("8414".into()),
                    default_gst_bps: Some(1800),
                    is_active: Some(true),
                },
            )?;
            let sale_res = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: ca.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: Some(p1.id.clone()),
                            name: p1.name.clone(),
                            unit: "Pcs".into(),
                            qty_milli: 4_000,
                            price_paise: 125_000,
                            discount_paise: 20_000,
                            tax_bps: 0,
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(90_000),
                        },
                        SaleItemInput {
                            product_id: None,
                            name: "Wall Mount Kit".into(),
                            unit: "Set".into(),
                            qty_milli: 2_000,
                            price_paise: 60_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "".into(),
                            direct_cost_paise: None, // mixed costed/uncosted
                        },
                    ],
                    transportation_cost_paise: 30_000,
                    bill_discount_paise: 50_000,
                    cgst_paise: 10_000,
                    sgst_paise: 10_000,
                    igst_paise: 0,
                    paid_amount_paise: 200_000,
                    payment_method: Some("upi".into()),
                    reference_no: "UTR1001".into(),
                    date: Some("2026-01-05".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sale-sharma-001".into(),
                    notes: "Dispatch note".into(),
                },
            )?;
            assert_eq!(sale_res.total_paise, 600_000);
            assert!(sale_res.is_new);

            // Idempotency replay returns existing without mutating balance
            let replay = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: ca.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: Some(p1.id.clone()),
                        name: p1.name.clone(),
                        unit: "Pcs".into(),
                        qty_milli: 4_000,
                        price_paise: 125_000,
                        discount_paise: 20_000,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: Some(90_000),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-01-05".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sale-sharma-001".into(),
                    notes: "".into(),
                },
            )?;
            assert!(!replay.is_new);
            assert_eq!(replay.tx_id, sale_res.tx_id);

            // Product catalog auto-created "Wall Mount Kit" too
            let prods = product_catalog::list_products(conn, Some("Wall Mount"), false)?;
            assert_eq!(prods.len(), 1);

            // 3. Same customer returns/sends us goods ("Product Received") worth Rs. 7,000 (700_000p), paid 0 -> balance 500_000 - 700_000 = -200_000 (Rs. 2,000 Payable!)
            let recv = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: ca.id.clone(),
                    sale_type: "received".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Copper Winding Coils".into(),
                        unit: "Kg".into(),
                        qty_milli: 7_000,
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
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-01-06".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "recv-sharma-001".into(),
                    notes: "".into(),
                },
            )?;
            let det = customers::get_customer_detail(conn, &ca.id)?;
            assert_eq!(det.financials.current_balance_paise, -200_000);

            // 4. Reverse the Product Received transaction -> balance returns to +500_000; double reversal blocked
            engine::reverse_transaction(
                conn,
                ReverseTransactionInput {
                    original_tx_id: recv.tx_id.clone(),
                    reason: "Duplicate receipt".into(),
                    date: Some("2026-01-07".into()),
                    idempotency_key: "rev-recv-001".into(),
                },
            )?;
            let double_rev = engine::reverse_transaction(
                conn,
                ReverseTransactionInput {
                    original_tx_id: recv.tx_id.clone(),
                    reason: "Again".into(),
                    date: Some("2026-01-07".into()),
                    idempotency_key: "rev-recv-002".into(),
                },
            );
            assert!(matches!(double_rev, Err(AppError::Conflict(_))));
            let det2 = customers::get_customer_detail(conn, &ca.id)?;
            assert_eq!(det2.financials.current_balance_paise, 500_000);

            // 5. Payment Received 300_000p via bank + Payable Adjustment 50_000p -> 500_000 - 300_000 - 50_000 = 150_000p
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: ca.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise: 300_000,
                    reference_no: "NEFT-88".into(),
                    date: Some("2026-01-08".into()),
                    notes: Some("Part payment".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "pay-sharma-001".into(),
                    allow_duplicate: false,
                },
            )?;
            engine::create_adjustment(
                conn,
                CreateAdjustmentInput {
                    customer_id: ca.id.clone(),
                    direction: "payable".into(),
                    amount_paise: 50_000,
                    date: Some("2026-01-09".into()),
                    notes: "Credit note".into(),
                    receipt_attachment_id: None,
                    idempotency_key: "adj-sharma-001".into(),
                },
            )?;

            let final_det = customers::get_customer_detail(conn, &ca.id)?;
            assert_eq!(final_det.financials.current_balance_paise, 150_000);
            assert_eq!(health::count_balance_mismatches(conn)?, 0);

            // 6. Linked invoice does NOT duplicate customer balance or sales revenue
            let (_, inv) = exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: None,
                    sale_transaction_id: sale_res.tx_id.clone(),
                    is_gst_invoice: true,
                    cgst_bps: 900,
                    sgst_bps: 900,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            )?;
            assert_eq!(inv.linked_sale_tx_id.as_deref(), Some(sale_res.tx_id.as_str()));
            // Duplicate linked invoice rejected
            let dup_inv = exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: None,
                    sale_transaction_id: sale_res.tx_id.clone(),
                    is_gst_invoice: true,
                    cgst_bps: 900,
                    sgst_bps: 900,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            );
            assert!(matches!(dup_inv, Err(AppError::Conflict(_))));
            assert_eq!(
                customers::get_customer_detail(conn, &ca.id)?
                    .financials
                    .current_balance_paise,
                150_000
            );

            // Trial Balance must balance cleanly
            let tb = accounting::get_trial_balance(conn, None)?;
            assert!(tb.is_balanced);
            assert_eq!(tb.total_debit_paise, tb.total_credit_paise);
            Ok(())
        })
        .unwrap();
}

#[test]
fn expenses_payroll_and_analysis_distinguish_accrual_pnl_from_cash_flow() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            // Custom expense category + Paid expense + Unpaid expense
            let custom_cat = expenses::create_expense_category(
                conn,
                CreateExpenseCategoryInput {
                    name: "Packaging Tape".into(),
                },
            )?;
            assert_eq!(custom_cat.name, "Packaging Tape");

            let exp_paid = expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-02-01".into()),
                    category: "Rent".into(),
                    description: "Shop Rent".into(),
                    amount_paise: 1_000_000, // 10,000
                    payment_method: "bank".into(),
                    is_paid: true,
                    vendor_name: Some("Landlord".into()),
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("exp-rent-1".into()),
                },
            )?;
            let exp_unpaid = expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-02-02".into()),
                    category: "Packaging Tape".into(),
                    description: "Tape Boxes".into(),
                    amount_paise: 200_000, // 2,000 unpaid!
                    payment_method: "cash".into(),
                    is_paid: false,
                    vendor_name: None,
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("exp-tape-1".into()),
                },
            )?;

            // Payroll: Daily worker present 2 days @ 500 = 1,000 earned; advance 300; salary paid 700 (300 adv deducted)
            let worker_id = labour::create_labour_staff(
                conn,
                CreateLabourInput {
                    name: "Ramesh Kumar".into(),
                    role: Some("Helper".into()),
                    phone: None,
                    wage_type: Some("DAILY".into()),
                    salary_paise: 50_000, // Rs 500/day
                    notes: None,
                },
            )?;
            labour::mark_attendance(
                conn,
                MarkAttendanceInput {
                    date: "2026-02-03".into(),
                    records: vec![AttendanceItemInput {
                        labour_id: worker_id.clone(),
                        status: "present".into(),
                        overtime_paise: 0,
                    }],
                },
            )?;
            labour::mark_attendance(
                conn,
                MarkAttendanceInput {
                    date: "2026-02-04".into(),
                    records: vec![AttendanceItemInput {
                        labour_id: worker_id.clone(),
                        status: "present".into(),
                        overtime_paise: 0,
                    }],
                },
            )?;
            labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: worker_id.clone(),
                    amount_paise: 30_000, // Rs 300 advance cash out
                    entry_date: Some("2026-02-03".into()),
                    payment_method: Some("cash".into()),
                    notes: Some("Midweek advance".into()),
                    idempotency_key: None,
                },
            )?;
            labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: worker_id.clone(),
                    month: Some("2026-02".into()),
                    amount_paise: 70_000, // Rs 700 net cash out
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 30_000,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-02-05".into()),
                    notes: None,
                    idempotency_key: Some("pay-ramesh-1".into()),
                },
            )?;

            // Check Analysis P&L vs Cash Flow before marking unpaid expense paid
            let ana = analytics::get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-02-01".into()),
                    end_date: Some("2026-02-28".into()),
                },
            )?;
            // P&L operating expenses include BOTH paid + unpaid = 12,000 (1,200,000p)
            let overview = analytics::get_analysis_overview(
                conn,
                &DateRangeFilter::default(),
            )?;
            assert_eq!(overview.net_cash_flow_paise, ana.cash_flow.net_cash_flow_paise);
            assert_eq!(ana.profit_and_loss.operating_expenses_paise, 1_200_000);
            // Cash Flow expense payments include ONLY paid = 10,000 (1,000,000p)!
            assert_eq!(ana.cash_flow.expense_payments_paise, 1_000_000);
            // Payroll expense accrued = 100,000p (daily attendance), Cash paid = 70,000 salary + 30,000 adv = 100,000p
            assert_eq!(ana.profit_and_loss.payroll_expenses_paise, 100_000);
            assert_eq!(ana.cash_flow.payroll_payments_paise, 70_000);
            assert_eq!(ana.cash_flow.payroll_advances_paise, 30_000);

            // Now mark unpaid expense paid on 2026-02-10 -> Cash Out becomes 1,200,000p, P&L remains 1,200,000p (no double count!)
            expenses::mark_expense_paid(conn, &exp_unpaid.id, Some("upi"), Some("2026-02-10"))?;
            let ana2 = analytics::get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-02-01".into()),
                    end_date: Some("2026-02-28".into()),
                },
            )?;
            assert_eq!(ana2.profit_and_loss.operating_expenses_paise, 1_200_000);
            assert_eq!(ana2.cash_flow.expense_payments_paise, 1_200_000);

            // Reverse first expense -> P&L opex drops to 200_000
            expenses::reverse_expense(conn, &exp_paid.id, "Mistake")?;
            let ana3 = analytics::get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-02-01".into()),
                    end_date: Some("2026-02-28".into()),
                },
            )?;
            assert_eq!(ana3.profit_and_loss.operating_expenses_paise, 200_000);

            // Verify Trial Balance stays balanced across every expense & payroll posting
            let tb = accounting::get_trial_balance(conn, None)?;
            assert!(tb.is_balanced);
            assert_eq!(health::count_balance_mismatches(conn)?, 0);
            Ok(())
        })
        .unwrap();
}

#[test]
fn product_received_is_never_treated_as_cogs_and_missing_cost_is_disclosed() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Babu Enterprises".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            // Receive products worth Rs. 8,000
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "received".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Scrap Return".into(),
                        unit: "Kg".into(),
                        qty_milli: 10_000,
                        price_paise: 80_000,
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
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-03-01".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "recv-only-01".into(),
                    notes: "".into(),
                },
            )?;
            // Sell item with no direct cost recorded worth Rs. 5,000
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Uncosted Fan".into(),
                        unit: "Pcs".into(),
                        qty_milli: 5_000,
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
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-03-02".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sent-uncosted-01".into(),
                    notes: "".into(),
                },
            )?;

            let ana = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana.products_received_total_paise, 800_000);
            assert_eq!(ana.profit_and_loss.sales_revenue_paise, 500_000);
            assert_eq!(ana.profit_and_loss.recorded_direct_cost_paise, 0);
            assert!(!ana.profit_and_loss.has_complete_cost_data);
            assert_eq!(ana.profit_and_loss.costed_lines_count, 0);
            assert_eq!(ana.profit_and_loss.uncosted_lines_count, 1);
            assert_eq!(ana.profit_and_loss.net_profit_paise, 500_000);
            Ok(())
        })
        .unwrap();
}

#[test]
fn audit_invoice_rejection_does_not_create_party_or_persist_invalid_money() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::initialize(root.path().to_owned()).unwrap();
    state.with_conn(|conn| {
        let invoice = GenerateInvoiceInput {
            invoice_number: "AUDIT-1".into(), invoice_date: "2026-01-10".into(),
            is_gst_invoice: false, customer_id: None, customer_name: "Original customer".into(),
            customer_business_name: "".into(), customer_addr1: "".into(), customer_addr2: "".into(),
            customer_gst: "".into(), bdesc: "".into(), cgst_bps: 0, sgst_bps: 0, igst_bps: 0,
            discount_paise: 0, transportation_cost_paise: 0, paid_amount_paise: 0,
            payment_method: None, notes: None, terms: None, bank_name: "".into(),
            bank_branch: "".into(), bank_account: "".into(), bank_ifsc: "".into(),
            products: vec![InvoiceProductLine {
                product_id: None, desc: "Service".into(), unit: "Job".into(), hsn: "".into(),
                qty_milli: 1000, rate_paise: 100, discount_paise: 0, line_net_paise: None,
            }],
        };
        assert_eq!(exports::generate_invoice_pdf(conn, invoice.clone())?.1.grand_total_paise, 100);
        for (number, line_discount, bill_discount, freight, paid) in [
            ("AUDIT-1", 0, 0, 0, 0), // Duplicate number, attempted with a new customer.
            ("AUDIT-2", 101, 0, 2, 0), // Freight cannot hide an excessive line discount.
            ("AUDIT-3", 0, 101, 2, 0), // Freight cannot hide an excessive bill discount.
            ("AUDIT-4", 0, 0, 0, 101), // Paid above the invoice total.
        ] {
            let mut invalid = invoice.clone();
            invalid.invoice_number = number.into();
            invalid.customer_name = "Never created".into();
            invalid.products[0].discount_paise = line_discount;
            invalid.discount_paise = bill_discount;
            invalid.transportation_cost_paise = freight;
            invalid.paid_amount_paise = paid;
            assert!(exports::generate_invoice_pdf(conn, invalid).is_err(), "{number}");
            let parties: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            let invoices: i64 = conn.query_row("SELECT COUNT(*) FROM invoices", [], |r| r.get(0))?;
            assert_eq!((parties, invoices), (1, 1), "{number}");
        }
        Ok(())
    }).unwrap();
}

#[test]
fn audit_sale_tax_and_discount_totals_reject_overflow_before_writes() {
    let root = tempfile::tempdir().unwrap();
    let state = AppState::initialize(root.path().to_owned()).unwrap();
    state.with_conn(|conn| {
        let party = customers::create_customer(conn, CreateCustomerInput {
            name: "Overflow boundary".into(), phone: None, business_name: None,
            gst_number: None, address: None, opening_balance_paise: None,
            opening_date: None, notes: None,
        })?;
        let mut input = PostSaleInput {
            customer_id: party.id, sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None, name: "Audit service".into(), unit: "Job".into(),
                qty_milli: 1000, price_paise: 100, discount_paise: 0, tax_bps: 0,
                hsn_code: "".into(), direct_cost_paise: None,
            }],
            transportation_cost_paise: 0, bill_discount_paise: 0, cgst_paise: i64::MAX,
            sgst_paise: 1, igst_paise: 0, paid_amount_paise: 0, payment_method: None,
            reference_no: "".into(), date: Some("2026-01-01".into()), notes: "".into(),
            receipt_attachment_id: None, idempotency_key: "audit-overflow".into(),
        };
        assert!(matches!(engine::post_sale(conn, input.clone()), Err(AppError::Validation(_))));
        input.cgst_paise = 0;
        input.sgst_paise = 0;
        input.items[0].price_paise = i64::MAX;
        input.items[0].discount_paise = i64::MAX;
        input.items.push(SaleItemInput {
            price_paise: 1, discount_paise: 0, ..input.items[0].clone()
        });
        input.bill_discount_paise = 1;
        assert!(matches!(engine::post_sale(conn, input), Err(AppError::Validation(_))));
        for query in [
            "SELECT COUNT(*) FROM transactions",
            "SELECT COUNT(*) FROM transaction_items",
            "SELECT COUNT(*) FROM product_catalog",
            "SELECT COUNT(*) FROM journal_entries",
            "SELECT current_due_paise FROM customers",
        ] {
            assert_eq!(conn.query_row(query, [], |r| r.get::<_, i64>(0))?, 0, "{query}");
        }
        Ok(())
    }).unwrap();
}

#[test]
fn query_only_trial_balance_and_overview_match_the_complete_report() {
    use rusqlite::{Connection, OpenFlags};

    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    state.with_conn(|conn| {
        for (name, date, opening) in [
            ("January synthetic", "2026-01-31", 12_345),
            ("February synthetic", "2026-02-01", 50_000),
        ] {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: name.into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(opening),
                    opening_date: Some(date.into()),
                },
            )?;
        }
        Ok(())
    }).unwrap();

    let conn = Connection::open_with_flags(&state.paths.db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    conn.execute_batch("PRAGMA query_only = ON").unwrap();
    for (cutoff, expected) in [(Some("2026-01-31"), 12_345), (None, 62_345)] {
        let balance = accounting::get_trial_balance(&conn, cutoff).unwrap();
        assert!(balance.is_balanced);
        assert_eq!(balance.total_debit_paise, expected);
        assert_eq!(balance.total_credit_paise, expected);
        assert!(balance.rows.iter().any(|row| row.debit_paise == 0 && row.credit_paise == 0));
    }

    let filter = DateRangeFilter { start_date: Some("2026-02-01".into()), end_date: Some("2026-02-28".into()) };
    let snapshot = conn.unchecked_transaction().unwrap();
    let overview = analytics::get_analysis_overview(&snapshot, &filter).unwrap();
    let complete = analytics::get_analysis(&snapshot, &filter).unwrap();
    snapshot.commit().unwrap();
    assert_eq!(serde_json::to_value(overview.profit_and_loss).unwrap(), serde_json::to_value(complete.profit_and_loss).unwrap());
    assert_eq!(overview.net_cash_flow_paise, complete.cash_flow.net_cash_flow_paise);
    assert_eq!(overview.total_receivables_paise, 62_345);
    assert_eq!(overview.total_receivables_paise, complete.total_receivables_paise);
    assert_eq!(overview.total_payables_paise, complete.total_payables_paise);
}
