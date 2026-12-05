//! Independent long-running payroll ledger QA using production payroll services.
use chrono::{Months, NaiveDate};
use hisab_desktop_lib::{
    models::{
        AddLabourAdvanceEntryInput, AttendanceItemInput, CreateLabourInput, MarkAttendanceInput,
        PayLabourInput, SetWorkerWageRateInput,
    },
    services::{
        accounting::{get_cash_flow, get_profit_and_loss},
        labour,
    },
    state::AppState,
};
use std::time::Instant;

const MONTHS: u32 = 168;
const WORKERS: usize = 6;

#[test]
#[ignore = "opt-in business history QA; exercises 168 monthly payroll periods"]
fn payroll_rollover_reconciles_each_worker_over_fourteen_financial_years() {
    std::env::set_var("HISAB_FAIL_CLOSED_ISOLATION", "1");
    std::env::set_var("HISAB_SECRET_BACKEND", "memory");
    let root = tempfile::tempdir().unwrap();
    let state = AppState::initialize(root.path().to_owned()).unwrap();
    state.with_conn(|conn| {
        conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", [])?;
        let started = Instant::now();
        let workers: Vec<_> = (0..WORKERS).map(|i| labour::create_labour_staff(conn, CreateLabourInput {
            name: format!("Synthetic historical fan assembler {i:02}"), role: Some("Assembly".into()),
            phone: None, wage_type: Some("DAILY".into()), salary_paise: 50_001, notes: None,
        })).collect::<Result<_, _>>()?;
        let first = NaiveDate::from_ymd_opt(2012, 4, 5).unwrap();
        let mut earned = [0i64; WORKERS];
        let mut paid = [0i64; WORKERS];
        let mut advance = [0i64; WORKERS];
        let mut purged = 0usize;
        let mut marked = 0usize;
        let mut payments = 0usize;
        let mut advances = 0usize;
        for n in 0..MONTHS {
            let date = first.checked_add_months(Months::new(n)).unwrap().to_string();
            let month = &date[..7];
            let rates: Vec<i64> = (0..WORKERS).map(|i| 50_001 + 123 * i as i64 + 721 * i64::from(n / 12)).collect();
            if n % 12 == 0 {
                for (id, &rate) in workers.iter().zip(&rates) {
                    labour::set_worker_wage_rate(conn, SetWorkerWageRateInput {
                        labour_id: id.clone(), daily_rate_paise: rate, wage_type: Some("DAILY".into()),
                        effective_from: Some(date.clone()), notes: None,
                    })?;
                }
            }
            let rows: Vec<_> = workers.iter().enumerate().map(|(i, id)| AttendanceItemInput {
                labour_id: id.clone(), overtime_paise: 0,
                status: if i == WORKERS - 1 { "absent" } else if (n as usize + i) % 4 == 0 { "half_day" } else { "present" }.into(),
            }).collect();
            marked += labour::mark_attendance_with_ref(conn, MarkAttendanceInput { date: date.clone(), records: rows.clone() }, month)?;
            for (i, entry) in rows.iter().enumerate() {
                let newly_earned = match entry.status.as_str() {
                    "present" => rates[i], "half_day" => (rates[i] + 1) / 2, "absent" => 0, _ => unreachable!(),
                };
                earned[i] += newly_earned;
                if newly_earned > 0 && (n as usize + i) % 3 != 0 {
                    let payment = labour::pay_labour(conn, PayLabourInput {
                        labour_id: entry.labour_id.clone(), month: Some(month.into()), amount_paise: newly_earned,
                        overtime_paise: 0, bonus_paise: 0, deduction_paise: 0, advance_deducted_paise: 0,
                        payment_method: Some("bank".into()), payment_date: Some(date.clone()), notes: None,
                        idempotency_key: Some(format!("qa-payroll-history-pay-{n}-{i}")),
                    })?;
                    assert_eq!(payment.net_paid_paise, newly_earned);
                    paid[i] += newly_earned;
                    payments += 1;
                }
                if i == WORKERS - 1 && n % 12 == 0 {
                    let amount = 1_011 + i64::from(n);
                    labour::add_labour_advance_entry(conn, AddLabourAdvanceEntryInput {
                        labour_id: entry.labour_id.clone(), amount_paise: amount, entry_date: Some(date.clone()),
                        payment_method: Some("cash".into()), notes: None, idempotency_key: Some(format!("qa-payroll-history-advance-{n}")),
                    })?;
                    advance[i] += amount;
                    advances += 1;
                }
            }
            purged += labour::reconcile_and_prune_attendance_retention_at(conn, month)?;
            let register = labour::get_payroll_register_with_ref(conn, Some(month), None, Some(&date))?;
            assert_eq!(register.active_months.len(), 3);
            for (i, id) in workers.iter().enumerate() {
                let row = register.workers.iter().find(|row| row.id == *id).unwrap();
                assert_eq!(row.lifetime_earned_paise, earned[i], "worker {i} earned on {date}");
                assert_eq!(row.lifetime_paid_paise, paid[i], "worker {i} paid on {date}");
                assert_eq!(row.outstanding_wages_paise, earned[i] - paid[i], "worker {i} due on {date}");
                assert_eq!(row.available_advance_paise, advance[i], "worker {i} advance on {date}");
            }
        }
        assert_eq!(marked, MONTHS as usize * WORKERS);
        assert_eq!(purged, (MONTHS as usize - 3) * WORKERS);
        let pnl = get_profit_and_loss(conn, None, None)?;
        let cf = get_cash_flow(conn, None, None)?;
        assert_eq!(pnl.payroll_expenses_paise, earned.iter().sum::<i64>());
        assert_eq!(cf.payroll_payments_paise, paid.iter().sum::<i64>());
        assert_eq!(cf.payroll_advances_paise, advance.iter().sum::<i64>());
        println!("payroll_months={MONTHS} workers={WORKERS} attendance_marked={marked} attendance_pruned={purged} wage_payments={payments} advance_entries={advances} elapsed_ms={}", started.elapsed().as_millis());
        Ok(())
    }).unwrap();
}
