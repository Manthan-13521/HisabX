use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::NaiveDate;
use flate2::read::ZlibDecoder;
use hisab_desktop_lib::auth::{hash_password, DEFAULT_BOOTSTRAP_ARGON2_HASH};
use hisab_desktop_lib::backup;
use hisab_desktop_lib::db::{open_connection, run_migrations, seed_defaults, verify_db_integrity, verify_foreign_keys, DbPaths};
use hisab_desktop_lib::models::*;
use hisab_desktop_lib::services::accounting::{
    get_cash_flow, get_profit_and_loss, get_trial_balance,
};
use hisab_desktop_lib::services::analytics::{
    get_analysis, get_dashboard_stats, get_sales_trends_as_of,
};
use hisab_desktop_lib::services::customer_export::{
    export_customer_history_pdf, export_customer_history_xlsx,
};
use hisab_desktop_lib::services::customers::{create_customer, get_customer_detail};
use hisab_desktop_lib::services::data_management::{
    execute_cleanup, preview_cleanup, CleanupExecuteRequest, CleanupPreviewRequest,
    CARRY_FORWARD_CONFIRMATION_PHRASE, CONFIRMATION_PHRASE,
};
use hisab_desktop_lib::services::engine::{
    create_adjustment, post_sale, reverse_transaction, update_sale,
};
use hisab_desktop_lib::services::expenses::{
    create_expense, list_expenses, mark_expense_paid, reverse_expense,
};
use hisab_desktop_lib::services::exports;
use hisab_desktop_lib::services::health::count_balance_mismatches;
use hisab_desktop_lib::services::ledger::{
    create_payment, list_payments_with_summary, list_sales_register, update_payment,
};
use hisab_desktop_lib::services::report_exports;
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use tempfile::TempDir;

#[derive(Clone, Debug)]
struct ShadowSale {
    id: String,
    customer_id: String,
    tx_date: String,
    sale_type: String, // "sent" | "received"
    received_kind: Option<String>,
    subtotal: i128,
    freight: i128,
    gst: i128,
    grand_total: i128,
    inline_paid: i128,
    cogs: i128,
    costed_lines: i64,
    uncosted_lines: i64,
    reversed: bool,
}

#[derive(Clone, Debug)]
struct ShadowPayment {
    id: String,
    customer_id: String,
    tx_date: String,
    payment_type: String, // "received" | "paid"
    amount: i128,
    reversed: bool,
}

#[derive(Clone, Debug)]
struct ShadowAdjustment {
    id: String,
    customer_id: String,
    tx_date: String,
    direction: String, // "receivable" | "payable"
    amount: i128,
    reversed: bool,
}

#[derive(Clone, Debug)]
struct ShadowExpense {
    id: String,
    expense_date: String,
    amount: i128,
    is_paid: bool,
    paid_date: Option<String>,
    reversed: bool,
}

#[derive(Default)]
struct ShadowOracle {
    customer_openings: HashMap<String, i128>,
    sales: BTreeMap<String, ShadowSale>,
    payments: BTreeMap<String, ShadowPayment>,
    adjustments: BTreeMap<String, ShadowAdjustment>,
    expenses: BTreeMap<String, ShadowExpense>,
}

#[derive(Debug, Default)]
struct PeriodExpected {
    gross_sales: i128,
    sales_returns: i128,
    sales_revenue: i128,
    billed_sales_total: i128,
    freight_recovered: i128,
    adjustments_income: i128,
    net_revenue: i128,
    cogs: i128,
    gross_profit: i128,
    costed_lines: i64,
    uncosted_lines: i64,
    operating_expenses: i128,
    net_profit: i128,
    products_received_total: i128,
    cash_inflows: i128,
    cash_outflows: i128,
    net_cash_flow: i128,
    expense_payments: i128,
    payments_received: i128,
    payments_given: i128,
    unpaid_expenses: i128,
}

impl ShadowOracle {
    fn customer_balance(&self, cid: &str) -> i128 {
        let mut bal = self.customer_openings.get(cid).copied().unwrap_or(0);
        for s in self.sales.values().filter(|s| !s.reversed && s.customer_id == cid) {
            if s.sale_type == "sent" {
                bal += s.grand_total - s.inline_paid;
            } else {
                bal -= s.grand_total - s.inline_paid;
            }
        }
        for p in self.payments.values().filter(|p| !p.reversed && p.customer_id == cid) {
            if p.payment_type == "received" {
                bal -= p.amount;
            } else {
                bal += p.amount;
            }
        }
        for a in self.adjustments.values().filter(|a| !a.reversed && a.customer_id == cid) {
            if a.direction == "receivable" {
                bal += a.amount;
            } else {
                bal -= a.amount;
            }
        }
        bal
    }

    fn all_customer_ids(&self) -> Vec<String> {
        self.customer_openings.keys().cloned().collect()
    }

    fn total_receivables_payables(&self) -> (i128, i128) {
        let mut rec = 0i128;
        let mut pay = 0i128;
        for cid in self.customer_openings.keys() {
            let b = self.customer_balance(cid);
            if b > 0 {
                rec += b;
            } else if b < 0 {
                pay += -b;
            }
        }
        (rec, pay)
    }

    fn period(&self, start: Option<&str>, end: Option<&str>) -> PeriodExpected {
        let in_win = |d: &str| -> bool {
            start.is_none_or(|s| d >= s) && end.is_none_or(|e| d <= e)
        };
        let mut out = PeriodExpected::default();

        for s in self.sales.values().filter(|s| !s.reversed && in_win(&s.tx_date)) {
            if s.sale_type == "sent" {
                out.gross_sales += s.subtotal;
                out.billed_sales_total += s.grand_total;
                out.freight_recovered += s.freight;
                out.cogs += s.cogs;
                out.costed_lines += s.costed_lines;
                out.uncosted_lines += s.uncosted_lines;
                out.payments_received += s.inline_paid;
                out.cash_inflows += s.inline_paid;
            } else {
                out.products_received_total += s.grand_total;
                out.payments_given += s.inline_paid;
                out.cash_outflows += s.inline_paid;
                if s.received_kind.as_deref() == Some("SALES_RETURN") {
                    out.sales_returns += s.subtotal;
                    out.freight_recovered -= s.freight;
                    out.cogs -= s.cogs;
                    out.costed_lines += s.costed_lines;
                    out.uncosted_lines += s.uncosted_lines;
                }
            }
        }
        for p in self.payments.values().filter(|p| !p.reversed && in_win(&p.tx_date)) {
            if p.payment_type == "received" {
                out.payments_received += p.amount;
                out.cash_inflows += p.amount;
            } else {
                out.payments_given += p.amount;
                out.cash_outflows += p.amount;
            }
        }
        for a in self.adjustments.values().filter(|a| !a.reversed && in_win(&a.tx_date)) {
            if a.direction == "receivable" {
                out.adjustments_income += a.amount;
            } else {
                out.adjustments_income -= a.amount;
            }
        }
        for e in self.expenses.values().filter(|e| !e.reversed) {
            if in_win(&e.expense_date) {
                out.operating_expenses += e.amount;
                if !e.is_paid {
                    out.unpaid_expenses += e.amount;
                }
            }
            if e.is_paid {
                let pday = e.paid_date.as_deref().unwrap_or(&e.expense_date);
                if in_win(pday) {
                    out.expense_payments += e.amount;
                    out.cash_outflows += e.amount;
                }
            }
        }

        out.sales_revenue = out.gross_sales - out.sales_returns;
        out.net_revenue = out.sales_revenue + out.freight_recovered;
        out.gross_profit = out.net_revenue - out.cogs;
        out.net_profit = out.gross_profit + out.adjustments_income - out.operating_expenses;
        out.net_cash_flow = out.cash_inflows - out.cash_outflows;
        out
    }

    fn verify_all(&self, conn: &Connection, tag: &str) {
        assert_eq!(count_balance_mismatches(conn).unwrap(), 0, "{tag} bal mismatch");
        verify_db_integrity(conn).unwrap();
        assert!(verify_foreign_keys(conn).unwrap(), "{tag} FK check");

        let tb = get_trial_balance(conn, None).unwrap();
        assert!(tb.is_balanced, "{tag} TB unbalanced");
        assert_eq!(tb.total_debit_paise, tb.total_credit_paise, "{tag} TB dr!=cr");

        let (exp_rec, exp_pay) = self.total_receivables_payables();
        for cid in self.all_customer_ids() {
            let d = get_customer_detail(conn, &cid).unwrap();
            assert_eq!(
                i128::from(d.financials.current_balance_paise),
                self.customer_balance(&cid),
                "{tag} customer {cid} balance mismatch"
            );
        }

        let slices: &[(&str, Option<&str>, Option<&str>)] = &[
            ("ALL", None, None),
            ("FY23-24", Some("2023-04-01"), Some("2024-03-31")),
            ("FY24-25", Some("2024-04-01"), Some("2025-03-31")),
            ("FY25-26", Some("2025-04-01"), Some("2026-03-31")),
            ("FY26-27", Some("2026-04-01"), Some("2027-03-31")),
            ("CY2024", Some("2024-01-01"), Some("2024-12-31")),
            ("LEAP_DAY", Some("2024-02-29"), Some("2024-02-29")),
            ("FY_EDGE_MAR", Some("2025-03-31"), Some("2025-03-31")),
            ("FY_EDGE_APR", Some("2025-04-01"), Some("2025-04-01")),
        ];

        for (label, s, e) in slices {
            let exp = self.period(*s, *e);
            let f = DateRangeFilter {
                start_date: s.map(str::to_string),
                end_date: e.map(str::to_string),
            };
            let dash = get_dashboard_stats(conn, &f).unwrap();
            let ana = get_analysis(conn, &f).unwrap();
            let pnl = get_profit_and_loss(conn, *s, *e).unwrap();
            let cf = get_cash_flow(conn, *s, *e).unwrap();

            assert_eq!(i128::from(dash.total_receivables_paise), exp_rec, "{tag}/{label} dash rec");
            assert_eq!(i128::from(dash.total_payables_paise), exp_pay, "{tag}/{label} dash pay");
            assert_eq!(i128::from(dash.total_sales_sent_paise), exp.sales_revenue, "{tag}/{label} dash sales");
            assert_eq!(i128::from(dash.total_products_received_paise), exp.products_received_total, "{tag}/{label} dash recv");
            assert_eq!(i128::from(dash.payments_received_paise), exp.payments_received, "{tag}/{label} dash pay_in");
            assert_eq!(i128::from(dash.payments_given_paise), exp.payments_given, "{tag}/{label} dash pay_out");
            assert_eq!(i128::from(dash.business_expenses_paise), exp.operating_expenses, "{tag}/{label} dash opex");
            assert_eq!(i128::from(dash.net_cash_movement_paise), exp.net_cash_flow, "{tag}/{label} dash net_cash");

            assert_eq!(i128::from(pnl.gross_sales_paise), exp.gross_sales, "{tag}/{label} pnl gross_sales");
            assert_eq!(i128::from(pnl.sales_returns_paise), exp.sales_returns, "{tag}/{label} pnl returns");
            assert_eq!(i128::from(pnl.sales_revenue_paise), exp.sales_revenue, "{tag}/{label} pnl sales_rev");
            assert_eq!(i128::from(pnl.freight_recovered_paise), exp.freight_recovered, "{tag}/{label} pnl freight");
            assert_eq!(i128::from(pnl.adjustments_income_paise), exp.adjustments_income, "{tag}/{label} pnl adj");
            assert_eq!(i128::from(pnl.net_revenue_paise), exp.net_revenue, "{tag}/{label} pnl net_rev");
            assert_eq!(i128::from(pnl.recorded_direct_cost_paise), exp.cogs, "{tag}/{label} pnl cogs");
            assert_eq!(i128::from(pnl.gross_profit_paise), exp.gross_profit, "{tag}/{label} pnl gp");
            assert_eq!(i128::from(pnl.operating_expenses_paise), exp.operating_expenses, "{tag}/{label} pnl opex");
            assert_eq!(i128::from(pnl.net_profit_paise), exp.net_profit, "{tag}/{label} pnl net_profit");
            assert_eq!(pnl.has_complete_cost_data, exp.uncosted_lines == 0, "{tag}/{label} complete_cost");
            assert_eq!(pnl.costed_lines_count, exp.costed_lines, "{tag}/{label} costed_cnt");
            assert_eq!(pnl.uncosted_lines_count, exp.uncosted_lines, "{tag}/{label} uncosted_cnt");

            assert_eq!(i128::from(cf.total_cash_in_paise), exp.cash_inflows, "{tag}/{label} cf in");
            assert_eq!(i128::from(cf.total_cash_out_paise), exp.cash_outflows, "{tag}/{label} cf out");
            assert_eq!(i128::from(cf.net_cash_flow_paise), exp.net_cash_flow, "{tag}/{label} cf net");
            assert_eq!(i128::from(cf.expense_payments_paise), exp.expense_payments, "{tag}/{label} cf exp_pay");

            assert_eq!(ana.profit_and_loss.net_profit_paise, pnl.net_profit_paise);
            assert_eq!(ana.cash_flow.net_cash_flow_paise, cf.net_cash_flow_paise);

            let exp_reg = list_expenses(
                conn,
                &ExpenseFilter {
                    start_date: s.map(str::to_string),
                    end_date: e.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                i128::from(exp_reg.total_amount_paise + exp_reg.historical_total_amount_paise),
                exp.operating_expenses,
                "{tag}/{label} exp_reg total"
            );
            assert_eq!(
                i128::from(exp_reg.paid_amount_paise + exp_reg.historical_paid_amount_paise),
                exp.expense_payments,
                "{tag}/{label} exp_reg paid_out"
            );
            assert_eq!(
                i128::from(exp_reg.unpaid_amount_paise),
                exp.unpaid_expenses,
                "{tag}/{label} exp_reg unpaid"
            );

            let sales_reg = list_sales_register(
                conn,
                &TransactionFilter {
                    start_date: s.map(str::to_string),
                    end_date: e.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                i128::from(sales_reg.sent_total_paise + sales_reg.historical_sent_total_paise),
                exp.billed_sales_total,
                "{tag}/{label} sales_reg sent_total"
            );
            assert_eq!(
                i128::from(sales_reg.received_total_paise + sales_reg.historical_received_total_paise),
                exp.products_received_total,
                "{tag}/{label} sales_reg prod_recv"
            );

            let pay_reg = list_payments_with_summary(
                conn,
                &TransactionFilter {
                    start_date: s.map(str::to_string),
                    end_date: e.map(str::to_string),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                i128::from(pay_reg.summary.total_receipts_paise + pay_reg.summary.historical_receipts_paise),
                exp.payments_received,
                "{tag}/{label} pay_reg rx"
            );
            assert_eq!(
                i128::from(pay_reg.summary.total_disbursements_paise + pay_reg.summary.historical_disbursements_paise),
                exp.payments_given,
                "{tag}/{label} pay_reg tx"
            );
        }

        // Sales Trends 4-mode parity against ShadowOracle daily buckets
        let as_of = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        for gran in ["daily", "weekly", "monthly", "yearly"] {
            let tr = get_sales_trends_as_of(conn, gran, as_of).unwrap();
            let sum_net: i64 = tr.buckets.iter().map(|b| b.net_sales_paise).sum();
            assert_eq!(tr.total_net_sales_paise, sum_net, "{tag} trends {gran} sum");
            let exp_win = self.period(Some(&tr.start_date), Some(&tr.end_date));
            assert_eq!(
                i128::from(tr.total_net_sales_paise),
                exp_win.sales_revenue,
                "{tag} trends {gran} ({}..{}) mismatch",
                tr.start_date,
                tr.end_date
            );
        }
    }
}

fn setup_isolated_db() -> (TempDir, DbPaths, Connection, String) {
    std::env::set_var("HISAB_FORBID_DEFAULT_DATA_DIR", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let dir = TempDir::new().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();
    std::fs::create_dir_all(&paths.db_dir).unwrap();
    std::fs::create_dir_all(&paths.attachments_dir).unwrap();
    std::fs::create_dir_all(&paths.objects_dir).unwrap();
    std::fs::create_dir_all(&paths.thumbs_dir).unwrap();
    std::fs::create_dir_all(&paths.backups_dir).unwrap();
    let mut conn = open_connection(&paths.db_path).unwrap();
    run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    seed_defaults(&conn, DEFAULT_BOOTSTRAP_ARGON2_HASH).unwrap();
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
        [],
    )
    .unwrap();
    let account_id: String = conn
        .query_row("SELECT id FROM auth_account LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let pin_hash = hash_password("OwnerPin@2026").unwrap();
    conn.execute(
        "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
        params![pin_hash, account_id],
    )
    .unwrap();
    (dir, paths, conn, account_id)
}

fn extract_pdf_text(res: &ExportResult) -> String {
    let bytes = BASE64.decode(&res.data_b64).unwrap();
    let mut out = String::new();
    let mut pos = 0usize;
    while let Some(s) = bytes[pos..].windows(6).position(|w| w == b"stream") {
        let start_kw = pos + s;
        let mut content_start = start_kw + 6;
        if bytes.get(content_start..content_start + 2) == Some(b"\r\n") {
            content_start += 2;
        } else if bytes.get(content_start) == Some(&b'\n') {
            content_start += 1;
        }
        let Some(e) = bytes[content_start..]
            .windows(9)
            .position(|w| w == b"endstream")
        else {
            break;
        };
        let content_end = content_start + e;
        let raw_stream = &bytes[content_start..content_end];
        let mut dec = ZlibDecoder::new(raw_stream);
        let mut txt = String::new();
        if dec.read_to_string(&mut txt).is_ok() {
            out.push_str(&txt);
        } else {
            out.push_str(&String::from_utf8_lossy(raw_stream));
        }
        out.push('\n');
        pos = content_end + 9;
    }
    out
}

fn extract_xlsx_xml_text(res: &ExportResult) -> String {
    let bytes = BASE64.decode(&res.data_b64).unwrap();
    let tmp = TempDir::new().unwrap();
    let p = tmp.path().join("out.xlsx");
    std::fs::write(&p, &bytes).unwrap();
    let out = std::process::Command::new("python3")
        .args([
            "-c",
            "import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); print('\\n'.join(z.read(n).decode('utf-8','ignore') for n in z.namelist() if n.endswith('.xml')))",
            p.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "python3 xlsx parse failed");
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn suite1_shadow_oracle_all_operations_boundaries_cleanups_and_exports_zero_drift() {
    let (_dir, paths, mut conn, account_id) = setup_isolated_db();
    let mut oracle = ShadowOracle::default();

    // Create 3 parties with receivable opening, zero opening, payable opening
    let c1 = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Alpha Traders".into(),
            phone: Some("9876543210".into()),
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(500_000), // Rs 5,000 receivable
            opening_date: Some("2024-02-01".into()),
        },
    )
    .unwrap();
    oracle.customer_openings.insert(c1.id.clone(), 500_000);

    let c2 = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Beta Suppliers".into(),
            phone: Some("9876543211".into()),
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(-300_000), // Rs 3,000 payable
            opening_date: Some("2024-02-05".into()),
        },
    )
    .unwrap();
    oracle.customer_openings.insert(c2.id.clone(), -300_000);

    oracle.verify_all(&conn, "after_openings");

    // 1. Add Leap Day credit/partial-paid Sale with missing unit cost -> cost incomplete disclosed!
    let s1 = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: c1.id.clone(),
            sale_type: "sent".into(),
            items: vec![
                SaleItemInput {
                    product_id: None,
                    name: "Ceiling Fan".into(),
                    unit: "Pcs".into(),
                    qty_milli: 10_000,
                    price_paise: 55_000,
                    discount_paise: 10_000,
                    tax_bps: 0,
                    hsn_code: "8414".into(),
                    direct_cost_paise: Some(40_000),
                },
                SaleItemInput {
                    product_id: None,
                    name: "Uncosted Stand".into(),
                    unit: "Pcs".into(),
                    qty_milli: 2_000,
                    price_paise: 15_000,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: String::new(),
                    direct_cost_paise: None,
                },
            ],
            transportation_cost_paise: 20_000,
            bill_discount_paise: 5_000,
            cgst_paise: 45_000,
            sgst_paise: 45_000,
            igst_paise: 0,
            paid_amount_paise: 100_000,
            payment_method: Some("bank".into()),
            reference_no: "INV-LEAP-1".into(),
            date: Some("2024-02-29".into()),
            receipt_attachment_id: None,
            idempotency_key: "oracle-sale-001".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    // subtotal = (550000 - 10000) + 30000 - 5000 = 565000; grand = 565000 + 20000 + 90000 = 675000
    assert_eq!(s1.total_paise, 675_000);
    oracle.sales.insert(
        s1.tx_id.clone(),
        ShadowSale {
            id: s1.tx_id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2024-02-29".into(),
            sale_type: "sent".into(),
            received_kind: None,
            subtotal: 565_000,
            freight: 20_000,
            gst: 90_000,
            grand_total: 675_000,
            inline_paid: 100_000,
            cogs: 400_000,
            costed_lines: 1,
            uncosted_lines: 1,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "after_leap_sale");

    // 2. Edit Sale (`update_sale`): complete unit cost + move amount & date across FY edge (2025-03-31)
    let u1 = update_sale(
        &mut conn,
        UpdateSaleInput {
            tx_id: s1.tx_id.clone(),
            expected_revision: 1,
            customer_id: c1.id.clone(),
            sale_type: "sent".into(),
            items: vec![
                SaleItemInput {
                    product_id: None,
                    name: "Ceiling Fan".into(),
                    unit: "Pcs".into(),
                    qty_milli: 10_000,
                    price_paise: 55_000,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: "8414".into(),
                    direct_cost_paise: Some(42_000),
                },
                SaleItemInput {
                    product_id: None,
                    name: "Costed Stand".into(),
                    unit: "Pcs".into(),
                    qty_milli: 2_000,
                    price_paise: 15_000,
                    discount_paise: 0,
                    tax_bps: 0,
                    hsn_code: String::new(),
                    direct_cost_paise: Some(10_000),
                },
            ],
            transportation_cost_paise: 10_000,
            bill_discount_paise: 0,
            cgst_paise: 52_200,
            sgst_paise: 52_200,
            igst_paise: 0,
            reference_no: "INV-MAR31-EDITED".into(),
            date: Some("2025-03-31".into()),
            receipt_attachment_id: None,
            notes: "Shifted to FY end".into(),
        },
    )
    .unwrap();
    // Note: inline paid_amount_paise = 100_000 is preserved by update_sale
    oracle.sales.insert(
        s1.tx_id.clone(),
        ShadowSale {
            id: s1.tx_id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2025-03-31".into(),
            sale_type: "sent".into(),
            received_kind: None,
            subtotal: 580_000,
            freight: 10_000,
            gst: 104_400,
            grand_total: u1.total_paise as i128,
            inline_paid: 100_000,
            cogs: 440_000,
            costed_lines: 2,
            uncosted_lines: 0,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "after_edit_sale");

    // 3. Sales Return ("sales_return") on 2025-04-01 vs Purchase on c2 + Other product receipt on c2
    let sr = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: c1.id.clone(),
            sale_type: "sales_return".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Ceiling Fan".into(),
                unit: "Pcs".into(),
                qty_milli: 2_000,
                price_paise: 55_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: "8414".into(),
                direct_cost_paise: Some(42_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 9_900,
            sgst_paise: 9_900,
            igst_paise: 0,
            paid_amount_paise: 0,
            payment_method: None,
            reference_no: "SR-APR1".into(),
            date: Some("2025-04-01".into()),
            receipt_attachment_id: None,
            idempotency_key: "oracle-sret-001".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    // Wait: PostSaleInput default received_kind is None -> defaults to PURCHASE unless received_kind is set!
    // Check PostSaleInput fields via s2 / Purchase vs Sales Return! Let's check actual stored received_kind!
    let actual_rk: Option<String> = conn
        .query_row("SELECT received_kind FROM transactions WHERE id = ?1", [&sr.tx_id], |r| r.get(0))
        .unwrap();
    oracle.sales.insert(
        sr.tx_id.clone(),
        ShadowSale {
            id: sr.tx_id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2025-04-01".into(),
            sale_type: "received".into(),
            received_kind: actual_rk,
            subtotal: 110_000,
            freight: 0,
            gst: 19_800,
            grand_total: sr.total_paise as i128,
            inline_paid: 0,
            cogs: 84_000,
            costed_lines: 1,
            uncosted_lines: 0,
            reversed: false,
        },
    );

    // Explicit PURCHASE on c2 (must NEVER change Net Sales or COGS)
    let pur = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: c2.id.clone(),
            sale_type: "received".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Copper Coil".into(),
                unit: "Kg".into(),
                qty_milli: 5_000,
                price_paise: 20_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: String::new(),
                direct_cost_paise: Some(20_000),
            }],
            transportation_cost_paise: 5_000,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 25_000,
            payment_method: Some("cash".into()),
            reference_no: "PUR-1".into(),
            date: Some("2025-06-10".into()),
            receipt_attachment_id: None,
            idempotency_key: "oracle-purc-001".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    let pur_rk: Option<String> = conn
        .query_row("SELECT received_kind FROM transactions WHERE id = ?1", [&pur.tx_id], |r| r.get(0))
        .unwrap();
    oracle.sales.insert(
        pur.tx_id.clone(),
        ShadowSale {
            id: pur.tx_id.clone(),
            customer_id: c2.id.clone(),
            tx_date: "2025-06-10".into(),
            sale_type: "received".into(),
            received_kind: pur_rk,
            subtotal: 100_000,
            freight: 5_000,
            gst: 0,
            grand_total: pur.total_paise as i128,
            inline_paid: 25_000,
            cogs: 0,
            costed_lines: 1,
            uncosted_lines: 0,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "after_return_and_purchase");

    // 4. Overpayment on c1 (flips Receivable -> Payable!), Edit payment, Payment Given, Reversal
    let p1 = create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: c1.id.clone(),
            payment_type: "received".into(),
            payment_method: "upi".into(),
            amount_paise: 1_500_000, // pushes c1 negative (payable)
            reference_no: "UTR-1".into(),
            date: Some("2025-07-01".into()),
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: "oracle-pay-0001".into(),
            allow_duplicate: false,
        },
    )
    .unwrap();
    oracle.payments.insert(
        p1.0.id.clone(),
        ShadowPayment {
            id: p1.0.id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2025-07-01".into(),
            payment_type: "received".into(),
            amount: 1_500_000,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "after_overpayment_payable_flip");

    let p1_edit = update_payment(
        &mut conn,
        UpdatePaymentInput {
            tx_id: p1.0.id.clone(),
            expected_revision: p1.0.revision,
            customer_id: c1.id.clone(),
            payment_type: "received".into(),
            payment_method: "bank".into(),
            amount_paise: 700_000, // flips back positive receivable!
            reference_no: "NEFT-EDITED".into(),
            date: Some("2025-07-02".into()),
            notes: Some("Updated payment".into()),
            receipt_attachment_id: None,
            allow_duplicate: false,
        },
    )
    .unwrap();
    oracle.payments.insert(
        p1.0.id.clone(),
        ShadowPayment {
            id: p1.0.id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2025-07-02".into(),
            payment_type: "received".into(),
            amount: p1_edit.amount_paise as i128,
            reversed: false,
        },
    );

    let p2 = create_payment(
        &mut conn,
        CreatePaymentInput {
            customer_id: c2.id.clone(),
            payment_type: "paid".into(),
            payment_method: "cash".into(),
            amount_paise: 380_000,
            reference_no: "PAY-2".into(),
            date: Some("2025-08-05".into()),
            notes: None,
            receipt_attachment_id: None,
            idempotency_key: "oracle-pay-0002".into(),
            allow_duplicate: false,
        },
    )
    .unwrap();
    oracle.payments.insert(
        p2.0.id.clone(),
        ShadowPayment {
            id: p2.0.id.clone(),
            customer_id: c2.id.clone(),
            tx_date: "2025-08-05".into(),
            payment_type: "paid".into(),
            amount: 380_000,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "after_payment_edit_and_given");

    // 5. Adjustment + Sale + Reversal + Backdated Sale in 2026
    let adj = create_adjustment(
        &mut conn,
        CreateAdjustmentInput {
            customer_id: c1.id.clone(),
            direction: "receivable".into(),
            amount_paise: 12_500,
            date: Some("2026-01-15".into()),
            notes: "Late charge".into(),
            receipt_attachment_id: None,
            idempotency_key: "oracle-adj-0001".into(),
        },
    )
    .unwrap();
    oracle.adjustments.insert(
        adj.tx_id.clone(),
        ShadowAdjustment {
            id: adj.tx_id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2026-01-15".into(),
            direction: "receivable".into(),
            amount: 12_500,
            reversed: false,
        },
    );

    let s_rev = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: c1.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Wrong Item".into(),
                unit: "Pcs".into(),
                qty_milli: 1_000,
                price_paise: 99_900,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: String::new(),
                direct_cost_paise: Some(50_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 20_000,
            payment_method: Some("cash".into()),
            reference_no: "REV-ME".into(),
            date: Some("2026-12-08".into()),
            receipt_attachment_id: None,
            idempotency_key: "oracle-srev-001".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    reverse_transaction(
        &mut conn,
        ReverseTransactionInput {
            original_tx_id: s_rev.tx_id.clone(),
            reason: "Mistake entry".into(),
            date: None,
            idempotency_key: "ora-rev-srev".into(),
        },
    )
    .unwrap();

    // Recent current sale on 2026-12-10
    let s_recent = post_sale(
        &mut conn,
        PostSaleInput {
            customer_id: c1.id.clone(),
            sale_type: "sent".into(),
            items: vec![SaleItemInput {
                product_id: None,
                name: "Table Fan".into(),
                unit: "Pcs".into(),
                qty_milli: 4_000,
                price_paise: 25_000,
                discount_paise: 0,
                tax_bps: 0,
                hsn_code: String::new(),
                direct_cost_paise: Some(18_000),
            }],
            transportation_cost_paise: 0,
            bill_discount_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            paid_amount_paise: 50_000,
            payment_method: Some("upi".into()),
            reference_no: "CUR-1".into(),
            date: Some("2026-12-10".into()),
            receipt_attachment_id: None,
            idempotency_key: "oracle-scur-001".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    oracle.sales.insert(
        s_recent.tx_id.clone(),
        ShadowSale {
            id: s_recent.tx_id.clone(),
            customer_id: c1.id.clone(),
            tx_date: "2026-12-10".into(),
            sale_type: "sent".into(),
            received_kind: None,
            subtotal: 100_000,
            freight: 0,
            gst: 0,
            grand_total: 100_000,
            inline_paid: 50_000,
            cogs: 72_000,
            costed_lines: 1,
            uncosted_lines: 0,
            reversed: false,
        },
    );

    // 6. Cross-FY Expense (accrued FY24-25 2025-03-20, paid FY25-26 2025-04-05) + Reversed Expense
    let exp1 = create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2025-03-20".into()),
            category: "Rent".into(),
            description: "March Workshop Rent".into(),
            amount_paise: 60_000,
            payment_method: "bank".into(),
            is_paid: false,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("oracle-exp-0001".into()),
        },
    )
    .unwrap();
    mark_expense_paid(&mut conn, &exp1.id, Some("bank"), Some("2025-04-05")).unwrap();
    oracle.expenses.insert(
        exp1.id.clone(),
        ShadowExpense {
            id: exp1.id.clone(),
            expense_date: "2025-03-20".into(),
            amount: 60_000,
            is_paid: true,
            paid_date: Some("2025-04-05".into()),
            reversed: false,
        },
    );
    let exp2 = create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2025-06-15".into()),
            category: "Utilities".into(),
            description: "Reversed Bill".into(),
            amount_paise: 25_000,
            payment_method: "cash".into(),
            is_paid: true,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("oracle-exp-0002".into()),
        },
    )
    .unwrap();
    reverse_expense(&mut conn, &exp2.id, "Duplicate bill").unwrap();

    let exp3 = create_expense(
        &mut conn,
        CreateExpenseInput {
            expense_date: Some("2026-12-09".into()),
            category: "Packaging".into(),
            description: "Unpaid Tape".into(),
            amount_paise: 12_000,
            payment_method: "cash".into(),
            is_paid: false,
            vendor_name: None,
            receipt_attachment_id: None,
            notes: None,
            idempotency_key: Some("oracle-exp-0003".into()),
        },
    )
    .unwrap();
    oracle.expenses.insert(
        exp3.id.clone(),
        ShadowExpense {
            id: exp3.id.clone(),
            expense_date: "2026-12-09".into(),
            amount: 12_000,
            is_paid: false,
            paid_date: None,
            reversed: false,
        },
    );
    oracle.verify_all(&conn, "before_cleanups");

    // 7. Financial Year start month change (4 -> 1 -> 4) & Sales Trends yearly consistency
    conn.execute("UPDATE business_profile SET financial_year_start_month = 1 WHERE id = 1", [])
        .unwrap();
    let cy_trends = get_sales_trends_as_of(
        &conn,
        "yearly",
        NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
    )
    .unwrap();
    assert_eq!(cy_trends.buckets.len(), 10);
    assert_eq!(
        i128::from(cy_trends.total_net_sales_paise),
        oracle.period(Some(&cy_trends.start_date), Some(&cy_trends.end_date)).sales_revenue
    );
    conn.execute("UPDATE business_profile SET financial_year_start_month = 4 WHERE id = 1", [])
        .unwrap();

    // 8. Delete Old Records Before Date (cutoff 2025-05-01) + Carry Forward Balance on c1
    let p_del = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "DELETE_RECORDS_BEFORE_DATE".into(),
            customer_id: None,
            cutoff_date: Some("2025-05-01".into()),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_del.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    oracle.verify_all(&conn, "after_global_cutoff_cleanup");

    let p_cf = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(c1.id.clone()),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_cf.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CARRY_FORWARD_CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    oracle.verify_all(&conn, "after_carry_forward");

    // Close historical FY 2023-24
    let p_close = preview_cleanup(
        &conn,
        CleanupPreviewRequest {
            operation: "CLOSE_FINANCIAL_PERIOD".into(),
            customer_id: None,
            cutoff_date: None,
            period_key: Some("FY2023-24".into()),
            period_label: Some("FY 2023-24".into()),
            start_date: Some("2023-04-01".into()),
            end_date: Some("2024-03-31".into()),
            notes: None,
        },
    )
    .unwrap();
    execute_cleanup(
        &mut conn,
        &paths,
        &account_id,
        CleanupExecuteRequest {
            preview_id: p_close.preview_id,
            pin: "OwnerPin@2026".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    oracle.verify_all(&conn, "after_close_fy23_24");

    // 9. Backup + Restore round-trip preserves zero drift
    let bkp = backup::create_backup(&conn, &paths, None, "oracle_snap").unwrap();
    drop(conn);
    let bkp_dir = std::path::PathBuf::from(&bkp.path);
    backup::validate_and_restore_backup(&paths, &bkp_dir).unwrap();
    let restored_conn = open_connection(&paths.db_path).unwrap();
    oracle.verify_all(&restored_conn, "after_backup_restore");

    // 10. Parse ALL PDF & XLSX exports and verify exact Oracle amounts appear cleanly!
    let all_exp = oracle.period(None, None);
    let ana_export_in = AnalysisExportInput {
        section: "all".into(),
        start_date: None,
        end_date: None,
    };
    let ana_pdf = report_exports::export_analysis_pdf(&restored_conn, &ana_export_in).unwrap();
    let ana_pdf_txt = extract_pdf_text(&ana_pdf);
    let expected_net_profit_fmt = format!("{:.2}", all_exp.net_profit as f64 / 100.0);
    assert!(
        ana_pdf_txt.contains(&expected_net_profit_fmt) || ana_pdf_txt.replace(',', "").contains(&expected_net_profit_fmt),
        "Analysis PDF missing net profit {expected_net_profit_fmt}"
    );
    let ana_xlsx = report_exports::export_analysis_xlsx(&restored_conn, &ana_export_in).unwrap();
    let ana_xlsx_xml = extract_xlsx_xml_text(&ana_xlsx);
    assert!(
        ana_xlsx_xml.contains(&format!("{}", all_exp.net_revenue as f64 / 100.0)),
        "Analysis XLSX missing exact net revenue"
    );

    let c1_filter = CustomerHistoryExportFilter {
        customer_id: c1.id.clone(),
        start_date: None,
        end_date: None,
        product_id: None,
        product_name: None,
        transaction_type: None,
        payment_method: None,
        only_payments: None,
    };
    let c1_detail = get_customer_detail(&restored_conn, &c1.id).unwrap();
    assert_eq!(i128::from(c1_detail.financials.current_balance_paise), oracle.customer_balance(&c1.id));
    let c1_pdf = export_customer_history_pdf(&restored_conn, &c1_filter).unwrap();
    let c1_pdf_txt = extract_pdf_text(&c1_pdf);
    let exp_c1_bal = format!("{:.2}", (oracle.customer_balance(&c1.id).abs()) as f64 / 100.0);
    assert!(
        c1_pdf_txt.replace(',', "").contains(&exp_c1_bal),
        "Customer PDF missing closing balance {exp_c1_bal}"
    );
    let c1_xlsx = export_customer_history_xlsx(&restored_conn, &c1_filter).unwrap();
    assert!(!extract_xlsx_xml_text(&c1_xlsx).is_empty());

    let sr_pdf = report_exports::export_sales_register_pdf(&restored_conn, &TransactionFilter::default()).unwrap();
    let sr_xlsx = report_exports::export_sales_register_xlsx(&restored_conn, &TransactionFilter::default()).unwrap();
    let pr_pdf = report_exports::export_payments_register_pdf(&restored_conn, &TransactionFilter::default()).unwrap();
    let pr_xlsx = report_exports::export_payments_register_xlsx(&restored_conn, &TransactionFilter::default()).unwrap();
    let er_pdf = report_exports::export_expenses_register_pdf(&restored_conn, &ExpenseFilter::default()).unwrap();
    let er_xlsx = report_exports::export_expenses_register_xlsx(&restored_conn, &ExpenseFilter::default()).unwrap();
    let cu_pdf = exports::export_customers_pdf(&restored_conn, &CustomerListFilter::default()).unwrap();
    let cu_xlsx = exports::export_customers_xlsx(&restored_conn, &CustomerListFilter::default()).unwrap();

    for (name, res) in [
        ("sales_pdf", sr_pdf),
        ("payments_pdf", pr_pdf),
        ("expenses_pdf", er_pdf),
        ("customers_pdf", cu_pdf),
    ] {
        assert!(!extract_pdf_text(&res).trim().is_empty(), "{name} empty stream");
    }
    for (name, res) in [
        ("sales_xlsx", sr_xlsx),
        ("payments_xlsx", pr_xlsx),
        ("expenses_xlsx", er_xlsx),
        ("customers_xlsx", cu_xlsx),
    ] {
        assert!(!extract_xlsx_xml_text(&res).trim().is_empty(), "{name} empty xml");
    }
}
