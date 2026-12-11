//! Hisab Expenses service — customizable categories, paid/unpaid status, and atomic GL posting.

use crate::error::{AppError, AppResult};
use crate::models::{
    CreateExpenseCategoryInput, CreateExpenseInput, ExpenseCategoryRecord, ExpenseFilter,
    ExpenseListResponse, ExpenseRecord,
};
use crate::services::accounting::{
    cash_or_bank_account, opex_account_for_category, post_journal_entry_in_tx,
    reverse_journal_by_source_in_tx, JournalLineInput, PostJournalInput, ACC_EXPENSES_PAYABLE,
};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use uuid::Uuid;

const DEFAULT_CATEGORIES: &[(&str, &str, &str)] = &[
    ("cat_transport", "Transport", "acc_opex_transport"),
    ("cat_electricity", "Electricity", "acc_opex_electricity"),
    ("cat_rent", "Rent", "acc_opex_rent"),
    ("cat_office", "Office Expenses", "acc_opex_office"),
    ("cat_maintenance", "Maintenance", "acc_opex_maintenance"),
    ("cat_fuel", "Fuel", "acc_opex_fuel"),
    ("cat_telecom", "Telephone & Internet", "acc_opex_telecom"),
    ("cat_misc", "Miscellaneous Expenses", "acc_opex_other"),
];

pub fn seed_default_expense_categories_in_tx(conn: &Connection) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    for (id, name, gl_acc) in DEFAULT_CATEGORIES {
        conn.execute(
            "INSERT OR IGNORE INTO expense_categories (id, name, name_lower, gl_account_id, is_system, is_active, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, 1, ?5)",
            params![id, name, name.to_lowercase(), gl_acc, now],
        )?;
    }
    Ok(())
}

pub fn list_expense_categories(conn: &Connection) -> AppResult<Vec<ExpenseCategoryRecord>> {
    seed_default_expense_categories_in_tx(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, gl_account_id, is_system, is_active
         FROM expense_categories
         WHERE is_active = 1
         ORDER BY is_system DESC, name_lower ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ExpenseCategoryRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                gl_account_id: r.get(2)?,
                is_system: r.get::<_, i64>(3)? != 0,
                is_active: r.get::<_, i64>(4)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create_expense_category(
    conn: &mut Connection,
    input: CreateExpenseCategoryInput,
) -> AppResult<ExpenseCategoryRecord> {
    seed_default_expense_categories_in_tx(conn)?;
    let name: String = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 80 {
        return Err(AppError::Validation(
            "Category name must be 1-80 characters".into(),
        ));
    }
    let lower = name.to_lowercase();
    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM expense_categories WHERE name_lower = ?1",
            [&lower],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        conn.execute(
            "UPDATE expense_categories SET is_active = 1 WHERE id = ?1",
            [&existing_id],
        )?;
        return Ok(ExpenseCategoryRecord {
            id: existing_id,
            name,
            gl_account_id: opex_account_for_category(&lower).to_string(),
            is_system: false,
            is_active: true,
        });
    }
    let id = format!("cat_{}", Uuid::new_v4().simple());
    let gl_acc = opex_account_for_category(&lower).to_string();
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO expense_categories (id, name, name_lower, gl_account_id, is_system, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, 0, 1, ?5)",
        params![id, name, lower, gl_acc, now],
    )?;
    Ok(ExpenseCategoryRecord {
        id,
        name,
        gl_account_id: gl_acc,
        is_system: false,
        is_active: true,
    })
}

pub fn create_expense(conn: &mut Connection, input: CreateExpenseInput) -> AppResult<ExpenseRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = create_expense_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_expense_in_tx(tx: &Connection, input: CreateExpenseInput) -> AppResult<ExpenseRecord> {
    seed_default_expense_categories_in_tx(tx)?;
    if let Some(ref key) = input.idempotency_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            if let Some(existing_id) = tx
                .query_row(
                    "SELECT id FROM expenses WHERE idempotency_key = ?1",
                    [trimmed],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                return get_expense_by_id(tx, &existing_id);
            }
        }
    }

    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Expense amount must be greater than zero".into(),
        ));
    }
    let description = input.description.trim().to_string();
    if description.is_empty() || description.len() > 240 {
        return Err(AppError::Validation(
            "Expense description is required (max 240 chars)".into(),
        ));
    }
    let cat_input = input.category.trim();
    if cat_input.is_empty() {
        return Err(AppError::Validation("Expense category is required".into()));
    }
    let cat_row: Option<(String, String, String)> = tx
        .query_row(
            "SELECT id, name, gl_account_id FROM expense_categories WHERE name_lower = ?1 AND is_active = 1",
            [cat_input.to_lowercase()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (category_id, category_name, op_acc) = match cat_row {
        Some((cid, cname, gacc)) => (Some(cid), cname, gacc),
        None => {
            let cid = format!("cat_{}", Uuid::new_v4().simple());
            let gacc = opex_account_for_category(cat_input).to_string();
            tx.execute(
                "INSERT INTO expense_categories (id, name, name_lower, gl_account_id, is_system, is_active, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 1, ?5)",
                params![cid, cat_input, cat_input.to_lowercase(), gacc, Utc::now().to_rfc3339()],
            )?;
            (Some(cid), cat_input.to_string(), gacc)
        }
    };

    let payment_method = match input.payment_method.trim().to_lowercase().as_str() {
        "cash" | "upi" | "bank" | "cheque" | "other" => input.payment_method.trim().to_lowercase(),
        "" => "cash".to_string(),
        other => {
            return Err(AppError::Validation(format!(
                "Invalid payment method '{}'. Expected cash, bank, upi, cheque, or other.",
                other
            )));
        }
    };

    if let Some(ref att_id) = input.receipt_attachment_id {
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            [att_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
        tx.execute(
            "UPDATE attachments SET status = 'COMMITTED' WHERE id = ?1",
            [att_id],
        )?;
    }

    let (expense_date, expense_date_epoch_ms) = parse_tx_date(input.expense_date.as_deref())?;
    crate::services::ensure_date_not_in_closed_period(tx, &expense_date)?;
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let vendor_name = input.vendor_name.unwrap_or_default().trim().to_string();
    let notes = input.notes.unwrap_or_default().trim().to_string();
    let paid_date = if input.is_paid {
        Some(expense_date.clone())
    } else {
        None
    };

    tx.execute(
        "INSERT INTO expenses (
            id, expense_date, expense_date_epoch_ms, category_id, category, description,
            amount_paise, payment_method, is_paid, paid_date, vendor_name,
            receipt_attachment_id, notes, is_reversed, reversal_of_id, idempotency_key,
            created_at, updated_at
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,0,NULL,?14,?15,?15)",
        params![
            id,
            expense_date,
            expense_date_epoch_ms,
            category_id,
            category_name,
            description,
            input.amount_paise,
            payment_method,
            i64::from(input.is_paid),
            paid_date,
            vendor_name,
            input.receipt_attachment_id,
            notes,
            input.idempotency_key.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            now
        ],
    )?;

    let credit_acc = if input.is_paid {
        cash_or_bank_account(Some(&payment_method))
    } else {
        ACC_EXPENSES_PAYABLE
    };
    post_journal_entry_in_tx(
        tx,
        PostJournalInput {
            entry_date: expense_date.clone(),
            entry_date_epoch_ms: expense_date_epoch_ms,
            source_type: "EXPENSE".to_string(),
            source_id: Some(id.clone()),
            narration: format!("{} — {}", category_name, description),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_exp_{}", id)),
            lines: vec![
                JournalLineInput::debit(op_acc, None, input.amount_paise),
                JournalLineInput::credit(credit_acc, None, input.amount_paise),
            ],
        },
    )?;

    get_expense_by_id(tx, &id)
}

pub fn mark_expense_paid(
    conn: &mut Connection,
    expense_id: &str,
    payment_method: Option<&str>,
    paid_date: Option<&str>,
) -> AppResult<ExpenseRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = get_expense_by_id(&tx, expense_id)?;
    if rec.is_reversed {
        return Err(AppError::Conflict("Cannot mark a reversed expense as paid".into()));
    }
    if rec.is_paid {
        return Ok(rec);
    }
    let method = match payment_method.unwrap_or(&rec.payment_method).trim().to_lowercase().as_str() {
        "cash" | "upi" | "bank" | "cheque" | "other" => payment_method.unwrap_or(&rec.payment_method).trim().to_lowercase(),
        _ => "cash".to_string(),
    };
    let (p_date, p_epoch) = parse_tx_date(paid_date)?;
    crate::services::ensure_date_not_in_closed_period(&tx, &p_date)?;
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE expenses SET is_paid = 1, paid_date = ?1, payment_method = ?2, updated_at = ?3 WHERE id = ?4",
        params![p_date, method, now, expense_id],
    )?;
    // Settle payable without double-counting the P&L expense!
    let cash_acc = cash_or_bank_account(Some(&method));
    post_journal_entry_in_tx(
        &tx,
        PostJournalInput {
            entry_date: p_date,
            entry_date_epoch_ms: p_epoch,
            source_type: "EXPENSE_SETTLE".to_string(),
            source_id: Some(expense_id.to_string()),
            narration: format!("Paid expense: {}", rec.description),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_exp_settle_{}", expense_id)),
            lines: vec![
                JournalLineInput::debit(ACC_EXPENSES_PAYABLE, None, rec.amount_paise),
                JournalLineInput::credit(cash_acc, None, rec.amount_paise),
            ],
        },
    )?;
    let updated = get_expense_by_id(&tx, expense_id)?;
    tx.commit()?;
    Ok(updated)
}

pub fn reverse_expense(conn: &mut Connection, expense_id: &str, reason: &str) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = get_expense_by_id(&tx, expense_id)?;
    if rec.is_reversed {
        return Err(AppError::Conflict("Expense is already reversed".into()));
    }
    let (rev_date, rev_epoch) = parse_tx_date(None)?;
    crate::services::ensure_date_not_in_closed_period(&tx, &rev_date)?;
    crate::services::ensure_date_not_in_closed_period(&tx, &rec.expense_date)?;
    if let Some(pd) = rec.paid_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        crate::services::ensure_date_not_in_closed_period(&tx, pd)?;
    }
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE expenses SET is_reversed = 1, updated_at = ?1 WHERE id = ?2",
        params![now, expense_id],
    )?;
    reverse_journal_by_source_in_tx(&tx, "EXPENSE", expense_id, &rev_date, rev_epoch, reason)?;
    reverse_journal_by_source_in_tx(&tx, "EXPENSE_SETTLE", expense_id, &rev_date, rev_epoch, reason)?;
    tx.commit()?;
    Ok(())
}

pub fn get_expense_by_id(conn: &Connection, id: &str) -> AppResult<ExpenseRecord> {
    conn.query_row(
        "SELECT id, expense_date, expense_date_epoch_ms, category_id, category, description,
                amount_paise, payment_method, is_paid, paid_date, vendor_name,
                receipt_attachment_id, notes, is_reversed, created_at, updated_at
         FROM expenses WHERE id = ?1",
        [id],
        |r| {
            Ok(ExpenseRecord {
                id: r.get(0)?,
                expense_date: r.get(1)?,
                expense_date_epoch_ms: r.get(2)?,
                category_id: r.get(3)?,
                category: r.get(4)?,
                description: r.get(5)?,
                amount_paise: r.get(6)?,
                payment_method: r.get(7)?,
                is_paid: r.get::<_, i64>(8)? != 0,
                paid_date: r.get(9)?,
                vendor_name: r.get(10)?,
                receipt_attachment_id: r.get(11)?,
                notes: r.get(12)?,
                is_reversed: r.get::<_, i64>(13)? != 0,
                created_at: r.get(14)?,
                updated_at: r.get(15)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound("Expense not found".into()))
}

pub fn list_expenses(conn: &Connection, filter: &ExpenseFilter) -> AppResult<ExpenseListResponse> {
    query_expenses(conn, filter, false)
}

pub(crate) fn expenses_for_export(
    conn: &Connection,
    filter: &ExpenseFilter,
) -> AppResult<ExpenseListResponse> {
    query_expenses(conn, filter, true)
}

fn query_expenses(
    conn: &Connection,
    filter: &ExpenseFilter,
    all_matches: bool,
) -> AppResult<ExpenseListResponse> {
    let mut clauses = vec!["is_reversed = 0".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();

    if let Some(ref s) = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let ms = ist_start_of_day_epoch_ms(s)?;
        clauses.push(format!("expense_date_epoch_ms >= ?{}", bind_vals.len() + 1));
        bind_vals.push(SqlValue::Integer(ms));
    }
    if let Some(ref e) = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let ms = ist_end_exclusive_epoch_ms(e)?;
        clauses.push(format!("expense_date_epoch_ms < ?{}", bind_vals.len() + 1));
        bind_vals.push(SqlValue::Integer(ms));
    }
    if let Some(ref cat) = filter.category.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        if !cat.eq_ignore_ascii_case("ALL") {
            clauses.push(format!("LOWER(category) = LOWER(?{})", bind_vals.len() + 1));
            bind_vals.push(SqlValue::Text(cat.to_string()));
        }
    }
    if let Some(ref pm) = filter.payment_method.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        if !pm.eq_ignore_ascii_case("ALL") {
            clauses.push(format!("LOWER(payment_method) = LOWER(?{})", bind_vals.len() + 1));
            bind_vals.push(SqlValue::Text(pm.to_string()));
        }
    }
    if let Some(paid) = filter.is_paid {
        clauses.push(format!("is_paid = {}", if paid { 1 } else { 0 }));
    }
    if let Some(ref q) = filter.search.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let idx = bind_vals.len() + 1;
        clauses.push(format!(
            "(LOWER(description) LIKE ?{idx} OR LOWER(vendor_name) LIKE ?{idx} OR LOWER(category) LIKE ?{idx} OR LOWER(notes) LIKE ?{idx})"
        ));
        bind_vals.push(SqlValue::Text(format!("%{}%", q.to_lowercase())));
    }

    let where_sql = format!("WHERE {}", clauses.join(" AND "));
    let (total_count, total_amount_paise, unpaid_amount_paise): (i64, i64, i64) =
        conn.query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(amount_paise), 0),
                        COALESCE(SUM(CASE WHEN is_paid = 0 THEN amount_paise ELSE 0 END), 0)
                 FROM expenses {where_sql}"
            ),
            rusqlite::params_from_iter(bind_vals.iter()),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    // Paid Out uses the settlement date (`COALESCE(NULLIF(TRIM(paid_date), ''), expense_date)`)
    // so active expenses and `historical_expense_daily_summaries` remain consistent with Cash Flow.
    let paid_amount_paise: i64 = if filter.is_paid == Some(false) {
        0
    } else {
        let mut paid_clauses = vec!["is_reversed = 0".to_string(), "is_paid = 1".to_string()];
        let mut paid_binds: Vec<SqlValue> = Vec::new();
        if let Some(ref s) = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            let _ = ist_start_of_day_epoch_ms(s)?;
            paid_clauses.push(format!(
                "COALESCE(NULLIF(TRIM(paid_date), ''), expense_date) >= ?{}",
                paid_binds.len() + 1
            ));
            paid_binds.push(SqlValue::Text(s.to_string()));
        }
        if let Some(ref e) = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            let _ = ist_end_exclusive_epoch_ms(e)?;
            paid_clauses.push(format!(
                "COALESCE(NULLIF(TRIM(paid_date), ''), expense_date) <= ?{}",
                paid_binds.len() + 1
            ));
            paid_binds.push(SqlValue::Text(e.to_string()));
        }
        if let Some(ref cat) = filter.category.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            if !cat.eq_ignore_ascii_case("ALL") {
                paid_clauses.push(format!("LOWER(category) = LOWER(?{})", paid_binds.len() + 1));
                paid_binds.push(SqlValue::Text(cat.to_string()));
            }
        }
        if let Some(ref pm) = filter.payment_method.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            if !pm.eq_ignore_ascii_case("ALL") {
                paid_clauses.push(format!("LOWER(payment_method) = LOWER(?{})", paid_binds.len() + 1));
                paid_binds.push(SqlValue::Text(pm.to_string()));
            }
        }
        if let Some(ref q) = filter.search.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            let idx = paid_binds.len() + 1;
            paid_clauses.push(format!(
                "(LOWER(description) LIKE ?{idx} OR LOWER(vendor_name) LIKE ?{idx} OR LOWER(category) LIKE ?{idx} OR LOWER(notes) LIKE ?{idx})"
            ));
            paid_binds.push(SqlValue::Text(format!("%{}%", q.to_lowercase())));
        }
        conn.query_row(
            &format!(
                "SELECT COALESCE(SUM(amount_paise), 0) FROM expenses WHERE {}",
                paid_clauses.join(" AND ")
            ),
            rusqlite::params_from_iter(paid_binds.iter()),
            |r| r.get(0),
        )?
    };

    let (limit, offset) = if all_matches {
        (-1, 0)
    } else {
        let page = filter.page.unwrap_or(1).max(1);
        let limit = filter.limit.unwrap_or(50).clamp(1, 200);
        (limit, crate::services::calc_page_offset(page, limit)?)
    };
    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let mut stmt = conn.prepare(&format!(
        "SELECT id, expense_date, expense_date_epoch_ms, category_id, category, description,
                amount_paise, payment_method, is_paid, paid_date, vendor_name,
                receipt_attachment_id, notes, is_reversed, created_at, updated_at
         FROM expenses
         {where_sql}
         ORDER BY expense_date_epoch_ms DESC, created_at DESC, id DESC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    ))?;
    let expenses = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok(ExpenseRecord {
                id: r.get(0)?,
                expense_date: r.get(1)?,
                expense_date_epoch_ms: r.get(2)?,
                category_id: r.get(3)?,
                category: r.get(4)?,
                description: r.get(5)?,
                amount_paise: r.get(6)?,
                payment_method: r.get(7)?,
                is_paid: r.get::<_, i64>(8)? != 0,
                paid_date: r.get(9)?,
                vendor_name: r.get(10)?,
                receipt_attachment_id: r.get(11)?,
                notes: r.get(12)?,
                is_reversed: r.get::<_, i64>(13)? != 0,
                created_at: r.get(14)?,
                updated_at: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut hist_clauses = vec!["1=1".to_string()];
    let mut hist_binds: Vec<SqlValue> = Vec::new();
    let has_unpaid_only = filter.is_paid == Some(false);
    let has_pm_filter = filter
        .payment_method
        .as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("ALL"));
    let has_search = filter
        .search
        .as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty());

    let (historical_count, historical_total_amount_paise, historical_paid_amount_paise): (i64, i64, i64) =
        if has_pm_filter || has_search || has_unpaid_only {
            (0, 0, 0)
        } else {
            if let Some(ref s) = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                let ms = ist_start_of_day_epoch_ms(s)?;
                hist_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_binds.len() + 1));
                hist_binds.push(SqlValue::Integer(ms));
            }
            if let Some(ref e) = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                let ms = ist_end_exclusive_epoch_ms(e)?;
                hist_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_binds.len() + 1));
                hist_binds.push(SqlValue::Integer(ms));
            }
            if let Some(ref cat) = filter.category.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                if !cat.eq_ignore_ascii_case("ALL") {
                    hist_clauses.push(format!("LOWER(category) = LOWER(?{})", hist_binds.len() + 1));
                    hist_binds.push(SqlValue::Text(cat.to_string()));
                }
            }
            conn.query_row(
                &format!(
                    "SELECT COALESCE(SUM(expense_count), 0),
                            COALESCE(SUM(total_amount_paise), 0),
                            COALESCE(SUM(paid_amount_paise), 0)
                     FROM historical_expense_daily_summaries
                     WHERE {}",
                    hist_clauses.join(" AND ")
                ),
                rusqlite::params_from_iter(hist_binds.iter()),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?
        };

    Ok(ExpenseListResponse {
        expenses,
        total_count,
        total_amount_paise,
        paid_amount_paise,
        unpaid_amount_paise,
        historical_count,
        historical_total_amount_paise,
        historical_paid_amount_paise,
    })
}
