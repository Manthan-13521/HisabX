// ============================================================
// src-tauri/src/services/expenses.rs
// Expense management — V1.2
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::accounting::{
    cash_or_bank_account, opex_account_for_category, post_journal_entry_in_tx,
    reverse_journal_by_source_in_tx, JournalLineInput, PostJournalInput,
};
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateExpenseInput {
    pub expense_date: String,
    pub expense_date_epoch_ms: i64,
    pub category: String,
    pub description: String,
    pub amount_paise: i64,
    pub payment_method: String,
    pub vendor_name: String,
    pub receipt_attachment_id: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseRecord {
    pub id: String,
    pub expense_date: String,
    pub expense_date_epoch_ms: i64,
    pub category: String,
    pub description: String,
    pub amount_paise: i64,
    pub payment_method: String,
    pub vendor_name: String,
    pub receipt_attachment_id: Option<String>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseListResponse {
    pub expenses: Vec<ExpenseRecord>,
    pub total_count: i64,
    pub total_amount_paise: i64,
}

const VALID_EXPENSE_CATEGORIES: &[&str] = &[
    "RENT",
    "ELECTRICITY",
    "TRANSPORT",
    "MAINTENANCE",
    "WAGES",
    "PURCHASE_FREIGHT",
    "MARKETING",
    "BANK_CHARGES",
    "OTHER",
];

pub fn create_expense(conn: &mut Connection, input: CreateExpenseInput) -> AppResult<ExpenseRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = create_expense_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_expense_in_tx(tx: &Connection, input: CreateExpenseInput) -> AppResult<ExpenseRecord> {
    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Expense amount must be greater than zero.".into(),
        ));
    }

    let category = input.category.trim().to_uppercase();
    if !VALID_EXPENSE_CATEGORIES.contains(&category.as_str()) {
        return Err(AppError::Validation(format!(
            "Invalid expense category: {}",
            input.category
        )));
    }
    let payment_method = match input.payment_method.trim().to_lowercase().as_str() {
        "cash" => "cash".to_string(),
        "upi" => "upi".to_string(),
        "bank" => "bank".to_string(),
        other => {
            return Err(AppError::Validation(format!(
                "Invalid payment method '{}'. Expected cash, upi, or bank.",
                other
            )));
        }
    };

    let id = Uuid::new_v4().to_string();
    let now = chrono::Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO expenses (
            id, expense_date, expense_date_epoch_ms,
            category, description, amount_paise,
            payment_method, vendor_name,
            receipt_attachment_id, notes,
            is_reversed, created_at, updated_at
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,?11,?11)",
        params![
            id,
            input.expense_date,
            input.expense_date_epoch_ms,
            category,
            input.description,
            input.amount_paise,
            payment_method,
            input.vendor_name,
            input.receipt_attachment_id,
            input.notes,
            now,
        ],
    )?;

    let op_acc = opex_account_for_category(&category);
    let cash_acc = cash_or_bank_account(Some(&payment_method));
    post_journal_entry_in_tx(
        tx,
        PostJournalInput {
            entry_date: input.expense_date.clone(),
            entry_date_epoch_ms: input.expense_date_epoch_ms,
            source_type: "EXPENSE".to_string(),
            source_id: Some(id.clone()),
            narration: format!("{} — {}", category, input.description.trim()),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_exp_{}", id)),
            lines: vec![
                JournalLineInput::debit(op_acc, None, input.amount_paise),
                JournalLineInput::credit(cash_acc, None, input.amount_paise),
            ],
        },
    )?;

    Ok(ExpenseRecord {
        id,
        expense_date: input.expense_date,
        expense_date_epoch_ms: input.expense_date_epoch_ms,
        category,
        description: input.description,
        amount_paise: input.amount_paise,
        payment_method,
        vendor_name: input.vendor_name,
        receipt_attachment_id: input.receipt_attachment_id,
        notes: input.notes,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn list_expenses(
    conn: &Connection,
    category: Option<&str>,
    start_epoch_ms: Option<i64>,
    end_epoch_ms: Option<i64>,
    page: i64,
    limit: i64,
) -> AppResult<ExpenseListResponse> {
    let page = page.max(1);
    let limit = limit.clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let mut clauses = vec!["is_reversed = 0".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(cat) = category.map(str::trim).filter(|s| !s.is_empty()) {
        bind_vals.push(SqlValue::Text(cat.to_uppercase()));
        clauses.push(format!("category = ?{}", bind_vals.len()));
    }
    if let Some(start) = start_epoch_ms {
        bind_vals.push(SqlValue::Integer(start));
        clauses.push(format!("expense_date_epoch_ms >= ?{}", bind_vals.len()));
    }
    if let Some(end) = end_epoch_ms {
        bind_vals.push(SqlValue::Integer(end));
        clauses.push(format!("expense_date_epoch_ms <= ?{}", bind_vals.len()));
    }
    let where_clause = clauses.join(" AND ");

    let (total_count, total_amount_paise): (i64, i64) = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(amount_paise), 0) FROM expenses WHERE {}",
            where_clause
        ),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let mut page_vals = bind_vals;
    page_vals.push(SqlValue::Integer(limit));
    let lim_idx = page_vals.len();
    page_vals.push(SqlValue::Integer(offset));
    let off_idx = page_vals.len();

    let mut stmt = conn.prepare(&format!(
        "SELECT id, expense_date, expense_date_epoch_ms,
                category, description, amount_paise,
                payment_method, vendor_name,
                receipt_attachment_id, notes,
                created_at, updated_at
         FROM expenses
         WHERE {}
         ORDER BY expense_date_epoch_ms DESC, created_at DESC
         LIMIT ?{} OFFSET ?{}",
        where_clause, lim_idx, off_idx
    ))?;

    let expenses = stmt
        .query_map(rusqlite::params_from_iter(page_vals.iter()), |r| {
            Ok(ExpenseRecord {
                id: r.get(0)?,
                expense_date: r.get(1)?,
                expense_date_epoch_ms: r.get(2)?,
                category: r.get(3)?,
                description: r.get(4)?,
                amount_paise: r.get(5)?,
                payment_method: r.get(6)?,
                vendor_name: r.get(7)?,
                receipt_attachment_id: r.get(8)?,
                notes: r.get(9)?,
                created_at: r.get(10)?,
                updated_at: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(ExpenseListResponse {
        expenses,
        total_count,
        total_amount_paise,
    })
}

/// Audit-safe expense reversal (replaces hard DELETE while preserving existing IPC signature).
pub fn delete_expense(conn: &mut Connection, id: &str) -> AppResult<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    reverse_expense_in_tx(&tx, id)?;
    tx.commit()?;
    Ok(())
}

pub fn reverse_expense_in_tx(tx: &Connection, id: &str) -> AppResult<()> {
    let row: Option<(String, i64, i64)> = tx
        .query_row(
            "SELECT expense_date, expense_date_epoch_ms, is_reversed FROM expenses WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((edate, eepoch, is_rev)) = row else {
        return Err(AppError::NotFound("Expense not found.".into()));
    };
    if is_rev != 0 {
        return Err(AppError::Conflict("Expense has already been reversed.".into()));
    }
    let now = chrono::Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE expenses SET is_reversed = 1, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    reverse_journal_by_source_in_tx(
        tx,
        "EXPENSE",
        id,
        &edate,
        eepoch,
        "Expense reversed",
        &format!("exp_rev_{}", id),
    )?;
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('EXPENSE_REVERSED', 'expenses', ?1, '{}', ?2)",
        params![id, now],
    )?;
    Ok(())
}
