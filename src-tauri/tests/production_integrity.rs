use hisab_desktop_lib::{
    auth::hash_password,
    db::{self, DbPaths},
    error::AppError,
    models::{
        CreateAdjustmentInput, CreateCustomerInput, CreateExpenseInput, CreatePaymentInput,
        DateRangeFilter, PostSaleInput, ReverseTransactionInput, SaleItemInput, TransactionFilter,
        UpdatePaymentInput, UpdateSaleInput,
    },
    services::{
        accounting::{
            get_cash_flow, get_profit_and_loss, get_trial_balance, post_journal_entry_in_tx,
            JournalLineInput, PostJournalInput, ACC_AR, ACC_CASH,
        },
        analytics::{get_analysis, get_dashboard_stats},
        calc_line_amount_paise, calc_tax_paise,
        customers::{create_customer, get_customer_detail},
        data_management::{
            execute_cleanup, expected_confirmation_phrase, preview_cleanup, CleanupExecuteRequest,
            CleanupPreviewRequest,
        },
        engine::{create_adjustment, post_sale, reverse_transaction, update_sale},
        expenses::create_expense,
        health::count_balance_mismatches,
        ledger::{
            create_payment, list_payments_with_summary, list_sales_register, list_transactions,
            update_payment,
        },
    },
};
use proptest::{
    prelude::*,
    test_runner::{RngSeed, TestCaseResult},
};
use rusqlite::Connection;
use std::{sync::Barrier, thread};

const DATE: &str = "2026-04-01";
const PRIOR_DAY: &str = "2026-03-31";

fn isolated_db() -> (tempfile::TempDir, DbPaths, Connection, String) {
    let dir = tempfile::tempdir().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().join("profile")).unwrap();
    let mut db = db::open_connection(&paths.db_path).unwrap();
    db::run_migrations(&mut db, &paths.db_path, &paths.backups_dir).unwrap();
    db::seed_defaults(&db, "invalid-test-hash").unwrap();
    let party = synthetic_party(&mut db, "Synthetic QA Party");
    (dir, paths, db, party)
}

fn synthetic_party(conn: &mut Connection, name: &str) -> String {
    create_customer(
        conn,
        CreateCustomerInput {
            name: name.into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(0),
            opening_date: None,
        },
    )
    .unwrap()
    .id
}

fn rounded(n: i128, denominator: i128) -> Option<i64> {
    let whole = n / denominator;
    let remainder = n % denominator;
    i64::try_from(whole + i128::from(remainder * 2 >= denominator)).ok()
}

fn sale(party: &str, id: &str, qty: i64, price: i64, cost: i64) -> PostSaleInput {
    PostSaleInput {
        customer_id: party.into(),
        sale_type: "sent".into(),
        items: vec![SaleItemInput {
            product_id: None,
            name: "QA Widget".into(),
            unit: "Pcs".into(),
            qty_milli: qty,
            price_paise: price,
            discount_paise: 0,
            tax_bps: 0,
            hsn_code: String::new(),
            direct_cost_paise: Some(cost),
        }],
        transportation_cost_paise: 0,
        bill_discount_paise: 0,
        cgst_paise: 0,
        sgst_paise: 0,
        igst_paise: 0,
        paid_amount_paise: 0,
        payment_method: None,
        reference_no: String::new(),
        date: Some(DATE.into()),
        notes: String::new(),
        receipt_attachment_id: None,
        idempotency_key: id.into(),
    }
}

fn payment(party: &str, id: &str, amount: i64, incoming: bool) -> CreatePaymentInput {
    CreatePaymentInput {
        customer_id: party.into(),
        payment_type: if incoming { "received" } else { "paid" }.into(),
        payment_method: "bank".into(),
        amount_paise: amount,
        reference_no: id.into(),
        date: Some(DATE.into()),
        notes: None,
        receipt_attachment_id: None,
        idempotency_key: id.into(),
        allow_duplicate: false,
    }
}

thread_local! {
    static FINANCIAL_FIXTURE: (tempfile::TempDir, DbPaths, Connection, String) = isolated_db();
}

fn financial_fixture() -> (Connection, String) {
    FINANCIAL_FIXTURE.with(|(_, _, template, party)| {
        let mut conn = Connection::open_in_memory().unwrap();
        rusqlite::backup::Backup::new(template, &mut conn)
            .unwrap()
            .step(-1)
            .unwrap();
        db::apply_pragmas(&conn).unwrap();
        (conn, party.clone())
    })
}

#[derive(Default)]
struct PeriodOracle {
    receipts: i64,
    disbursements: i64,
    sent: i64,
    received: i64,
    net_sales: i64,
    revenue: i64,
    cost: i64,
    expenses: i64,
    paid_expenses: i64,
    sales_ids: Vec<String>,
    payment_ids: Vec<String>,
    ledger_ids: Vec<String>,
}

fn financial_cases() -> ProptestConfig {
    let mut config = ProptestConfig::default();
    if matches!(config.rng_seed, RngSeed::Random) {
        config.rng_seed = RngSeed::Fixed(31810);
    }
    config
}

fn compare_ids(actual: Vec<String>, expected: &[String]) -> TestCaseResult {
    let mut expected = expected.to_vec();
    let mut actual = actual;
    expected.sort_unstable();
    actual.sort_unstable();
    prop_assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn invalid_journal_leaves_no_header_lines_or_sequence_change() {
    let (mut conn, _) = financial_fixture();
    let sequence = |db: &Connection| -> i64 {
        db.query_row(
            "SELECT gl_next_entry_seq FROM business_profile WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    let before = sequence(&conn);
    let tx = conn.transaction().unwrap();
    let result = post_journal_entry_in_tx(
        &tx,
        PostJournalInput {
            entry_date: DATE.into(),
            entry_date_epoch_ms: hisab_desktop_lib::services::ist_start_of_day_epoch_ms(DATE)
                .unwrap(),
            source_type: "QA".into(),
            source_id: None,
            narration: String::new(),
            is_complete_cost: true,
            idempotency_key: None,
            lines: vec![
                JournalLineInput::debit(ACC_AR, None, 100),
                JournalLineInput::credit(ACC_CASH, None, 99),
            ],
        },
    );
    assert!(
        matches!(result, Err(AppError::Validation(message)) if message.contains("Unbalanced journal entry"))
    );
    for table in ["journal_entries", "journal_lines"] {
        let count: i64 = tx
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
    assert_eq!(sequence(&tx), before);
}

#[test]
fn sale_accepts_exact_amount_boundaries_and_rejects_invalid_values() {
    let (mut conn, party) = financial_fixture();
    let basic = sale(&party, "mutation-sale-boundary", 1_000, 100, 25);
    let mut invalid = basic.clone();
    invalid.items[0].discount_paise = 101;
    assert!(post_sale(&mut conn, invalid).is_err());

    let mut invalid = basic.clone();
    invalid.bill_discount_paise = 101;
    assert!(post_sale(&mut conn, invalid).is_err());

    let mut invalid = basic.clone();
    invalid.paid_amount_paise = 101;
    assert!(post_sale(&mut conn, invalid).is_err());

    let mut invalid = basic.clone();
    invalid.igst_paise = 12;
    invalid.cgst_paise = 6;
    assert!(post_sale(&mut conn, invalid).is_err());

    let mut invalid = basic.clone();
    invalid.transportation_cost_paise = -1;
    assert!(
        matches!(post_sale(&mut conn, invalid), Err(AppError::Validation(message)) if message.contains("cannot be negative"))
    );

    let mut invalid = basic.clone();
    invalid.bill_discount_paise = -1;
    assert!(
        matches!(post_sale(&mut conn, invalid), Err(AppError::Validation(message)) if message.contains("cannot be negative"))
    );

    let mut too_many = basic.clone();
    too_many.items = vec![basic.items[0].clone(); 101];
    assert!(post_sale(&mut conn, too_many).is_err());

    let mut many = basic.clone();
    many.items = vec![basic.items[0].clone(); 100];
    many.paid_amount_paise = 10_000;
    assert_eq!(post_sale(&mut conn, many).unwrap().total_paise, 10_000);

    let mut line = basic.clone();
    line.idempotency_key = "mutation-exact-line-discount".into();
    line.items[0].discount_paise = 100;
    assert_eq!(post_sale(&mut conn, line).unwrap().total_paise, 0);

    let mut bill = basic;
    bill.idempotency_key = "mutation-exact-bill-discount".into();
    bill.bill_discount_paise = 100;
    assert_eq!(post_sale(&mut conn, bill).unwrap().total_paise, 0);
    assert_eq!(
        get_customer_detail(&conn, &party)
            .unwrap()
            .customer
            .current_due_paise,
        0
    );
}

#[test]
fn zero_revenue_has_finite_zero_profit_margins() {
    let (conn, _) = financial_fixture();
    let report = get_profit_and_loss(&conn, Some(DATE), Some(DATE)).unwrap();
    assert_eq!(report.net_revenue_paise, 0);
    assert_eq!(report.gross_margin_pct, 0.0);
    assert_eq!(report.profit_margin_pct, 0.0);
}

#[test]
fn partially_costed_sale_keeps_known_cost_without_claiming_complete_profit() {
    let (mut conn, party) = financial_fixture();
    let mut input = sale(&party, "mutation-partial-cost", 1_000, 800, 200);
    let mut uncosted = input.items[0].clone();
    uncosted.name = "Uncosted synthetic item".into();
    uncosted.direct_cost_paise = None;
    input.items.push(uncosted);
    let sale = post_sale(&mut conn, input).unwrap();
    assert_eq!(sale.total_paise, 1_600);
    assert_eq!(sale.total_direct_cost_paise, 200);
    assert_eq!(sale.gross_profit_paise, 0);
    let row =
        hisab_desktop_lib::services::ledger::get_transaction_by_id(&conn, &sale.tx_id).unwrap();
    assert_eq!(row.cost_status, "PARTIAL_COST");
    let report = get_profit_and_loss(&conn, Some(DATE), Some(DATE)).unwrap();
    assert_eq!(
        (report.costed_lines_count, report.uncosted_lines_count),
        (1, 1)
    );
    assert!(!report.has_complete_cost_data);
}

#[test]
fn reversal_undoes_each_direction_and_rejects_a_second_cancellation() {
    let (mut conn, party) = financial_fixture();
    let mut purchase = sale(&party, "mutation-reversal-purchase", 1_000, 700, 250);
    purchase.sale_type = "purchase".into();
    let purchase = post_sale(&mut conn, purchase).unwrap().tx_id;
    let incoming = create_payment(
        &mut conn,
        payment(&party, "mutation-reversal-receipt", 300, true),
    )
    .unwrap()
    .0;
    let outgoing = create_payment(
        &mut conn,
        payment(&party, "mutation-reversal-disbursement", 200, false),
    )
    .unwrap()
    .0;
    assert_eq!(
        get_customer_detail(&conn, &party)
            .unwrap()
            .customer
            .current_due_paise,
        -800
    );

    for (original, expected_due) in [
        (purchase, -100),
        (incoming.id, 200),
        (outgoing.id.clone(), 0),
    ] {
        let input = ReverseTransactionInput {
            original_tx_id: original.clone(),
            reason: "Synthetic cancellation".into(),
            date: Some(DATE.into()),
            idempotency_key: format!("reversal-{original}"),
        };
        let posted = reverse_transaction(&mut conn, input.clone()).unwrap();
        assert_eq!(
            get_customer_detail(&conn, &party)
                .unwrap()
                .customer
                .current_due_paise,
            expected_due
        );
        for id in [posted.tx_id, original] {
            let mut again = input.clone();
            again.idempotency_key = format!("second-reversal-{id}");
            again.original_tx_id = id;
            assert!(matches!(
                reverse_transaction(&mut conn, again),
                Err(AppError::Conflict(_))
            ));
        }
    }
    let edit = UpdatePaymentInput {
        tx_id: outgoing.id,
        expected_revision: outgoing.revision + 1,
        customer_id: party.clone(),
        payment_type: "paid".into(),
        payment_method: "bank".into(),
        amount_paise: 200,
        reference_no: String::new(),
        date: Some(DATE.into()),
        notes: None,
        receipt_attachment_id: None,
        allow_duplicate: false,
    };
    assert!(matches!(
        update_payment(&mut conn, edit),
        Err(AppError::Conflict(message)) if message.contains("Reversed transactions cannot be edited")
    ));
    assert_eq!(
        get_customer_detail(&conn, &party)
            .unwrap()
            .customer
            .total_paid_paise,
        0
    );
    assert_eq!(
        get_cash_flow(&conn, Some(DATE), Some(DATE))
            .unwrap()
            .net_cash_flow_paise,
        0
    );
    assert!(get_trial_balance(&conn, Some(DATE)).unwrap().is_balanced);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 4096,
        rng_seed: RngSeed::Fixed(31809),
        ..ProptestConfig::default()
    })]
    #[test]
    fn monetary_primitives_match_integer_oracle(
        qty in any::<i64>(), price in any::<i64>(), rate in 0i64..=10_000,
        ordinary_qty in 0i64..1_000_000, ordinary_price in 0i64..100_000_000,
    ) {
        for (q, p) in [(qty, price), (ordinary_qty, ordinary_price)] {
            let expected = if q >= 0 && p >= 0 {
                rounded(i128::from(q) * i128::from(p), 1000)
            } else {
                None
            };
            prop_assert_eq!(calc_line_amount_paise(q, p).ok(), expected);
        }
        let subtotal = price.saturating_abs();
        prop_assert_eq!(calc_tax_paise(subtotal, rate).ok(),
            rounded(i128::from(subtotal) * i128::from(rate), 10_000));
    }
}

#[test]
fn monetary_primitives_handle_zero_and_reject_negative_operands() {
    assert_eq!(calc_line_amount_paise(0, 1).unwrap(), 0);
    assert_eq!(calc_line_amount_paise(1, 0).unwrap(), 0);
    assert!(calc_line_amount_paise(-1, 1).is_err());
    assert!(calc_line_amount_paise(1, -1).is_err());
    assert_eq!(calc_tax_paise(0, 1_800).unwrap(), 0);
    assert_eq!(calc_tax_paise(1_000, 0).unwrap(), 0);
    assert!(calc_tax_paise(-1, 1_800).is_err());
    assert!(calc_tax_paise(1_000, -1).is_err());
}

#[test]
fn payment_direction_edit_reconciles_both_sides_of_fiscal_boundary() {
    let (_dir, _paths, mut conn, party) = isolated_db();
    let mut receipt = payment(&party, "integrity-payment-edit", 12_300, true);
    receipt.date = Some(PRIOR_DAY.into());
    let (original, _) = create_payment(&mut conn, receipt).unwrap();
    let input = UpdatePaymentInput {
        tx_id: original.id,
        expected_revision: original.revision,
        customer_id: party.clone(),
        payment_type: "paid".into(),
        payment_method: "bank".into(),
        amount_paise: 4_500,
        reference_no: "integrity-payment-edit".into(),
        date: Some(DATE.into()),
        notes: None,
        receipt_attachment_id: None,
        allow_duplicate: false,
    };
    update_payment(&mut conn, input.clone()).unwrap();
    assert!(update_payment(&mut conn, input).is_err());
    let party = get_customer_detail(&conn, &party).unwrap();
    assert_eq!(party.customer.current_due_paise, 4_500);
    assert_eq!(party.customer.total_paid_paise, 0);
    assert_eq!(party.financials.payment_received_paise, 0);
    assert_eq!(party.financials.payment_given_paise, 4_500);
    assert_eq!(
        get_cash_flow(&conn, Some(PRIOR_DAY), Some(PRIOR_DAY))
            .unwrap()
            .net_cash_flow_paise,
        0,
    );
    assert_eq!(
        get_cash_flow(&conn, Some(DATE), Some(DATE))
            .unwrap()
            .net_cash_flow_paise,
        -4_500
    );
    assert!(get_trial_balance(&conn, Some(DATE)).unwrap().is_balanced);
}

#[test]
fn payment_edit_moves_the_posting_between_customers() {
    let (mut conn, original_party) = financial_fixture();
    let new_party = synthetic_party(&mut conn, "Different synthetic party");
    let (receipt, _) = create_payment(
        &mut conn,
        payment(&original_party, "mutation-payment-move", 7_000, true),
    )
    .unwrap();
    let input = UpdatePaymentInput {
        tx_id: receipt.id,
        expected_revision: receipt.revision,
        customer_id: new_party.clone(),
        payment_type: "received".into(),
        payment_method: "bank".into(),
        amount_paise: 4_500,
        reference_no: receipt.reference_no,
        date: Some(DATE.into()),
        notes: None,
        receipt_attachment_id: None,
        allow_duplicate: false,
    };
    update_payment(&mut conn, input).unwrap();
    let outgoing = get_customer_detail(&conn, &original_party).unwrap();
    let incoming = get_customer_detail(&conn, &new_party).unwrap();
    assert_eq!(
        (
            outgoing.customer.current_due_paise,
            outgoing.customer.total_paid_paise
        ),
        (0, 0)
    );
    assert_eq!(
        (
            incoming.customer.current_due_paise,
            incoming.customer.total_paid_paise
        ),
        (-4_500, 4_500)
    );
    assert_eq!(count_balance_mismatches(&conn).unwrap(), 0);
}

proptest! {
    #![proptest_config(financial_cases())]
    #[test]
    fn ledger_and_reports_reconcile_across_transactions(
        entries in prop::collection::vec(
            (1_000i64..50_000, 100i64..300_000, 0i64..70_000, 0i64..10_000, 0u8..=10, any::<bool>()),
            16..=16,
        ),
    ) {
        let (mut db, party) = financial_fixture();
        let mut periods = [PeriodOracle::default(), PeriodOracle::default()];
        let mut due = 0;
        let mut stored_transactions = 0;
        for (i, (qty, price, unit_cost, ancillary, kind, new_year)) in entries.into_iter().enumerate() {
            let [prior, current] = &mut periods;
            let period = if new_year { current } else { prior };
            let date = if new_year { DATE } else { PRIOR_DAY };
            let alternate_date = if new_year { PRIOR_DAY } else { DATE };
            let key = format!("integrity-entry-{i}");
            match kind {
                0..=3 | 10 => {
                    let is_purchase = kind == 2;
                    let is_return = kind == 3;
                    let gross = rounded(i128::from(qty) * i128::from(price), 1000).unwrap();
                    let discount = ancillary % (gross / 2 + 1);
                    let net = gross - 2 * discount;
                    let freight = ancillary % 17;
                    let tax = if i % 2 == 0 {
                        rounded(i128::from(net) * 1_800, 10_000).unwrap()
                    } else {
                        2 * rounded(i128::from(net) * 900, 10_000).unwrap()
                    };
                    let total = net + freight + tax;
                    let paid = if kind == 10 { 0 } else { ancillary % (total + 1) };
                    let direct = rounded(i128::from(qty) * i128::from(unit_cost), 1000).unwrap();
                    let mut input = sale(&party, &key, qty, price, unit_cost);
                    input.date = Some(date.into());
                    if is_purchase { input.sale_type = "purchase".into(); }
                    if is_return { input.sale_type = "sales_return".into(); }
                    input.items[0].discount_paise = discount;
                    input.bill_discount_paise = discount;
                    if i % 2 == 0 {
                        input.igst_paise = tax;
                    } else {
                        input.cgst_paise = tax / 2;
                        input.sgst_paise = tax / 2;
                    }
                    input.transportation_cost_paise = freight;
                    input.paid_amount_paise = paid;
                    let posted = if kind == 10 {
                        let mut original = sale(&party, &key, 1_000, price, unit_cost);
                        original.date = Some(alternate_date.into());
                        let original = post_sale(&mut db, original).unwrap();
                        let edit = UpdateSaleInput {
                            tx_id: original.tx_id.clone(), expected_revision: 1, customer_id: party.clone(),
                            sale_type: input.sale_type.clone(), items: input.items.clone(),
                            transportation_cost_paise: freight, bill_discount_paise: discount,
                            cgst_paise: input.cgst_paise, sgst_paise: input.sgst_paise, igst_paise: input.igst_paise,
                            reference_no: String::new(), date: Some(date.into()),
                            receipt_attachment_id: None, notes: String::new(),
                        };
                        let updated = update_sale(&mut db, edit.clone()).unwrap();
                        prop_assert!(update_sale(&mut db, edit).is_err());
                        prop_assert_eq!(&updated.tx_id, &original.tx_id);
                        updated
                    } else {
                        post_sale(&mut db, input.clone()).unwrap()
                    };
                    stored_transactions += 1;
                    prop_assert_eq!(posted.total_paise, total);
                    prop_assert_eq!(posted.total_direct_cost_paise, if is_purchase { 0 } else { direct });
                    let expected_gross = match (is_purchase, is_return) {
                        (true, _) => 0,
                        (_, true) => direct - net,
                        _ => net - direct,
                    };
                    prop_assert_eq!(posted.gross_profit_paise, expected_gross);

                    if kind == 1 {
                        let reverse = ReverseTransactionInput {
                            original_tx_id: posted.tx_id,
                            reason: "QA cancellation".into(),
                            date: Some(date.into()),
                            idempotency_key: format!("reverse-{key}"),
                        };
                        let reversed = reverse_transaction(&mut db, reverse.clone()).unwrap();
                        let replay = reverse_transaction(&mut db, reverse).unwrap();
                        prop_assert!(reversed.is_new);
                        prop_assert!(!replay.is_new);
                        prop_assert_eq!(replay.tx_id, reversed.tx_id);
                        stored_transactions += 1;
                    } else {
                        let duplicate = post_sale(&mut db, input).unwrap();
                        prop_assert!(!duplicate.is_new);
                        prop_assert_eq!(&duplicate.tx_id, &posted.tx_id);
                        period.sales_ids.push(posted.tx_id.clone());
                        if paid > 0 { period.payment_ids.push(posted.tx_id.clone()); }
                        period.ledger_ids.push(posted.tx_id);
                        if is_purchase || is_return {
                            period.received += total;
                            period.disbursements += paid;
                            due -= total - paid;
                        } else {
                            period.sent += total;
                            period.receipts += paid;
                            due += total - paid;
                        }
                        if !is_purchase {
                            let sign = if is_return { -1 } else { 1 };
                            period.net_sales += sign * net;
                            period.revenue += sign * (net + freight);
                            period.cost += sign * direct;
                        }
                    }
                }
                4 | 5 | 8 | 9 => {
                    let incoming = kind == 4 || kind == 8;
                    let mut input = payment(&party, &key, price, incoming);
                    input.date = Some(date.into());
                    let record = if kind >= 8 {
                        let mut original = payment(&party, &key, price + 17, !incoming);
                        original.date = Some(alternate_date.into());

                        let (original, fresh) = create_payment(&mut db, original).unwrap();
                        prop_assert!(fresh);
                        let edit = UpdatePaymentInput {
                            tx_id: original.id, expected_revision: original.revision,
                            customer_id: party.clone(), payment_type: input.payment_type.clone(),
                            payment_method: input.payment_method.clone(), amount_paise: price,
                            reference_no: input.reference_no.clone(), date: Some(date.into()),
                            notes: None, receipt_attachment_id: None, allow_duplicate: false,
                        };

                        let updated = update_payment(&mut db, edit.clone()).unwrap();
                        prop_assert!(update_payment(&mut db, edit).is_err());
                        updated
                    } else {

                        let (record, fresh) = create_payment(&mut db, input.clone()).unwrap();
                        prop_assert!(fresh);
                        record
                    };
                    stored_transactions += 1;
                    let (replay, fresh) = create_payment(&mut db, input).unwrap();
                    prop_assert!(!fresh);
                    prop_assert_eq!(&replay.id, &record.id);
                    period.payment_ids.push(record.id.clone());
                    period.ledger_ids.push(record.id);
                    if incoming {
                        due -= price;
                        period.receipts += price;
                    } else {
                        due += price;
                        period.disbursements += price;
                    }
                }
                _ => {
                    let paid = kind == 6;
                    let input = CreateExpenseInput {
                        expense_date: Some(date.into()), category: "Electricity".into(),
                        description: "QA usage".into(), amount_paise: price, payment_method: "bank".into(),
                        is_paid: paid, vendor_name: None, receipt_attachment_id: None,
                        notes: None, idempotency_key: Some(key),
                    };
                    let created = create_expense(&mut db, input.clone()).unwrap();
                    let replay = create_expense(&mut db, input).unwrap();
                    prop_assert_eq!(created.id, replay.id);
                    period.expenses += price;
                    if paid { period.paid_expenses += price; }
                }
            }
            let detail = get_customer_detail(&db, &party).unwrap();
            prop_assert_eq!(detail.financials.current_balance_paise, due);
            prop_assert_eq!(detail.customer.current_due_paise, due);
            prop_assert_eq!(detail.customer.total_purchase_paise, periods.iter().map(|p| p.sent).sum::<i64>());
            prop_assert_eq!(detail.customer.total_paid_paise, periods.iter().map(|p| p.receipts).sum::<i64>());
        }
        let actual_count: i64 = db.query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0)).unwrap();
        prop_assert_eq!(actual_count, stored_transactions);
        for (period, date) in periods.iter().zip([PRIOR_DAY, DATE]) {
            check_period(&db, &party, date, period, due)?;
        }
        prop_assert!(get_trial_balance(&db, Some(DATE)).unwrap().is_balanced);
        prop_assert_eq!(count_balance_mismatches(&db).unwrap(), 0);
        db::verify_db_integrity(&db).unwrap();
        prop_assert!(db::verify_foreign_keys(&db).unwrap());
    }
}

fn check_period(
    conn: &Connection,
    party: &str,
    date: &str,
    expected: &PeriodOracle,
    due: i64,
) -> TestCaseResult {
    let range = DateRangeFilter {
        start_date: Some(date.into()),
        end_date: Some(date.into()),
    };
    let filter = TransactionFilter {
        start_date: range.start_date.clone(),
        end_date: range.end_date.clone(),
        include_reversed: Some(false),
        limit: Some(50),
        ..Default::default()
    };
    let sales = list_sales_register(conn, &filter).unwrap();
    let payments = list_payments_with_summary(conn, &filter).unwrap();
    let ledger = list_transactions(
        conn,
        &TransactionFilter {
            customer_id: Some(party.into()),
            ..filter
        },
    )
    .unwrap();
    prop_assert_eq!(
        (sales.sent_total_paise, sales.received_total_paise),
        (expected.sent, expected.received)
    );
    prop_assert_eq!(sales.total as usize, expected.sales_ids.len());
    prop_assert_eq!(
        (
            payments.summary.total_receipts_paise,
            payments.summary.total_disbursements_paise
        ),
        (expected.receipts, expected.disbursements)
    );
    prop_assert_eq!(payments.total as usize, expected.payment_ids.len());
    prop_assert_eq!(ledger.total as usize, expected.ledger_ids.len());
    compare_ids(
        sales.data.into_iter().map(|row| row.id).collect(),
        &expected.sales_ids,
    )?;
    compare_ids(
        payments.data.into_iter().map(|row| row.id).collect(),
        &expected.payment_ids,
    )?;
    compare_ids(
        ledger.data.into_iter().map(|row| row.id).collect(),
        &expected.ledger_ids,
    )?;
    let dashboard = get_dashboard_stats(conn, &range).unwrap();
    let analysis = get_analysis(conn, &range).unwrap();
    let cash = expected.receipts - expected.disbursements - expected.paid_expenses;
    prop_assert_eq!(
        (
            dashboard.total_sales_sent_paise,
            dashboard.total_products_received_paise,
            dashboard.payments_received_paise,
            dashboard.payments_given_paise,
            dashboard.business_expenses_paise,
            dashboard.net_cash_movement_paise,
            dashboard.total_receivables_paise,
            dashboard.total_payables_paise,
        ),
        (
            expected.net_sales,
            expected.received,
            expected.receipts,
            expected.disbursements,
            expected.expenses,
            cash,
            due.max(0),
            (-due).max(0),
        )
    );
    prop_assert_eq!(analysis.profit_and_loss.net_revenue_paise, expected.revenue);
    prop_assert_eq!(
        analysis.profit_and_loss.recorded_direct_cost_paise,
        expected.cost
    );
    prop_assert_eq!(
        analysis.profit_and_loss.operating_expenses_paise,
        expected.expenses
    );
    prop_assert_eq!(
        analysis.profit_and_loss.net_profit_paise,
        expected.revenue - expected.cost - expected.expenses
    );
    prop_assert_eq!(analysis.cash_flow.net_cash_flow_paise, cash);
    prop_assert_eq!(analysis.cash_flow.methods_breakdown.iter().map(|m| m.total_paise).sum::<i64>(), cash);
    Ok(())
}

const CLEANUP_PIN: &str = "synthetic-property-fixture";
const HISTORICAL_DAY: &str = "2011-03-31";
const CUTOFF_DAY: &str = "2011-04-01";

thread_local! {
    static CLEANUP_HASH: String = hash_password(CLEANUP_PIN).unwrap();
}

fn authorize_cleanup_fixture(conn: &Connection) -> String {
    let account: String = conn
        .query_row(
            "SELECT id FROM auth_account WHERE username = 'business'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    CLEANUP_HASH.with(|hash| {
        conn.execute(
            "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
            [hash, &account],
        )
        .unwrap();
    });
    conn.execute(
        "UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'",
        [],
    )
    .unwrap();
    account
}

#[test]
fn cleanup_preserves_reversal_pairs_that_straddle_cutoff() {
    for (original_date, reversal_date) in
        [(HISTORICAL_DAY, CUTOFF_DAY), (CUTOFF_DAY, HISTORICAL_DAY)]
    {
        let (_dir, paths, mut conn, party) = isolated_db();
        let account = authorize_cleanup_fixture(&conn);
        let mut original = sale(&party, "mutation-cutoff-original", 1_000, 500, 300);
        original.date = Some(original_date.into());
        let original = post_sale(&mut conn, original).unwrap().tx_id;
        let reversal = reverse_transaction(
            &mut conn,
            ReverseTransactionInput {
                original_tx_id: original.clone(),
                reason: "Synthetic reversal".into(),
                date: Some(reversal_date.into()),
                idempotency_key: "mutation-cutoff-reversal".into(),
            },
        )
        .unwrap()
        .tx_id;
        let mut eligible = sale(&party, "mutation-cutoff-eligible", 1_000, 250, 100);
        eligible.date = Some(HISTORICAL_DAY.into());
        let eligible = post_sale(&mut conn, eligible).unwrap().tx_id;
        let operation = "DELETE_CUSTOMER_BEFORE_DATE";
        let preview = preview_cleanup(
            &conn,
            CleanupPreviewRequest {
                operation: operation.into(),
                customer_id: Some(party.clone()),
                cutoff_date: Some(CUTOFF_DAY.into()),
                period_key: None,
                period_label: None,
                start_date: None,
                end_date: None,
                notes: None,
            },
        )
        .unwrap();
        assert!(preview.can_execute);
        assert_eq!(preview.protected_tx_skipped, 1);
        assert_eq!(preview.transactions_to_delete, 1);
        assert_eq!(
            cleanup_party(
                &mut conn,
                &paths,
                &account,
                &party,
                operation,
                Some(CUTOFF_DAY)
            ),
            (1, 250)
        );
        let kept: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE id IN (?1, ?2)",
                [&original, &reversal],
                |row| row.get(0),
            )
            .unwrap();
        let removed: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE id = ?1",
                [&eligible],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!((kept, removed), (2, 0));
        assert!(db::verify_foreign_keys(&conn).unwrap());
    }
}

fn cleanup_party(
    conn: &mut Connection,
    paths: &DbPaths,
    account: &str,
    party: &str,
    operation: &str,
    cutoff: Option<&str>,
) -> (i64, i64) {
    let preview = preview_cleanup(
        conn,
        CleanupPreviewRequest {
            operation: operation.into(),
            customer_id: Some(party.into()),
            cutoff_date: cutoff.map(str::to_owned),
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )
    .unwrap();
    assert!(preview.can_execute, "{:?}", preview.blockers);
    let result = execute_cleanup(
        conn,
        paths,
        account,
        CleanupExecuteRequest {
            preview_id: preview.preview_id,
            pin: CLEANUP_PIN.into(),
            confirmation_phrase: expected_confirmation_phrase(operation).into(),
            acknowledge_backup_copies: true,
        },
    )
    .unwrap();
    assert_eq!(result.balance_mismatches, 0);
    assert!(result.integrity_verified && result.trial_balance_ok);
    assert_eq!(result.before_balance_paise, result.after_balance_paise);
    assert_eq!(preview.transactions_to_delete, result.deleted_transactions);
    let audit_scope: String = conn
        .query_row(
            "SELECT scope_label FROM data_cleanup_audit WHERE id = ?1",
            [&result.audit_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(audit_scope, preview.scope_label);
    (result.deleted_transactions, result.after_balance_paise)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: ProptestConfig::default().cases.min(96),
        rng_seed: RngSeed::Fixed(31812),
        ..ProptestConfig::default()
    })]
    #[test]
    fn cutoff_and_reset_preserve_exact_historical_reports(
        old_price in 1_001i64..500_000,
        boundary_price in 1_001i64..500_000,
        receipt in 1i64..1_000_000,
        cost in 1i64..100_000,
        untouched_price in 1_001i64..50_000,
        settle_exactly in any::<bool>(),
        record_old_cost in any::<bool>(),
    ) {
        let (_dir, paths, mut conn, party) = isolated_db();
        let account = authorize_cleanup_fixture(&conn);
        let untouched_party = synthetic_party(&mut conn, "Unrelated QA Party");
        let mut old = sale(&party, "integrity-old-sale", 1_000, old_price, cost);
        old.date = Some(HISTORICAL_DAY.into());
        old.items[0].direct_cost_paise = record_old_cost.then_some(cost);
        let old_id = post_sale(&mut conn, old).unwrap().tx_id;
        let mut boundary = sale(&party, "integrity-boundary-sale", 1_000, boundary_price, cost);
        boundary.date = Some(CUTOFF_DAY.into());
        let boundary_id = post_sale(&mut conn, boundary).unwrap().tx_id;
        let receipt = if settle_exactly { old_price + boundary_price } else { receipt };
        let mut old_receipt = payment(&party, "integrity-historical-receipt", receipt, true);
        old_receipt.date = Some(HISTORICAL_DAY.into());
        let receipt_id = create_payment(&mut conn, old_receipt).unwrap().0.id;
        let mut untouched = sale(&untouched_party, "integrity-untouched-sale", 1_000, untouched_price, cost);
        untouched.date = Some(CUTOFF_DAY.into());
        let untouched_id = post_sale(&mut conn, untouched).unwrap().tx_id;
        let due = old_price + boundary_price - receipt;

        for phase in 0..=2 {
            match phase {
                1 => prop_assert_eq!(cleanup_party(&mut conn, &paths, &account, &party, "DELETE_CUSTOMER_BEFORE_DATE", Some(CUTOFF_DAY)), (2, due)),
                2 => {
                    let operation = if due == 0 { "RESET_CUSTOMER_FRESH_ZERO" } else { "RESET_CUSTOMER_WITH_BALANCE" };
                    prop_assert_eq!(cleanup_party(&mut conn, &paths, &account, &party, operation, None), (1, due));
                }
                _ => {}
            }

            let target = get_customer_detail(&conn, &party).unwrap();
            prop_assert_eq!(target.financials.current_balance_paise, due);
            prop_assert_eq!(target.customer.current_due_paise, due);
            prop_assert_eq!(target.financials.product_sent_paise, if phase == 2 { 0 } else { old_price + boundary_price });
            prop_assert_eq!(target.financials.payment_received_paise, if phase == 2 { 0 } else { receipt });
            if phase == 1 {
                prop_assert_eq!(target.financials.opening_balance_paise, old_price - receipt);
            } else if phase == 2 {
                prop_assert_eq!(target.financials.opening_balance_paise, due);
            }
            let unrelated = get_customer_detail(&conn, &untouched_party).unwrap();
            prop_assert_eq!(unrelated.customer.current_due_paise, untouched_price);
            let mut ledger_ids = vec![untouched_id.clone()];
            if phase < 2 { ledger_ids.push(boundary_id.clone()); }
            if phase == 0 { ledger_ids.extend([old_id.clone(), receipt_id.clone()]); }
            let active_ids = conn.prepare("SELECT id FROM transactions WHERE category <> 'OPENING'").unwrap()
                .query_map([], |r| r.get(0)).unwrap().collect::<Result<Vec<String>, _>>().unwrap();
            compare_ids(active_ids, &ledger_ids)?;

            let old_direct = if record_old_cost { cost } else { 0 };
            for (date, revenue, direct, cash, uncosted) in [(HISTORICAL_DAY, old_price, old_direct, receipt, i64::from(!record_old_cost)), (CUTOFF_DAY, boundary_price + untouched_price, cost * 2, 0, 0)] {
                let range = DateRangeFilter { start_date: Some(date.into()), end_date: Some(date.into()) };
                let filter = TransactionFilter { start_date: range.start_date.clone(), end_date: range.end_date.clone(), include_reversed: Some(false), ..Default::default() };
                let dashboard = get_dashboard_stats(&conn, &range).unwrap();
                let analysis = get_analysis(&conn, &range).unwrap();
                let sales = list_sales_register(&conn, &filter).unwrap();
                let payments = list_payments_with_summary(&conn, &filter).unwrap();
                prop_assert_eq!(dashboard.total_sales_sent_paise, revenue);
                prop_assert_eq!(dashboard.net_cash_movement_paise, cash);
                prop_assert_eq!(analysis.profit_and_loss.net_profit_paise, revenue - direct);
                prop_assert_eq!(analysis.profit_and_loss.uncosted_lines_count, uncosted);
                prop_assert_eq!(analysis.profit_and_loss.has_complete_cost_data, uncosted == 0);
                prop_assert_eq!(analysis.cash_flow.net_cash_flow_paise, cash);
                prop_assert_eq!(analysis.cash_flow.methods_breakdown.iter().map(|m| m.total_paise).sum::<i64>(), cash);
                prop_assert_eq!(sales.sent_total_paise + sales.historical_sent_total_paise, revenue);
                prop_assert_eq!(payments.summary.total_receipts_paise + payments.summary.historical_receipts_paise, cash);
            }
            prop_assert!(get_trial_balance(&conn, None).unwrap().is_balanced);
            db::verify_db_integrity(&conn).unwrap();
            prop_assert!(db::verify_foreign_keys(&conn).unwrap());
        }
    }
}

#[test]
fn failed_post_is_atomic_and_concurrent_retries_commit_once() {
    let (_dir, paths, mut db, party) = isolated_db();
    let input = sale(&party, "integrity-raced-sale", 1_500, 101, 31);
    db.execute_batch(
        "CREATE TEMP TRIGGER reject_items BEFORE INSERT ON transaction_items
                      BEGIN SELECT RAISE(ABORT, 'integrity test injected failure'); END;",
    )
    .unwrap();
    let error = post_sale(&mut db, input.clone()).unwrap_err();
    assert!(error
        .to_string()
        .contains("integrity test injected failure"));
    for table in [
        "transactions",
        "transaction_items",
        "product_catalog",
        "journal_entries",
        "sales_daily_summaries",
    ] {
        let rows: i64 = db
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rows, 0, "{table} retained a write after rollback");
    }
    assert_eq!(
        get_customer_detail(&db, &party)
            .unwrap()
            .customer
            .current_due_paise,
        0
    );
    db.execute_batch("DROP TRIGGER reject_items").unwrap();

    let start = Barrier::new(8);
    let outcomes = thread::scope(|scope| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let mut worker = db::open_existing_connection(&paths.db_path).unwrap();
                    start.wait();
                    post_sale(&mut worker, input.clone()).unwrap()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outcomes.iter().filter(|result| result.is_new).count(), 1);
    assert!(outcomes
        .iter()
        .all(|result| result.tx_id == outcomes[0].tx_id));
    let transaction_rows: i64 = db
        .query_row("SELECT COUNT(*) FROM transactions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(transaction_rows, 1);
    assert_eq!(
        get_customer_detail(&db, &party)
            .unwrap()
            .customer
            .current_due_paise,
        152
    );
    assert!(get_trial_balance(&db, None).unwrap().is_balanced);
    db::verify_db_integrity(&db).unwrap();
    assert!(db::verify_foreign_keys(&db).unwrap());
}

#[test]
fn rejected_migration_keeps_legacy_schema_and_allows_a_repaired_retry() {
    let (_dir, paths, mut conn, customer) = isolated_db();
    let tx_id = post_sale(
        &mut conn,
        sale(&customer, "integrity-migration-sale", 1_000, 5_199, 30),
    )
    .unwrap()
    .tx_id;
    conn.execute_batch(include_str!("fixtures/drop_v23_product_analysis.sql")).unwrap();
    conn.execute_batch(include_str!("fixtures/drop_v22_financial_daily_totals.sql")).unwrap();
    conn.execute_batch(include_str!("fixtures/drop_v20_search_projections.sql")).unwrap();
    conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))
        .unwrap();
    conn.execute_batch(
        "DELETE FROM schema_migrations WHERE version >= 17;
                        PRAGMA foreign_keys = OFF;",
    )
    .unwrap();
    conn.execute(
        "UPDATE transactions SET customer_id = 'missing-party' WHERE id = ?1",
        [&tx_id],
    )
    .unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    assert!(!db::verify_foreign_keys(&conn).unwrap());

    let error = db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap_err();
    assert!(error
        .to_string()
        .contains("Foreign key integrity verification failed"));
    let version: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        version, 16,
        "rejected migration advanced the recorded schema"
    );
    let leaked_objects: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('dashboard_daily_totals', 'sales_register_daily_totals', 'product_analysis_single', 'product_analysis_multi', 'product_analysis_source')",
        [], |row| row.get(0),
    ).unwrap();
    assert_eq!(leaked_objects, 0);
    assert_eq!(
        conn.pragma_query_value(None, "foreign_keys", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );

    conn.execute(
        "UPDATE transactions SET customer_id = ?1 WHERE id = ?2",
        [&customer, &tx_id],
    )
    .unwrap();
    assert_eq!(
        db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap(),
        db::SCHEMA_VERSION
    );
    let amount: i64 = conn
        .query_row(
            "SELECT sent_paise FROM sales_register_daily_totals",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(amount, 5_199);
    assert_eq!(
        get_customer_detail(&conn, &customer)
            .unwrap()
            .financials
            .current_balance_paise,
        5_199
    );
    assert!(db::verify_foreign_keys(&conn).unwrap());
}

#[test]
fn audit_out_of_range_customer_balance_rolls_back_posting() {
    let (_dir, paths, mut conn, party) = isolated_db();
    create_adjustment(
        &mut conn,
        CreateAdjustmentInput {
            customer_id: party.clone(),
            direction: "receivable".into(),
            amount_paise: i64::MAX - 100,
            date: Some(DATE.into()),
            notes: String::new(),
            receipt_attachment_id: None,
            idempotency_key: "audit-large-adjustment".into(),
        },
    )
    .unwrap();

    let result = post_sale(
        &mut conn,
        sale(&party, "audit-balance-overflow", 1_000, 101, 25),
    );
    let storage_class: String = conn
        .query_row(
            "SELECT typeof(current_due_paise) FROM customers WHERE id = ?1",
            [&party],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        matches!(&result, Err(AppError::Validation(message)) if message.contains("out of range")),
        "large balance wrote {storage_class}, operation returned {result:?}"
    );
    assert_eq!(storage_class, "integer");
    assert_eq!(
        get_customer_detail(&conn, &party)
            .unwrap()
            .customer
            .current_due_paise,
        i64::MAX - 100
    );
    let counts: (i64, i64, i64) = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM transactions), (SELECT COUNT(*) FROM transaction_items), (SELECT COUNT(*) FROM journal_entries)",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).unwrap();
    assert_eq!(counts, (1, 0, 1));

    let backup =
        hisab_desktop_lib::backup::create_backup(&conn, &paths, None, "audit-balance").unwrap();
    let restore_dir = tempfile::tempdir().unwrap();
    let restored = hisab_desktop_lib::state::AppState::initialize_with_secrets(
        restore_dir.path().to_path_buf(),
        std::sync::Arc::new(hisab_desktop_lib::cloud::secrets::MemorySecretStore::new()),
    )
    .unwrap();
    restored
        .restore_from_backup_folder(std::path::Path::new(&backup.path))
        .unwrap();
    restored
        .with_conn(|db| {
            assert_eq!(
                get_customer_detail(db, &party)?.customer.current_due_paise,
                i64::MAX - 100
            );
            db::verify_db_integrity(db)?;
            assert!(db::verify_foreign_keys(db)?);
            Ok(())
        })
        .unwrap();
}

#[test]
fn audit_reversing_payment_direction_preserves_exact_large_balance() {
    let (mut conn, party) = financial_fixture();
    let amount = 5_000_000_000_000_000_000;
    let (original, _) = create_payment(
        &mut conn,
        payment(&party, "audit-large-receipt", amount, true),
    )
    .unwrap();
    update_payment(
        &mut conn,
        UpdatePaymentInput {
            tx_id: original.id,
            expected_revision: original.revision,
            customer_id: party.clone(),
            payment_type: "paid".into(),
            payment_method: "bank".into(),
            amount_paise: amount,
            reference_no: original.reference_no,
            date: Some(DATE.into()),
            notes: None,
            receipt_attachment_id: None,
            allow_duplicate: false,
        },
    )
    .unwrap();
    let detail = get_customer_detail(&conn, &party).unwrap();
    assert_eq!(detail.customer.current_due_paise, amount);
    assert_eq!(detail.financials.current_balance_paise, amount);
    assert_eq!(detail.customer.total_paid_paise, 0);
}

#[test]
fn audit_minimum_opening_balance_returns_validation_without_party_write() {
    let (mut conn, _) = financial_fixture();
    let result = create_customer(
        &mut conn,
        CreateCustomerInput {
            name: "Overflow opening synthetic party".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(i64::MIN),
            opening_date: Some(DATE.into()),
        },
    );
    assert!(
        matches!(result, Err(AppError::Validation(message)) if message.contains("out of range"))
    );
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM customers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn audit_simultaneous_payment_edits_commit_only_one_revision() {
    let (_dir, paths, mut conn, party) = isolated_db();
    let original = create_payment(&mut conn, payment(&party, "audit-raced-payment", 100, true))
        .unwrap()
        .0;
    let first_writer = db::open_existing_connection(&paths.db_path).unwrap();
    let second_writer = db::open_existing_connection(&paths.db_path).unwrap();
    let begin = Barrier::new(2);
    let (first, second) = thread::scope(|scope| {
        let edit = |mut writer, amount_paise| {
            begin.wait();
            update_payment(
                &mut writer,
                UpdatePaymentInput {
                    tx_id: original.id.clone(),
                    expected_revision: original.revision,
                    customer_id: party.clone(),
                    payment_type: "received".into(),
                    payment_method: "bank".into(),
                    amount_paise,
                    reference_no: original.reference_no.clone(),
                    date: Some(DATE.into()),
                    notes: None,
                    receipt_attachment_id: None,
                    allow_duplicate: false,
                },
            )
        };
        let first = scope.spawn(move || edit(first_writer, 225));
        let second = scope.spawn(move || edit(second_writer, 375));
        (first.join().unwrap(), second.join().unwrap())
    });
    let (record, error) = match (first, second) {
        (Ok(record), Err(error)) | (Err(error), Ok(record)) => (record, error),
        other => panic!("expected one successful edit and one conflict: {other:?}"),
    };
    assert!(matches!(error, AppError::Conflict(message) if message.contains("modified")));
    assert_eq!(record.revision, original.revision + 1);
    let detail = get_customer_detail(&conn, &party).unwrap();
    assert_eq!(detail.customer.current_due_paise, -record.amount_paise);
    assert_eq!(detail.customer.total_paid_paise, record.amount_paise);
    assert_eq!(
        get_cash_flow(&conn, Some(DATE), Some(DATE))
            .unwrap()
            .net_cash_flow_paise,
        record.amount_paise
    );
    assert_eq!(count_balance_mismatches(&conn).unwrap(), 0);
    assert!(get_trial_balance(&conn, Some(DATE)).unwrap().is_balanced);
}

#[test]
fn sales_search_uses_the_replacement_database_even_when_connection_counters_repeat() {
    use hisab_desktop_lib::services::ledger::list_sales_register;
    use std::fs;
    let (dir_a, paths_a, mut a, party_a) = isolated_db();
    let (dir_b, paths_b, mut b, party_b) = isolated_db();
    let first = post_sale(&mut a, sale(&party_a, "cache-audit-first", 1_000, 359, 25)).unwrap();
    let second = post_sale(&mut b, sale(&party_b, "cache-audit-second", 1_000, 492, 25)).unwrap();
    assert_ne!(first.tx_id, second.tx_id);
    a.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    b.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    drop(a);
    drop(b);
    let active = dir_a.path().join("audit-active.db");
    fs::copy(&paths_a.db_path, &active).unwrap();
    let filter = TransactionFilter { search: Some("Synthetic QA Party".into()), include_reversed: Some(false), ..Default::default() };
    let db_a = db::open_existing_connection(&active).unwrap();
    let read_version = |db: &Connection| db.pragma_query_value(None, "data_version", |row| row.get::<_, i64>(0)).unwrap();
    let version_a = read_version(&db_a);
    let changes_a = db_a.total_changes();
    let prior = list_sales_register(&db_a, &filter).unwrap();
    assert_eq!(prior.sent_total_paise, 359);
    assert_eq!(prior.data[0].id, first.tx_id);
    drop(db_a);
    fs::copy(&paths_b.db_path, &active).unwrap();
    let db_b = db::open_existing_connection(&active).unwrap();
    assert_eq!((read_version(&db_b), db_b.total_changes()), (version_a, changes_a));
    let exact = list_sales_register(&db_b, &TransactionFilter::default()).unwrap();
    assert_eq!(exact.sent_total_paise, 492);
    let actual = list_sales_register(&db_b, &filter).unwrap();
    assert_eq!((actual.sent_total_paise, actual.data.first().map(|r| r.id.as_str())), (492, Some(second.tx_id.as_str())));
    drop(dir_b);
}

#[test]
fn customer_directory_preserves_activity_and_balances_across_reversals() {
    use hisab_desktop_lib::models::CustomerListFilter;
    use hisab_desktop_lib::services::customers::list_customers;

    let (_dir, _paths, mut conn, party) = isolated_db();
    let other = synthetic_party(&mut conn, "Secondary QA Party");
    post_sale(&mut conn, sale(&party, "first-active", 1_000, 900, 25)).unwrap();
    let mut upcoming = sale(&party, "later-reversed", 1_000, 4_000, 25);
    upcoming.date = Some("2026-04-03".into());
    let reversed = post_sale(&mut conn, upcoming).unwrap();
    let args = ReverseTransactionInput {
        original_tx_id: reversed.tx_id,
        reason: "Synthetic return to verified balance".into(),
        date: Some("2026-04-03".into()),
        idempotency_key: "directory-reversal".into(),
    };
    reverse_transaction(&mut conn, args).unwrap();
    create_payment(&mut conn, payment(&party, "directory-receipt", 300, true)).unwrap();
    post_sale(&mut conn, sale(&other, "different-party", 1_000, 87, 25)).unwrap();

    let response = list_customers(&conn, &CustomerListFilter::default()).unwrap();
    assert_eq!(response.total, 2);
    let entry = response.data.iter().find(|row| row.id == party).unwrap();
    assert_eq!(entry.current_due_paise, 600);
    assert_eq!(entry.last_sale.as_ref().unwrap().amount_paise, 900);
    assert_eq!(entry.last_sale.as_ref().unwrap().date, DATE);
    assert_eq!(entry.last_payment.as_ref().unwrap().amount_paise, 300);
    assert_eq!(get_customer_detail(&conn, &party).unwrap().financials.current_balance_paise, 600);
}

#[test]
fn cleanup_revision_tracks_committed_item_changes_without_count_or_balance_changes() {
    let (_dir, _paths, mut conn, party) = isolated_db();
    let posted = post_sale(&mut conn, sale(&party, "snapshot-revision-sale", 1_000, 359, 25)).unwrap();
    let request = CleanupPreviewRequest {
        operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
        customer_id: Some(party.clone()),
        cutoff_date: None,
        period_key: None,
        period_label: None,
        start_date: None,
        end_date: None,
        notes: None,
    };
    let original = preview_cleanup(&conn, request.clone()).unwrap();
    {
        let tx = conn.transaction().unwrap();
        tx.execute("UPDATE transaction_items SET name = 'Uncommitted label' WHERE transaction_id = ?1", [&posted.tx_id]).unwrap();
        tx.rollback().unwrap();
    }
    let after_rollback = preview_cleanup(&conn, request.clone()).unwrap();
    assert_eq!(original.snapshot_hash, after_rollback.snapshot_hash);
    conn.execute("UPDATE transaction_items SET name = 'Committed label' WHERE transaction_id = ?1", [&posted.tx_id]).unwrap();
    let after_commit = preview_cleanup(&conn, request).unwrap();
    assert_ne!(original.snapshot_hash, after_commit.snapshot_hash);
    assert_eq!(original.transactions_to_delete, after_commit.transactions_to_delete);
    assert_eq!(original.before_balance_paise, after_commit.before_balance_paise);
}

#[test]
fn product_projection_preserves_split_rounding_edits_rollback_and_rebuild() {
    let (_root, paths, mut conn, customer) = isolated_db();
    let mut input = sale(&customer, "product-projection", 1000, 1001, 120);
    input.bill_discount_paise = 1;
    post_sale(&mut conn, input).unwrap();
    let check = |conn: &Connection, revenue: i64, units: i64| {
        use hisab_desktop_lib::{models::DateRangeFilter,services::analytics::analysis_section};
        let report = analysis_section(conn, &DateRangeFilter::default(), "sales").unwrap();
        let rows = report["topProducts"].as_array().unwrap();
        assert_eq!(rows.iter().map(|r|r["totalRevenuePaise"].as_i64().unwrap()).sum::<i64>(), revenue);
        assert_eq!(rows.iter().map(|r|r["totalSoldMilli"].as_i64().unwrap()).sum::<i64>(), units);
        let bounded = DateRangeFilter { start_date: Some("1900-01-01".into()), end_date: None };
        assert_eq!(report["topProducts"],analysis_section(conn,&bounded,"sales").unwrap()["topProducts"]);
    };
    check(&conn,1000,1000);
    let transaction = conn.transaction().unwrap();
    transaction.execute("INSERT INTO transaction_items(transaction_id,line_order,name,qty_milli,price_paise)
        SELECT id,1,'Second',2000,500 FROM transactions WHERE category='SALE'",[]).unwrap();
    check(&transaction,1000,3000);
    transaction.execute("DELETE FROM transaction_items WHERE name='Second'",[]).unwrap();
    check(&transaction,1000,1000);
    transaction.execute("UPDATE transaction_items SET name='Renamed',qty_milli=1500",[]).unwrap();
    check(&transaction,1000,1500);
    transaction.execute("UPDATE transactions SET is_reversed=1 WHERE category='SALE'",[]).unwrap();
    check(&transaction,0,0);
    transaction.rollback().unwrap();
    check(&conn,1000,1000);
    conn.execute_batch(include_str!("fixtures/drop_v23_product_analysis.sql")).unwrap();
    conn.execute("DELETE FROM schema_migrations WHERE version>=23",[]).unwrap();
    db::run_migrations(&mut conn,&paths.db_path,&paths.backups_dir).unwrap();
    check(&conn,1000,1000);
    let mut returned = sale(&customer, "product-projection-return", 500, 600, 120);
    returned.sale_type = "sales_return".into();
    post_sale(&mut conn,returned).unwrap();
    check(&conn,700,500);
    let tx = conn.transaction().unwrap();
    tx.execute("UPDATE transaction_items SET name='qa widget' WHERE transaction_id IN
        (SELECT id FROM transactions WHERE transaction_type='received')",[]).unwrap();
    check(&tx,700,500);
    tx.execute("DELETE FROM transactions WHERE category='SALE'",[]).unwrap();
    check(&tx,0,0);
    tx.rollback().unwrap();
    check(&conn,700,500);
    assert!(db::verify_foreign_keys(&conn).unwrap());
}

#[test]
fn customer_codes_survive_migration_edits_and_exact_lookup() {
    use hisab_desktop_lib::{models::{CustomerListFilter, UpdateCustomerInput}, services::customers};
    let (_dir, paths, mut conn, original) = isolated_db();
    conn.execute_batch("DROP TABLE customer_codes; DELETE FROM schema_migrations WHERE version=24;").unwrap();
    db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
    let legacy = customers::get_customer_by_id(&conn, &original).unwrap();
    assert_eq!(legacy.customer_code.as_ref().unwrap().len(), 5);
    let add = |conn: &mut Connection, city: &str, phone: &str| {
        customers::create_customer_with_city(conn, CreateCustomerInput {
            name: "Same name".into(), phone: Some(phone.into()), business_name: Some("Store".into()),
            gst_number: None, address: None, notes: None, opening_balance_paise: None, opening_date: None,
        }, city).unwrap()
    };
    let a = add(&mut conn, " New   Delhi ", "9876543210");
    let b = add(&mut conn, "new delhi", "9876543211");
    let c = add(&mut conn, "Mumbai", "9876543212");
    let code = a.customer_code.unwrap();
    assert_eq!(a.city, "New Delhi");
    assert_eq!(code.len(), 5);
    assert_ne!(code, b.customer_code.clone().unwrap());
    assert_eq!(&code[..2], &b.customer_code.unwrap()[..2]);
    assert_ne!(&code[..2], &c.customer_code.unwrap()[..2]);
    let updated = customers::update_customer_with_city(&mut conn, UpdateCustomerInput {
        id: a.id.clone(), expected_revision: a.revision, name: a.name, phone: Some(a.phone),
        business_name: Some(a.business_name), gst_number: None, address: None, notes: None,
    }, Some("Mumbai")).unwrap();
    assert_eq!(updated.city, "Mumbai");
    assert_eq!(updated.customer_code.as_ref(), Some(&code));
    drop(conn);
    let conn = db::open_existing_connection(&paths.db_path).unwrap();
    for search in [code.clone(), format!("#{code}")] {
        let result = customers::list_customers(&conn, &CustomerListFilter {
            search: Some(search), selector: Some(true), ..Default::default()
        }).unwrap();
        assert_eq!(result.total, 1);
        assert_eq!(result.data[0].id, a.id);
        assert_eq!(result.data[0].business_name, "Store");
    }
    assert_eq!(customers::get_customer_by_id(&conn, &original).unwrap().customer_code, legacy.customer_code);
    conn.execute("DELETE FROM customers WHERE id=?1", [&a.id]).unwrap();
    assert!(conn.query_row("SELECT customer_id IS NULL AND city='' AND issue_city='' FROM customer_codes WHERE code=?1",
        [&code], |r| r.get::<_,bool>(0)).unwrap());
    assert!(db::verify_foreign_keys(&conn).unwrap());
    db::verify_db_integrity(&conn).unwrap();
}

#[test]
fn cash_methods_net_outgoing_and_incoming_in_the_same_fiscal_year() {
    let (mut db, party) = financial_fixture();
    for (key, amount, incoming, day) in [
        ("cash-in-first", 10_000_000, true, "2026-04-01"),
        ("cash-in-second", 12_000_000, true, "2026-12-26"),
        ("cash-out-first", 1_000_000, false, "2026-12-25"),
        ("cash-out-second", 1_000_000, false, "2027-03-31"),
        ("out-of-period", 75, false, "2027-04-01"),
    ] {
        let mut p = payment(&party, key, amount, incoming);
        p.date = Some(day.into());
        p.payment_method = "cash".into();
        create_payment(&mut db, p).unwrap();
    }
    let cf = get_cash_flow(&db, Some(DATE), Some("2027-03-31")).unwrap();
    assert_eq!(cf.net_cash_flow_paise, 20_000_000);
    assert_eq!(cf.methods_breakdown.len(), 1);
    assert_eq!(cf.methods_breakdown[0].method, "cash");
    assert_eq!(cf.methods_breakdown[0].total_paise, 20_000_000);

    let mut purchase = sale(&party, "inline-purchase", 1000, 50000, 0);
    purchase.sale_type = "purchase".into();
    purchase.paid_amount_paise = 12345;
    purchase.payment_method = Some("upi".into());
    post_sale(&mut db, purchase).unwrap();
    let cf = get_cash_flow(&db, None, None).unwrap();
    assert_eq!(cf.methods_breakdown[1].method, "upi");
    assert_eq!(cf.methods_breakdown[1].total_paise, -12345);
    assert_eq!(cf.methods_breakdown.iter().map(|m| m.total_paise).sum::<i64>(), cf.net_cash_flow_paise);
}

#[test]
fn same_amount_payments_need_matching_proof_for_the_same_customer() {
    let (mut db, party) = financial_fixture();
    let other = synthetic_party(&mut db, "Other party");
    let mut bill = sale(&party, "sale-100", 1000, 10_000, 0);
    bill.reference_no = "BILL-100".into();
    post_sale(&mut db, bill).unwrap();
    let mut p = payment(&party, "upi-first", 10_000, true);
    p.payment_method = "upi".into();
    p.reference_no.clear();
    create_payment(&mut db, p.clone()).unwrap();
    assert_eq!(get_customer_detail(&db, &party).unwrap().customer.current_due_paise, 0);
    p.idempotency_key = "upi-second".into();
    create_payment(&mut db, p.clone()).unwrap();
    p.reference_no = "BILL-100".into();
    p.idempotency_key = "upi-with-ref".into();
    create_payment(&mut db, p.clone()).unwrap();
    p.reference_no = " bill-100 ".into();
    p.amount_paise = 900;
    p.idempotency_key = "upi-another-party".into();
    p.customer_id = other;
    create_payment(&mut db, p.clone()).unwrap();
    p.customer_id = party.clone();
    p.idempotency_key = "upi-confirmed".into();
    assert!(matches!(create_payment(&mut db, p.clone()), Err(AppError::Conflict(_))));
    assert_eq!(get_customer_detail(&db, &party).unwrap().customer.current_due_paise, -20_000);
    p.allow_duplicate = true;
    assert!(create_payment(&mut db, p.clone()).unwrap().1);
    assert!(!create_payment(&mut db, p).unwrap().1);
    assert_eq!(get_customer_detail(&db, &party).unwrap().customer.current_due_paise, -20_900);
    db::verify_db_integrity(&db).unwrap();
}

#[test]
fn archived_outgoing_cash_stays_negative_without_a_false_duplicate() {
    let (_dir, paths, mut conn, party) = isolated_db();
    let account = authorize_cleanup_fixture(&conn);
    let mut p = payment(&party, "historic-payment", 1200, false);
    p.date = Some(HISTORICAL_DAY.into());
    p.payment_method = "cash".into();
    p.reference_no.clear();
    create_payment(&mut conn, p).unwrap();
    cleanup_party(&mut conn, &paths, &account, &party, "DELETE_CUSTOMER_BEFORE_DATE", Some(CUTOFF_DAY));
    let cf = get_cash_flow(&conn, Some(HISTORICAL_DAY), Some(HISTORICAL_DAY)).unwrap();
    assert_eq!(cf.net_cash_flow_paise, -1200);
    assert_eq!(cf.methods_breakdown.len(), 1);
    assert_eq!(cf.methods_breakdown[0].method, "cash");
    assert_eq!(cf.methods_breakdown[0].total_paise, -1200);
    let duplicate = hisab_desktop_lib::storage::find_duplicate_payment_candidates(
        &conn, &party, 1200, HISTORICAL_DAY, "", None,
    ).unwrap();
    assert!(!duplicate.has_potential_duplicate);
}
