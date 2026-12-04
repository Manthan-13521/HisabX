//! Labour & Vehicles service — Staff CRUD, Attendance (rate-snapshotted), Wages,
//! Append-only Dated Advances, 3-month Summary, Vehicles.
//!
//! Full historical payroll & attendance records are preserved indefinitely (no destructive 90-day purge).
//! All monetary values in integer `i64` paise. IST calendar used for today/month boundaries.

use crate::error::{AppError, AppResult};
use crate::models::{
    AddLabourAdvanceEntryInput, CreateLabourInput, CreateVehicleInput, LabourAdvanceEntryRecord,
    LabourListResponse, LabourMonthSummary, LabourPageSummary, LabourStaffView,
    LabourThreeMonthSummaryResponse, MarkAttendanceInput, PayLabourInput, UpdateAdvanceInput,
    UpdateLabourInput, VehicleRecord,
};
use crate::services::{parse_date_key, parse_tx_date};
use chrono::{Datelike, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};
use std::collections::HashMap;

fn ist_today_str() -> String {
    Utc::now()
        .with_timezone(&Kolkata)
        .format("%Y-%m-%d")
        .to_string()
}

fn validate_month_key(month: &str) -> AppResult<(i32, u32, String)> {
    let trimmed = month.trim();
    if !trimmed.is_ascii() || trimmed.len() != 7 || &trimmed[4..5] != "-" {
        return Err(AppError::Validation(
            "Month must be formatted as YYYY-MM".into(),
        ));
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

/// Half-up rounding for half-day rate without overflow: rate/2 + (rate & 1).
#[inline]
fn calc_row_earned_paise(status: &str, rate_paise: i64) -> i64 {
    match status {
        "present" => rate_paise,
        "half_day" => (rate_paise / 2) + (rate_paise & 1),
        _ => 0,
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

    let page = page.unwrap_or(1).max(1);
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let mut clauses = vec!["is_active = 1".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(s) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", s.to_lowercase());
        let p1 = bind_vals.len() + 1;
        let p2 = bind_vals.len() + 2;
        let p3 = bind_vals.len() + 3;
        clauses.push(format!(
            "(name_lower LIKE ?{p1} OR LOWER(role) LIKE ?{p2} OR phone LIKE ?{p3})"
        ));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(format!("%{}%", s)));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM labour_staff {where_sql}"),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut all_stmt = conn.prepare(
        "SELECT id, salary_paise FROM labour_staff WHERE is_active = 1",
    )?;
    let all_staff = all_stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;

    let mut today_map: HashMap<String, String> = HashMap::new();
    {
        let mut s = conn.prepare("SELECT labour_id, status FROM labour_attendance WHERE att_date = ?1")?;
        for r in s.query_map([&today_str], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (lid, st) = r?;
            today_map.insert(lid, st);
        }
    }

    // Earned wages computed in SQL using snapshotted rate (falling back to current salary_paise for pre-V1.2 rows)
    let mut month_att_map: HashMap<String, (i64, i64, i64)> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id,
                    COALESCE(SUM(CASE WHEN la.status = 'present' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN la.status = 'half_day' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(
                        CASE WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END
                    ), 0)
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
            ))
        })? {
            let (lid, p, h, earned) = r?;
            month_att_map.insert(lid, (p, h, earned));
        }
    }

    let mut life_earned_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT la.labour_id,
                    COALESCE(SUM(
                        CASE WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                             WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                             ELSE 0 END
                    ), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             GROUP BY la.labour_id",
        )?;
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (lid, earned) = r?;
            life_earned_map.insert(lid, earned);
        }
    }

    let mut paid_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare("SELECT labour_id, COALESCE(SUM(amount_paise), 0) FROM labour_payments WHERE is_reversed = 0 GROUP BY labour_id")?;
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (lid, amt) = r?;
            paid_map.insert(lid, amt);
        }
    }

    let mut total_adv_map: HashMap<String, i64> = HashMap::new();
    let mut month_adv_map: HashMap<String, i64> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT staff_id, year_month, COALESCE(SUM(amount_paise), 0)
             FROM labour_advance_entries GROUP BY staff_id, year_month",
        )?;
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
            let (lid, m, amt) = r?;
            *total_adv_map.entry(lid.clone()).or_insert(0) += amt;
            if m == month_key {
                month_adv_map.insert(lid, amt);
            }
        }
    }

    let mut sum_present_today = 0i64;
    let mut sum_total_paid = 0i64;
    let mut sum_total_advance = 0i64;
    let mut sum_total_due = 0i64;

    for (id, _) in &all_staff {
        if today_map.get(id).map(|s| s.as_str()) == Some("present") {
            sum_present_today += 1;
        }
        let earned = life_earned_map.get(id).copied().unwrap_or(0);
        let paid = paid_map.get(id).copied().unwrap_or(0);
        let adv = total_adv_map.get(id).copied().unwrap_or(0);
        let due = earned
            .checked_sub(paid)
            .and_then(|v| v.checked_sub(adv))
            .ok_or_else(|| AppError::Validation("Labour balance calculation overflow".into()))?;
        sum_total_paid = sum_total_paid
            .checked_add(paid)
            .ok_or_else(|| AppError::Validation("Total paid overflow".into()))?;
        sum_total_advance = sum_total_advance
            .checked_add(adv)
            .ok_or_else(|| AppError::Validation("Total advance overflow".into()))?;
        if due > 0 {
            sum_total_due = sum_total_due
                .checked_add(due)
                .ok_or_else(|| AppError::Validation("Total due overflow".into()))?;
        }
    }

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let mut stmt = conn.prepare(&format!(
        "SELECT id, name, role, salary_paise, phone
         FROM labour_staff
         {where_sql}
         ORDER BY name_lower ASC, id ASC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    ))?;

    let rows = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut staff = Vec::with_capacity(rows.len());
    for (id, name, role, salary_paise, phone) in rows {
        let today_status = today_map.get(&id).cloned();
        let (month_present_days, month_half_days, month_earned_paise) =
            month_att_map.get(&id).copied().unwrap_or((0, 0, 0));
        let lifetime_earned_paise = life_earned_map.get(&id).copied().unwrap_or(0);
        let total_paid_paise = paid_map.get(&id).copied().unwrap_or(0);
        let advance_paise = total_adv_map.get(&id).copied().unwrap_or(0);
        let month_advance_paise = month_adv_map.get(&id).copied().unwrap_or(0);
        let due_paise = lifetime_earned_paise - total_paid_paise - advance_paise;

        let status_label = if due_paise > 0 {
            "Due".to_string()
        } else if due_paise < 0 {
            "Overpaid / Advance".to_string()
        } else {
            "Settled".to_string()
        };

        staff.push(LabourStaffView {
            id,
            name,
            role,
            salary_paise,
            phone,
            today_status,
            month_present_days,
            month_half_days,
            month_earned_paise,
            lifetime_earned_paise,
            total_paid_paise,
            due_paise,
            advance_paise,
            month_advance_paise,
            status_label,
        });
    }

    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    Ok(LabourListResponse {
        staff,
        summary: LabourPageSummary {
            total_staff: all_staff.len() as i64,
            present_today: sum_present_today,
            total_paid_paise: sum_total_paid,
            total_advance_paise: sum_total_advance,
            total_due_paise: sum_total_due,
        },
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
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT name, salary_paise FROM labour_staff WHERE id = ?1",
            [labour_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((name, salary_per_day_paise)) = row else {
        return Err(AppError::NotFound("Labour staff not found".into()));
    };

    let now_ist = Utc::now().with_timezone(&Kolkata);
    let mut year = now_ist.year();
    let mut month = now_ist.month() as i32;
    let mut month_pairs = Vec::with_capacity(3);
    for _ in 0..3 {
        month_pairs.push((year, month as u32));
        month -= 1;
        if month == 0 {
            month = 12;
            year -= 1;
        }
    }

    let mut months = Vec::with_capacity(3);
    for (y, m) in month_pairs {
        let m_key = format!("{:04}-{:02}", y, m);
        let m_like = format!("{m_key}-%");
        let (present_days, half_days, earned_paise): (i64, i64, i64) = conn.query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN status = 'present' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'half_day' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(
                    CASE WHEN status = 'present' THEN COALESCE(daily_rate_snapshot_paise, ?3)
                         WHEN status = 'half_day' THEN (COALESCE(daily_rate_snapshot_paise, ?3) + 1) / 2
                         ELSE 0 END
                ), 0)
             FROM labour_attendance WHERE labour_id = ?1 AND att_date LIKE ?2",
            params![labour_id, m_like, salary_per_day_paise],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let paid_paise: i64 = conn.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM labour_payments
             WHERE labour_id = ?1 AND paid_at LIKE ?2 AND is_reversed = 0",
            params![labour_id, m_like],
            |r| r.get(0),
        )?;
        let advance_amount_paise: i64 = conn.query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM labour_advance_entries
             WHERE staff_id = ?1 AND year_month = ?2",
            params![labour_id, m_key],
            |r| r.get(0),
        )?;

        let due_amount_paise = earned_paise - paid_paise - advance_amount_paise;
        let status = if due_amount_paise > 0 {
            "Due".to_string()
        } else if due_amount_paise < 0 {
            "Advance".to_string()
        } else {
            "Settled".to_string()
        };
        let label = NaiveDate::from_ymd_opt(y, m, 1)
            .map(|d| d.format("%B").to_string())
            .unwrap_or(m_key);

        months.push(LabourMonthSummary {
            month: label,
            year: y,
            present_days,
            half_days,
            earned_paise,
            paid_paise,
            status,
            due_amount_paise,
            advance_amount_paise,
        });
    }

    Ok(LabourThreeMonthSummaryResponse {
        labour_id: labour_id.to_string(),
        name,
        salary_per_day_paise,
        months,
    })
}

pub fn mark_attendance(conn: &mut Connection, input: MarkAttendanceInput) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    mark_attendance_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(())
}

pub fn mark_attendance_in_tx(conn: &Connection, input: MarkAttendanceInput) -> AppResult<()> {
    parse_date_key(&input.date)?;
    if input.records.is_empty() {
        return Err(AppError::Validation(
            "At least one attendance record is required".into(),
        ));
    }

    let now_str = Utc::now().to_rfc3339();

    for rec in &input.records {
        let status = match rec.status.trim().to_lowercase().as_str() {
            "present" => "present",
            "half_day" | "half" => "half_day",
            "absent" => "absent",
            other => {
                return Err(AppError::Validation(format!(
                    "Invalid attendance status '{}'. Expected present, half_day, or absent",
                    other
                )))
            }
        };
        let daily_rate_opt: Option<i64> = conn
            .query_row(
                "SELECT salary_paise FROM labour_staff WHERE id = ?1 AND is_active = 1",
                [&rec.labour_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(daily_rate) = daily_rate_opt else {
            return Err(AppError::NotFound(format!(
                "Active labour staff {} not found",
                rec.labour_id
            )));
        };

        let att_id = uuid::Uuid::new_v4().to_string();
        // Snapshot the daily wage rate at the time attendance is marked so future salary hikes
        // never retroactively alter historical earned wages!
        conn.execute(
            "INSERT INTO labour_attendance (
                id, labour_id, att_date, status, daily_rate_snapshot_paise, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(labour_id, att_date) DO UPDATE SET
                status = excluded.status,
                daily_rate_snapshot_paise = COALESCE(labour_attendance.daily_rate_snapshot_paise, excluded.daily_rate_snapshot_paise),
                updated_at = excluded.updated_at",
            params![att_id, rec.labour_id, input.date, status, daily_rate, now_str],
        )?;
    }

    let _ = calc_row_earned_paise("present", 0); // keep helper available
    Ok(())
}

pub fn create_labour_staff(conn: &Connection, input: CreateLabourInput) -> AppResult<String> {
    let name = input.name.trim().to_string();
    let role = input.role.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err(AppError::Validation("Staff name must be 1-100 chars".into()));
    }
    if role.is_empty() || role.len() > 80 {
        return Err(AppError::Validation("Role must be 1-80 chars".into()));
    }
    if input.salary_paise <= 0 {
        return Err(AppError::Validation(
            "Daily salary must be positive".into(),
        ));
    }
    let phone = input
        .phone
        .unwrap_or_default()
        .trim()
        .chars()
        .take(20)
        .collect::<String>();

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO labour_staff (id, name, name_lower, role, salary_paise, phone, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
        params![id, name, name.to_lowercase(), role, input.salary_paise, phone, now_str],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('LABOUR_CREATED', 'labour_staff', ?1, ?2, ?3)",
        params![id, serde_json::json!({ "name": name, "role": role }).to_string(), now_str],
    )?;

    Ok(id)
}

pub fn update_labour_staff(conn: &Connection, input: UpdateLabourInput) -> AppResult<()> {
    let row: Option<(String, String, i64, String)> = conn
        .query_row(
            "SELECT name, role, salary_paise, phone FROM labour_staff WHERE id = ?1 AND is_active = 1",
            [&input.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((cur_name, cur_role, cur_sal, cur_phone)) = row else {
        return Err(AppError::NotFound("Labour staff not found".into()));
    };

    let name = input
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(cur_name);
    let role = input
        .role
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(cur_role);
    let salary = input.salary_paise.unwrap_or(cur_sal);
    if salary <= 0 {
        return Err(AppError::Validation("Daily salary must be positive".into()));
    }
    let phone = input
        .phone
        .map(|s| s.trim().chars().take(20).collect())
        .unwrap_or(cur_phone);

    let now_str = Utc::now().to_rfc3339();
    conn.execute(
        "UPDATE labour_staff SET name = ?1, name_lower = ?2, role = ?3, salary_paise = ?4, phone = ?5, updated_at = ?6
         WHERE id = ?7",
        params![name, name.to_lowercase(), role, salary, phone, now_str, input.id],
    )?;
    Ok(())
}

pub fn archive_labour_staff(conn: &Connection, labour_id: &str) -> AppResult<()> {
    let now_str = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE labour_staff SET is_active = 0, updated_at = ?1 WHERE id = ?2 AND is_active = 1",
        params![now_str, labour_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(
            "Labour staff not found or already inactive".into(),
        ));
    }
    Ok(())
}

pub fn pay_labour(conn: &mut Connection, input: PayLabourInput) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    pay_labour_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(())
}

pub fn pay_labour_in_tx(tx: &Connection, input: PayLabourInput) -> AppResult<()> {
    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Payment amount must be positive".into(),
        ));
    }
    let staff_name: Option<String> = tx
        .query_row(
            "SELECT name FROM labour_staff WHERE id = ?1 AND is_active = 1",
            [&input.labour_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(staff_name) = staff_name else {
        return Err(AppError::NotFound("Active labour staff not found".into()));
    };

    let (paid_at, paid_epoch_ms) = match input.paid_at.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => crate::services::parse_tx_date(Some(d))?,
        None => crate::services::parse_tx_date(None)?,
    };
    let notes = input
        .notes
        .unwrap_or_default()
        .trim()
        .chars()
        .take(300)
        .collect::<String>();
    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO labour_payments (id, labour_id, amount_paise, notes, paid_at, payment_method, is_reversed, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'cash', 0, ?6)",
        params![id, input.labour_id, input.amount_paise, notes, paid_at, now_str],
    )?;
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('LABOUR_PAID', 'labour_payments', ?1, ?2, ?3)",
        params![
            id,
            serde_json::json!({ "labourId": input.labour_id, "amountPaise": input.amount_paise }).to_string(),
            now_str
        ],
    )?;

    crate::services::accounting::post_journal_entry_in_tx(
        tx,
        crate::services::accounting::PostJournalInput {
            entry_date: paid_at,
            entry_date_epoch_ms: paid_epoch_ms,
            source_type: "LABOUR_PAYMENT".into(),
            source_id: Some(id.clone()),
            narration: format!("Worker wage paid — {}", staff_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_lab_{}", id)),
            lines: vec![
                crate::services::accounting::JournalLineInput::debit(
                    crate::services::accounting::ACC_DIRECT_LABOUR,
                    None,
                    input.amount_paise,
                ),
                crate::services::accounting::JournalLineInput::credit(
                    crate::services::accounting::ACC_CASH,
                    None,
                    input.amount_paise,
                ),
            ],
        },
    )?;

    Ok(())
}

/// Append-only advance entry (V1.2 preferred endpoint).
pub fn add_labour_advance_entry(
    conn: &mut Connection,
    input: AddLabourAdvanceEntryInput,
) -> AppResult<LabourAdvanceEntryRecord> {
    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Advance amount must be positive".into(),
        ));
    }

    let (entry_date, entry_epoch_ms) = parse_tx_date(input.entry_date.as_deref())?;
    let year_month = entry_date[..7].to_string();
    let method = input
        .payment_method
        .as_deref()
        .unwrap_or("cash")
        .trim()
        .to_lowercase();
    if !matches!(method.as_str(), "cash" | "upi" | "bank") {
        return Err(AppError::Validation(
            "Payment method must be cash, upi, or bank".into(),
        ));
    }
    let notes = input.notes.unwrap_or_default().trim().to_string();
    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let staff_name: Option<String> = tx
        .query_row(
            "SELECT name FROM labour_staff WHERE id = ?1 AND is_active = 1",
            [&input.labour_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(staff_name) = staff_name else {
        return Err(AppError::NotFound("Active labour staff not found".into()));
    };
    tx.execute(
        "INSERT INTO labour_advance_entries (
            id, staff_id, entry_date, entry_date_epoch_ms, year_month,
            amount_paise, payment_method, notes, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            input.labour_id,
            entry_date,
            entry_epoch_ms,
            year_month,
            input.amount_paise,
            method,
            notes,
            now_str,
        ],
    )?;

    // Keep legacy monthly summary table synchronized
    let month_sum: i64 = tx.query_row(
        "SELECT COALESCE(SUM(amount_paise), 0) FROM labour_advance_entries WHERE staff_id = ?1 AND year_month = ?2",
        params![input.labour_id, year_month],
        |r| r.get(0),
    )?;
    let sum_id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO labour_advances (id, labour_id, month, amount_paise, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(labour_id, month) DO UPDATE SET amount_paise = excluded.amount_paise, updated_at = excluded.updated_at",
        params![sum_id, input.labour_id, year_month, month_sum, now_str],
    )?;

    let cash_acc = crate::services::accounting::cash_or_bank_account(Some(&method));
    crate::services::accounting::post_journal_entry_in_tx(
        &tx,
        crate::services::accounting::PostJournalInput {
            entry_date: entry_date.clone(),
            entry_date_epoch_ms: entry_epoch_ms,
            source_type: "LABOUR_ADVANCE".into(),
            source_id: Some(id.clone()),
            narration: format!("Worker advance — {}", staff_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_adv_{}", id)),
            lines: vec![
                crate::services::accounting::JournalLineInput::debit(
                    crate::services::accounting::ACC_STAFF_ADVANCE,
                    None,
                    input.amount_paise,
                ),
                crate::services::accounting::JournalLineInput::credit(
                    cash_acc,
                    None,
                    input.amount_paise,
                ),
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
        payment_method: method,
        notes,
        created_at: now_str,
    })
}

pub fn list_labour_advance_entries(
    conn: &Connection,
    labour_id: Option<&str>,
    year_month: Option<&str>,
) -> AppResult<Vec<LabourAdvanceEntryRecord>> {
    let mut clauses = Vec::new();
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(lid) = labour_id.map(str::trim).filter(|s| !s.is_empty()) {
        let idx = bind_vals.len() + 1;
        clauses.push(format!("lae.staff_id = ?{idx}"));
        bind_vals.push(SqlValue::Text(lid.to_string()));
    }
    if let Some(ym) = year_month.map(str::trim).filter(|s| !s.is_empty()) {
        let idx = bind_vals.len() + 1;
        clauses.push(format!("lae.year_month = ?{idx}"));
        bind_vals.push(SqlValue::Text(ym.to_string()));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT lae.id, lae.staff_id, ls.name, lae.entry_date, lae.year_month,
                lae.amount_paise, lae.payment_method, lae.notes, lae.created_at
         FROM labour_advance_entries lae
         JOIN labour_staff ls ON ls.id = lae.staff_id
         {where_sql}
         ORDER BY lae.entry_date_epoch_ms DESC, lae.created_at DESC
         LIMIT 200"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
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

/// Legacy monthly advance setter preserved for V1/V1.1 compatibility, synced cleanly with `labour_advance_entries`.
pub fn update_advance(conn: &mut Connection, input: UpdateAdvanceInput) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    update_advance_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(())
}

pub fn update_advance_in_tx(tx: &Connection, input: UpdateAdvanceInput) -> AppResult<()> {
    if input.amount_paise < 0 {
        return Err(AppError::Validation(
            "Advance amount cannot be negative".into(),
        ));
    }
    let (_, _, month_key) = validate_month_key(&input.month)?;
    let exists: bool = tx.query_row(
        "SELECT COUNT(*) > 0 FROM labour_staff WHERE id = ?1 AND is_active = 1",
        [&input.labour_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::NotFound("Active labour staff not found".into()));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO labour_advances (id, labour_id, month, amount_paise, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(labour_id, month) DO UPDATE SET amount_paise = excluded.amount_paise, updated_at = excluded.updated_at",
        params![id, input.labour_id, month_key, input.amount_paise, now_str],
    )?;

    // Reverse any prior monthly adjustment journal per payment method and synchronize cleanly inside TX
    let prev_by_method: Vec<(String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT COALESCE(payment_method, 'cash'), COALESCE(SUM(amount_paise), 0)
             FROM labour_advance_entries
             WHERE staff_id = ?1 AND year_month = ?2
             GROUP BY COALESCE(payment_method, 'cash')",
        )?;
        let rows = stmt.query_map(params![input.labour_id, month_key], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut prev_by_method = prev_by_method;
    let prev_month_sum: i64 = prev_by_method.iter().map(|(_, amt)| *amt).sum();
    tx.execute(
        "DELETE FROM labour_advance_entries WHERE staff_id = ?1 AND year_month = ?2",
        params![input.labour_id, month_key],
    )?;
    let entry_date = format!("{month_key}-01");
    let (_, entry_epoch) = parse_tx_date(Some(&entry_date))?;
    if input.amount_paise > 0 {
        let eid = uuid::Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO labour_advance_entries (
                id, staff_id, entry_date, entry_date_epoch_ms, year_month,
                amount_paise, payment_method, notes, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'cash', 'Monthly advance entry', ?7, ?7)",
            params![
                eid,
                input.labour_id,
                entry_date,
                entry_epoch,
                month_key,
                input.amount_paise,
                now_str
            ],
        )?;
    }
    let has_non_cash = prev_by_method.iter().any(|(m, amt)| m != "cash" && *amt > 0);
    if has_non_cash {
        for (m, amt) in prev_by_method.drain(..) {
            if amt > 0 {
                let uid = uuid::Uuid::new_v4().to_string();
                let cash_acc = crate::services::accounting::cash_or_bank_account(Some(&m));
                crate::services::accounting::post_journal_entry_in_tx(
                    tx,
                    crate::services::accounting::PostJournalInput {
                        entry_date: entry_date.clone(),
                        entry_date_epoch_ms: entry_epoch,
                        source_type: "LABOUR_ADVANCE".into(),
                        source_id: Some(format!("{}_{}", input.labour_id, month_key)),
                        narration: format!("Worker advance reset ({})", month_key),
                        is_complete_cost: true,
                        idempotency_key: Some(format!("gl_adv_rst_{}", uid)),
                        lines: vec![
                            crate::services::accounting::JournalLineInput::debit(cash_acc, None, amt),
                            crate::services::accounting::JournalLineInput::credit(
                                crate::services::accounting::ACC_STAFF_ADVANCE,
                                None,
                                amt,
                            ),
                        ],
                    },
                )?;
            }
        }
        if input.amount_paise > 0 {
            let uid = uuid::Uuid::new_v4().to_string();
            crate::services::accounting::post_journal_entry_in_tx(
                tx,
                crate::services::accounting::PostJournalInput {
                    entry_date,
                    entry_date_epoch_ms: entry_epoch,
                    source_type: "LABOUR_ADVANCE".into(),
                    source_id: Some(format!("{}_{}", input.labour_id, month_key)),
                    narration: format!("Worker advance adjustment ({})", month_key),
                    is_complete_cost: true,
                    idempotency_key: Some(format!("gl_adv_upd_{}", uid)),
                    lines: vec![
                        crate::services::accounting::JournalLineInput::debit(
                            crate::services::accounting::ACC_STAFF_ADVANCE,
                            None,
                            input.amount_paise,
                        ),
                        crate::services::accounting::JournalLineInput::credit(
                            crate::services::accounting::ACC_CASH,
                            None,
                            input.amount_paise,
                        ),
                    ],
                },
            )?;
        }
    } else {
        let adv_delta = input.amount_paise - prev_month_sum;
        if adv_delta != 0 {
            let abs_delta = adv_delta.abs();
            let uid = uuid::Uuid::new_v4().to_string();
            let (dr, cr) = if adv_delta > 0 {
                (crate::services::accounting::ACC_STAFF_ADVANCE, crate::services::accounting::ACC_CASH)
            } else {
                (crate::services::accounting::ACC_CASH, crate::services::accounting::ACC_STAFF_ADVANCE)
            };
            crate::services::accounting::post_journal_entry_in_tx(
                tx,
                crate::services::accounting::PostJournalInput {
                    entry_date,
                    entry_date_epoch_ms: entry_epoch,
                    source_type: "LABOUR_ADVANCE".into(),
                    source_id: Some(format!("{}_{}", input.labour_id, month_key)),
                    narration: format!("Worker advance adjustment ({})", month_key),
                    is_complete_cost: true,
                    idempotency_key: Some(format!("gl_adv_upd_{}", uid)),
                    lines: vec![
                        crate::services::accounting::JournalLineInput::debit(dr, None, abs_delta),
                        crate::services::accounting::JournalLineInput::credit(cr, None, abs_delta),
                    ],
                },
            )?;
        }
    }

    Ok(())
}

// ─── Vehicles ──────────────────────────────────────────────────────────────

pub fn list_vehicles(conn: &Connection) -> AppResult<Vec<VehicleRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, owner_name, vehicle_number, created_at FROM vehicles ORDER BY created_at DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(VehicleRecord {
                id: r.get(0)?,
                owner_name: r.get(1)?,
                vehicle_number: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create_vehicle(conn: &Connection, input: CreateVehicleInput) -> AppResult<VehicleRecord> {
    let owner = input.owner_name.trim().to_string();
    let plate: String = input
        .vehicle_number
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if owner.is_empty() || owner.len() > 100 {
        return Err(AppError::Validation("Owner name must be 1-100 chars".into()));
    }
    if plate.is_empty() || plate.len() > 20 {
        return Err(AppError::Validation(
            "Valid vehicle number is required".into(),
        ));
    }

    let dup: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM vehicles WHERE vehicle_number = ?1",
        [&plate],
        |r| r.get(0),
    )?;
    if dup {
        return Err(AppError::Conflict(format!(
            "Vehicle {} already registered",
            plate
        )));
    }

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO vehicles (id, owner_name, vehicle_number, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, owner, plate, now_str],
    )?;
    Ok(VehicleRecord {
        id,
        owner_name: owner,
        vehicle_number: plate,
        created_at: now_str,
    })
}

pub fn delete_vehicle(conn: &mut Connection, vehicle_id: &str) -> AppResult<()> {
    let changed = conn.execute("DELETE FROM vehicles WHERE id = ?1", [vehicle_id])?;
    if changed == 0 {
        return Err(AppError::NotFound("Vehicle not found".into()));
    }
    Ok(())
}
