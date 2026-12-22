//! Phase 4 tests: PDF & Excel generation across every Hisab module,
//! structural/geometry comparison with AquaSync A4 reference PDFs, and column verification.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use hisab_desktop_lib::{
    models::*,
    services::{customer_export, customers, engine, expenses, exports, labour, ledger, report_exports},
    state::AppState,
};
use std::path::Path;

fn decode(res: &ExportResult) -> Vec<u8> {
    let bytes = BASE64.decode(&res.data_b64).unwrap();
    assert_eq!(bytes.len(), res.size_bytes);
    assert!(!bytes.is_empty());
    bytes
}

fn assert_valid_hisab_pdf(res: &ExportResult) {
    assert_eq!(res.mime_type, "application/pdf");
    let bytes = decode(res);
    let txt = String::from_utf8_lossy(&bytes);
    assert!(txt.starts_with("%PDF-1."), "Invalid PDF header");
    // Exact AquaSync A4 millimeter bounding box: 210mm x 297mm -> [0 0 595.27563 841.8898]
    assert!(
        txt.contains("595.2756") && txt.contains("841.8898"),
        "PDF page dimensions must match AquaSync A4 layout"
    );
    assert!(
        txt.contains("Hisab Desktop"),
        "PDF creator must reflect Hisab Desktop"
    );
    assert!(
        txt.contains("/Helvetica") && txt.contains("/Helvetica-Bold"),
        "PDF fonts must match AquaSync Helvetica layout"
    );
}

fn assert_valid_xlsx(res: &ExportResult) {
    assert_eq!(
        res.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let bytes = decode(res);
    assert!(bytes.starts_with(b"PK\x03\x04"), "Invalid XLSX ZIP header");
}

#[test]
fn reference_fixtures_exist_and_share_a4_pdf_structure() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tests/reference_fixtures");
    assert!(fixture_dir.exists(), "Reference fixtures dir missing");
    let entries: Vec<_> = std::fs::read_dir(&fixture_dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "pdf"))
        .collect();
    assert!(!entries.is_empty(), "No reference PDF fixtures found");
    for e in entries {
        let bytes = std::fs::read(e.path()).unwrap();
        let txt = String::from_utf8_lossy(&bytes);
        assert!(txt.starts_with("%PDF-1."));
        assert!(txt.contains("595.2756") && txt.contains("841.8898"));
        assert!(txt.contains("/Helvetica"));
    }
}

#[test]
fn all_pdf_and_xlsx_exports_succeed_with_expected_columns_and_totals() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let cust = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Apex Dealers".into(),
                    phone: Some("9999900000".into()),
                    business_name: Some("Apex Fans Co.".into()),
                    gst_number: Some("27AABCA1111B1Z5".into()),
                    address: Some("Mumbai".into()),
                    notes: None,
                    opening_balance_paise: Some(50_000),
                    opening_date: Some("2026-04-01".into()),
                },
            )?;
            let sale = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: cust.id.clone(),
                    sale_type: "sent".into(),
                    items: vec![
                        SaleItemInput {
                            product_id: None,
                            name: "Heavy Box 24in".into(),
                            unit: "Pcs".into(),
                            qty_milli: 2_000,
                            price_paise: 6_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "4819".into(),
                            direct_cost_paise: Some(4_000),
                        },
                        SaleItemInput {
                            product_id: None,
                            name: "Apex Wall Fan 16in".into(),
                            unit: "Pcs".into(),
                            qty_milli: 1_000,
                            price_paise: 120_000,
                            discount_paise: 0,
                            tax_bps: 0,
                            hsn_code: "8414".into(),
                            direct_cost_paise: Some(90_000),
                        },
                    ],
                    transportation_cost_paise: 10_000,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-04-02".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "exp-sale-01".into(),
                    notes: "Multi-item".into(),
                },
            )?;
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: cust.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 30_000,
                    reference_no: "UPI-42".into(),
                    date: Some("2026-04-03".into()),
                    notes: None,
                    receipt_attachment_id: None,
                    idempotency_key: "exp-pay-01".into(),
                    allow_duplicate: false,
                },
            )?;
            expenses::create_expense(
                conn,
                CreateExpenseInput {
                    expense_date: Some("2026-04-03".into()),
                    category: "Transport".into(),
                    description: "Tempo Hire".into(),
                    amount_paise: 15_000,
                    payment_method: "cash".into(),
                    is_paid: true,
                    vendor_name: Some("Raju".into()),
                    receipt_attachment_id: None,
                    notes: None,
                    idempotency_key: Some("exp-exp-01".into()),
                },
            )?;
            let worker_id = labour::create_labour_staff(
                conn,
                CreateLabourInput {
                    name: "Sunil".into(),
                    role: Some("Packer".into()),
                    phone: None,
                    wage_type: Some("MONTHLY".into()),
                    salary_paise: 1_500_000,
                    notes: None,
                },
            )?;
            labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: worker_id.clone(),
                    amount_paise: 50_000,
                    entry_date: Some("2026-04-04".into()),
                    payment_method: Some("cash".into()),
                    notes: None,
                    idempotency_key: None,
                },
            )?;

            // Customer Ledger PDF & XLSX (all & product-filtered)
            let cl_pdf = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: cust.id.clone(),
                    ..Default::default()
                },
            )?;
            assert_valid_hisab_pdf(&cl_pdf);
            let cl_txt = String::from_utf8_lossy(&decode(&cl_pdf)).to_string();
            assert!(cl_txt.contains("(Type)"));
            assert!(cl_txt.contains("(Product / details)"));
            assert!(cl_txt.contains("(Rate)"));
            assert!(cl_txt.contains("(Amount)"));
            assert!(cl_txt.contains("(Balance)"));
            assert!(cl_txt.contains("Closing balance"));
            assert!(cl_txt.contains("Apex Wall Fan 16in"));
            assert!(cl_txt.contains("01-04-2026"));

            let cl_xlsx = customer_export::export_customer_history_xlsx(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: cust.id.clone(),
                    product_name: Some("Heavy Box 24in".into()),
                    ..Default::default()
                },
            )?;
            assert_valid_xlsx(&cl_xlsx);

            // Customers directory, Sales, Payments, Expenses, Payroll, Worker, Analysis
            assert_valid_hisab_pdf(&exports::export_customers_pdf(conn, &CustomerListFilter::default())?);
            assert_valid_xlsx(&exports::export_customers_xlsx(conn, &CustomerListFilter::default())?);

            assert_valid_hisab_pdf(&exports::export_transactions_pdf(conn, &TransactionFilter::default())?);
            assert_valid_xlsx(&exports::export_transactions_xlsx(conn, &TransactionFilter::default())?);

            assert_valid_hisab_pdf(&report_exports::export_sales_register_pdf(conn, &TransactionFilter::default())?);
            assert_valid_xlsx(&report_exports::export_sales_register_xlsx(conn, &TransactionFilter::default())?);

            assert_valid_hisab_pdf(&report_exports::export_payments_register_pdf(conn, &TransactionFilter::default())?);
            assert_valid_xlsx(&report_exports::export_payments_register_xlsx(conn, &TransactionFilter::default())?);

            assert_valid_hisab_pdf(&report_exports::export_expenses_register_pdf(conn, &ExpenseFilter::default())?);
            assert_valid_xlsx(&report_exports::export_expenses_register_xlsx(conn, &ExpenseFilter::default())?);

            assert_valid_hisab_pdf(&report_exports::export_payroll_register_pdf(conn, Some("2026-04"))?);
            assert_valid_xlsx(&report_exports::export_payroll_register_xlsx(conn, Some("2026-04"))?);

            assert_valid_hisab_pdf(&report_exports::export_worker_statement_pdf(conn, &worker_id)?);
            assert_valid_xlsx(&report_exports::export_worker_statement_xlsx(conn, &worker_id)?);

            for sec in ["overview", "pnl", "cashflow", "balances", "expenses", "payroll", "sales"] {
                let inp = AnalysisExportInput {
                    section: sec.into(),
                    start_date: Some("2026-04-01".into()),
                    end_date: Some("2026-04-30".into()),
                };
                assert_valid_hisab_pdf(&report_exports::export_analysis_pdf(conn, &inp)?);
                assert_valid_xlsx(&report_exports::export_analysis_xlsx(conn, &inp)?);
            }

            // GST linked invoice + Non-GST standalone invoice + fetch saved PDF
            let (gst_pdf, gst_inv) = exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: None,
                    sale_transaction_id: sale.tx_id.clone(),
                    is_gst_invoice: true,
                    cgst_bps: 900,
                    sgst_bps: 900,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            )?;
            assert_valid_hisab_pdf(&gst_pdf);
            assert_valid_hisab_pdf(&exports::get_invoice_pdf(conn, &gst_inv.id)?);
            conn.execute_batch("SAVEPOINT reprint; UPDATE business_profile SET bank_name='Changed after issuance';")?;
            assert_eq!(exports::get_invoice_pdf(conn, &gst_inv.id)?.data_b64, gst_pdf.data_b64);
            conn.execute_batch("ROLLBACK TO reprint; RELEASE reprint;")?;

            let (non_gst_pdf, _) = exports::generate_invoice_pdf(
                conn,
                GenerateInvoiceInput {
                    invoice_number: "HSB-NG-001".into(),
                    invoice_date: "2026-04-05".into(),
                    is_gst_invoice: false,
                    customer_id: Some(cust.id),
                    customer_name: cust.name,
                    customer_business_name: cust.business_name,
                    customer_addr1: cust.address,
                    customer_addr2: cust.phone,
                    customer_gst: cust.gst_number,
                    bdesc: "Retail Bill".into(),
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                    discount_paise: 0,
                    transportation_cost_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    notes: None,
                    terms: None,
                    bank_name: "".into(),
                    bank_branch: "".into(),
                    bank_account: "".into(),
                    bank_ifsc: "".into(),
                    products: vec![InvoiceProductLine {
                        product_id: None,
                        desc: "Service Visit".into(),
                        unit: "Job".into(),
                        hsn: "".into(),
                        qty_milli: 1_000,
                        rate_paise: 50_000,
                        discount_paise: 0,
                        line_net_paise: None,
                    }],
                },
            )?;
            assert_valid_hisab_pdf(&non_gst_pdf);
            assert!(String::from_utf8_lossy(&decode(&non_gst_pdf)).contains("BILL OF SUPPLY"));
            Ok(())
        })
        .unwrap();
}

#[test]
fn register_downloads_cover_filtered_records_beyond_screen_page_limits() {
    let fixture = tempfile::tempdir().unwrap();
    let state = AppState::initialize(fixture.path().to_path_buf()).unwrap();
    let artifacts = state.with_conn(|conn| {
        let customer = customers::create_customer(conn, CreateCustomerInput {
            name: "Export boundary customer".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: None,
            opening_date: None,
        })?;
        for i in 0..205 {
            engine::post_sale(conn, PostSaleInput {
                customer_id: customer.id.clone(),
                sale_type: "sent".into(),
                items: vec![SaleItemInput {
                    product_id: None,
                    name: format!("SaleMark{i:03}"),
                    unit: "Pcs".into(),
                    qty_milli: 1_000,
                    price_paise: 10_000,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: String::new(),
                    direct_cost_paise: Some(6_000),
                }],
                transportation_cost_paise: 0,
                bill_discount_paise: 0,
                cgst_paise: 0,
                sgst_paise: 0,
                igst_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                reference_no: String::new(),
                date: Some("2026-06-01".into()),
                receipt_attachment_id: None,
                idempotency_key: format!("boundary-sale-{i}"),
                notes: String::new(),
            })?;
            ledger::create_payment(conn, CreatePaymentInput {
                customer_id: customer.id.clone(),
                payment_type: "received".into(),
                payment_method: "bank".into(),
                amount_paise: 100,
                reference_no: format!("PayMark{i:03}"),
                date: Some("2026-06-01".into()),
                notes: None,
                receipt_attachment_id: None,
                idempotency_key: format!("boundary-payment-{i}"),
                allow_duplicate: true,
            })?;
        }
        for i in 0..505 {
            expenses::create_expense(conn, CreateExpenseInput {
                expense_date: Some("2026-06-01".into()),
                category: "Transport".into(),
                description: format!("OutlayMark{i:03}"),
                amount_paise: 125,
                payment_method: "cash".into(),
                is_paid: true,
                vendor_name: None,
                receipt_attachment_id: None,
                notes: None,
                idempotency_key: Some(format!("boundary-expense-{i}")),
            })?;
        }
        let mut last_worker = String::new();
        for i in 0..205 {
            last_worker = labour::create_labour_staff(conn, CreateLabourInput {
                name: format!("RosterMark{i:03}"),
                role: None,
                phone: None,
                wage_type: Some("DAILY".into()),
                salary_paise: 0,
                notes: None,
            })?;
        }

        let tx = TransactionFilter {
            customer_id: Some(customer.id),
            start_date: Some("2026-06-01".into()),
            end_date: Some("2026-06-01".into()),
            page: Some(2),
            limit: Some(5),
            ..Default::default()
        };
        let outlay = ExpenseFilter {
            category: Some("Transport".into()),
            start_date: Some("2026-06-01".into()),
            end_date: Some("2026-06-01".into()),
            page: Some(2),
            limit: Some(5),
            ..Default::default()
        };
        assert_eq!(ledger::list_sales_register(conn, &tx)?.data.len(), 5);
        assert_eq!(ledger::list_payments_with_summary(conn, &tx)?.data.len(), 5);
        assert_eq!(expenses::list_expenses(conn, &outlay)?.expenses.len(), 5);
        Ok(vec![
            ("sales.pdf", report_exports::export_sales_register_pdf(conn, &tx)?),
            ("sales.xlsx", report_exports::export_sales_register_xlsx(conn, &tx)?),
            ("payments.pdf", report_exports::export_payments_register_pdf(conn, &tx)?),
            ("payments.xlsx", report_exports::export_payments_register_xlsx(conn, &tx)?),
            ("expenses.pdf", report_exports::export_expenses_register_pdf(conn, &outlay)?),
            ("expenses.xlsx", report_exports::export_expenses_register_xlsx(conn, &outlay)?),
            ("payroll.pdf", report_exports::export_payroll_register_pdf(conn, Some("2026-06"))?),
            ("payroll.xlsx", report_exports::export_payroll_register_xlsx(conn, Some("2026-06"))?),
            ("worker.pdf", report_exports::export_worker_statement_pdf(conn, &last_worker)?),
            ("worker.xlsx", report_exports::export_worker_statement_xlsx(conn, &last_worker)?),
        ])
    }).unwrap();

    for (name, artifact) in artifacts {
        let bytes = decode(&artifact);
        if let Some(dir) = std::env::var_os("HISAB_EXPORT_VALIDATION_DIR") {
            std::fs::write(Path::new(&dir).join(name), &bytes).unwrap();
        }
        let (marker, count) = match name {
            "sales.pdf" => ("SaleMark", 205),
            "payments.pdf" => ("PayMark", 205),
            "expenses.pdf" => ("OutlayMark", 505),
            "payroll.pdf" => ("RosterMark", 205),
            "worker.pdf" => ("RosterMark204", 2),
            _ => {
                assert_valid_xlsx(&artifact);
                continue;
            }
        };
        let document = extract_pdf_joined_text(&bytes);
        assert_eq!(document.matches(marker).count(), count, "{name} dropped or repeated data");
    }
}

#[test]
fn analysis_expense_and_payroll_pdfs_include_the_selected_detail_sections() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_owned()).unwrap();
    state.with_conn(|conn| {
        for (section, labels) in [
            ("expenses", vec!["Expense Analysis", "Total Expenses", "Paid Expenses", "Unpaid Expenses"]),
            ("payroll", vec!["Payroll Analysis", "Payroll Expense (Period)", "Salary Paid (Period)", "Advances Paid (Period)", "Staff Outstanding Due"]),
        ] {
            let result = report_exports::export_analysis_pdf(conn, &AnalysisExportInput {
                section: section.into(), start_date: None, end_date: None,
            })?;
            let bytes = decode(&result);
            let text = String::from_utf8_lossy(&bytes).replace(r"\(", "(").replace(r"\)", ")");
            for label in labels { assert!(text.contains(label), "{section} missing {label}"); }
        }
        Ok(())
    }).unwrap();
}

#[test]
fn customer_statement_pdf_and_xlsx_cover_single_multi_payment_return_and_carry_forward() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_owned()).unwrap();
    let party = state.with_conn(|conn| {
        let c = customers::create_customer(
            conn,
            CreateCustomerInput {
                name: "manthan".into(),
                phone: Some("9880011223".into()),
                business_name: Some("aquasync".into()),
                gst_number: None,
                address: None,
                notes: None,
                opening_balance_paise: Some(10_000),
                opening_date: Some("2026-12-01".into()),
            },
        )?;
        conn.execute(
            "UPDATE transactions SET notes = 'Balance Carried Forward' WHERE customer_id = ?1 AND doc_kind = 'OPENING_RECEIVABLE'",
            [&c.id],
        )?;
        // 1. Multi-product transaction: product 1 (34) + product 2 (45) + Transport (10) - Discount (5) + IGST (13.32) -> 97.32
        engine::post_sale(
            conn,
            PostSaleInput {
                customer_id: c.id.clone(),
                sale_type: "sent".into(),
                transportation_cost_paise: 1_000,
                bill_discount_paise: 500,
                cgst_paise: 0,
                sgst_paise: 0,
                igst_paise: 1_332,
                paid_amount_paise: 0,
                payment_method: None,
                reference_no: "".into(),
                date: Some("2026-12-08".into()),
                receipt_attachment_id: None,
                idempotency_key: "cs-multi-1".into(),
                notes: "Multi bill".into(),
                items: vec![
                    SaleItemInput {
                        product_id: None,
                        name: "product 1".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 3_400,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: None,
                    },
                    SaleItemInput {
                        product_id: None,
                        name: "product 2".into(),
                        unit: "Pcs".into(),
                        qty_milli: 1_000,
                        price_paise: 4_500,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: None,
                    },
                ],
            },
        )?;
        // 2. Single-product transaction: 45 + 18% GST = 53.10
        engine::post_sale(
            conn,
            PostSaleInput {
                customer_id: c.id.clone(),
                sale_type: "sent".into(),
                transportation_cost_paise: 0,
                bill_discount_paise: 0,
                cgst_paise: 405,
                sgst_paise: 405,
                igst_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                reference_no: "".into(),
                date: Some("2026-12-08".into()),
                receipt_attachment_id: None,
                idempotency_key: "cs-single-1".into(),
                notes: "".into(),
                items: vec![SaleItemInput {
                    product_id: None,
                    name: "single widget".into(),
                    unit: "Pcs".into(),
                    qty_milli: 1_000,
                    price_paise: 4_500,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: "".into(),
                    direct_cost_paise: None,
                }],
            },
        )?;
        // 3. Sales Return: 15.00
        let ret = engine::post_sale(
            conn,
            PostSaleInput {
                customer_id: c.id.clone(),
                sale_type: "received".into(),
                transportation_cost_paise: 0,
                bill_discount_paise: 0,
                cgst_paise: 0,
                sgst_paise: 0,
                igst_paise: 0,
                paid_amount_paise: 0,
                payment_method: None,
                reference_no: "".into(),
                date: Some("2026-12-08".into()),
                receipt_attachment_id: None,
                idempotency_key: "cs-ret-1".into(),
                notes: "".into(),
                items: vec![SaleItemInput {
                    product_id: None,
                    name: "returned part".into(),
                    unit: "Pcs".into(),
                    qty_milli: 1_000,
                    price_paise: 1_500,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: "".into(),
                    direct_cost_paise: None,
                }],
            },
        )?;
        conn.execute(
            "UPDATE transactions SET received_kind = 'SALES_RETURN' WHERE id = ?1",
            [&ret.tx_id],
        )?;
        // 4. Payment received: 50.00
        ledger::create_payment(
            conn,
            CreatePaymentInput {
                customer_id: c.id.clone(),
                payment_type: "received".into(),
                payment_method: "upi".into(),
                amount_paise: 5_000,
                reference_no: "UTR123".into(),
                date: Some("2026-12-09".into()),
                notes: None,
                receipt_attachment_id: None,
                idempotency_key: "cs-pay-1".into(),
                allow_duplicate: true,
            },
        )?;
        Ok(c)
    }).unwrap();

    // Expected closing balance: 100.00 + 97.32 + 53.10 - 15.00 - 50.00 = 185.42
    state.with_conn(|conn| {
        let fin = customers::compute_customer_financials(conn, &party.id)?;
        assert_eq!(fin.current_balance_paise, 18_542);

        let pdf = customer_export::export_customer_history_pdf(
            conn,
            &CustomerHistoryExportFilter {
                customer_id: party.id.clone(),
                ..Default::default()
            },
        )?;
        assert_valid_hisab_pdf(&pdf);
        let pdf_bytes = decode(&pdf);
        let txt = String::from_utf8_lossy(&pdf_bytes).replace(r"\(", "(").replace(r"\)", ")");
        for expected in [
            "01-12-2026",
            "08-12-2026",
            "09-12-2026",
            "Balance Carried Forward",
            "product 1",
            "product 2",
            "Subtotal 79.00",
            "Discount -5.00",
            "GST 13.32",
            "97.32",
            "single widget",
            "Sales Return",
            "Payment Received",
            "185.42",
            "Closing balance (receivable)",
        ] {
            assert!(txt.contains(expected), "Customer PDF missing {expected}");
        }

        let xlsx = customer_export::export_customer_history_xlsx(
            conn,
            &CustomerHistoryExportFilter {
                customer_id: party.id.clone(),
                ..Default::default()
            },
        )?;
        assert_valid_xlsx(&xlsx);
        let xlsx_bytes = decode(&xlsx);

        if let Some(out_dir) = std::env::var_os("HISAB_EXPORT_VALIDATION_DIR") {
            std::fs::write(Path::new(&out_dir).join("customer_statement_sample.pdf"), &pdf_bytes).unwrap();
            std::fs::write(Path::new(&out_dir).join("customer_statement_sample.xlsx"), &xlsx_bytes).unwrap();
        }
        Ok(())
    }).unwrap();
}

fn extract_xlsx_text(xlsx_bytes: &[u8]) -> String {
    use flate2::read::DeflateDecoder;
    use std::io::Read;

    // Parse ZIP Central Directory headers ("PK\x01\x02") so sizes work even with bit-3 data descriptors.
    let mut out = String::new();
    let mut i = 0usize;
    while i + 46 <= xlsx_bytes.len() {
        if &xlsx_bytes[i..i + 4] == b"PK\x01\x02" {
            let method = u16::from_le_bytes([xlsx_bytes[i + 10], xlsx_bytes[i + 11]]);
            let comp_size = u32::from_le_bytes([
                xlsx_bytes[i + 20],
                xlsx_bytes[i + 21],
                xlsx_bytes[i + 22],
                xlsx_bytes[i + 23],
            ]) as usize;
            let name_len = u16::from_le_bytes([xlsx_bytes[i + 28], xlsx_bytes[i + 29]]) as usize;
            let extra_len = u16::from_le_bytes([xlsx_bytes[i + 30], xlsx_bytes[i + 31]]) as usize;
            let comment_len = u16::from_le_bytes([xlsx_bytes[i + 32], xlsx_bytes[i + 33]]) as usize;
            let lfh_off = u32::from_le_bytes([
                xlsx_bytes[i + 42],
                xlsx_bytes[i + 43],
                xlsx_bytes[i + 44],
                xlsx_bytes[i + 45],
            ]) as usize;
            if lfh_off + 30 <= xlsx_bytes.len() && &xlsx_bytes[lfh_off..lfh_off + 4] == b"PK\x03\x04" {
                let l_name_len =
                    u16::from_le_bytes([xlsx_bytes[lfh_off + 26], xlsx_bytes[lfh_off + 27]]) as usize;
                let l_extra_len =
                    u16::from_le_bytes([xlsx_bytes[lfh_off + 28], xlsx_bytes[lfh_off + 29]]) as usize;
                let data_start = lfh_off + 30 + l_name_len + l_extra_len;
                if data_start + comp_size <= xlsx_bytes.len() {
                    let slice = &xlsx_bytes[data_start..data_start + comp_size];
                    if method == 0 {
                        out.push_str(&String::from_utf8_lossy(slice));
                    } else if method == 8 {
                        let mut dec = DeflateDecoder::new(slice);
                        let mut s = String::new();
                        if dec.read_to_string(&mut s).is_ok() {
                            out.push_str(&s);
                        }
                    }
                }
            }
            i += 46 + name_len + extra_len + comment_len;
            continue;
        }
        i += 1;
    }
    out
}

fn extract_pdf_joined_text(pdf_bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(pdf_bytes);
    // Read the writer's uncompressed marked runs and WinAnsi Tj operators.
    // Do not mistake embedded binary font programs for literal PDF strings.
    let mut out = Vec::new();
    let mut marked = false;
    for line in raw.lines().map(str::trim) {
        if line == "EMC" { marked = false; continue; }
        if line.starts_with("/ActualText ") { marked = true; }
        else if marked { continue; }
        if let Some(hex) = line.strip_prefix("/ActualText <FEFF").or_else(|| line.strip_prefix("/Title <FEFF")).and_then(|s| s.strip_suffix('>')) {
            let units = hex.as_bytes().chunks_exact(4).map(|part|
                u16::from_str_radix(std::str::from_utf8(part).unwrap(),16).unwrap()
            ).collect::<Vec<_>>();
            out.push(String::from_utf16(&units).unwrap());
        } else if let Some(literal) = line.strip_prefix("/ActualText (").or_else(|| line.strip_prefix("/Title (")).and_then(|s| s.strip_suffix(')'))
            .or_else(|| line.strip_prefix('(').and_then(|s| s.strip_suffix(") Tj"))) {
            out.push(literal.replace(r"\(", "(").replace(r"\)", ")"));
        }
    }
    out.join(" ")
}

#[test]
fn customer_statement_includes_polite_balance_settlement_note_for_all_states_and_periods() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let party = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Manthan".into(),
                    phone: Some("9880011223".into()),
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(0),
                    opening_date: Some("2026-04-01".into()),
                },
            )?;

            // 1. Receivable ₹50,000.00 on 2026-05-01
            engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: party.id.clone(),
                    sale_type: "sent".into(),
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    reference_no: "".into(),
                    date: Some("2026-05-01".into()),
                    receipt_attachment_id: None,
                    idempotency_key: "note-sale-1".into(),
                    notes: "".into(),
                    items: vec![SaleItemInput {
                        product_id: None,
                        name: "Fan Lot".into(),
                        unit: "Pcs".into(),
                        qty_milli: 100_000,
                        price_paise: 50_000,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: "".into(),
                        direct_cost_paise: None,
                    }],
                },
            )?;

            // Period 1 (up to 2026-05-31): Closing = Receivable ₹50,000.00
            let pdf_rec = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    start_date: Some("2026-05-01".into()),
                    end_date: Some("2026-05-31".into()),
                    ..Default::default()
                },
            )?;
            let txt_rec = extract_pdf_joined_text(&decode(&pdf_rec));
            assert!(txt_rec.contains("Dear Manthan, we kindly request you to settle the outstanding balance of ₹50,000.00 at your convenience. Thank you for your continued business."));
            let xlsx_rec = customer_export::export_customer_history_xlsx(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    start_date: Some("2026-05-01".into()),
                    end_date: Some("2026-05-31".into()),
                    ..Default::default()
                },
            )?;
            assert!(extract_xlsx_text(&decode(&xlsx_rec)).contains(
                "Dear Manthan, we kindly request you to settle the outstanding balance of ₹50,000.00 at your convenience. Thank you for your continued business."
            ));

            // 2. Payment Received ₹50,000.00 on 2026-06-15 -> Zero balance as of 2026-06-30
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: party.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise: 5_000_000,
                    reference_no: "".into(),
                    date: Some("2026-06-15".into()),
                    notes: None,
                    idempotency_key: "note-pay-1".into(),
                    receipt_attachment_id: None,
                    allow_duplicate: true,
                },
            )?;
            let pdf_zero = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    end_date: Some("2026-06-30".into()),
                    ..Default::default()
                },
            )?;
            let txt_zero = extract_pdf_joined_text(&decode(&pdf_zero));
            assert!(txt_zero.contains("Dear Manthan, your account is fully settled with no outstanding balance. Thank you for your continued business."));
            let xlsx_zero = customer_export::export_customer_history_xlsx(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    end_date: Some("2026-06-30".into()),
                    ..Default::default()
                },
            )?;
            assert!(extract_xlsx_text(&decode(&xlsx_zero)).contains(
                "Dear Manthan, your account is fully settled with no outstanding balance. Thank you for your continued business."
            ));

            // 3. Another Payment Received ₹50,000.00 on 2026-07-10 -> Payable ₹50,000.00 all-time
            ledger::create_payment(
                conn,
                CreatePaymentInput {
                    customer_id: party.id.clone(),
                    payment_type: "received".into(),
                    payment_method: "upi".into(),
                    amount_paise: 5_000_000,
                    reference_no: "".into(),
                    date: Some("2026-07-10".into()),
                    notes: None,
                    idempotency_key: "note-pay-2".into(),
                    receipt_attachment_id: None,
                    allow_duplicate: true,
                },
            )?;
            let pdf_pay = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    ..Default::default()
                },
            )?;
            let txt_pay = extract_pdf_joined_text(&decode(&pdf_pay));
            assert!(txt_pay.contains("Dear Manthan, your account reflects a balance of ₹50,000.00 payable to you. Thank you for your continued trust and support."));
            let xlsx_pay = customer_export::export_customer_history_xlsx(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    ..Default::default()
                },
            )?;
            assert!(extract_xlsx_text(&decode(&xlsx_pay)).contains(
                "Dear Manthan, your account reflects a balance of ₹50,000.00 payable to you. Thank you for your continued trust and support."
            ));

            // Ensure earlier period (up to 2026-05-31) still reports Receivable ₹50,000.00 despite later payments
            let pdf_period = customer_export::export_customer_history_pdf(
                conn,
                &CustomerHistoryExportFilter {
                    customer_id: party.id.clone(),
                    start_date: Some("2026-05-01".into()),
                    end_date: Some("2026-05-31".into()),
                    ..Default::default()
                },
            )?;
            let txt_period = extract_pdf_joined_text(&decode(&pdf_period));
            assert!(txt_period.contains("settle the outstanding balance of ₹50,000.00"));

            Ok(())
        })
        .unwrap();
}
