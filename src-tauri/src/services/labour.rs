//! Hisab Payroll service — workers (daily or monthly), attendance, overtime,
//! bonuses, advances, deductions, salary payments, and worker statements.

use crate::error::{AppError, AppResult};
use crate::models::{
    AddLabourAdvanceEntryInput, CreateLabourInput, LabourAdvanceEntryRecord, LabourListResponse,
    LabourMonthSummary, LabourPageSummary, LabourPaymentRecord, LabourStaffView,
    LabourThreeMonthSummaryResponse, MarkAttendanceInput, PayLabourInput, UpdateLabourInput,
};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, JournalLineInput, PostJournalInput,
    ACC_DIRECT_LABOUR, ACC_STAFF_ADVANCE,
};
use crate::services::{parse_date_key, parse_tx_date};
use chrono::{Datelike, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use std::collections::HashMap;
use uuid::Uuid;

fn ist_today_str() -> String {
    Utc::now().with_timezone(&Kolkata).format("%Y-%m-%d").to_string()
}

fn validate_month_key(month: &str) -> AppResult<(i32, u32, String)> {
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

fn norm_pm(raw: Option<&str>) -> AppResult<String> {
    let m = raw.unwrap_or("cash").trim().to_lowercase();
    match m.as_str() {
        "cash" | "upi" | "bank" | "cheque" | "other" => Ok(m),
        "" => Ok("cash".to_string()),
        other => Err(AppError::Validation(format!("Invalid payment method '{}'", other))),
    }
}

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

    // Earned from attendance (daily workers + attendance overtime)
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

    let mut life_att_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id,
                    COALESCE(SUM(
                        CASE WHEN ls.wage_type = 'MONTHLY' THEN 0
                             WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END + la.overtime_paise
                    ), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             GROUP BY la.labour_id",
        )?;
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (lid, earned) = r?;
            life_att_map.insert(lid, earned);
        }
    }

    // Payments + bonus/overtime/deductions + advance deductions
    let mut life_pay_map: HashMap<String, (i64, i64, i64, i64)> = HashMap::new();
    let mut month_pay_map: HashMap<String, (i64, i64, i64, i64, i64)> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT lp.labour_id, lp.month,
                    CASE WHEN ls.wage_type = 'MONTHLY' THEN lp.base_earned_paise ELSE 0 END,
                    lp.overtime_paise, lp.bonus_paise, lp.deduction_paise,
                    lp.advance_deducted_paise, lp.net_paid_paise
             FROM labour_payments lp
             JOIN labour_staff ls ON ls.id = lp.labour_id
             WHERE lp.is_reversed = 0",
        )?;
        for r in s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })? {
            let (lid, m, monthly_base, ot, bonus, ded, adv_ded, net_paid) = r?;
            let extra_exp = monthly_base + ot + bonus - ded;
            let entry = life_pay_map.entry(lid.clone()).or_insert((0, 0, 0, 0));
            entry.0 += extra_exp;
            entry.1 += net_paid;
            entry.2 += adv_ded;
            if m == month_key {
                let me = month_pay_map.entry(lid).or_insert((0, 0, 0, 0, 0));
                me.0 += monthly_base;
                me.1 += ot;
                me.2 += bonus;
                me.3 += ded;
                me.4 += net_paid;
            }
        }
    }

    let mut total_adv_map: HashMap<String, i64> = HashMap::new();
    let mut month_adv_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT staff_id, year_month, amount_paise FROM labour_advance_entries WHERE is_reversed = 0",
        )?;
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
            let (sid, ym, amt) = r?;
            *total_adv_map.entry(sid.clone()).or_insert(0) += amt;
            if ym == month_key {
                *month_adv_map.entry(sid).or_insert(0) += amt;
            }
        }
    }

    // Full summary across all active workers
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
        let att_earned = life_att_map.get(id).copied().unwrap_or(0);
        let (extra_exp, net_paid, adv_ded, _) = life_pay_map.get(id).copied().unwrap_or((0, 0, 0, 0));
        let month_extra = month_pay_map.get(id).copied().unwrap_or((0, 0, 0, 0, 0));
        let m_att = month_att_map.get(id).copied().unwrap_or((0, 0, 0, 0));
        let m_base = if wage_type == "MONTHLY" && month_extra.0 == 0 {
            *sal
        } else {
            m_att.2 + month_extra.0
        };
        let life_earned = if wage_type == "MONTHLY" && extra_exp == 0 {
            *sal
        } else {
            att_earned + extra_exp
        };
        let adv_given = total_adv_map.get(id).copied().unwrap_or(0);
        let net_adv_bal = (adv_given - adv_ded).max(0);
        let due = (life_earned - net_paid - adv_ded).max(0);
        summary.total_payroll_expense_paise += m_base + m_att.3 + month_extra.1 + month_extra.2 - month_extra.3;
        summary.total_paid_paise += net_paid;
        summary.total_advance_paise += net_adv_bal;
        summary.total_due_paise += due;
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
        let (m_p, m_h, m_att_earned, m_att_ot) = month_att_map.get(&id).copied().unwrap_or((0, 0, 0, 0));
        let (m_base_pay, m_pay_ot, m_bonus, m_ded, _) = month_pay_map.get(&id).copied().unwrap_or((0, 0, 0, 0, 0));
        let month_earned = if wage_type == "MONTHLY" && m_base_pay == 0 {
            salary_paise
        } else {
            m_att_earned + m_base_pay
        };
        let life_att = life_att_map.get(&id).copied().unwrap_or(0);
        let (extra_exp, net_paid, adv_ded, _) = life_pay_map.get(&id).copied().unwrap_or((0, 0, 0, 0));
        let lifetime_earned = if wage_type == "MONTHLY" && extra_exp == 0 {
            salary_paise
        } else {
            life_att + extra_exp
        };
        let adv_given = total_adv_map.get(&id).copied().unwrap_or(0);
        let adv_bal = (adv_given - adv_ded).max(0);
        let due = (lifetime_earned - net_paid - adv_ded).max(0);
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
            lifetime_earned_paise: lifetime_earned,
            total_paid_paise: net_paid,
            due_paise: due,
            advance_paise: adv_bal,
            month_advance_paise: month_adv_map.get(&id).copied().unwrap_or(0),
            status_label,
        });
    }

    let total_pages = if pagination.is_none() || total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(LabourListResponse {
        staff,
        summary,
        total,
        page,
        limit,
        total_pages,
    })
}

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
    conn.execute(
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
    Ok(id)
}

pub fn update_labour_staff(conn: &mut Connection, input: UpdateLabourInput) -> AppResult<()> {
    let existing: Option<(String, String, String, String, i64, String)> = conn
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
        .unwrap_or(cur_wt);
    let salary_paise = input.salary_paise.unwrap_or(cur_sal).max(0);
    let notes = input.notes.map(|s| s.trim().to_string()).unwrap_or(cur_notes);

    conn.execute(
        "UPDATE labour_staff SET name = ?1, name_lower = ?2, role = ?3, phone = ?4, wage_type = ?5, salary_paise = ?6, notes = ?7, updated_at = ?8 WHERE id = ?9",
        params![name, name.to_lowercase(), role, phone, wage_type, salary_paise, notes, Utc::now().to_rfc3339(), input.id],
    )?;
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

pub fn mark_attendance(conn: &mut Connection, input: MarkAttendanceInput) -> AppResult<usize> {
    parse_date_key(&input.date)?;
    let tx = conn.transaction()?;
    let now = Utc::now().to_rfc3339();
    let mut count = 0usize;
    for rec in input.records {
        if !matches!(rec.status.as_str(), "present" | "absent" | "half_day") {
            return Err(AppError::Validation("Invalid attendance status".into()));
        }
        let rate: Option<i64> = tx
            .query_row(
                "SELECT salary_paise FROM labour_staff WHERE id = ?1 AND is_active = 1",
                [&rec.labour_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(rate_paise) = rate else {
            return Err(AppError::NotFound("Worker not found".into()));
        };
        tx.execute(
            "INSERT INTO labour_attendance (id, labour_id, att_date, status, daily_rate_snapshot_paise, overtime_paise, notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7)
             ON CONFLICT(labour_id, att_date) DO UPDATE SET
                status = excluded.status,
                daily_rate_snapshot_paise = excluded.daily_rate_snapshot_paise,
                overtime_paise = excluded.overtime_paise",
            params![
                Uuid::new_v4().to_string(),
                rec.labour_id,
                input.date,
                rec.status,
                rate_paise,
                rec.overtime_paise.max(0),
                now
            ],
        )?;
        count += 1;
    }
    tx.commit()?;
    Ok(count)
}

pub fn add_labour_advance_entry(
    conn: &mut Connection,
    input: AddLabourAdvanceEntryInput,
) -> AppResult<LabourAdvanceEntryRecord> {
    if input.amount_paise <= 0 {
        return Err(AppError::Validation("Advance amount must be positive".into()));
    }
    let pm = norm_pm(input.payment_method.as_deref())?;
    let (entry_date, entry_epoch) = parse_tx_date(input.entry_date.as_deref())?;
    let year_month = entry_date[..7].to_string();
    let staff_name: Option<String> = conn
        .query_row("SELECT name FROM labour_staff WHERE id = ?1", [&input.labour_id], |r| r.get(0))
        .optional()?;
    let Some(staff_name) = staff_name else {
        return Err(AppError::NotFound("Worker not found".into()));
    };

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();
    tx.execute(
        "INSERT INTO labour_advance_entries (id, staff_id, entry_date, entry_date_epoch_ms, year_month, amount_paise, payment_method, notes, is_reversed, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,?9,?9)",
        params![id, input.labour_id, entry_date, entry_epoch, year_month, input.amount_paise, pm, notes, now],
    )?;

    let cash_acc = cash_or_bank_account(Some(&pm));
    post_journal_entry_in_tx(
        &tx,
        PostJournalInput {
            entry_date: entry_date.clone(),
            entry_date_epoch_ms: entry_epoch,
            source_type: "LABOUR_ADVANCE".to_string(),
            source_id: Some(id.clone()),
            narration: format!("Worker advance — {}", staff_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_ladv_{}", id)),
            lines: vec![
                JournalLineInput::debit(ACC_STAFF_ADVANCE, None, input.amount_paise),
                JournalLineInput::credit(cash_acc, None, input.amount_paise),
            ],
        },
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
                            lp.bonus_paise, lp.deduction_paise, lp.advance_deducted_paise, lp.net_paid_paise,
                            lp.payment_method, lp.payment_date, lp.notes, lp.created_at
                     FROM labour_payments lp
                     JOIN labour_staff ls ON ls.id = lp.labour_id
                     WHERE lp.idempotency_key = ?1",
                    [trimmed],
                    |r| {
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
                            net_paid_paise: r.get(9)?,
                            payment_method: r.get(10)?,
                            payment_date: r.get(11)?,
                            notes: r.get(12)?,
                            created_at: r.get(13)?,
                        })
                    },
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
        return Err(AppError::Validation("Payment or advance deduction amount is required".into()));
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

    let base_earned = if wage_type == "MONTHLY" { salary_paise } else { 0 };
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();

    tx.execute(
        "INSERT INTO labour_payments (
            id, labour_id, month, base_earned_paise, overtime_paise, bonus_paise,
            deduction_paise, advance_deducted_paise, net_paid_paise, payment_method,
            payment_date, payment_date_epoch_ms, notes, is_reversed, idempotency_key, created_at
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,0,?14,?15)",
        params![
            id,
            input.labour_id,
            month,
            base_earned,
            input.overtime_paise,
            input.bonus_paise,
            input.deduction_paise,
            input.advance_deducted_paise,
            input.amount_paise,
            pm,
            payment_date,
            pay_epoch,
            notes,
            input.idempotency_key.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            now
        ],
    )?;

    let cash_acc = cash_or_bank_account(Some(&pm));
    let total_settlement = input.amount_paise + input.advance_deducted_paise;
    let mut lines = vec![JournalLineInput::debit(ACC_DIRECT_LABOUR, None, total_settlement)];
    if input.amount_paise > 0 {
        lines.push(JournalLineInput::credit(cash_acc, None, input.amount_paise));
    }
    if input.advance_deducted_paise > 0 {
        lines.push(JournalLineInput::credit(ACC_STAFF_ADVANCE, None, input.advance_deducted_paise));
    }
    post_journal_entry_in_tx(
        &tx,
        PostJournalInput {
            entry_date: payment_date.clone(),
            entry_date_epoch_ms: pay_epoch,
            source_type: "LABOUR_PAYMENT".to_string(),
            source_id: Some(id.clone()),
            narration: format!("Salary payment ({}) — {}", month, staff_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_lpay_{}", id)),
            lines,
        },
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
        net_paid_paise: input.amount_paise,
        payment_method: pm,
        payment_date,
        notes,
        created_at: now,
    })
}

pub fn list_labour_payments(
    conn: &Connection,
    labour_id: Option<&str>,
    month: Option<&str>,
) -> AppResult<Vec<LabourPaymentRecord>> {
    let mut clauses = vec!["lp.is_reversed = 0".to_string()];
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
    let mut stmt = conn.prepare(&format!(
        "SELECT lp.id, lp.labour_id, ls.name, lp.month, lp.base_earned_paise, lp.overtime_paise,
                lp.bonus_paise, lp.deduction_paise, lp.advance_deducted_paise, lp.net_paid_paise,
                lp.payment_method, lp.payment_date, lp.notes, lp.created_at
         FROM labour_payments lp
         JOIN labour_staff ls ON ls.id = lp.labour_id
         WHERE {}
         ORDER BY lp.payment_date_epoch_ms DESC, lp.created_at DESC",
        clauses.join(" AND ")
    ))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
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
                net_paid_paise: r.get(9)?,
                payment_method: r.get(10)?,
                payment_date: r.get(11)?,
                notes: r.get(12)?,
                created_at: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn list_labour_advance_entries(
    conn: &Connection,
    labour_id: Option<&str>,
) -> AppResult<Vec<LabourAdvanceEntryRecord>> {
    let mut clauses = vec!["a.is_reversed = 0".to_string()];
    let mut binds: Vec<SqlValue> = Vec::new();
    if let Some(lid) = labour_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("a.staff_id = ?{}", binds.len() + 1));
        binds.push(SqlValue::Text(lid.to_string()));
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT a.id, a.staff_id, ls.name, a.entry_date, a.year_month, a.amount_paise, a.payment_method, a.notes, a.created_at
         FROM labour_advance_entries a
         JOIN labour_staff ls ON ls.id = a.staff_id
         WHERE {}
         ORDER BY a.entry_date_epoch_ms DESC, a.created_at DESC",
        clauses.join(" AND ")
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
                created_at: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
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

    let today = Utc::now().with_timezone(&Kolkata).date_naive();
    let mut months = Vec::with_capacity(3);
    for back in 0..3 {
        let total_m = today.year() * 12 + (today.month() as i32 - 1) - back;
        let y = total_m.div_euclid(12);
        let m = (total_m.rem_euclid(12) + 1) as u32;
        let ym = format!("{:04}-{:02}", y, m);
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
            if back == 0 || paid > 0 || p_days > 0 { salary_paise } else { 0 }
        } else if wage_type == "MONTHLY" {
            m_base
        } else {
            att_earned
        };
        let total_earned = (base_earned + att_ot + pay_ot + bonus - ded).max(0);
        let due = (total_earned - paid - adv_ded).max(0);
        let status = if due > 0 { "DUE" } else if total_earned == 0 && paid == 0 { "NO_ACTIVITY" } else { "PAID" };
        let _ = NaiveDate::from_ymd_opt(y, m, 1);
        months.push(LabourMonthSummary {
            month: ym,
            year: y,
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
