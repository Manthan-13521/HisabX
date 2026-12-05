//! Hisab Payroll service — 3-month daily attendance register, historical wage rates,
//! integer-paise earned wages, automatic excess-payment -> advance & advance -> wages engine,
//! 3-month retention summarization/pruning, payment/advance reversals, and worker audit details.

use crate::error::{AppError, AppResult};
use crate::models::{
    AddLabourAdvanceEntryInput, CreateLabourInput, DateAttendanceRecord,
    LabourAdvanceEntryRecord, LabourListResponse, LabourMonthSummary, LabourMonthlySummaryRecord,
    LabourPageSummary, LabourPaymentRecord, LabourStaffView, LabourThreeMonthSummaryResponse,
    LabourWageHistoryRecord, MarkAttendanceInput, PayLabourInput, PayrollDashboardSummary,
    PayrollDayCell, PayrollMonthTab, PayrollRegisterResponse, PayrollRegisterWorkerRow,
    SetWorkerWageRateInput, UpdateLabourInput, WorkerAttendanceDayDetail,
    WorkerAttendanceMonthDetail, WorkerPayrollDetailResponse,
};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, JournalLineInput, PostJournalInput,
    ACC_DIRECT_LABOUR, ACC_STAFF_ADVANCE, ACC_WAGES_PAYABLE,
};
use crate::services::{ist_start_of_day_epoch_ms, parse_date_key, parse_tx_date};
use chrono::{Datelike, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) fn ist_today_str() -> String {
    Utc::now().with_timezone(&Kolkata).format("%Y-%m-%d").to_string()
}

pub fn validate_month_key(month: &str) -> AppResult<(i32, u32, String)> {
    let trimmed = month.trim();
    if !trimmed.is_ascii() || trimmed.len() != 7 || &trimmed[4..5] != "-" {
        return Err(AppError::Validation("Month must be formatted as YYYY-MM".into()));
    }
    let y: i32 = trimmed[0..4]
        .parse()
        .map_err(|_| AppError::Validation("Invalid year in month".into()))?;
    let m: u32 = trimmed[5..7]
        .parse()
        .map_err(|_| AppError::Validation("Invalid month number".into()))?;
    if !(1..=12).contains(&m) {
        return Err(AppError::Validation("Month must be between 01 and 12".into()));
    }
    Ok((y, m, format!("{:04}-{:02}", y, m)))
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, month, 28).unwrap());
    first_next.pred_opt().map(|d| d.day()).unwrap_or(28)
}

pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32, String) {
    let total_m = year * 12 + (month as i32 - 1) + delta;
    let y = total_m.div_euclid(12);
    let m = (total_m.rem_euclid(12) + 1) as u32;
    (y, m, format!("{:04}-{:02}", y, m))
}

fn month_label(year: i32, month: u32) -> (String, String) {
    let full_name = match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    };
    let short_name = &full_name[..3];
    (format!("{full_name} {year}"), format!("{short_name} {year}"))
}

pub fn active_three_months_for(ref_month: &str) -> AppResult<Vec<PayrollMonthTab>> {
    let (y, m, cur_ym) = validate_month_key(ref_month)?;
    let mut tabs = Vec::with_capacity(3);
    for delta in [-2, -1, 0] {
        let (ty, tm, ym) = shift_month(y, m, delta);
        let (label, short_label) = month_label(ty, tm);
        tabs.push(PayrollMonthTab {
            month: ym.clone(),
            year: ty,
            month_num: tm,
            label,
            short_label,
            days_in_month: days_in_month(ty, tm),
            is_current: ym == cur_ym,
        });
    }
    Ok(tabs)
}

fn norm_pm(raw: Option<&str>) -> AppResult<String> {
    let m = raw.unwrap_or("cash").trim().to_lowercase();
    match m.as_str() {
        "cash" | "upi" | "bank" | "cheque" | "other" => Ok(m),
        "" => Ok("cash".to_string()),
        other => Err(AppError::Validation(format!("Invalid payment method '{}'", other))),
    }
}

/// Daily earned wage in integer paise using half-up integer rounding (`(rate + 1) / 2`) for half days.
pub fn compute_attendance_day_earned(
    wage_type: &str,
    status: &str,
    rate_paise: i64,
    overtime_paise: i64,
) -> i64 {
    let base = if wage_type == "MONTHLY" {
        0
    } else {
        match status {
            "present" => rate_paise.max(0),
            "half_day" => (rate_paise.max(0) + 1) / 2,
            _ => 0,
        }
    };
    base + overtime_paise.max(0)
}

fn lookup_effective_wage_rate_in_tx(
    conn: &Connection,
    labour_id: &str,
    att_date: &str,
) -> AppResult<(String, i64)> {
    let at_date: Option<(String, i64)> = conn
        .query_row(
            "SELECT wage_type, daily_rate_paise
             FROM labour_wage_history
             WHERE labour_id = ?1 AND effective_from <= ?2
             ORDER BY effective_from DESC, created_at DESC
             LIMIT 1",
            params![labour_id, att_date],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some(res) = at_date {
        return Ok(res);
    }

    let earliest: Option<(String, i64)> = conn
        .query_row(
            "SELECT wage_type, daily_rate_paise
             FROM labour_wage_history
             WHERE labour_id = ?1
             ORDER BY effective_from ASC, created_at ASC
             LIMIT 1",
            [labour_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some(res) = earliest {
        return Ok(res);
    }

    conn.query_row(
        "SELECT wage_type, salary_paise FROM labour_staff WHERE id = ?1",
        [labour_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(|e| AppError::Database(format!("Failed to resolve worker rate: {e}")))
}

#[derive(Debug, Clone, Default)]
pub(crate) struct WorkerLedgerTotals {
    pub lifetime_earned_paise: i64,
    pub total_cash_paid_paise: i64,
    pub total_advances_given_paise: i64,
    pub outstanding_wages_paise: i64,
    pub available_advance_paise: i64,
    pub advance_applied_paise: i64,
}

pub(crate) fn compute_worker_ledger_totals(conn: &Connection, labour_id: &str) -> AppResult<WorkerLedgerTotals> {
    let (wage_type, opening_net_balance_paise): (String, i64) = conn.query_row(
        "SELECT wage_type, opening_net_balance_paise FROM labour_staff WHERE id = ?1",
        [labour_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let live_att_earned_paise: i64 = conn.query_row(
        "SELECT COALESCE(SUM(
            CASE WHEN ?2 = 'MONTHLY' THEN 0
                 WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                 WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                 ELSE 0 END + la.overtime_paise
         ), 0)
         FROM labour_attendance la
         JOIN labour_staff ls ON ls.id = la.labour_id
         WHERE la.labour_id = ?1",
        params![labour_id, wage_type],
        |r| r.get(0),
    )?;

    let purged_summary_earned_paise: i64 = conn.query_row(
        "SELECT COALESCE(SUM(earned_wages_paise + overtime_paise), 0)
         FROM labour_monthly_summaries
         WHERE labour_id = ?1 AND retention_purged_at IS NOT NULL",
        [labour_id],
        |r| r.get(0),
    )?;

    let (payment_extra_earned_paise, total_cash_paid_paise, total_excess_to_advance_paise): (
        i64,
        i64,
        i64,
    ) = conn.query_row(
        "SELECT COALESCE(SUM(CASE WHEN ?2 = 'MONTHLY' THEN lp.base_earned_paise ELSE 0 END + lp.overtime_paise + lp.bonus_paise - lp.deduction_paise), 0),
                COALESCE(SUM(lp.net_paid_paise), 0),
                COALESCE(SUM(lp.excess_to_advance_paise), 0)
         FROM labour_payments lp
         WHERE lp.labour_id = ?1 AND lp.is_reversed = 0",
        params![labour_id, wage_type],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;

    let total_advances_given_paise: i64 = conn.query_row(
        "SELECT COALESCE(SUM(amount_paise), 0)
         FROM labour_advance_entries
         WHERE staff_id = ?1 AND is_reversed = 0",
        [labour_id],
        |r| r.get(0),
    )?;

    let lifetime_earned_paise =
        (live_att_earned_paise + purged_summary_earned_paise + payment_extra_earned_paise).max(0);
    let total_outflow = total_cash_paid_paise + total_advances_given_paise;
    let net_balance = opening_net_balance_paise + lifetime_earned_paise - total_outflow;
    let outstanding_wages_paise = net_balance.max(0);
    let available_advance_paise = (-net_balance).max(0);
    let total_adv_pool = total_advances_given_paise + total_excess_to_advance_paise;
    let advance_applied_paise = (total_adv_pool - available_advance_paise).max(0);

    Ok(WorkerLedgerTotals {
        lifetime_earned_paise,
        total_cash_paid_paise,
        total_advances_given_paise,
        outstanding_wages_paise,
        available_advance_paise,
        advance_applied_paise,
    })
}

/// Posts a mathematically self-balancing GL journal entry for the exact delta between
/// `before` and `after` worker account state:
/// Dr/Cr Direct Labour (`delta_earned`) + Dr/Cr Staff Advance (`delta_adv`)
/// = Cr/Dr Wages Payable (`delta_due`) + Cr/Dr Cash/Bank (`delta_cash`).
fn post_worker_balance_delta_gl(
    tx: &Connection,
    entry_date: &str,
    entry_epoch: i64,
    source_type: &str,
    source_id: &str,
    idempotency_key: &str,
    narration: String,
    before: &WorkerLedgerTotals,
    after: &WorkerLedgerTotals,
    payment_method: Option<&str>,
) -> AppResult<()> {
    let delta_earned = after.lifetime_earned_paise - before.lifetime_earned_paise;
    let before_cash = before.total_cash_paid_paise + before.total_advances_given_paise;
    let after_cash = after.total_cash_paid_paise + after.total_advances_given_paise;
    let delta_cash = after_cash - before_cash;
    let delta_adv = after.available_advance_paise - before.available_advance_paise;
    let delta_due = after.outstanding_wages_paise - before.outstanding_wages_paise;

    let mut lines: Vec<JournalLineInput> = Vec::new();
    if delta_earned > 0 {
        lines.push(JournalLineInput::debit(ACC_DIRECT_LABOUR, None, delta_earned));
    } else if delta_earned < 0 {
        lines.push(JournalLineInput::credit(ACC_DIRECT_LABOUR, None, -delta_earned));
    }

    if delta_adv > 0 {
        lines.push(JournalLineInput::debit(ACC_STAFF_ADVANCE, None, delta_adv));
    } else if delta_adv < 0 {
        lines.push(JournalLineInput::credit(ACC_STAFF_ADVANCE, None, -delta_adv));
    }

    if delta_due > 0 {
        lines.push(JournalLineInput::credit(ACC_WAGES_PAYABLE, None, delta_due));
    } else if delta_due < 0 {
        lines.push(JournalLineInput::debit(ACC_WAGES_PAYABLE, None, -delta_due));
    }

    if delta_cash != 0 {
        let cash_acc = cash_or_bank_account(payment_method);
        if delta_cash > 0 {
            lines.push(JournalLineInput::credit(cash_acc, None, delta_cash));
        } else {
            lines.push(JournalLineInput::debit(cash_acc, None, -delta_cash));
        }
    }

    if lines.len() < 2 {
        return Ok(());
    }

    post_journal_entry_in_tx(
        tx,
        PostJournalInput {
            entry_date: entry_date.to_string(),
            entry_date_epoch_ms: entry_epoch,
            source_type: source_type.to_string(),
            source_id: Some(source_id.to_string()),
            narration,
            is_complete_cost: true,
            idempotency_key: Some(idempotency_key.to_string()),
            lines,
        },
    )?;

    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// 3-MONTH ATTENDANCE RETENTION ENGINE
// ═══════════════════════════════════════════════════════════════════════════

pub fn set_retention_warning(conn: &Connection, warning: Option<&str>) -> AppResult<()> {
    match warning.map(str::trim).filter(|s| !s.is_empty()) {
        Some(msg) => {
            conn.execute(
                "INSERT INTO app_metadata (key, value) VALUES ('payroll_retention_warning', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [msg],
            )?;
        }
        None => {
            conn.execute(
                "DELETE FROM app_metadata WHERE key = 'payroll_retention_warning'",
                [],
            )?;
        }
    }
    Ok(())
}

fn read_retention_meta(conn: &Connection) -> (Option<String>, Option<String>) {
    let last_at: Option<String> = conn
        .query_row(
            "SELECT value FROM app_metadata WHERE key = 'payroll_last_retention_at'",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let warning: Option<String> = conn
        .query_row(
            "SELECT value FROM app_metadata WHERE key = 'payroll_retention_warning'",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    (last_at, warning)
}

pub fn reconcile_and_prune_attendance_retention(conn: &mut Connection) -> AppResult<usize> {
    let cur_month = ist_today_str()[..7].to_string();
    reconcile_and_prune_attendance_retention_at(conn, &cur_month)
}

/// Fast rollover guard for continuously running desktop sessions and Payroll views:
/// only runs full retention summarization/pruning when `payroll_retention_cutoff` lags behind
/// the active 3-month window or unpruned expired attendance rows exist.
pub fn reconcile_retention_if_month_changed(conn: &mut Connection) -> AppResult<usize> {
    let cur_month = ist_today_str()[..7].to_string();
    let active_tabs = active_three_months_for(&cur_month)?;
    let target_cutoff = &active_tabs[0].month;
    let stored_cutoff: Option<String> = conn
        .query_row(
            "SELECT value FROM app_metadata WHERE key = 'payroll_retention_cutoff'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let has_expired: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM labour_attendance WHERE substr(att_date, 1, 7) < ?1",
            [target_cutoff],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if stored_cutoff.as_deref() == Some(target_cutoff.as_str()) && !has_expired {
        return Ok(0);
    }
    reconcile_and_prune_attendance_retention_at(conn, &cur_month)
}

/// Strictly retains daily `labour_attendance` only for the 3 active months
/// (`reference_month - 2 ..= reference_month`). Older daily records are summarized into
/// `labour_monthly_summaries`, verified against pre-purge earned wage totals, and pruned atomically.
/// Never deletes unpaid wage liabilities, advances, payments, or journal entries.
pub fn reconcile_and_prune_attendance_retention_at(
    conn: &mut Connection,
    reference_month: &str,
) -> AppResult<usize> {
    let active_tabs = active_three_months_for(reference_month)?;
    let cutoff_month = active_tabs[0].month.clone();

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let now = Utc::now().to_rfc3339();
    let policy = super::retention_policy::get_retention_policy_snapshot(&tx)?;
    let prune_before_month = policy.effective_statutory_cutoff_date.as_deref()
        .map_or(cutoff_month.as_str(), |date| cutoff_month.as_str().min(&date[..7]));

    let expired_months: Vec<String> = {
        let mut st = tx.prepare(
            "SELECT DISTINCT substr(la.att_date, 1, 7) AS ym
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE substr(la.att_date, 1, 7) < ?1 AND ls.legal_hold = 0
             ORDER BY ym ASC",
        )?;
        let rows = st
            .query_map([prune_before_month], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let mut total_pruned_rows = 0usize;

    for ym in expired_months {
        let (y, m, _) = validate_month_key(&ym)?;
        let total_days = days_in_month(y, m) as i64;
        let like = format!("{ym}-%");

        let mut st = tx.prepare(
            "SELECT la.labour_id,
                    COALESCE(SUM(CASE WHEN la.status = 'present' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN la.status = 'half_day' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN la.status = 'absent' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(
                        CASE WHEN ls.wage_type = 'MONTHLY' THEN 0
                             WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END
                    ), 0),
                    COALESCE(SUM(la.overtime_paise), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE la.att_date LIKE ?1 AND ls.legal_hold = 0
             GROUP BY la.labour_id",
        )?;
        let rows = st
            .query_map([&like], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(st);

        let mut expected_month_total: i64 = 0;
        let mut expected_day_rows: i64 = 0;
        for (lid, p, h, a, earned, ot) in &rows {
            // Check if a previously purged summary row already existed for this (lid, ym)
            let prev: Option<(i64, i64, i64, i64, i64, Option<String>)> = tx
                .query_row(
                    "SELECT present_days, half_days, absent_days, earned_wages_paise, overtime_paise, retention_purged_at
                     FROM labour_monthly_summaries
                     WHERE labour_id = ?1 AND year_month = ?2",
                    params![lid, ym],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .optional()?;

            let (fp, fh, fa, fearned, fot) = match prev {
                Some((pp, ph, pa, pe, pot, Some(_))) => (pp + p, ph + h, pa + a, pe + earned, pot + ot),
                _ => (*p, *h, *a, *earned, *ot),
            };
            let unmarked = (total_days - (fp + fh + fa)).max(0);
            expected_month_total += fearned + fot;
            expected_day_rows += fp + fh + fa;

            tx.execute(
                "INSERT INTO labour_monthly_summaries (
                    id, labour_id, year_month, present_days, half_days, absent_days, unmarked_days,
                    earned_wages_paise, overtime_paise, is_finalized, finalized_at, retention_purged_at,
                    created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, NULL, ?10, ?10)
                 ON CONFLICT(labour_id, year_month) DO UPDATE SET
                    present_days = excluded.present_days,
                    half_days = excluded.half_days,
                    absent_days = excluded.absent_days,
                    unmarked_days = excluded.unmarked_days,
                    earned_wages_paise = excluded.earned_wages_paise,
                    overtime_paise = excluded.overtime_paise,
                    is_finalized = 1,
                    finalized_at = COALESCE(labour_monthly_summaries.finalized_at, excluded.finalized_at),
                    updated_at = excluded.updated_at",
                params![Uuid::new_v4().to_string(), lid, ym, fp, fh, fa, unmarked, fearned, fot, now],
            )?;
        }

        // Verify both summarized financial total AND recorded attendance day counts match pre-purge records before delete
        let (actual_summary_total, actual_day_rows): (i64, i64) = tx.query_row(
            "SELECT COALESCE(SUM(earned_wages_paise + overtime_paise), 0),
                    COALESCE(SUM(present_days + half_days + absent_days), 0)
             FROM labour_monthly_summaries
             WHERE year_month = ?1
               AND labour_id IN (SELECT la.labour_id FROM labour_attendance la
                 JOIN labour_staff ls ON ls.id = la.labour_id
                 WHERE la.att_date LIKE ?2 AND ls.legal_hold = 0)",
            params![ym, like],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if actual_summary_total != expected_month_total || actual_day_rows != expected_day_rows {
            return Err(AppError::DatabaseCorrupted(format!(
                "Attendance retention verification mismatch for {}: summary={}p/{}d vs attendance={}p/{}d",
                ym, actual_summary_total, actual_day_rows, expected_month_total, expected_day_rows
            )));
        }

        tx.execute(
            "UPDATE labour_monthly_summaries SET retention_purged_at = ?3, updated_at = ?3
             WHERE year_month = ?1 AND labour_id IN (
                 SELECT la.labour_id FROM labour_attendance la
                 JOIN labour_staff ls ON ls.id = la.labour_id
                 WHERE la.att_date LIKE ?2 AND ls.legal_hold = 0)",
            params![ym, like, now],
        )?;
        total_pruned_rows += tx.execute(
            "DELETE FROM labour_attendance WHERE att_date LIKE ?1
             AND labour_id IN (SELECT id FROM labour_staff WHERE legal_hold = 0)",
            [&like],
        )?;
    }

    tx.execute(
        "INSERT INTO app_metadata (key, value) VALUES ('payroll_retention_cutoff', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [&cutoff_month],
    )?;
    tx.execute(
        "INSERT INTO app_metadata (key, value) VALUES ('payroll_last_retention_at', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [&now],
    )?;
    tx.execute("DELETE FROM app_metadata WHERE key = 'payroll_retention_warning'", [])?;

    tx.commit()?;
    Ok(total_pruned_rows)
}

fn ensure_month_editable_in_tx(
    conn: &Connection,
    att_date: &str,
    ref_month: &str,
) -> AppResult<()> {
    let active_tabs = active_three_months_for(ref_month)?;
    let cutoff = &active_tabs[0].month;
    let att_ym = &att_date[..7];
    let purged: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM labour_monthly_summaries
             WHERE year_month = ?1 AND retention_purged_at IS NOT NULL",
            [att_ym],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if purged {
        return Err(AppError::Validation(format!(
            "Attendance for {} is locked and archived under the 3-month retention policy.",
            att_ym
        )));
    }
    let _ = cutoff;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// WORKER CRUD & WAGE RATE HISTORY
// ═══════════════════════════════════════════════════════════════════════════

pub fn create_labour_staff(conn: &mut Connection, input: CreateLabourInput) -> AppResult<String> {
    let name: String = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 120 {
        return Err(AppError::Validation("Worker name is required (max 120 chars)".into()));
    }
    if input.salary_paise < 0 {
        return Err(AppError::Validation("Wage / salary cannot be negative".into()));
    }
    let wage_type = match input.wage_type.as_deref().unwrap_or("DAILY").trim().to_uppercase().as_str() {
        "MONTHLY" => "MONTHLY".to_string(),
        _ => "DAILY".to_string(),
    };
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO labour_staff (id, name, name_lower, role, phone, wage_type, salary_paise, notes, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
        params![
            id,
            name,
            name.to_lowercase(),
            input.role.unwrap_or_default().trim().to_string(),
            input.phone.unwrap_or_default().trim().to_string(),
            wage_type,
            input.salary_paise,
            input.notes.unwrap_or_default().trim().to_string(),
            now
        ],
    )?;
    tx.execute(
        "INSERT INTO labour_wage_history (id, labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at)
         VALUES (?1, ?2, '1970-01-01', ?3, ?4, 'Initial wage rate', ?5)",
        params![Uuid::new_v4().to_string(), id, wage_type, input.salary_paise, now],
    )?;
    tx.commit()?;
    Ok(id)
}

pub fn update_labour_staff(conn: &mut Connection, input: UpdateLabourInput) -> AppResult<()> {
    let tx = conn.transaction()?;
    let existing: Option<(String, String, String, String, i64, String)> = tx
        .query_row(
            "SELECT name, role, phone, wage_type, salary_paise, notes FROM labour_staff WHERE id = ?1",
            [&input.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((cur_name, cur_role, cur_phone, cur_wt, cur_sal, cur_notes)) = existing else {
        return Err(AppError::NotFound("Worker not found".into()));
    };
    let name = input
        .name
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or(cur_name);
    let role = input.role.map(|s| s.trim().to_string()).unwrap_or(cur_role);
    let phone = input.phone.map(|s| s.trim().to_string()).unwrap_or(cur_phone);
    let wage_type = input
        .wage_type
        .map(|w| if w.trim().eq_ignore_ascii_case("MONTHLY") { "MONTHLY".into() } else { "DAILY".into() })
        .unwrap_or(cur_wt.clone());
    let salary_paise = input.salary_paise.unwrap_or(cur_sal).max(0);
    let notes = input.notes.map(|s| s.trim().to_string()).unwrap_or(cur_notes);
    let now = Utc::now().to_rfc3339();
    let today = ist_today_str();

    tx.execute(
        "UPDATE labour_staff SET name = ?1, name_lower = ?2, role = ?3, phone = ?4, wage_type = ?5, salary_paise = ?6, notes = ?7, updated_at = ?8 WHERE id = ?9",
        params![name, name.to_lowercase(), role, phone, wage_type, salary_paise, notes, now, input.id],
    )?;

    if salary_paise != cur_sal || wage_type != cur_wt {
        tx.execute(
            "INSERT INTO labour_wage_history (id, labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'Wage rate updated', ?6)
             ON CONFLICT(labour_id, effective_from) DO UPDATE SET
                wage_type = excluded.wage_type,
                daily_rate_paise = excluded.daily_rate_paise,
                notes = excluded.notes",
            params![Uuid::new_v4().to_string(), input.id, today, wage_type, salary_paise, now],
        )?;
    }

    tx.commit()?;
    Ok(())
}

/// Sets a worker's wage rate effective from `effective_from` (`YYYY-MM-DD`, defaults to today IST).
/// Past attendance records keep their snapshotted rates, and edits to historical dates use the
/// rate effective on that historical date.
pub fn set_worker_wage_rate(conn: &mut Connection, input: SetWorkerWageRateInput) -> AppResult<()> {
    if input.daily_rate_paise < 0 {
        return Err(AppError::Validation("Wage rate cannot be negative".into()));
    }
    let effective_from = match input.effective_from.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            parse_date_key(d)?;
            d.to_string()
        }
        None => ist_today_str(),
    };

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let cur_wt: Option<String> = tx
        .query_row("SELECT wage_type FROM labour_staff WHERE id = ?1", [&input.labour_id], |r| r.get(0))
        .optional()?;
    let Some(cur_wt) = cur_wt else {
        return Err(AppError::NotFound("Worker not found".into()));
    };
    let wage_type = match input.wage_type.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(w) if w.eq_ignore_ascii_case("MONTHLY") => "MONTHLY".to_string(),
        Some(_) => "DAILY".to_string(),
        None => cur_wt,
    };
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_else(|| format!("Effective from {effective_from}"));

    tx.execute(
        "INSERT INTO labour_wage_history (id, labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(labour_id, effective_from) DO UPDATE SET
            wage_type = excluded.wage_type,
            daily_rate_paise = excluded.daily_rate_paise,
            notes = excluded.notes",
        params![
            Uuid::new_v4().to_string(),
            input.labour_id,
            effective_from,
            wage_type,
            input.daily_rate_paise,
            notes,
            now
        ],
    )?;

    // Keep labour_staff.salary_paise & wage_type aligned with latest rate effective <= today (or latest overall)
    let today = ist_today_str();
    let (latest_wt, latest_rate) = lookup_effective_wage_rate_in_tx(&tx, &input.labour_id, &today)?;
    tx.execute(
        "UPDATE labour_staff SET wage_type = ?1, salary_paise = ?2, updated_at = ?3 WHERE id = ?4",
        params![latest_wt, latest_rate, now, input.labour_id],
    )?;

    tx.commit()?;
    Ok(())
}

pub fn archive_labour_staff(conn: &mut Connection, labour_id: &str) -> AppResult<()> {
    let affected = conn.execute(
        "UPDATE labour_staff SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![Utc::now().to_rfc3339(), labour_id],
    )?;
    if affected == 0 {
        return Err(AppError::NotFound("Worker not found".into()));
    }
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// ATTENDANCE MARKING, EDITING, UNMARKING & DATE PRELOAD
// ═══════════════════════════════════════════════════════════════════════════

pub fn mark_attendance(conn: &mut Connection, input: MarkAttendanceInput) -> AppResult<usize> {
    mark_attendance_with_ref(conn, input, &ist_today_str()[..7])
}

pub fn mark_attendance_with_ref(
    conn: &mut Connection,
    input: MarkAttendanceInput,
    ref_month: &str,
) -> AppResult<usize> {
    parse_date_key(&input.date)?;
    let att_epoch = ist_start_of_day_epoch_ms(&input.date)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_month_editable_in_tx(&tx, &input.date, ref_month)?;

    let now = Utc::now().to_rfc3339();
    let mut count = 0usize;

    // Deduplicate same-date payload items safely while keeping last specified status
    let mut seen_ids: HashMap<String, (String, i64)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for rec in input.records {
        let norm_status = rec.status.trim().to_ascii_lowercase();
        if !matches!(norm_status.as_str(), "present" | "absent" | "half_day" | "unmarked") {
            return Err(AppError::Validation(format!("Invalid attendance status '{}'", rec.status)));
        }
        if !seen_ids.contains_key(&rec.labour_id) {
            order.push(rec.labour_id.clone());
        }
        seen_ids.insert(rec.labour_id, (norm_status, rec.overtime_paise.max(0)));
    }

    for lid in order {
        let (status, overtime_paise) = seen_ids.get(&lid).unwrap().clone();
        let staff_info: Option<(String, String)> = tx
            .query_row(
                "SELECT name, wage_type FROM labour_staff WHERE id = ?1 AND is_active = 1",
                [&lid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((staff_name, _)) = staff_info else {
            return Err(AppError::NotFound("Worker not found".into()));
        };

        let before = compute_worker_ledger_totals(&tx, &lid)?;
        let (_eff_wt, eff_rate) = lookup_effective_wage_rate_in_tx(&tx, &lid, &input.date)?;

        if status == "unmarked" {
            tx.execute(
                "DELETE FROM labour_attendance WHERE labour_id = ?1 AND att_date = ?2",
                params![lid, input.date],
            )?;
        } else {
            tx.execute(
                "INSERT INTO labour_attendance (id, labour_id, att_date, status, daily_rate_snapshot_paise, overtime_paise, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?7)
                 ON CONFLICT(labour_id, att_date) DO UPDATE SET
                    status = excluded.status,
                    daily_rate_snapshot_paise = excluded.daily_rate_snapshot_paise,
                    overtime_paise = excluded.overtime_paise,
                    updated_at = excluded.updated_at",
                params![
                    Uuid::new_v4().to_string(),
                    lid,
                    input.date,
                    status,
                    eff_rate,
                    overtime_paise,
                    now
                ],
            )?;
        }

        let after = compute_worker_ledger_totals(&tx, &lid)?;
        let event_key = format!("gl_att_{}", Uuid::new_v4());
        post_worker_balance_delta_gl(
            &tx,
            &input.date,
            att_epoch,
            "LABOUR_ATT_ACCRUAL",
            &format!("{}:{}", lid, input.date),
            &event_key,
            format!("Wage accrual ({}) — {} [{}]", input.date, staff_name, status),
            &before,
            &after,
            Some("cash"),
        )?;

        count += 1;
    }

    tx.commit()?;
    Ok(count)
}

pub fn get_attendance_for_date(conn: &Connection, date: &str) -> AppResult<Vec<DateAttendanceRecord>> {
    parse_date_key(date)?;
    let mut existing: HashMap<String, (String, i64, Option<i64>)> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT labour_id, status, overtime_paise, daily_rate_snapshot_paise
             FROM labour_attendance WHERE att_date = ?1",
        )?;
        for r in st.query_map([date], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })? {
            let (lid, st_str, ot, snap) = r?;
            existing.insert(lid, (st_str, ot, snap));
        }
    }

    let mut st = conn.prepare(
        "SELECT id, name, role, wage_type, salary_paise
         FROM labour_staff
         WHERE is_active = 1
         ORDER BY name_lower ASC, id ASC",
    )?;
    let staff = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(staff.len());
    for (id, name, role, wt, _) in staff {
        let (_, eff_rate) = lookup_effective_wage_rate_in_tx(conn, &id, date)?;
        let (status, overtime_paise, snap) = existing
            .remove(&id)
            .unwrap_or_else(|| ("unmarked".to_string(), 0, None));
        out.push(DateAttendanceRecord {
            labour_id: id,
            name,
            role,
            wage_type: wt,
            effective_daily_rate_paise: snap.unwrap_or(eff_rate),
            status,
            overtime_paise,
        });
    }
    Ok(out)
}

// ═══════════════════════════════════════════════════════════════════════════
// ADVANCES, PAYMENTS (AUTO-SPLIT EXCESS -> ADVANCE), & SAFE REVERSALS
// ═══════════════════════════════════════════════════════════════════════════

pub fn add_labour_advance_entry(
    conn: &mut Connection,
    input: AddLabourAdvanceEntryInput,
) -> AppResult<LabourAdvanceEntryRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(ref idem) = input.idempotency_key {
        let trimmed = idem.trim();
        if !trimmed.is_empty() {
            if let Some(existing) = tx
                .query_row(
                    "SELECT a.id, a.staff_id, ls.name, a.entry_date, a.year_month, a.amount_paise, a.payment_method,
                            a.notes, a.is_reversed, a.reversed_at, a.reversal_reason, a.created_at
                     FROM labour_advance_entries a
                     JOIN labour_staff ls ON ls.id = a.staff_id
                     WHERE a.idempotency_key = ?1",
                    [trimmed],
                    |r| {
                        Ok(LabourAdvanceEntryRecord {
                            id: r.get(0)?,
                            staff_id: r.get(1)?,
                            staff_name: r.get(2)?,
                            entry_date: r.get(3)?,
                            year_month: r.get(4)?,
                            amount_paise: r.get(5)?,
                            payment_method: r.get(6)?,
                            notes: r.get(7)?,
                            is_reversed: r.get::<_, i64>(8)? != 0,
                            reversed_at: r.get(9)?,
                            reversal_reason: r.get(10)?,
                            created_at: r.get(11)?,
                        })
                    },
                )
                .optional()?
            {
                return Ok(existing);
            }
        }
    }

    if input.amount_paise <= 0 {
        return Err(AppError::Validation("Advance amount must be positive".into()));
    }
    let pm = norm_pm(input.payment_method.as_deref())?;
    let (entry_date, entry_epoch) = parse_tx_date(input.entry_date.as_deref())?;
    let year_month = entry_date[..7].to_string();

    let staff_name: Option<String> = tx
        .query_row("SELECT name FROM labour_staff WHERE id = ?1", [&input.labour_id], |r| r.get(0))
        .optional()?;
    let Some(staff_name) = staff_name else {
        return Err(AppError::NotFound("Worker not found".into()));
    };

    let before = compute_worker_ledger_totals(&tx, &input.labour_id)?;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();
    let idem_bind = input.idempotency_key.as_deref().map(str::trim).filter(|s| !s.is_empty());
    tx.execute(
        "INSERT INTO labour_advance_entries (id, staff_id, entry_date, entry_date_epoch_ms, year_month, amount_paise, payment_method, notes, is_reversed, reversal_of_id, reversed_at, reversal_reason, idempotency_key, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,NULL,NULL,'',?9,?10,?10)",
        params![id, input.labour_id, entry_date, entry_epoch, year_month, input.amount_paise, pm, notes, idem_bind, now],
    )?;

    let after = compute_worker_ledger_totals(&tx, &input.labour_id)?;
    post_worker_balance_delta_gl(
        &tx,
        &entry_date,
        entry_epoch,
        "LABOUR_ADVANCE",
        &id,
        &format!("gl_ladv_{}", id),
        format!("Worker advance — {}", staff_name),
        &before,
        &after,
        Some(&pm),
    )?;
    tx.commit()?;

    Ok(LabourAdvanceEntryRecord {
        id,
        staff_id: input.labour_id,
        staff_name,
        entry_date,
        year_month,
        amount_paise: input.amount_paise,
        payment_method: pm,
        notes,
        is_reversed: false,
        reversed_at: None,
        reversal_reason: String::new(),
        created_at: now,
    })
}

pub fn pay_labour(conn: &mut Connection, input: PayLabourInput) -> AppResult<LabourPaymentRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(ref idem) = input.idempotency_key {
        let trimmed = idem.trim();
        if !trimmed.is_empty() {
            if let Some(existing) = tx
                .query_row(
                    "SELECT lp.id, lp.labour_id, ls.name, lp.month, lp.base_earned_paise, lp.overtime_paise,
                            lp.bonus_paise, lp.deduction_paise, lp.advance_deducted_paise,
                            lp.settled_wages_paise, lp.excess_to_advance_paise, lp.net_paid_paise,
                            lp.payment_method, lp.payment_date, lp.notes,
                            lp.is_reversed, lp.reversed_at, lp.reversal_reason, lp.created_at
                     FROM labour_payments lp
                     JOIN labour_staff ls ON ls.id = lp.labour_id
                     WHERE lp.idempotency_key = ?1",
                    [trimmed],
                    map_payment_row,
                )
                .optional()?
            {
                return Ok(existing);
            }
        }
    }

    if input.amount_paise < 0
        || input.overtime_paise < 0
        || input.bonus_paise < 0
        || input.deduction_paise < 0
        || input.advance_deducted_paise < 0
    {
        return Err(AppError::Validation("Payroll amounts cannot be negative".into()));
    }
    if input.amount_paise == 0 && input.advance_deducted_paise == 0 {
        return Err(AppError::Validation("Payment amount is required".into()));
    }

    let staff: Option<(String, String, i64)> = tx
        .query_row(
            "SELECT name, wage_type, salary_paise FROM labour_staff WHERE id = ?1",
            [&input.labour_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((staff_name, wage_type, salary_paise)) = staff else {
        return Err(AppError::NotFound("Worker not found".into()));
    };

    let pm = norm_pm(input.payment_method.as_deref())?;
    let (payment_date, pay_epoch) = parse_tx_date(input.payment_date.as_deref())?;
    let month = match input.month.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => validate_month_key(m)?.2,
        None => payment_date[..7].to_string(),
    };

    let before = compute_worker_ledger_totals(&tx, &input.labour_id)?;

    let base_earned = if wage_type == "MONTHLY" { salary_paise } else { 0 };
    let extra_earned_delta = base_earned + input.overtime_paise + input.bonus_paise - input.deduction_paise;
    let effective_due_before_cash = (before.outstanding_wages_paise + extra_earned_delta).max(0);
    let settled_wages_paise = input.amount_paise.min(effective_due_before_cash);
    let excess_to_advance_paise = (input.amount_paise - settled_wages_paise).max(0);

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();

    tx.execute(
        "INSERT INTO labour_payments (
            id, labour_id, month, base_earned_paise, overtime_paise, bonus_paise,
            deduction_paise, advance_deducted_paise, settled_wages_paise, excess_to_advance_paise,
            net_paid_paise, payment_method, payment_date, payment_date_epoch_ms, notes,
            is_reversed, reversal_of_id, reversed_at, reversal_reason, idempotency_key, created_at
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,0,NULL,NULL,'',?16,?17)",
        params![
            id,
            input.labour_id,
            month,
            base_earned,
            input.overtime_paise,
            input.bonus_paise,
            input.deduction_paise,
            input.advance_deducted_paise,
            settled_wages_paise,
            excess_to_advance_paise,
            input.amount_paise,
            pm,
            payment_date,
            pay_epoch,
            notes,
            input.idempotency_key.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            now
        ],
    )?;

    let after = compute_worker_ledger_totals(&tx, &input.labour_id)?;
    post_worker_balance_delta_gl(
        &tx,
        &payment_date,
        pay_epoch,
        "LABOUR_PAYMENT",
        &id,
        &format!("gl_lpay_{}", id),
        format!("Salary payment ({}) — {}", month, staff_name),
        &before,
        &after,
        Some(&pm),
    )?;

    tx.commit()?;
    Ok(LabourPaymentRecord {
        id,
        labour_id: input.labour_id,
        staff_name,
        month,
        base_earned_paise: base_earned,
        overtime_paise: input.overtime_paise,
        bonus_paise: input.bonus_paise,
        deduction_paise: input.deduction_paise,
        advance_deducted_paise: input.advance_deducted_paise,
        settled_wages_paise,
        excess_to_advance_paise,
        net_paid_paise: input.amount_paise,
        payment_method: pm,
        payment_date,
        notes,
        is_reversed: false,
        reversed_at: None,
        reversal_reason: String::new(),
        created_at: now,
    })
}

pub fn reverse_labour_payment(
    conn: &mut Connection,
    payment_id: &str,
    reason: Option<&str>,
) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String, String, i64)> = tx
        .query_row(
            "SELECT lp.labour_id, ls.name, lp.payment_method, lp.payment_date, lp.is_reversed
             FROM labour_payments lp
             JOIN labour_staff ls ON ls.id = lp.labour_id
             WHERE lp.id = ?1",
            [payment_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((labour_id, staff_name, pm, pay_date, is_rev)) = row else {
        return Err(AppError::NotFound("Payroll payment not found".into()));
    };
    if is_rev != 0 {
        return Err(AppError::Validation("This payroll payment is already reversed".into()));
    }

    let before = compute_worker_ledger_totals(&tx, &labour_id)?;
    let now = Utc::now().to_rfc3339();
    let rev_reason = reason.unwrap_or("Payment reversed").trim().to_string();
    let (rev_date, rev_epoch) = (pay_date.clone(), ist_start_of_day_epoch_ms(&pay_date)?);

    tx.execute(
        "UPDATE labour_payments
         SET is_reversed = 1, reversed_at = ?1, reversal_reason = ?2
         WHERE id = ?3",
        params![now, rev_reason, payment_id],
    )?;

    let after = compute_worker_ledger_totals(&tx, &labour_id)?;
    post_worker_balance_delta_gl(
        &tx,
        &rev_date,
        rev_epoch,
        "LABOUR_PAYMENT_REV",
        payment_id,
        &format!("gl_lpay_rev_{}", payment_id),
        format!("Reversal of salary payout ({}) — {}", staff_name, rev_reason),
        &before,
        &after,
        Some(&pm),
    )?;

    tx.commit()?;
    Ok(())
}

pub fn reverse_labour_advance(
    conn: &mut Connection,
    advance_id: &str,
    reason: Option<&str>,
) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String, String, String, i64)> = tx
        .query_row(
            "SELECT a.staff_id, ls.name, a.payment_method, a.entry_date, a.is_reversed
             FROM labour_advance_entries a
             JOIN labour_staff ls ON ls.id = a.staff_id
             WHERE a.id = ?1",
            [advance_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((labour_id, staff_name, pm, entry_date, is_rev)) = row else {
        return Err(AppError::NotFound("Advance entry not found".into()));
    };
    if is_rev != 0 {
        return Err(AppError::Validation("This advance entry is already reversed".into()));
    }

    let before = compute_worker_ledger_totals(&tx, &labour_id)?;
    let now = Utc::now().to_rfc3339();
    let rev_reason = reason.unwrap_or("Advance reversed").trim().to_string();
    let rev_epoch = ist_start_of_day_epoch_ms(&entry_date)?;

    tx.execute(
        "UPDATE labour_advance_entries
         SET is_reversed = 1, reversed_at = ?1, reversal_reason = ?2, updated_at = ?1
         WHERE id = ?3",
        params![now, rev_reason, advance_id],
    )?;

    let after = compute_worker_ledger_totals(&tx, &labour_id)?;
    post_worker_balance_delta_gl(
        &tx,
        &entry_date,
        rev_epoch,
        "LABOUR_ADVANCE_REV",
        advance_id,
        &format!("gl_ladv_rev_{}", advance_id),
        format!("Reversal of worker advance ({}) — {}", staff_name, rev_reason),
        &before,
        &after,
        Some(&pm),
    )?;

    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// LISTS, 3-MONTH REGISTER MATRIX & WORKER DETAIL QUERIES
// ═══════════════════════════════════════════════════════════════════════════

fn map_payment_row(r: &rusqlite::Row) -> rusqlite::Result<LabourPaymentRecord> {
    Ok(LabourPaymentRecord {
        id: r.get(0)?,
        labour_id: r.get(1)?,
        staff_name: r.get(2)?,
        month: r.get(3)?,
        base_earned_paise: r.get(4)?,
        overtime_paise: r.get(5)?,
        bonus_paise: r.get(6)?,
        deduction_paise: r.get(7)?,
        advance_deducted_paise: r.get(8)?,
        settled_wages_paise: r.get(9)?,
        excess_to_advance_paise: r.get(10)?,
        net_paid_paise: r.get(11)?,
        payment_method: r.get(12)?,
        payment_date: r.get(13)?,
        notes: r.get(14)?,
        is_reversed: r.get::<_, i64>(15)? != 0,
        reversed_at: r.get(16)?,
        reversal_reason: r.get(17)?,
        created_at: r.get(18)?,
    })
}

pub fn list_labour_payments(
    conn: &Connection,
    labour_id: Option<&str>,
    month: Option<&str>,
) -> AppResult<Vec<LabourPaymentRecord>> {
    list_labour_payments_ext(conn, labour_id, month, false)
}

pub fn list_labour_payments_ext(
    conn: &Connection,
    labour_id: Option<&str>,
    month: Option<&str>,
    include_reversed: bool,
) -> AppResult<Vec<LabourPaymentRecord>> {
    let mut clauses: Vec<String> = Vec::new();
    if !include_reversed {
        clauses.push("lp.is_reversed = 0".to_string());
    }
    let mut binds: Vec<SqlValue> = Vec::new();
    if let Some(lid) = labour_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("lp.labour_id = ?{}", binds.len() + 1));
        binds.push(SqlValue::Text(lid.to_string()));
    }
    if let Some(m) = month.map(str::trim).filter(|s| !s.is_empty()) {
        let mk = validate_month_key(m)?.2;
        clauses.push(format!("lp.month = ?{}", binds.len() + 1));
        binds.push(SqlValue::Text(mk));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT lp.id, lp.labour_id, ls.name, lp.month, lp.base_earned_paise, lp.overtime_paise,
                lp.bonus_paise, lp.deduction_paise, lp.advance_deducted_paise,
                lp.settled_wages_paise, lp.excess_to_advance_paise, lp.net_paid_paise,
                lp.payment_method, lp.payment_date, lp.notes,
                lp.is_reversed, lp.reversed_at, lp.reversal_reason, lp.created_at
         FROM labour_payments lp
         JOIN labour_staff ls ON ls.id = lp.labour_id
         {where_sql}
         ORDER BY lp.payment_date_epoch_ms DESC, lp.created_at DESC"
    ))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), map_payment_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_labour_advance_entries(
    conn: &Connection,
    labour_id: Option<&str>,
) -> AppResult<Vec<LabourAdvanceEntryRecord>> {
    list_labour_advance_entries_ext(conn, labour_id, false)
}

pub fn list_labour_advance_entries_ext(
    conn: &Connection,
    labour_id: Option<&str>,
    include_reversed: bool,
) -> AppResult<Vec<LabourAdvanceEntryRecord>> {
    let mut clauses: Vec<String> = Vec::new();
    if !include_reversed {
        clauses.push("a.is_reversed = 0".to_string());
    }
    let mut binds: Vec<SqlValue> = Vec::new();
    if let Some(lid) = labour_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("a.staff_id = ?{}", binds.len() + 1));
        binds.push(SqlValue::Text(lid.to_string()));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT a.id, a.staff_id, ls.name, a.entry_date, a.year_month, a.amount_paise, a.payment_method,
                a.notes, a.is_reversed, a.reversed_at, a.reversal_reason, a.created_at
         FROM labour_advance_entries a
         JOIN labour_staff ls ON ls.id = a.staff_id
         {where_sql}
         ORDER BY a.entry_date_epoch_ms DESC, a.created_at DESC"
    ))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            Ok(LabourAdvanceEntryRecord {
                id: r.get(0)?,
                staff_id: r.get(1)?,
                staff_name: r.get(2)?,
                entry_date: r.get(3)?,
                year_month: r.get(4)?,
                amount_paise: r.get(5)?,
                payment_method: r.get(6)?,
                notes: r.get(7)?,
                is_reversed: r.get::<_, i64>(8)? != 0,
                reversed_at: r.get(9)?,
                reversal_reason: r.get(10)?,
                created_at: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_payroll_register(
    conn: &Connection,
    month_override: Option<&str>,
    search: Option<&str>,
) -> AppResult<PayrollRegisterResponse> {
    get_payroll_register_with_ref(conn, month_override, search, None)
}

pub fn get_payroll_register_with_ref(
    conn: &Connection,
    month_override: Option<&str>,
    search: Option<&str>,
    today_override: Option<&str>,
) -> AppResult<PayrollRegisterResponse> {
    let today_str = match today_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            parse_date_key(d)?;
            d.to_string()
        }
        None => ist_today_str(),
    };
    let current_month = today_str[..7].to_string();
    let active_months = active_three_months_for(&current_month)?;
    let cutoff_month = active_months[0].month.clone();

    let selected_month = match month_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => {
            let mk = validate_month_key(m)?.2;
            if active_months.iter().any(|t| t.month == mk) {
                mk
            } else {
                current_month.clone()
            }
        }
        None => current_month.clone(),
    };
    let (sel_y, sel_m, _) = validate_month_key(&selected_month)?;
    let dim = days_in_month(sel_y, sel_m);
    let today_day = if today_str[..7] == selected_month {
        today_str[8..10].parse::<u32>().ok()
    } else {
        None
    };

    // Today's statuses across all active workers
    let mut today_map: HashMap<String, String> = HashMap::new();
    {
        let mut s = conn.prepare("SELECT labour_id, status FROM labour_attendance WHERE att_date = ?1")?;
        for r in s.query_map([&today_str], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (lid, st) = r?;
            today_map.insert(lid, st);
        }
    }

    // Monthly attendance earned map for selected_month & current_month
    let mut month_earned_by_worker: HashMap<(String, String), i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id, substr(la.att_date, 1, 7) AS ym,
                    COALESCE(SUM(
                        CASE WHEN ls.wage_type = 'MONTHLY' THEN 0
                             WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END + la.overtime_paise
                    ), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE substr(la.att_date, 1, 7) IN (?1, ?2)
             GROUP BY la.labour_id, ym",
        )?;
        for r in s.query_map(params![selected_month, current_month], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })? {
            let (lid, ym, amt) = r?;
            month_earned_by_worker.insert((lid, ym), amt);
        }
    }

    // Selected month day-by-day attendance rows
    let sel_like = format!("{selected_month}-%");
    let mut sel_days_map: HashMap<(String, String), (String, i64, i64)> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id, la.att_date, la.status,
                    COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise),
                    la.overtime_paise
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE la.att_date LIKE ?1",
        )?;
        for r in s.query_map([&sel_like], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })? {
            let (lid, dt, st, rate, ot) = r?;
            sel_days_map.insert((lid, dt), (st, rate, ot));
        }
    }

    // All active workers for dashboard summary
    let mut all_active_stmt = conn.prepare(
        "SELECT id, wage_type FROM labour_staff WHERE is_active = 1",
    )?;
    let all_active_rows = all_active_stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut summary = PayrollDashboardSummary {
        total_active_workers: all_active_rows.len() as i64,
        present_today: 0,
        half_day_today: 0,
        absent_today: 0,
        unmarked_today: 0,
        current_month_earned_paise: 0,
        selected_month_earned_paise: 0,
        total_outstanding_wages_paise: 0,
        total_worker_advances_paise: 0,
        total_paid_selected_month_paise: 0,
        total_lifetime_paid_paise: 0,
        retention_cutoff_month: cutoff_month,
        last_retention_at: None,
        retention_warning: None,
    };
    let (last_ret, ret_warn) = read_retention_meta(conn);
    summary.last_retention_at = last_ret;
    summary.retention_warning = ret_warn;

    for (lid, wt) in &all_active_rows {
        match today_map.get(lid).map(String::as_str) {
            Some("present") => summary.present_today += 1,
            Some("half_day") => summary.half_day_today += 1,
            Some("absent") => summary.absent_today += 1,
            _ => summary.unmarked_today += 1,
        }
        let ledger = compute_worker_ledger_totals(conn, lid)?;
        summary.total_outstanding_wages_paise += ledger.outstanding_wages_paise;
        summary.total_worker_advances_paise += ledger.available_advance_paise;
        summary.total_lifetime_paid_paise += ledger.total_cash_paid_paise;

        let cur_att_e = month_earned_by_worker
            .get(&(lid.clone(), current_month.clone()))
            .copied()
            .unwrap_or(0);
        let cur_pay_extra: i64 = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN ?3 = 'MONTHLY' THEN base_earned_paise ELSE 0 END + overtime_paise + bonus_paise - deduction_paise), 0)
             FROM labour_payments WHERE labour_id = ?1 AND month = ?2 AND is_reversed = 0",
            params![lid, current_month, wt],
            |r| r.get(0),
        )?;
        summary.current_month_earned_paise += (cur_att_e + cur_pay_extra).max(0);
    }

    // Filtered worker rows for register matrix
    let mut clauses = vec!["is_active = 1".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(s) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", s.to_lowercase());
        let p1 = bind_vals.len() + 1;
        let p2 = bind_vals.len() + 2;
        clauses.push(format!("(name_lower LIKE ?{p1} OR LOWER(role) LIKE ?{p2} OR phone LIKE ?{p1})"));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(pat));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));
    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, role, phone, wage_type, salary_paise, notes
         FROM labour_staff
         {where_sql}
         ORDER BY name_lower ASC, id ASC"
    ))?;
    let staff_rows = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let sel_month_purged: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM labour_monthly_summaries WHERE year_month = ?1 AND retention_purged_at IS NOT NULL",
            [&selected_month],
            |r| r.get(0),
        )
        .unwrap_or(false);

    let mut workers = Vec::with_capacity(staff_rows.len());
    for (id, name, role, phone, wage_type, salary_paise, notes) in staff_rows {
        let (_, current_daily_rate_paise) = lookup_effective_wage_rate_in_tx(conn, &id, &today_str)?;
        let actual_rate = if current_daily_rate_paise > 0 { current_daily_rate_paise } else { salary_paise };

        let mut days = Vec::with_capacity(dim as usize);
        let mut present_days = 0i64;
        let mut half_days = 0i64;
        let mut absent_days = 0i64;
        let mut unmarked_days = 0i64;
        let mut sel_att_earned = 0i64;

        for day in 1..=dim {
            let d_str = format!("{selected_month}-{day:02}");
            if let Some((status, snap_rate, ot)) = sel_days_map.get(&(id.clone(), d_str.clone())) {
                let day_earned = compute_attendance_day_earned(&wage_type, status, *snap_rate, *ot);
                match status.as_str() {
                    "present" => present_days += 1,
                    "half_day" => half_days += 1,
                    "absent" => absent_days += 1,
                    _ => {}
                }
                sel_att_earned += day_earned;
                days.push(PayrollDayCell {
                    day,
                    date: d_str,
                    status: status.clone(),
                    rate_snapshot_paise: *snap_rate,
                    earned_paise: day_earned,
                    overtime_paise: *ot,
                    editable: !sel_month_purged,
                });
            } else {
                unmarked_days += 1;
                days.push(PayrollDayCell {
                    day,
                    date: d_str,
                    status: "unmarked".to_string(),
                    rate_snapshot_paise: actual_rate,
                    earned_paise: 0,
                    overtime_paise: 0,
                    editable: !sel_month_purged,
                });
            }
        }

        let (sel_pay_extra, sel_paid_cash): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN ?3 = 'MONTHLY' THEN base_earned_paise ELSE 0 END + overtime_paise + bonus_paise - deduction_paise), 0),
                    COALESCE(SUM(net_paid_paise), 0)
             FROM labour_payments
             WHERE labour_id = ?1 AND month = ?2 AND is_reversed = 0",
            params![id, selected_month, wage_type],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let sel_adv_given: i64 = conn.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0)
             FROM labour_advance_entries
             WHERE staff_id = ?1 AND year_month = ?2 AND is_reversed = 0",
            params![id, selected_month],
            |r| r.get(0),
        )?;

        // Carry-forward before selected_month: earned before selected_month - cash before selected_month
        let prev_att_earned: i64 = conn.query_row(
            "SELECT COALESCE(SUM(
                CASE WHEN ?3 = 'MONTHLY' THEN 0
                     WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                     WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                     ELSE 0 END + la.overtime_paise
             ), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE la.labour_id = ?1 AND substr(la.att_date, 1, 7) < ?2",
            params![id, selected_month, wage_type],
            |r| r.get(0),
        )?;
        let prev_sum_earned: i64 = conn.query_row(
            "SELECT COALESCE(SUM(earned_wages_paise + overtime_paise), 0)
             FROM labour_monthly_summaries
             WHERE labour_id = ?1 AND year_month < ?2 AND retention_purged_at IS NOT NULL",
            params![id, selected_month],
            |r| r.get(0),
        )?;
        let (prev_pay_extra, prev_cash_paid): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN ?3 = 'MONTHLY' THEN base_earned_paise ELSE 0 END + overtime_paise + bonus_paise - deduction_paise), 0),
                    COALESCE(SUM(net_paid_paise), 0)
             FROM labour_payments
             WHERE labour_id = ?1 AND month < ?2 AND is_reversed = 0",
            params![id, selected_month, wage_type],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let prev_adv_given: i64 = conn.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0)
             FROM labour_advance_entries
             WHERE staff_id = ?1 AND year_month < ?2 AND is_reversed = 0",
            params![id, selected_month],
            |r| r.get(0),
        )?;
        let worker_opening_net: i64 = conn
            .query_row(
                "SELECT opening_net_balance_paise FROM labour_staff WHERE id = ?1",
                [&id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let previous_balance_net_paise =
            worker_opening_net + (prev_att_earned + prev_sum_earned + prev_pay_extra) - (prev_cash_paid + prev_adv_given);

        let month_earned_paise = (sel_att_earned + sel_pay_extra).max(0);
        summary.selected_month_earned_paise += month_earned_paise;
        summary.total_paid_selected_month_paise += sel_paid_cash;

        let ledger = compute_worker_ledger_totals(conn, &id)?;
        let status_label = if ledger.outstanding_wages_paise > 0 {
            "DUE".to_string()
        } else if ledger.available_advance_paise > 0 {
            "ADVANCE".to_string()
        } else {
            "SETTLED".to_string()
        };

        workers.push(PayrollRegisterWorkerRow {
            id: id.clone(),
            name,
            role,
            phone,
            wage_type,
            current_daily_rate_paise: actual_rate,
            notes,
            today_status: today_map.get(&id).cloned().unwrap_or_else(|| "unmarked".to_string()),
            days,
            present_days,
            half_days,
            absent_days,
            unmarked_days,
            payable_days_x2: present_days * 2 + half_days,
            month_earned_paise,
            previous_balance_net_paise,
            month_payments_cash_paise: sel_paid_cash,
            month_advances_given_paise: sel_adv_given,
            advance_applied_paise: ledger.advance_applied_paise,
            lifetime_earned_paise: ledger.lifetime_earned_paise,
            lifetime_paid_paise: ledger.total_cash_paid_paise,
            lifetime_advances_given_paise: ledger.total_advances_given_paise,
            available_advance_paise: ledger.available_advance_paise,
            outstanding_wages_paise: ledger.outstanding_wages_paise,
            status_label,
        });
    }

    Ok(PayrollRegisterResponse {
        active_months,
        selected_month,
        days_in_month: dim,
        today_date: today_str,
        today_day,
        summary,
        workers,
    })
}

pub fn get_worker_payroll_detail(
    conn: &Connection,
    labour_id: &str,
) -> AppResult<WorkerPayrollDetailResponse> {
    get_worker_payroll_detail_with_ref(conn, labour_id, &ist_today_str()[..7])
}

pub fn get_worker_payroll_detail_with_ref(
    conn: &Connection,
    labour_id: &str,
    ref_month: &str,
) -> AppResult<WorkerPayrollDetailResponse> {
    let staff: Option<(String, String, String, String, i64, String, i64)> = conn
        .query_row(
            "SELECT name, role, phone, wage_type, salary_paise, notes, is_active
             FROM labour_staff WHERE id = ?1",
            [labour_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;
    let Some((name, role, phone, wage_type, salary_paise, notes, is_active_i)) = staff else {
        return Err(AppError::NotFound("Worker not found".into()));
    };

    let ledger = compute_worker_ledger_totals(conn, labour_id)?;
    let status_label = if ledger.outstanding_wages_paise > 0 {
        "DUE".to_string()
    } else if ledger.available_advance_paise > 0 {
        "ADVANCE".to_string()
    } else {
        "SETTLED".to_string()
    };

    let mut wh_stmt = conn.prepare(
        "SELECT id, labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at
         FROM labour_wage_history
         WHERE labour_id = ?1
         ORDER BY effective_from DESC, created_at DESC",
    )?;
    let wage_history = wh_stmt
        .query_map([labour_id], |r| {
            Ok(LabourWageHistoryRecord {
                id: r.get(0)?,
                labour_id: r.get(1)?,
                effective_from: r.get(2)?,
                wage_type: r.get(3)?,
                daily_rate_paise: r.get(4)?,
                notes: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let active_tabs = active_three_months_for(ref_month)?;
    let mut recent_attendance_months = Vec::with_capacity(3);
    for tab in active_tabs.into_iter().rev() {
        let like = format!("{}-%", tab.month);
        let mut att_stmt = conn.prepare(
            "SELECT att_date, status, COALESCE(daily_rate_snapshot_paise, ?2), overtime_paise
             FROM labour_attendance
             WHERE labour_id = ?1 AND att_date LIKE ?3
             ORDER BY att_date DESC",
        )?;
        let day_rows = att_stmt
            .query_map(params![labour_id, salary_paise, like], |r| {
                let d: String = r.get(0)?;
                let st: String = r.get(1)?;
                let snap: i64 = r.get(2)?;
                let ot: i64 = r.get(3)?;
                let earned = compute_attendance_day_earned(&wage_type, &st, snap, ot);
                Ok(WorkerAttendanceDayDetail {
                    date: d,
                    status: st,
                    rate_snapshot_paise: snap,
                    earned_paise: earned,
                    overtime_paise: ot,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut p_days = 0i64;
        let mut h_days = 0i64;
        let mut a_days = 0i64;
        let mut earned = 0i64;
        let mut ot = 0i64;
        for dr in &day_rows {
            match dr.status.as_str() {
                "present" => p_days += 1,
                "half_day" => h_days += 1,
                "absent" => a_days += 1,
                _ => {}
            }
            earned += dr.earned_paise;
            ot += dr.overtime_paise;
        }
        let unmarked = (tab.days_in_month as i64 - (p_days + h_days + a_days)).max(0);
        recent_attendance_months.push(WorkerAttendanceMonthDetail {
            month: tab.month,
            label: tab.label,
            present_days: p_days,
            half_days: h_days,
            absent_days: a_days,
            unmarked_days: unmarked,
            earned_paise: earned,
            overtime_paise: ot,
            records: day_rows,
        });
    }

    let mut ms_stmt = conn.prepare(
        "SELECT id, labour_id, year_month, present_days, half_days, absent_days, unmarked_days,
                earned_wages_paise, overtime_paise, is_finalized, finalized_at, retention_purged_at
         FROM labour_monthly_summaries
         WHERE labour_id = ?1
         ORDER BY year_month DESC",
    )?;
    let monthly_summaries = ms_stmt
        .query_map([labour_id], |r| {
            Ok(LabourMonthlySummaryRecord {
                id: r.get(0)?,
                labour_id: r.get(1)?,
                year_month: r.get(2)?,
                present_days: r.get(3)?,
                half_days: r.get(4)?,
                absent_days: r.get(5)?,
                unmarked_days: r.get(6)?,
                earned_wages_paise: r.get(7)?,
                overtime_paise: r.get(8)?,
                is_finalized: r.get::<_, i64>(9)? != 0,
                finalized_at: r.get(10)?,
                retention_purged_at: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let payments = list_labour_payments_ext(conn, Some(labour_id), None, true)?;
    let advances = list_labour_advance_entries_ext(conn, Some(labour_id), true)?;

    Ok(WorkerPayrollDetailResponse {
        id: labour_id.to_string(),
        name,
        role,
        phone,
        wage_type,
        current_daily_rate_paise: salary_paise,
        notes,
        is_active: is_active_i != 0,
        lifetime_earned_paise: ledger.lifetime_earned_paise,
        total_cash_paid_paise: ledger.total_cash_paid_paise,
        total_advances_given_paise: ledger.total_advances_given_paise,
        total_advance_applied_paise: ledger.advance_applied_paise,
        outstanding_wages_paise: ledger.outstanding_wages_paise,
        available_advance_paise: ledger.available_advance_paise,
        status_label,
        wage_history,
        recent_attendance_months,
        monthly_summaries,
        payments,
        advances,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// BACKWARD-COMPATIBLE LIST & 3-MONTH SUMMARY ENDPOINTS (USED BY EXPORTS/TESTS)
// ═══════════════════════════════════════════════════════════════════════════

pub fn get_labour_list(
    conn: &Connection,
    search: Option<&str>,
    date_override: Option<&str>,
    month_override: Option<&str>,
    page: Option<i64>,
    limit: Option<i64>,
) -> AppResult<LabourListResponse> {
    query_labour(conn, search, date_override, month_override, Some((page, limit)), None)
}

pub(crate) fn labour_for_export(
    conn: &Connection,
    month: Option<&str>,
    worker_id: Option<&str>,
) -> AppResult<LabourListResponse> {
    query_labour(conn, None, None, month, None, worker_id)
}

fn query_labour(
    conn: &Connection,
    search: Option<&str>,
    date_override: Option<&str>,
    month_override: Option<&str>,
    pagination: Option<(Option<i64>, Option<i64>)>,
    worker_id: Option<&str>,
) -> AppResult<LabourListResponse> {
    let today_str = match date_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => {
            parse_date_key(d)?;
            d.to_string()
        }
        None => ist_today_str(),
    };
    let month_key = match month_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => validate_month_key(m)?.2,
        None => today_str[..7].to_string(),
    };
    let month_like = format!("{month_key}-%");

    let (page, limit, offset) = if let Some((page, limit)) = pagination {
        let page = page.unwrap_or(1).max(1);
        let limit = limit.unwrap_or(50).clamp(1, 200);
        (page, limit, crate::services::calc_page_offset(page, limit)?)
    } else {
        (1, -1, 0)
    };

    let mut clauses = vec!["is_active = 1".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(s) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", s.to_lowercase());
        let p1 = bind_vals.len() + 1;
        let p2 = bind_vals.len() + 2;
        clauses.push(format!("(name_lower LIKE ?{p1} OR LOWER(role) LIKE ?{p2} OR phone LIKE ?{p1})"));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(pat));
    }
    if let Some(id) = worker_id {
        clauses.push(format!("id = ?{}", bind_vals.len() + 1));
        bind_vals.push(SqlValue::Text(id.to_owned()));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM labour_staff {where_sql}"),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut today_map: HashMap<String, String> = HashMap::new();
    {
        let mut s = conn.prepare("SELECT labour_id, status FROM labour_attendance WHERE att_date = ?1")?;
        for r in s.query_map([&today_str], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (lid, st) = r?;
            today_map.insert(lid, st);
        }
    }

    let mut month_att_map: HashMap<String, (i64, i64, i64, i64)> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id,
                    COALESCE(SUM(CASE WHEN la.status = 'present' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN la.status = 'half_day' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(
                        CASE WHEN ls.wage_type = 'MONTHLY' THEN 0
                             WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END
                    ), 0),
                    COALESCE(SUM(la.overtime_paise), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE la.att_date LIKE ?1
             GROUP BY la.labour_id",
        )?;
        for r in s.query_map([&month_like], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })? {
            let (lid, p, h, earned, ot) = r?;
            month_att_map.insert(lid, (p, h, earned, ot));
        }
    }

    // Add finalized purged month summary if queried month was retention-purged
    {
        let mut s = conn.prepare(
            "SELECT labour_id, present_days, half_days, earned_wages_paise, overtime_paise
             FROM labour_monthly_summaries
             WHERE year_month = ?1 AND retention_purged_at IS NOT NULL",
        )?;
        for r in s.query_map([&month_key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })? {
            let (lid, p, h, earned, ot) = r?;
            let e = month_att_map.entry(lid).or_insert((0, 0, 0, 0));
            e.0 += p;
            e.1 += h;
            e.2 += earned;
            e.3 += ot;
        }
    }

    let mut month_pay_map: HashMap<String, (i64, i64, i64, i64)> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT lp.labour_id,
                    COALESCE(SUM(CASE WHEN ls.wage_type = 'MONTHLY' THEN lp.base_earned_paise ELSE 0 END), 0),
                    COALESCE(SUM(lp.overtime_paise), 0),
                    COALESCE(SUM(lp.bonus_paise), 0),
                    COALESCE(SUM(lp.deduction_paise), 0)
             FROM labour_payments lp
             JOIN labour_staff ls ON ls.id = lp.labour_id
             WHERE lp.is_reversed = 0 AND lp.month = ?1
             GROUP BY lp.labour_id",
        )?;
        for r in s.query_map([&month_key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })? {
            let (lid, base, ot, bonus, ded) = r?;
            month_pay_map.insert(lid, (base, ot, bonus, ded));
        }
    }

    let mut month_adv_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT staff_id, COALESCE(SUM(amount_paise), 0)
             FROM labour_advance_entries
             WHERE is_reversed = 0 AND year_month = ?1
             GROUP BY staff_id",
        )?;
        for r in s.query_map([&month_key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (sid, amt) = r?;
            month_adv_map.insert(sid, amt);
        }
    }

    let mut all_stmt = conn.prepare(
        "SELECT id, wage_type, salary_paise FROM labour_staff WHERE is_active = 1",
    )?;
    let all_rows = all_stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut summary = LabourPageSummary {
        total_staff: all_rows.len() as i64,
        present_today: 0,
        total_payroll_expense_paise: 0,
        total_paid_paise: 0,
        total_advance_paise: 0,
        total_due_paise: 0,
    };
    for (id, wage_type, sal) in &all_rows {
        if matches!(today_map.get(id).map(String::as_str), Some("present") | Some("half_day")) {
            summary.present_today += 1;
        }
        let ledger = compute_worker_ledger_totals(conn, id)?;
        let m_att = month_att_map.get(id).copied().unwrap_or((0, 0, 0, 0));
        let m_pay = month_pay_map.get(id).copied().unwrap_or((0, 0, 0, 0));
        let m_base = if wage_type == "MONTHLY" && m_pay.0 == 0 { *sal } else { m_att.2 + m_pay.0 };
        summary.total_payroll_expense_paise += (m_base + m_att.3 + m_pay.1 + m_pay.2 - m_pay.3).max(0);
        summary.total_paid_paise += ledger.total_cash_paid_paise;
        summary.total_advance_paise += ledger.available_advance_paise;
        summary.total_due_paise += ledger.outstanding_wages_paise;
    }

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, role, phone, wage_type, salary_paise, notes
         FROM labour_staff
         {where_sql}
         ORDER BY name_lower ASC, id ASC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    ))?;
    let staff_rows = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut staff = Vec::with_capacity(staff_rows.len());
    for (id, name, role, phone, wage_type, salary_paise, notes) in staff_rows {
        let ledger = compute_worker_ledger_totals(conn, &id)?;
        let (m_p, m_h, m_att_earned, m_att_ot) = month_att_map.get(&id).copied().unwrap_or((0, 0, 0, 0));
        let (m_base_pay, m_pay_ot, m_bonus, m_ded) = month_pay_map.get(&id).copied().unwrap_or((0, 0, 0, 0));
        let month_earned = if wage_type == "MONTHLY" && m_base_pay == 0 {
            salary_paise
        } else {
            m_att_earned + m_base_pay + m_att_ot + m_pay_ot + m_bonus - m_ded
        }
        .max(0);
        let due = ledger.outstanding_wages_paise;
        let adv_bal = ledger.available_advance_paise;
        let status_label = if due > 0 {
            "DUE".to_string()
        } else if adv_bal > 0 {
            "ADVANCE".to_string()
        } else {
            "SETTLED".to_string()
        };
        staff.push(LabourStaffView {
            id: id.clone(),
            name,
            role,
            phone,
            wage_type,
            salary_paise,
            notes,
            today_status: today_map.get(&id).cloned(),
            month_present_days: m_p,
            month_half_days: m_h,
            month_earned_paise: month_earned,
            month_overtime_paise: m_att_ot + m_pay_ot,
            month_bonus_paise: m_bonus,
            month_deduction_paise: m_ded,
            lifetime_earned_paise: ledger.lifetime_earned_paise,
            total_paid_paise: ledger.total_cash_paid_paise,
            due_paise: due,
            advance_paise: adv_bal,
            month_advance_paise: month_adv_map.get(&id).copied().unwrap_or(0),
            status_label,
        });
    }

    let total_pages = if pagination.is_none() || total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };
    Ok(LabourListResponse {
        staff,
        summary,
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn get_labour_three_month_summary(
    conn: &Connection,
    labour_id: &str,
) -> AppResult<LabourThreeMonthSummaryResponse> {
    let staff: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT name, wage_type, salary_paise FROM labour_staff WHERE id = ?1",
            [labour_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((name, wage_type, salary_paise)) = staff else {
        return Err(AppError::NotFound("Worker not found".into()));
    };

    let cur_ym = ist_today_str()[..7].to_string();
    let active_tabs = active_three_months_for(&cur_ym)?;
    let mut months = Vec::with_capacity(3);
    for (idx, tab) in active_tabs.into_iter().rev().enumerate() {
        let ym = tab.month;
        let like = format!("{ym}-%");
        let (p_days, h_days, att_earned, att_ot): (i64, i64, i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN status = 'present' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN status = 'half_day' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(
                        CASE WHEN ?2 = 'MONTHLY' THEN 0
                             WHEN status = 'present' THEN COALESCE(daily_rate_snapshot_paise, ?3)
                             WHEN status = 'half_day' THEN (COALESCE(daily_rate_snapshot_paise, ?3) + 1) / 2
                             ELSE 0 END
                    ), 0),
                    COALESCE(SUM(overtime_paise), 0)
             FROM labour_attendance WHERE labour_id = ?1 AND att_date LIKE ?4",
            params![labour_id, wage_type, salary_paise, like],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let (m_base, pay_ot, bonus, ded, adv_ded, paid): (i64, i64, i64, i64, i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(base_earned_paise), 0),
                    COALESCE(SUM(overtime_paise), 0),
                    COALESCE(SUM(bonus_paise), 0),
                    COALESCE(SUM(deduction_paise), 0),
                    COALESCE(SUM(advance_deducted_paise), 0),
                    COALESCE(SUM(net_paid_paise), 0)
             FROM labour_payments WHERE labour_id = ?1 AND month = ?2 AND is_reversed = 0",
            params![labour_id, ym],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?;
        let adv: i64 = conn.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM labour_advance_entries WHERE staff_id = ?1 AND year_month = ?2 AND is_reversed = 0",
            params![labour_id, ym],
            |r| r.get(0),
        )?;
        let base_earned = if wage_type == "MONTHLY" && m_base == 0 {
            if idx == 0 || paid > 0 || p_days > 0 { salary_paise } else { 0 }
        } else if wage_type == "MONTHLY" {
            m_base
        } else {
            att_earned
        };
        let total_earned = (base_earned + att_ot + pay_ot + bonus - ded).max(0);
        let due = (total_earned - paid - adv_ded - adv).max(0);
        let status = if due > 0 {
            "DUE"
        } else if total_earned == 0 && paid == 0 {
            "NO_ACTIVITY"
        } else {
            "PAID"
        };
        months.push(LabourMonthSummary {
            month: ym,
            year: tab.year,
            present_days: p_days,
            half_days: h_days,
            earned_paise: total_earned,
            overtime_paise: att_ot + pay_ot,
            bonus_paise: bonus,
            deduction_paise: ded,
            paid_paise: paid,
            status: status.to_string(),
            due_amount_paise: due,
            advance_amount_paise: adv,
        });
    }

    Ok(LabourThreeMonthSummaryResponse {
        labour_id: labour_id.to_string(),
        name,
        wage_type,
        salary_paise,
        months,
    })
}
