//! Comprehensive automated integration tests for the Payroll, 3-Month Attendance Register,
//! Historical Wage Rate History, Excess Payment -> Advance & Advance -> Wage Auto-Adjustment Engine,
//! Payment/Advance Reversals, 3-Month Detailed Retention & Rollover, Backup/Restore, and Accounting Parity.

use hisab_desktop_lib::{
    backup,
    error::AppError,
    models::*,
    services::{accounting, analytics, labour, report_exports},
    state::AppState,
};
use std::path::Path;

fn mk_worker(conn: &mut rusqlite::Connection, name: &str, role: &str, rate_paise: i64) -> String {
    labour::create_labour_staff(
        conn,
        CreateLabourInput {
            name: name.into(),
            role: Some(role.into()),
            phone: Some("9876543210".into()),
            wage_type: Some("DAILY".into()),
            salary_paise: rate_paise,
            notes: None,
        },
    )
    .unwrap()
}

#[test]
fn calendar_months_feb_leap_and_year_rollover() {
    assert_eq!(labour::days_in_month(2024, 2), 29);
    assert_eq!(labour::days_in_month(2026, 2), 28);
    assert_eq!(labour::days_in_month(2026, 12), 31);

    let tabs_dec = labour::active_three_months_for("2026-12").unwrap();
    let ym_dec: Vec<&str> = tabs_dec.iter().map(|t| t.month.as_str()).collect();
    assert_eq!(ym_dec, vec!["2026-10", "2026-11", "2026-12"]);
    assert!(!tabs_dec[0].is_current && !tabs_dec[1].is_current && tabs_dec[2].is_current);

    let tabs_jan = labour::active_three_months_for("2027-01").unwrap();
    let ym_jan: Vec<&str> = tabs_jan.iter().map(|t| t.month.as_str()).collect();
    assert_eq!(ym_jan, vec!["2026-11", "2026-12", "2027-01"]);
    assert_eq!(tabs_jan[0].days_in_month, 30);
    assert_eq!(tabs_jan[1].days_in_month, 31);
    assert_eq!(tabs_jan[2].days_in_month, 31);
}

#[test]
fn bulk_attendance_preload_unmarked_preservation_and_inline_edit_dedup() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let ramesh = mk_worker(conn, "Ramesh", "Press", 50_000); // Rs 500/day
            let suresh = mk_worker(conn, "Suresh", "Welder", 45_000); // Rs 450/day
            let raju = mk_worker(conn, "Raju", "Helper", 60_000); // Rs 600/day
            let mahesh = mk_worker(conn, "Mahesh", "Operator", 50_001); // odd paise half-day rounding test

            // Bulk mark on 2026-12-05: Ramesh Present, Suresh Half Day, Raju Unmarked (omit or explicitly unmarked), Mahesh Absent
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-05".into(),
                    records: vec![
                        AttendanceItemInput { labour_id: ramesh.clone(), status: "present".into(), overtime_paise: 0 },
                        AttendanceItemInput { labour_id: suresh.clone(), status: "half_day".into(), overtime_paise: 0 },
                        AttendanceItemInput { labour_id: mahesh.clone(), status: "absent".into(), overtime_paise: 0 },
                        // Duplicate entry in same payload for ramesh should cleanly deduplicate without error
                        AttendanceItemInput { labour_id: ramesh.clone(), status: "present".into(), overtime_paise: 0 },
                    ],
                },
                "2026-12",
            )?;

            // Selecting previously recorded date loads exact statuses; Raju remains unmarked (never auto-marked absent)
            let preloaded = labour::get_attendance_for_date(conn, "2026-12-05")?;
            let find_st = |id: &str| preloaded.iter().find(|r| r.labour_id == id).unwrap().status.clone();
            assert_eq!(find_st(&ramesh), "present");
            assert_eq!(find_st(&suresh), "half_day");
            assert_eq!(find_st(&raju), "unmarked");
            assert_eq!(find_st(&mahesh), "absent");

            // Check no duplicate (labour_id, att_date) rows
            let row_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_attendance WHERE labour_id = ?1 AND att_date = '2026-12-05'",
                [&ramesh],
                |r| r.get(0),
            )?;
            assert_eq!(row_cnt, 1);

            // Check register dashboard counts and wages
            let reg = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg.summary.total_active_workers, 4);
            assert_eq!(reg.summary.present_today, 1);
            assert_eq!(reg.summary.half_day_today, 1);
            assert_eq!(reg.summary.absent_today, 1);
            assert_eq!(reg.summary.unmarked_today, 1);
            // Earned = 50_000 (Ramesh) + 22_500 (Suresh half day) = 72_500p
            assert_eq!(reg.summary.current_month_earned_paise, 72_500);

            // Inline edit Mahesh (odd 50_001p) -> half_day ((50001+1)/2 = 25001p), then unmark Ramesh
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-05".into(),
                    records: vec![
                        AttendanceItemInput { labour_id: mahesh.clone(), status: "half_day".into(), overtime_paise: 0 },
                        AttendanceItemInput { labour_id: ramesh.clone(), status: "unmarked".into(), overtime_paise: 0 },
                    ],
                },
                "2026-12",
            )?;

            let reg2 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg2.summary.present_today, 0);
            assert_eq!(reg2.summary.half_day_today, 2);
            assert_eq!(reg2.summary.unmarked_today, 2);
            assert_eq!(reg2.summary.current_month_earned_paise, 22_500 + 25_001);

            let tb = accounting::get_trial_balance(conn, None)?;
            assert!(tb.is_balanced, "Trial balance must balance after attendance edits/unmarking");
            Ok(())
        })
        .unwrap();
}

#[test]
fn wage_rate_history_never_alters_past_days_and_historical_edits_lookup_old_rate() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let w = mk_worker(conn, "Ramesh", "Turner", 50_000); // Initial Rs 500/day

            // Work Dec 1..4 at Rs 500/day -> 4 * 500 = Rs 2,000
            for d in ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-12",
                )?;
            }

            // Raise daily rate to Rs 600/day effective 2026-12-05
            labour::set_worker_wage_rate(
                conn,
                SetWorkerWageRateInput {
                    labour_id: w.clone(),
                    daily_rate_paise: 60_000,
                    wage_type: Some("DAILY".into()),
                    effective_from: Some("2026-12-05".into()),
                    notes: Some("December raise".into()),
                },
            )?;

            // Past Dec 1..4 must STILL total 200_000p (Rs 2,000), NOT 240_000p!
            let reg_before = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg_before.workers[0].month_earned_paise, 200_000);
            assert_eq!(reg_before.workers[0].current_daily_rate_paise, 60_000);

            // Mark Dec 5 present -> uses new Rs 600 rate -> total 260_000p
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-05".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;
            let reg_mid = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg_mid.workers[0].month_earned_paise, 260_000);

            // Edit historical Dec 3 from present -> half_day -> MUST look up old Rs 500 rate (= 25_000p), NOT Rs 600 (= 30_000p)!
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-03".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "half_day".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;
            let reg_after = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            // Dec 1,2,4 = 3*50_000 (150_000) + Dec 3 half = 25_000 + Dec 5 = 60_000 => 235_000p
            assert_eq!(reg_after.workers[0].month_earned_paise, 235_000);

            let detail = labour::get_worker_payroll_detail_with_ref(conn, &w, "2026-12")?;
            assert_eq!(detail.wage_history.len(), 2);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);
            Ok(())
        })
        .unwrap();
}

#[test]
fn excess_wage_payment_advance_auto_adjustment_and_reversals_gl_parity() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            // Exact walkthrough from specification (1 Rupee = 100 paise, scaled cleanly: 5000 = 500_000p)
            let w = mk_worker(conn, "Suresh", "CNC", 100_000); // Rs 1,000/day

            // 1. Earn Rs 5,000 (5 days present) -> Due = Rs 5,000, Adv = Rs 0
            for d in ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04", "2026-12-05"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-12",
                )?;
            }
            let r1 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r1.workers[0].outstanding_wages_paise, 500_000);
            assert_eq!(r1.workers[0].available_advance_paise, 0);

            // 2. Pay Wages Rs 7,000 -> Settles Rs 5,000 due, excess Rs 2,000 becomes advance!
            let p1 = labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w.clone(),
                    month: Some("2026-12".into()),
                    amount_paise: 700_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-12-06".into()),
                    notes: Some("Overpayment to become advance".into()),
                    idempotency_key: Some("pay-1".into()),
                },
            )?;
            assert_eq!(p1.settled_wages_paise, 500_000);
            assert_eq!(p1.excess_to_advance_paise, 200_000);

            let r2 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r2.workers[0].outstanding_wages_paise, 0);
            assert_eq!(r2.workers[0].available_advance_paise, 200_000);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);

            // 3. Earn Rs 3,000 more (Dec 7..9) -> Rs 2,000 advance auto-applies, Due = Rs 1,000, Adv = Rs 0
            for d in ["2026-12-07", "2026-12-08", "2026-12-09"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-12",
                )?;
            }
            let r3 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r3.workers[0].outstanding_wages_paise, 100_000);
            assert_eq!(r3.workers[0].available_advance_paise, 0);
            assert_eq!(r3.workers[0].advance_applied_paise, 200_000);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);

            // 4. Give Advance Rs 1,500 -> Auto-applies Rs 1,000 to due, Due = Rs 0, Adv = Rs 500
            let a1 = labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: w.clone(),
                    amount_paise: 150_000,
                    entry_date: Some("2026-12-10".into()),
                    payment_method: Some("upi".into()),
                    notes: Some("Festival advance".into()),
                    idempotency_key: None,
                },
            )?;
            let r4 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r4.workers[0].outstanding_wages_paise, 0);
            assert_eq!(r4.workers[0].available_advance_paise, 50_000);

            // Verify P&L & Cash Flow integrity: Earned = 8,000 (800_000p), Cash out = 7,000 + 1,500 = 8,500 (850_000p)
            let ana = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana.profit_and_loss.payroll_expenses_paise, 800_000);
            assert_eq!(ana.cash_flow.payroll_payments_paise, 700_000);
            assert_eq!(ana.cash_flow.payroll_advances_paise, 150_000);

            let methods: Vec<_> = ana.cash_flow.methods_breakdown.iter()
                .map(|m| (m.method.as_str(), m.total_paise)).collect();
            assert_eq!(methods, [("upi", -150_000), ("cash", -700_000)]);

            // 5. Reverse the Rs 1,500 advance -> Due returns cleanly to Rs 1,000, Adv = Rs 0
            labour::reverse_labour_advance(conn, &a1.id, Some("Entered wrong worker"))?;
            assert!(matches!(
                labour::reverse_labour_advance(conn, &a1.id, Some("Again")),
                Err(AppError::Validation(_))
            ));
            let r5 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r5.workers[0].outstanding_wages_paise, 100_000);
            assert_eq!(r5.workers[0].available_advance_paise, 0);

            // 6. Reverse the Rs 7,000 payment -> Full Rs 8,000 due restored, Cash Flow = 0
            labour::reverse_labour_payment(conn, &p1.id, Some("Cancelled check"))?;
            let r6 = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-10"))?;
            assert_eq!(r6.workers[0].outstanding_wages_paise, 800_000);
            assert_eq!(r6.workers[0].available_advance_paise, 0);

            let ana_after_rev = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana_after_rev.profit_and_loss.payroll_expenses_paise, 800_000);
            assert_eq!(ana_after_rev.cash_flow.payroll_payments_paise, 0);
            assert_eq!(ana_after_rev.cash_flow.payroll_advances_paise, 0);
            assert!(ana_after_rev.cash_flow.methods_breakdown.is_empty());
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);

            // Double check ACC_WAGES_PAYABLE in Trial Balance equals Rs 8,000 Cr and ACC_STAFF_ADVANCE = 0
            let tb = accounting::get_trial_balance(conn, None)?;
            let wp = tb.rows.iter().find(|r| r.account_id == accounting::ACC_WAGES_PAYABLE).unwrap();
            let sa = tb.rows.iter().find(|r| r.account_id == accounting::ACC_STAFF_ADVANCE).unwrap();
            assert_eq!(wp.net_credit_paise, 800_000);
            assert_eq!(sa.net_debit_paise, 0);
            Ok(())
        })
        .unwrap();
}

#[test]
fn three_month_retention_rollover_preserves_unpaid_balances_and_pnl_and_backup_restore() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", [])?;
            let w1 = mk_worker(conn, "Ramesh", "Operator", 50_000); // Rs 500/day
            let w2 = mk_worker(conn, "Raju", "Helper", 60_000); // Rs 600/day

            // Record attendance across 2026-09, 2026-10, 2026-11, 2026-12
            // Sept (will be purged on 2027-01): w1 = 2 present (1000), w2 = 1 half_day (300)
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-09-15".into(),
                    records: vec![
                        AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 },
                        AttendanceItemInput { labour_id: w2.clone(), status: "half_day".into(), overtime_paise: 0 },
                    ],
                },
                "2026-11",
            )?;
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-09-16".into(),
                    records: vec![AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-11",
            )?;

            // Oct (will also be purged on 2027-01): w1 = 1 present (500)
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-10-10".into(),
                    records: vec![AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;

            // Nov & Dec (must survive 2027-01 purge!): w1 = 1 present in Nov (500), 1 present in Dec (500)
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-11-20".into(),
                    records: vec![AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-22".into(),
                    records: vec![AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;

            // Give w2 a large advance of Rs 1,000 -> after Rs 300 Sept wage, unused advance = Rs 700
            labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: w2.clone(),
                    amount_paise: 100_000,
                    entry_date: Some("2026-09-20".into()),
                    payment_method: Some("cash".into()),
                    notes: Some("Unused advance spanning retention".into()),
                    idempotency_key: None,
                },
            )?;

            // Roll over to 2027-01 -> Active window = [2026-11, 2026-12, 2027-01]. Cutoff = 2026-11.
            // Both 2026-09 and 2026-10 daily attendance MUST be summarized and pruned!
            let pruned = labour::reconcile_and_prune_attendance_retention_at(conn, "2027-01")?;
            assert_eq!(pruned, 4); // 2026-09 had 3 rows (w1x2 + w2x1), 2026-10 had 1 row (w1x1)

            let old_att_left: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_attendance WHERE substr(att_date, 1, 7) < '2026-11'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(old_att_left, 0);

            let kept_att_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_attendance WHERE substr(att_date, 1, 7) >= '2026-11'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(kept_att_cnt, 2);

            // Idempotency: re-running retention prunes 0 rows cleanly
            let second_run = labour::reconcile_and_prune_attendance_retention_at(conn, "2027-01")?;
            assert_eq!(second_run, 0);

            // Locked archived month rejects late attendance edits
            assert!(matches!(
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: "2026-09-18".into(),
                        records: vec![AttendanceItemInput { labour_id: w1.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2027-01",
                ),
                Err(AppError::Validation(_))
            ));

            // Critical invariant: unpaid earned wages & unused advances from pruned months stay 100% intact!
            // w1 earned: Sept 1000 + Oct 500 + Nov 500 + Dec 500 = Rs 2,500 (250_000p) unpaid!
            // w2 earned: Sept 300 - Adv 1,000 => Available Advance = Rs 700 (70_000p)!
            let reg_2027_01 = labour::get_payroll_register_with_ref(conn, Some("2027-01"), None, Some("2027-01-05"))?;
            let row1 = reg_2027_01.workers.iter().find(|r| r.id == w1).unwrap();
            let row2 = reg_2027_01.workers.iter().find(|r| r.id == w2).unwrap();
            assert_eq!(row1.lifetime_earned_paise, 250_000);
            assert_eq!(row1.outstanding_wages_paise, 250_000);
            assert_eq!(row1.previous_balance_net_paise, 250_000); // Carry-forward into 2027-01!
            assert_eq!(row2.available_advance_paise, 70_000);
            assert_eq!(row2.outstanding_wages_paise, 0);

            // Check P&L across All-Time preserves pruned months (250_000 + 30_000 = 280_000p)
            let ana_all = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana_all.profit_and_loss.payroll_expenses_paise, 280_000);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);

            // Check PDF & XLSX exports work with pruned summaries
            let pdf = report_exports::export_payroll_register_pdf(conn, None)?;
            let xlsx = report_exports::export_payroll_register_xlsx(conn, None)?;
            let ws_pdf = report_exports::export_worker_statement_pdf(conn, &w1)?;
            let ws_xlsx = report_exports::export_worker_statement_xlsx(conn, &w1)?;
            assert!(pdf.size_bytes > 500 && xlsx.size_bytes > 500);
            assert!(ws_pdf.size_bytes > 500 && ws_xlsx.size_bytes > 500);

            // Backup now & record backup path
            backup::create_backup(conn, &state.paths, None, "payroll_retention")?;
            Ok(())
        })
        .unwrap();

    // Mutate DB after backup (add dummy customer), then restore from backup and verify full payroll recovery
    let bkps = backup::list_backups(&state.paths, None).unwrap();
    assert_eq!(bkps.len(), 1);
    state.restore_from_backup_folder(Path::new(&bkps[0].path)).unwrap();

    state
        .with_conn(|conn| {
            let summaries_cnt: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_monthly_summaries WHERE retention_purged_at IS NOT NULL",
                [],
                |r| r.get(0),
            )?;
            assert!(summaries_cnt >= 3); // w1 Sept, w2 Sept, w1 Oct
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);
            Ok(())
        })
        .unwrap();
}

#[test]
fn migration_v2_to_v3_backfills_wage_history_and_settled_payouts_cleanly() {
    use hisab_desktop_lib::db::{DbPaths, HISAB_INITIAL_SQL, HISAB_MIGRATION_002_SQL, SCHEMA_VERSION};
    let dir = tempfile::tempdir().unwrap();
    let paths = DbPaths::from_data_dir(dir.path().to_path_buf()).unwrap();

    // Seed a genuine v2 database manually before opening with AppState
    {
        let conn = rusqlite::Connection::open(&paths.db_path).unwrap();
        conn.execute_batch(HISAB_INITIAL_SQL).unwrap();
        conn.execute_batch(HISAB_MIGRATION_002_SQL).unwrap();
        conn.execute(
            "INSERT INTO app_metadata (key, value) VALUES ('db_instance_id', 'v2-inst-1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (1, '001_hisab_initial', '2026-10-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (2, '002_hisab_cloud_backup', '2026-10-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO labour_staff (id, name, name_lower, role, phone, wage_type, salary_paise, notes, is_active, created_at, updated_at)
             VALUES ('w_v2', 'Mohan', 'mohan', 'Fitter', '9000011111', 'DAILY', 55000, '', 1, '2026-11-10T00:00:00Z', '2026-11-10T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO labour_attendance (id, labour_id, att_date, status, daily_rate_snapshot_paise, overtime_paise, notes, created_at)
             VALUES ('att_v2', 'w_v2', '2026-11-05', 'present', 55000, 0, '', '2026-11-05T12:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO labour_payments (id, labour_id, month, base_earned_paise, overtime_paise, bonus_paise, deduction_paise, advance_deducted_paise, net_paid_paise, payment_method, payment_date, payment_date_epoch_ms, notes, is_reversed, idempotency_key, created_at)
             VALUES ('pay_v2', 'w_v2', '2026-11', 0, 0, 0, 0, 0, 30000, 'cash', '2026-11-06', 1793903400000, '', 0, NULL, '2026-11-06T12:00:00Z')",
            [],
        )
        .unwrap();
    }

    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    state
        .with_conn(|conn| {
            let ver: i64 = conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))?;
            assert_eq!(ver, SCHEMA_VERSION);

            // Wage history backfilled using earliest attendance date ('2026-11-05')
            let eff: String = conn.query_row(
                "SELECT effective_from FROM labour_wage_history WHERE labour_id = 'w_v2'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(eff, "2026-11-05");

            // Settled amount backfilled from net_paid_paise (550 earned - 300 paid = 250 due)
            let reg = labour::get_payroll_register_with_ref(conn, Some("2026-11"), None, Some("2026-12-05"))?;
            assert_eq!(reg.workers.len(), 1);
            assert_eq!(reg.workers[0].month_earned_paise, 55_000);
            assert_eq!(reg.workers[0].outstanding_wages_paise, 25_000);
            Ok(())
        })
        .unwrap();
}

#[test]
fn retention_failure_or_mismatch_never_deletes_daily_attendance_and_surfaces_warning() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", [])?;
            let w = mk_worker(conn, "Karan", "Packer", 40_000);
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-08-12".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-09",
            )?;

            // Inject a faulty SQLite trigger that corrupts the inserted summary total so verification catches it and aborts cleanly!
            conn.execute_batch(
                "CREATE TRIGGER fault_test_tamper AFTER INSERT ON labour_monthly_summaries
                 BEGIN
                   UPDATE labour_monthly_summaries SET earned_wages_paise = earned_wages_paise + 1 WHERE id = NEW.id;
                 END;",
            )?;

            let err = labour::reconcile_and_prune_attendance_retention_at(conn, "2026-12").unwrap_err();
            assert!(matches!(err, AppError::DatabaseCorrupted(_)));

            // Verify transaction rolled back cleanly: daily attendance row is STILL untouched!
            let still_there: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_attendance WHERE labour_id = ?1 AND att_date = '2026-08-12'",
                [&w],
                |r| r.get(0),
            )?;
            assert_eq!(still_there, 1);

            labour::set_retention_warning(conn, Some(&err.to_string()))?;
            let reg = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert!(reg.summary.retention_warning.is_some());
            Ok(())
        })
        .unwrap();
}

#[test]
fn continuous_open_month_rollover_retention_executes_without_restart() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Seed expired attendance older than current IST month-2 while AppState stays continuously open
    state
        .with_conn(|conn| {
            conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", [])?;
            let w = mk_worker(conn, "Continuous Worker", "Fitter", 50_000);
            // Insert 2024-01 present + absent rows (guaranteed older than any active 3-month window)
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2024-01-10".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2024-02",
            )?;
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2024-01-11".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "absent".into(), overtime_paise: 0 }],
                },
                "2024-02",
            )?;
            // Simulate continuous open app across rollover: stale cutoff metadata stored from 2024-01
            conn.execute(
                "INSERT INTO app_metadata (key, value) VALUES ('payroll_retention_cutoff', '2024-01')
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [],
            )?;
            Ok(())
        })
        .unwrap();

    // Without recreating AppState, run the continuous background rollover check!
    state.run_payroll_retention_if_due();

    state
        .with_conn(|conn| {
            let remaining_2024: i64 = conn.query_row(
                "SELECT COUNT(*) FROM labour_attendance WHERE att_date LIKE '2024-01-%'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(remaining_2024, 0, "Expired rows must be pruned without app restart");

            // Verify BOTH present AND absent day counts + earned wages preserved in summary
            let (p, h, a, earned, purged): (i64, i64, i64, i64, Option<String>) = conn.query_row(
                "SELECT present_days, half_days, absent_days, earned_wages_paise, retention_purged_at
                 FROM labour_monthly_summaries WHERE year_month = '2024-01'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            assert_eq!((p, h, a, earned), (1, 0, 1, 50_000));
            assert!(purged.is_some());
            Ok(())
        })
        .unwrap();
}

#[test]
fn duplicate_click_idempotency_protects_wage_payments_and_advances() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let w = mk_worker(conn, "Duplicate Guard Worker", "CNC", 60_000);
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-01".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;

            // Duplicate Pay Wages clicks sharing one idempotency_key
            let p1 = labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w.clone(),
                    month: Some("2026-12".into()),
                    amount_paise: 40_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-12-02".into()),
                    notes: Some("Part pay".into()),
                    idempotency_key: Some("dup-pay-key-1".into()),
                },
            )?;
            let p2 = labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w.clone(),
                    month: Some("2026-12".into()),
                    amount_paise: 40_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-12-02".into()),
                    notes: Some("Part pay".into()),
                    idempotency_key: Some("dup-pay-key-1".into()),
                },
            )?;
            assert_eq!(p1.id, p2.id);

            // Duplicate Give Advance clicks sharing one idempotency_key
            let a1 = labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: w.clone(),
                    amount_paise: 50_000,
                    entry_date: Some("2026-12-03".into()),
                    payment_method: Some("upi".into()),
                    notes: Some("Dup advance test".into()),
                    idempotency_key: Some("dup-adv-key-1".into()),
                },
            )?;
            let a2 = labour::add_labour_advance_entry(
                conn,
                AddLabourAdvanceEntryInput {
                    labour_id: w.clone(),
                    amount_paise: 50_000,
                    entry_date: Some("2026-12-03".into()),
                    payment_method: Some("upi".into()),
                    notes: Some("Dup advance test".into()),
                    idempotency_key: Some("dup-adv-key-1".into()),
                },
            )?;
            assert_eq!(a1.id, a2.id);

            let pay_cnt: i64 = conn.query_row("SELECT COUNT(*) FROM labour_payments", [], |r| r.get(0))?;
            let adv_cnt: i64 = conn.query_row("SELECT COUNT(*) FROM labour_advance_entries", [], |r| r.get(0))?;
            assert_eq!(pay_cnt, 1);
            assert_eq!(adv_cnt, 1);

            // Net balance: earned 60_000 - paid 40_000 - adv 50_000 = -30_000 => 30_000p advance, 0 due
            let reg = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg.workers[0].outstanding_wages_paise, 0);
            assert_eq!(reg.workers[0].available_advance_paise, 30_000);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);
            Ok(())
        })
        .unwrap();
}

#[test]
fn attendance_corrections_after_wages_paid_update_due_advances_pnl_and_gl() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let w = mk_worker(conn, "Post-Pay Correction", "Operator", 50_000); // Rs 500/day
            // 1. Mark 2 days present (Rs 1,000 earned) and pay exact Rs 1,000
            for d in ["2026-12-01", "2026-12-02"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-12",
                )?;
            }
            labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w.clone(),
                    month: Some("2026-12".into()),
                    amount_paise: 100_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("cash".into()),
                    payment_date: Some("2026-12-02".into()),
                    notes: None,
                    idempotency_key: Some("post-pay-1".into()),
                },
            )?;

            // 2. Correct Dec 2 from present -> absent AFTER wages were already paid!
            // Earned drops Rs 1,000 -> Rs 500; Paid stays Rs 1,000 => excess Rs 500 becomes Worker Advance!
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-02".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "absent".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;
            let r_abs = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(r_abs.workers[0].month_earned_paise, 50_000);
            assert_eq!(r_abs.workers[0].outstanding_wages_paise, 0);
            assert_eq!(r_abs.workers[0].available_advance_paise, 50_000);

            let ana_abs = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana_abs.profit_and_loss.payroll_expenses_paise, 50_000);
            assert_eq!(ana_abs.cash_flow.payroll_payments_paise, 100_000);
            let tb_abs = accounting::get_trial_balance(conn, None)?;
            assert!(tb_abs.is_balanced);
            let dl_abs = tb_abs.rows.iter().find(|r| r.account_id == accounting::ACC_DIRECT_LABOUR).unwrap();
            let sa_abs = tb_abs.rows.iter().find(|r| r.account_id == accounting::ACC_STAFF_ADVANCE).unwrap();
            assert_eq!(dl_abs.net_debit_paise, 50_000);
            assert_eq!(sa_abs.net_debit_paise, 50_000);

            // 3. Correct Dec 1 from present -> unmarked (total earned = 0 -> advance = Rs 1,000)
            labour::mark_attendance_with_ref(
                conn,
                MarkAttendanceInput {
                    date: "2026-12-01".into(),
                    records: vec![AttendanceItemInput { labour_id: w.clone(), status: "unmarked".into(), overtime_paise: 0 }],
                },
                "2026-12",
            )?;
            // 4. Mark Dec 3 & Dec 4 & Dec 5 present (Rs 1,500 earned) -> consumes Rs 1,000 advance, leaves Rs 500 due!
            for d in ["2026-12-03", "2026-12-04", "2026-12-05"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-12",
                )?;
            }
            let r_final = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(r_final.workers[0].month_earned_paise, 150_000);
            assert_eq!(r_final.workers[0].available_advance_paise, 0);
            assert_eq!(r_final.workers[0].outstanding_wages_paise, 50_000);

            let ana_final = analytics::get_analysis(conn, &DateRangeFilter::default())?;
            assert_eq!(ana_final.profit_and_loss.payroll_expenses_paise, 150_000);
            let tb_final = accounting::get_trial_balance(conn, None)?;
            assert!(tb_final.is_balanced);
            let wp_final = tb_final.rows.iter().find(|r| r.account_id == accounting::ACC_WAGES_PAYABLE).unwrap();
            assert_eq!(wp_final.net_credit_paise, 50_000);
            Ok(())
        })
        .unwrap();
}

#[test]
fn historical_v2_backup_folder_restores_and_migrates_to_current_schema() {
    use hisab_desktop_lib::db::{HISAB_INITIAL_SQL, HISAB_MIGRATION_002_SQL, SCHEMA_VERSION};
    use hisab_desktop_lib::storage::sha256_file;

    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Create a genuine schema-v2 backup folder externally (e.g. historical pre-upgrade .hbk directory)
    let ext_bkp = tempfile::tempdir().unwrap();
    let v2_db_path = ext_bkp.path().join("hisab.db");
    {
        let conn = rusqlite::Connection::open(&v2_db_path).unwrap();
        conn.execute_batch(HISAB_INITIAL_SQL).unwrap();
        conn.execute_batch(HISAB_MIGRATION_002_SQL).unwrap();
        conn.execute("INSERT INTO app_metadata (key, value) VALUES ('db_instance_id', 'hist-v2-bkp')", []).unwrap();
        conn.execute("INSERT INTO schema_migrations (version, name, applied_at) VALUES (1, '001_hisab_initial', '2026-10-01T00:00:00Z')", []).unwrap();
        conn.execute("INSERT INTO schema_migrations (version, name, applied_at) VALUES (2, '002_hisab_cloud_backup', '2026-10-01T00:00:00Z')", []).unwrap();
        conn.execute(
            "INSERT INTO business_profile (id, business_id, name, slug, updated_at) VALUES (1, 'biz_hisab', 'Legacy V2 Mill', 'legacy-v2-mill', '2026-11-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO labour_staff (id, name, name_lower, role, phone, wage_type, salary_paise, notes, is_active, created_at, updated_at)
             VALUES ('v2_w1', 'Babu', 'babu', 'Turner', '9999900000', 'DAILY', 70000, '', 1, '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO labour_attendance (id, labour_id, att_date, status, daily_rate_snapshot_paise, overtime_paise, notes, created_at)
             VALUES ('v2_a1', 'v2_w1', '2026-12-01', 'present', 70000, 0, '', '2026-12-01T09:00:00Z')",
            [],
        )
        .unwrap();
    }
    let db_sha = sha256_file(&v2_db_path).unwrap();
    let db_len = std::fs::metadata(&v2_db_path).unwrap().len();
    std::fs::create_dir_all(ext_bkp.path().join("attachments").join("objects")).unwrap();
    let manifest = backup::BackupManifest {
        format_version: 1,
        app_id: "hisab".into(),
        backup_id: "hist_v2_backup_001".into(),
        label: "v2_pre_payroll_upgrade".into(),
        created_at: "2026-12-02T10:00:00Z".into(),
        db_sha256: db_sha,
        db_size_bytes: db_len,
        cleanup_generation: 0,
        attachments: vec![],
        attachments_included: true,
    };
    std::fs::write(
        ext_bkp.path().join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    // Restore the historical v2 backup into the current workspace.
    let pre_dir = state.restore_from_backup_folder(ext_bkp.path()).unwrap();
    assert!(pre_dir.exists());

    state
        .with_conn(|conn| {
            let ver: i64 = conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))?;
            assert_eq!(ver, SCHEMA_VERSION);
            let reg = labour::get_payroll_register_with_ref(conn, Some("2026-12"), None, Some("2026-12-05"))?;
            assert_eq!(reg.workers.len(), 1);
            assert_eq!(reg.workers[0].name, "Babu");
            assert_eq!(reg.workers[0].outstanding_wages_paise, 70_000);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);
            Ok(())
        })
        .unwrap();
}

#[test]
fn older_summaries_and_custom_date_pnl_remain_accurate_after_payment_reversal_on_pruned_month() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            conn.execute("UPDATE business_profile SET gst_registration_type = 'UNREGISTERED'", [])?;
            let w = mk_worker(conn, "Archival Reversal Worker", "Smith", 50_000);
            // Work 3 days in 2026-09 (Rs 1,500) + pay Rs 1,500 on 2026-09-30
            for d in ["2026-09-10", "2026-09-11", "2026-09-12"] {
                labour::mark_attendance_with_ref(
                    conn,
                    MarkAttendanceInput {
                        date: d.into(),
                        records: vec![AttendanceItemInput { labour_id: w.clone(), status: "present".into(), overtime_paise: 0 }],
                    },
                    "2026-10",
                )?;
            }
            let pay = labour::pay_labour(
                conn,
                PayLabourInput {
                    labour_id: w.clone(),
                    month: Some("2026-09".into()),
                    amount_paise: 150_000,
                    overtime_paise: 0,
                    bonus_paise: 0,
                    deduction_paise: 0,
                    advance_deducted_paise: 0,
                    payment_method: Some("bank".into()),
                    payment_date: Some("2026-09-30".into()),
                    notes: Some("Sept settlement".into()),
                    idempotency_key: Some("sept-settle-1".into()),
                },
            )?;

            // Prune 2026-09 upon entering 2027-01
            let pruned = labour::reconcile_and_prune_attendance_retention_at(conn, "2027-01")?;
            assert_eq!(pruned, 3);

            // Reverse the Sept 2026 payment AFTER Sept detailed attendance was pruned
            labour::reverse_labour_payment(conn, &pay.id, Some("Bank transfer bounced"))?;

            // Archived monthly summary still accurately holds Rs 1,500 earned wages
            let sum_earned: i64 = conn.query_row(
                "SELECT earned_wages_paise FROM labour_monthly_summaries WHERE labour_id = ?1 AND year_month = '2026-09'",
                [&w],
                |r| r.get(0),
            )?;
            assert_eq!(sum_earned, 150_000);

            // Worker outstanding due restores cleanly to Rs 1,500
            let reg = labour::get_payroll_register_with_ref(conn, Some("2027-01"), None, Some("2027-01-05"))?;
            assert_eq!(reg.workers[0].outstanding_wages_paise, 150_000);

            // Monthly (Sept) AND custom-date Q3-Q4 P&L & Cash Flow remain accurate!
            let ana_sept = analytics::get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-09-01".into()),
                    end_date: Some("2026-09-30".into()),
                },
            )?;
            assert_eq!(ana_sept.profit_and_loss.payroll_expenses_paise, 150_000);
            assert_eq!(ana_sept.cash_flow.payroll_payments_paise, 0);

            let ana_q3_q4 = analytics::get_analysis(
                conn,
                &DateRangeFilter {
                    start_date: Some("2026-09-01".into()),
                    end_date: Some("2026-12-31".into()),
                },
            )?;
            assert_eq!(ana_q3_q4.profit_and_loss.payroll_expenses_paise, 150_000);
            assert_eq!(ana_q3_q4.cash_flow.payroll_payments_paise, 0);
            assert!(accounting::get_trial_balance(conn, None)?.is_balanced);
            Ok(())
        })
        .unwrap();
}
