//! Generates realistic sample PDF & Excel deliverables in deliverables/samples/
//! using Hisab's live database and export engines.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use hisab_desktop_lib::{
    models::*,
    services::{
        business, customer_export, customers, engine, expenses, exports, labour, ledger,
        product_catalog, report_exports,
    },
    state::AppState,
};
use std::path::Path;

fn write_export(out_dir: &Path, filename: &str, res: &ExportResult) {
    let bytes = BASE64.decode(&res.data_b64).expect("valid base64");
    let path = out_dir.join(filename);
    std::fs::write(&path, &bytes).expect("write export file");
    println!("  wrote {} ({} bytes)", path.display(), bytes.len());
}

fn main() {
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("deliverables/samples");
    std::fs::create_dir_all(&out_dir).expect("create samples dir");

    let tmp = tempfile::tempdir().expect("tempdir");
    let state = AppState::initialize(tmp.path().to_path_buf()).expect("init state");

    state
        .with_conn(|conn| {
            business::update_business_profile(
                conn,
                UpdateBusinessProfileInput {
                    name: Some("Sharma Electricals & Hardware".into()),
                    phone: Some("+91 98450 11223".into()),
                    address: Some("42 Chickpet Main Road, Bengaluru - 560053".into()),
                    gst_number: Some("29AABCS1234F1Z5".into()),
                    invoice_description: Some("Electrical Fans, Boxes & Hardware Supplies".into()),
                    invoice_terms: Some(
                        "1. Goods once sold are adjusted via credit notes.\n2. Subject to Bengaluru jurisdiction."
                            .into(),
                    ),
                    cgst_bps: Some(900),
                    sgst_bps: Some(900),
                    igst_bps: Some(0),
                    gst_registration_type: Some("REGULAR_ITC".into()),
                    gst_price_mode: Some("EXCLUSIVE".into()),
                    bank_name: Some("State Bank of India".into()),
                    bank_branch: Some("Chickpet Branch".into()),
                    bank_account: Some("30124567890".into()),
                    bank_ifsc: Some("SBIN0001234".into()),
                    currency_symbol: Some("₹".into()),
                    financial_year_start_month: Some(4),
                    invoice_prefix: Some("HSB".into()),
                    invoice_next_seq: Some(101),
                    logo_attachment_id: None,
                    payment_methods: None,
                    report_footer_note: Some("Hisab — Business Made Simple".into()),
                    show_gst_on_reports: Some(true),
                    theme: None,
                    auto_backup_enabled: None,
                    auto_backup_time: None,
                    backup_dir: None,
                    backup_retention_days: None,
                },
            )?;

            let p_fan = product_catalog::upsert_product(
                conn,
                UpsertProductCatalogInput {
                    id: None,
                    name: "Narmada Aero-24 High Speed Fan".into(),
                    unit: Some("Pcs".into()),
                    default_sell_price_paise: Some(125_000),
                    default_direct_cost_paise: Some(Some(92_000)),
                    hsn_code: Some("8414".into()),
                    default_gst_bps: Some(1800),
                    is_active: Some(true),
                },
            )?;
            let p_box = product_catalog::upsert_product(
                conn,
                UpsertProductCatalogInput {
                    id: None,
                    name: "Heavy Corrugated Box 24in".into(),
                    unit: Some("Pcs".into()),
                    default_sell_price_paise: Some(6_000),
                    default_direct_cost_paise: Some(Some(4_200)),
                    hsn_code: Some("4819".into()),
                    default_gst_bps: Some(1800),
                    is_active: Some(true),
                },
            )?;

            let c1 = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Rajeshwari Electricals".into(),
                    phone: Some("98800 11223".into()),
                    business_name: Some("Rajeshwari Traders LLP".into()),
                    gst_number: Some("29AAACR4455B1Z8".into()),
                    address: Some("SP Road, Bengaluru".into()),
                    notes: Some("Priority wholesale buyer".into()),
                    opening_balance_paise: Some(250_000),
                    opening_date: Some("2026-04-01".into()),
                },
            )?;
            let c2 = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Kaveri Packaging Works".into(),
                    phone: Some("99001 44556".into()),
                    business_name: Some("Kaveri Cartons".into()),
                    gst_number: Some("29AAACK8899C1Z1".into()),
                    address: Some("Peenya Industrial Area, Bengaluru".into()),
                    notes: Some("Box & carton supplier (unified party)".into()),
                    opening_balance_paise: Some(-50_000),
                    opening_date: Some("2026-04-01".into()),
                },
            )?;

            let s1 = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c1.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: Some(p_fan.id.clone()),
                            name: p_fan.name.clone(),
                            unit: "Pcs".into(),
                            qty_milli: 4_000,
                            price_paise: 125_000,
                            discount_paise: 10_000,
                            tax_bps: 0,
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(92_000),
                        },
                        SaleItemInput {
                            product_id: Some(p_box.id.clone()),
                            name: p_box.name.clone(),
                            unit: "Pcs".into(),
                            qty_milli: 10_000,
                            price_paise: 6_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "4819".into(),
                            direct_cost_paise: Some(4_200),
                        },
                    ],
                    transportation_cost_paise: 15_000,
                    bill_discount_paise: 5_000,
                    cgst_paise: 45_000,
                    sgst_paise: 45_000,
                    igst_paise: 0,
                    paid_amount_paise: 200_000,
                    payment_method: Some("upi".into()),
                    reference_no: "UPI-88912".into(),
                    date: Some("2026-04-05".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sample-sale-1".into(),
                    notes: "Morning dispatch".into(),
                },
            )?;

            // Second sale (without entered direct cost, to showcase honest completeness note)
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c1.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Apex Wall Fan 16in".into(),
                        unit: "Pcs".into(),
                        qty_milli: 2_000,
                        price_paise: 145_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "8414".into(),
                        direct_cost_paise: None,
                    }],
                    transportation_cost_paise: 10_000,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-07".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sample-sale-2".into(),
                    notes: "Counter pickup".into(),
                },
            )?;

            // Product Received from unified customer C2
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: c2.id.clone(),
                    sale_type: "received".into(),
                    items: vec![SaleItemInput {
                        product_id: Some(p_box.id.clone()),
                        name: p_box.name.clone(),
                        unit: "Pcs".into(),
                        qty_milli: 50_000,
                        price_paise: 4_200,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "4819".into(),
                        direct_cost_paise: None,
                    }],
                    transportation_cost_paise: 5_000,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 100_000,
                    payment_method: Some("bank".into()),
                    reference_no: "NEFT-401".into(),
                    date: Some("2026-04-06".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sample-recv-1".into(),
                    notes: "Monthly carton supply".into(),
                },
            )?;

            // Payments
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: c1.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 300_000,
                    reference_no: "UTR-550192".into(),
                    date: Some("2026-04-08".into()),
                    notes: Some("Part settlement".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sample-pay-in-1".into(),
                    allow_duplicate: false,
                },
            )?;
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: c2.id.clone(),
                    payment_type: "paid".into(),
                    payment_method: "cash".into(),
                    amount_paise: 80_000,
                    reference_no: "VCH-19".into(),
                    date: Some("2026-04-09".into()),
                    notes: Some("Cash voucher payment".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "sample-pay-out-1".into(),
                    allow_duplicate: false,
                },
            )?;

            // Expenses (Paid + Unpaid)
            expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-04-02".into()),
                    category: "Rent".into(),
                    description: "Showroom Monthly Rent (April)".into(),
                    amount_paise: 1_800_000,
                    payment_method: "bank".into(),
                    is_paid: true,
                    vendor_name: Some("Sri Lakshmi Estates".into()),
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("sample-exp-1".into()),
                },
            )?;
            expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-04-07".into()),
                    category: "Electricity / Utilities".into(),
                    description: "BESCOM Shop Power Bill".into(),
                    amount_paise: 245_000,
                    payment_method: "upi".into(),
                    is_paid: false,
                    vendor_name: Some("BESCOM".into()),
                    receipt_attachment_id: None,
                    notes: Some("Due 15th Apr".into()),
                    idempotency_key: Some("sample-exp-2".into()),
                },
            )?;

            // Payroll (Daily + Monthly, attendance, advance, salary payout)
            let w1 = labour::create_labour_staff(
                conn,
                CreateLabourInput {
                    name: "Ramesh Kumar".into(),
                    role: Some("Store & Delivery".into()),
                    phone: Some("98451 00112".into()),
                    wage_type: Some("DAILY".into()),
                    salary_paise: 70_000,
                    notes: None,
                },
            )?;
            let w2 = labour::create_labour_staff(
                conn,
                CreateLabourInput {
                    name: "Suresh Gowda".into(),
                    role: Some("Accounts Clerk".into()),
                    phone: Some("98452 00334".into()),
                    wage_type: Some("MONTHLY".into()),
                    salary_paise: 1_800_000,
                    notes: None,
                },
            )?;
            for day in ["2026-04-01", "2026-04-02", "2026-04-03", "2026-04-04", "2026-04-05"] {
                labour::mark_attendance(
                    conn,
                    MarkAttendanceInput {
                        date: day.into(),
                        records: vec![
                            AttendanceItemInput {
                                labour_id: w1.clone(),
                                status: "present".into(),
                                overtime_paise: if day == "2026-04-05" { 15_000 } else { 0 },
                            },
                            AttendanceItemInput {
                                labour_id: w2.clone(),
                                status: "present".into(),
                                overtime_paise: 0,
                            },
                        ],
                    },
                )?;
            }
            labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: w1.clone(),
                    amount_paise: 100_000,
                    entry_date: Some("2026-04-03".into()),
                    payment_method: Some("cash".into()),
                    notes: Some("Festival advance".into()),
                    idempotency_key: None,
                },
            )?;
            labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w2.clone(),
                    month: Some("2026-04".into()),
                    amount_paise: 900_000,
                    overtime_paise: 0,
                    bonus_paise: 50_000,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("bank".into()),
                    payment_date: Some("2026-04-09".into()),
                    notes: Some("Mid-month advance salary release".into()),
                    idempotency_key: Some("sample-pay-lab-1".into()),
                },
            )?;

            println!("Generating Hisab deliverable sample outputs into {}...", out_dir.display());

            // 1. Customer Ledger PDF & XLSX
            write_export(
                &out_dir,
                "01_Customer_Ledger_Rajeshwari_Electricals.pdf",
                &customer_export::export_customer_history_pdf(
                    conn,
                    &CustomerHistoryExportFilter {
                        customer_id: c1.id.clone(),
                        ..Default::default()
                    },
                )?,
            );
            write_export(
                &out_dir,
                "01_Customer_Ledger_Rajeshwari_Electricals.xlsx",
                &customer_export::export_customer_history_xlsx(
                    conn,
                    &CustomerHistoryExportFilter {
                        customer_id: c1.id.clone(),
                        ..Default::default()
                    },
                )?,
            );

            // 2. Customers Summary PDF & XLSX
            write_export(
                &out_dir,
                "02_Customers_Balances_Summary.pdf",
                &exports::export_customers_pdf(conn, &CustomerListFilter::default())?,
            );
            write_export(
                &out_dir,
                "02_Customers_Balances_Summary.xlsx",
                &exports::export_customers_xlsx(conn, &CustomerListFilter::default())?,
            );

            // 3. Sales Register PDF & XLSX
            write_export(
                &out_dir,
                "03_Sales_Register.pdf",
                &report_exports::export_sales_register_pdf(conn, &TransactionFilter::default())?,
            );
            write_export(
                &out_dir,
                "03_Sales_Register.xlsx",
                &report_exports::export_sales_register_xlsx(conn, &TransactionFilter::default())?,
            );

            // 4. Payments Register PDF & XLSX
            write_export(
                &out_dir,
                "04_Payments_Register.pdf",
                &report_exports::export_payments_register_pdf(conn, &TransactionFilter::default())?,
            );
            write_export(
                &out_dir,
                "04_Payments_Register.xlsx",
                &report_exports::export_payments_register_xlsx(conn, &TransactionFilter::default())?,
            );

            // 5. Expenses Register PDF & XLSX
            write_export(
                &out_dir,
                "05_Expenses_Register.pdf",
                &report_exports::export_expenses_register_pdf(conn, &ExpenseFilter::default())?,
            );
            write_export(
                &out_dir,
                "05_Expenses_Register.xlsx",
                &report_exports::export_expenses_register_xlsx(conn, &ExpenseFilter::default())?,
            );

            // 6. Payroll Register & Worker Statement PDF & XLSX
            write_export(
                &out_dir,
                "06_Payroll_Register_2026_04.pdf",
                &report_exports::export_payroll_register_pdf(conn, Some("2026-04"))?,
            );
            write_export(
                &out_dir,
                "06_Payroll_Register_2026_04.xlsx",
                &report_exports::export_payroll_register_xlsx(conn, Some("2026-04"))?,
            );
            write_export(
                &out_dir,
                "07_Worker_Statement_Ramesh_Kumar.pdf",
                &report_exports::export_worker_statement_pdf(conn, &w1)?,
            );
            write_export(
                &out_dir,
                "07_Worker_Statement_Ramesh_Kumar.xlsx",
                &report_exports::export_worker_statement_xlsx(conn, &w1)?,
            );

            // 7. Financial Analysis (P&L, Cash Flow, Overview) PDF & XLSX
            let pnl_inp = AnalysisExportInput {
                section: "pnl".into(),
                start_date: Some("2026-04-01".into()),
                end_date: Some("2026-04-30".into()),
            };
            write_export(
                &out_dir,
                "08_Profit_And_Loss_Statement.pdf",
                &report_exports::export_analysis_pdf(conn, &pnl_inp)?,
            );
            write_export(
                &out_dir,
                "08_Profit_And_Loss_Statement.xlsx",
                &report_exports::export_analysis_xlsx(conn, &pnl_inp)?,
            );

            let cf_inp = AnalysisExportInput {
                section: "cashflow".into(),
                start_date: Some("2026-04-01".into()),
                end_date: Some("2026-04-30".into()),
            };
            write_export(
                &out_dir,
                "09_Cash_Flow_Statement.pdf",
                &report_exports::export_analysis_pdf(conn, &cf_inp)?,
            );
            write_export(
                &out_dir,
                "09_Cash_Flow_Statement.xlsx",
                &report_exports::export_analysis_xlsx(conn, &cf_inp)?,
            );

            // 8. Linked GST Tax Invoice & Standalone Non-GST Bill of Supply
            let (gst_pdf, _) = exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: Some("HSB-0101".into()),
                    sale_transaction_id: s1.tx_id,
                    is_gst_invoice: true,
                    cgst_bps: 900,
                    sgst_bps: 900,
                    igst_bps: 0,
                    notes: Some("Linked to Sale S1 — no balance duplication".into()),
                    terms: None,
                },
            )?;
            write_export(&out_dir, "10_Tax_Invoice_GST_HSB-0101.pdf", &gst_pdf);

            let (non_gst_pdf, _) = exports::generate_invoice_pdf(
                conn,
                GenerateInvoiceInput {
                    invoice_number: "HSB-NG-0102".into(),
                    invoice_date: "2026-04-09".into(),
                    is_gst_invoice: false,
                    customer_id: Some(c1.id),
                    customer_name: c1.name,
                    customer_business_name: c1.business_name,
                    customer_addr1: c1.address,
                    customer_addr2: c1.phone,
                    customer_gst: "".into(),
                    bdesc: "Bill of Supply / Counter Estimate".into(),
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                    discount_paise: 0,
                    transportation_cost_paise: 10_000,
                    paid_amount_paise: 50_000,
                    payment_method: Some("cash".into()),
                    notes: Some("Cash counter delivery".into()),
                    terms: None,
                    bank_name: "State Bank of India".into(),
                    bank_branch: "Chickpet Branch".into(),
                    bank_account: "30124567890".into(),
                    bank_ifsc: "SBIN0001234".into(),
                    products: vec![InvoiceProductLine {
                        product_id: None,
                        desc: "Apex Wall Fan 16in".into(),
                        unit: "Pcs".into(),
                        hsn: "8414".into(),
                        qty_milli: 2_000,
                        rate_paise: 145_000,
                        discount_paise: 0,
                        line_net_paise: None,
                    }],
                },
            )?;
            write_export(&out_dir, "11_Bill_Of_Supply_NonGST_HSB-NG-0102.pdf", &non_gst_pdf);

            Ok(())
        })
        .expect("generate samples cleanly");
}
