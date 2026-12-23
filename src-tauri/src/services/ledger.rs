//! Hisab Ledger, Sales Register, and Payments Register service.

use crate::error::{AppError, AppResult};
use crate::models::{
    CreatePaymentInput, EntryActivityFilter, EntryActivityItem, EntryActivityResponse,
    EntryActivitySummary, EntryDayTab, LedgerPageCursor, PaginatedResponse, PaymentSummaryStats,
    PaymentsPageResponse, SalesRegisterResponse, TransactionFilter, TransactionItemDto,
    TransactionRecord, UpdatePaymentInput,
};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, supersede_and_post_journal_for_edit_in_tx,
    JournalLineInput, PostJournalInput, ACC_AR,
};
use crate::services::customers::{apply_customer_posting_in_tx, replace_customer_posting_in_tx};
use crate::services::engine::{
    ensure_customer_unlocked_in_tx, ensure_no_linked_invoice_in_tx, normalize_payment_method,
    validate_attachment_if_present,
};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use serde_json::json;
use std::collections::HashMap;
use std::time::Instant;
use uuid::Uuid;

pub(crate) fn entry_cutoff_date_ist(today_ist: NaiveDate) -> String {
    (today_ist - Duration::days(6)).format("%Y-%m-%d").to_string()
}

pub fn purge_expired_entry_activity_at(
    conn: &Connection,
    today_ist: NaiveDate,
) -> AppResult<usize> {
    let cutoff = entry_cutoff_date_ist(today_ist);
    let has_expired: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM entry_activity_log WHERE entry_date_ist < ?1 LIMIT 1)",
            [&cutoff],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_expired {
        return Ok(0);
    }
    let deleted = conn.execute(
        "DELETE FROM entry_activity_log WHERE entry_date_ist < ?1",
        [&cutoff],
    )?;
    Ok(deleted)
}

/// Runs rolling 7-day temporary Entry metadata expiration only if expired rows exist.
/// Never touches `transactions`, `journal_entries`, `attachments`, `invoices`, or summaries.
pub fn purge_expired_entry_activity_if_needed(conn: &Connection) -> AppResult<usize> {
    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();
    purge_expired_entry_activity_at(conn, today_ist)
}

pub(crate) fn record_entry_activity_at_in_tx(
    tx: &Connection,
    tx_id: &str,
    entry_date_ist: &str,
    entered_at: &str,
) -> AppResult<()> {
    tx.execute(
        "INSERT OR IGNORE INTO entry_activity_log (tx_id, entry_date_ist, entered_at)
         VALUES (?1, ?2, ?3)",
        params![tx_id, entry_date_ist, entered_at],
    )?;
    Ok(())
}

pub(crate) fn record_entry_activity_in_tx(tx: &Connection, tx_id: &str) -> AppResult<()> {
    let now_ist = Utc::now().with_timezone(&Kolkata);
    purge_expired_entry_activity_at(tx, now_ist.date_naive())?;
    let entry_date_ist = now_ist.date_naive().format("%Y-%m-%d").to_string();
    let entered_at = now_ist.to_rfc3339();
    record_entry_activity_at_in_tx(tx, tx_id, &entry_date_ist, &entered_at)
}

pub fn load_transaction_items_batch(
    conn: &Connection,
    tx_ids: &[String],
) -> AppResult<HashMap<String, Vec<TransactionItemDto>>> {
    let mut map: HashMap<String, Vec<TransactionItemDto>> = HashMap::new();
    if tx_ids.is_empty() {
        return Ok(map);
    }
    for chunk in tx_ids.chunks(400) {
        let placeholders = (1..=chunk.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT transaction_id, product_id, name, unit, qty_milli, price_paise,
                    discount_paise, tax_bps, hsn_code, direct_cost_paise
             FROM transaction_items
             WHERE transaction_id IN ({placeholders})
             ORDER BY transaction_id ASC, line_order ASC, id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                TransactionItemDto {
                    product_id: r.get(1)?,
                    name: r.get(2)?,
                    unit: r.get(3)?,
                    qty_milli: r.get(4)?,
                    price_paise: r.get(5)?,
                    discount_paise: r.get(6)?,
                    tax_bps: r.get(7)?,
                    hsn_code: r.get(8)?,
                    direct_cost_paise: r.get(9)?,
                },
            ))
        })?;
        for row in rows {
            let (tid, dto) = row?;
            map.entry(tid).or_default().push(dto);
        }
    }
    Ok(map)
}

pub fn load_transaction_items(conn: &Connection, tx_id: &str) -> AppResult<Vec<TransactionItemDto>> {
    let mut stmt = conn.prepare_cached(
        "SELECT product_id, name, unit, qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
         FROM transaction_items
         WHERE transaction_id = ?1
         ORDER BY line_order ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([tx_id], |r| {
            Ok(TransactionItemDto {
                product_id: r.get(0)?,
                name: r.get(1)?,
                unit: r.get(2)?,
                qty_milli: r.get(3)?,
                price_paise: r.get(4)?,
                discount_paise: r.get(5)?,
                tax_bps: r.get(6)?,
                hsn_code: r.get(7)?,
                direct_cost_paise: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create_payment(
    conn: &mut Connection,
    input: CreatePaymentInput,
) -> AppResult<(TransactionRecord, bool)> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (rec, is_new) = create_payment_in_tx(&tx, input)?;
    tx.commit()?;
    Ok((rec, is_new))
}

pub fn create_payment_in_tx(
    conn: &Connection,
    input: CreatePaymentInput,
) -> AppResult<(TransactionRecord, bool)> {
    let idem = input.idempotency_key.trim();
    if idem.len() < 8 || idem.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) is required".into(),
        ));
    }
    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM transactions WHERE idempotency_key = ?1",
            [idem],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok((get_transaction_by_id(conn, &existing_id)?, false));
    }

    if input.amount_paise <= 0 {
        return Err(AppError::Validation("Payment amount must be positive".into()));
    }
    if !matches!(input.payment_type.as_str(), "received" | "paid") {
        return Err(AppError::Validation(
            "paymentType must be 'received' or 'paid'".into(),
        ));
    }
    let method = normalize_payment_method(input.amount_paise, Some(&input.payment_method))?
        .unwrap_or_else(|| "cash".to_string());

    let customer_name: Option<String> = conn
        .query_row(
            "SELECT name FROM customers WHERE id = ?1",
            [&input.customer_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(cust_name) = customer_name else {
        return Err(AppError::NotFound("Customer not found".into()));
    };

    if let Some(ref att_id) = input.receipt_attachment_id {
        let exists: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            [att_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
        conn.execute(
            "UPDATE attachments SET status = 'COMMITTED' WHERE id = ?1",
            [att_id],
        )?;
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    crate::services::ensure_date_not_in_closed_period(conn, &tx_date)?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();
    let ref_no = input.reference_no.trim().chars().take(80).collect::<String>();

    if !input.allow_duplicate {
        let dup = crate::storage::find_duplicate_payment_candidates(
            conn,
            &input.customer_id,
            input.amount_paise,
            &tx_date,
            &ref_no,
            input.receipt_attachment_id.as_deref(),
        )?;
        if dup.has_potential_duplicate {
            let summary = dup
                .candidates
                .first()
                .map(|c| format!("{} ({})", c.match_reason, c.tx_date))
                .unwrap_or_else(|| "Matching recent payment found".to_string());
            return Err(AppError::Conflict(format!(
                "Potential duplicate payment blocked: {}. Confirm duplicate override to proceed.",
                summary
            )));
        }
    }

    conn.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type, amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise, discount_paise,
            cgst_paise, sgst_paise, igst_paise, subtotal_paise,
            payment_method, reference_no, notes, receipt_attachment_id,
            idempotency_key, doc_kind, is_reversed, reversal_of_tx_id,
            total_direct_cost_paise, gross_profit_paise, cost_status,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            'PAYMENT',?5,?6,?6,
            0,0,0,
            0,0,0,0,
            ?7,?8,?9,?10,
            ?11,'PAYMENT',0,NULL,
            0,0,'NOT_APPLICABLE',
            ?12,?12
        )",
        params![
            tx_id,
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.payment_type,
            input.amount_paise,
            method,
            ref_no,
            notes,
            input.receipt_attachment_id,
            idem,
            now
        ],
    )?;

    let (paid_inc, due_delta) = payment_customer_deltas(&input.payment_type, input.amount_paise);
    apply_customer_posting_in_tx(conn, &input.customer_id, (0, paid_inc, due_delta), (0, 0, 0), &now)?;

    let cash_acc = cash_or_bank_account(Some(&method));
    let gl_lines = if input.payment_type == "received" {
        vec![
            JournalLineInput::debit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
            JournalLineInput::credit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
        ]
    } else {
        vec![
            JournalLineInput::debit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
            JournalLineInput::credit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
        ]
    };
    post_journal_entry_in_tx(
        conn,
        PostJournalInput {
            entry_date: tx_date,
            entry_date_epoch_ms: tx_date_epoch_ms,
            source_type: "PAYMENT".to_string(),
            source_id: Some(tx_id.clone()),
            narration: format!("Payment {} — {}", input.payment_type, cust_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_pay_{}", tx_id)),
            lines: gl_lines,
        },
    )?;

    record_entry_activity_in_tx(conn, &tx_id)?;

    Ok((get_transaction_by_id(conn, &tx_id)?, true))
}

fn payment_customer_deltas(payment_type: &str, amount_paise: i64) -> (i64, i64) {
    if payment_type == "received" {
        (amount_paise, -amount_paise)
    } else {
        (0, amount_paise)
    }
}

pub fn update_payment(
    conn: &mut Connection,
    input: UpdatePaymentInput,
) -> AppResult<TransactionRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = update_payment_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn update_payment_in_tx(
    tx: &Connection,
    input: UpdatePaymentInput,
) -> AppResult<TransactionRecord> {
    let tx_id = input.tx_id.trim().to_string();
    if tx_id.is_empty() {
        return Err(AppError::Validation("Transaction ID is required".into()));
    }
    if input.expected_revision < 1 {
        return Err(AppError::Validation("Valid transaction revision token is required".into()));
    }
    if input.amount_paise <= 0 {
        return Err(AppError::Validation("Payment amount must be positive".into()));
    }
    if !matches!(input.payment_type.as_str(), "received" | "paid") {
        return Err(AppError::Validation(
            "paymentType must be 'received' or 'paid'".into(),
        ));
    }

    let old_opt: Option<(
        String, String, i64, String, String, String,
        i64, Option<String>, String, String, Option<String>, i64, i64,
    )> = tx
        .query_row(
            "SELECT customer_id, tx_date, tx_date_epoch_ms, category, transaction_type, doc_kind,
                    amount_paise, payment_method, reference_no, notes, receipt_attachment_id, is_reversed, revision
             FROM transactions WHERE id = ?1",
            [&tx_id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                    r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?,
                ))
            },
        )
        .optional()?;

    let Some((
        old_cust_id, old_tx_date, old_tx_epoch_ms, old_cat, old_ttype, old_doc_kind,
        old_amount, old_pm, old_ref, old_notes, old_att_id, old_is_rev, old_revision,
    )) = old_opt else {
        return Err(AppError::NotFound("Payment transaction not found".into()));
    };

    if old_is_rev != 0 || old_doc_kind == "REVERSAL" {
        return Err(AppError::Conflict("Reversed transactions cannot be edited.".into()));
    }
    if old_cat != "PAYMENT" || !matches!(old_ttype.as_str(), "received" | "paid" | "sent") {
        return Err(AppError::Validation(
            "Only Payment Received / Payment Given transactions can be edited here.".into(),
        ));
    }
    if old_revision != input.expected_revision {
        return Err(AppError::Conflict(
            "This payment transaction was modified since you opened it. Please refresh and try again.".into(),
        ));
    }

    ensure_no_linked_invoice_in_tx(tx, &tx_id)?;
    crate::services::ensure_date_not_in_closed_period(tx, &old_tx_date)?;
    let _ = ensure_customer_unlocked_in_tx(tx, &old_cust_id)?;
    let new_cust_name = ensure_customer_unlocked_in_tx(tx, &input.customer_id)?;

    let method = normalize_payment_method(input.amount_paise, Some(&input.payment_method))?
        .unwrap_or_else(|| "cash".to_string());
    validate_attachment_if_present(tx, &input.receipt_attachment_id)?;

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    crate::services::ensure_date_not_in_closed_period(tx, &tx_date)?;
    let now = Utc::now().to_rfc3339();
    let notes = input.notes.unwrap_or_default().trim().to_string();
    let ref_no = input.reference_no.trim().chars().take(80).collect::<String>();

    if !input.allow_duplicate {
        let dup = crate::storage::find_duplicate_payment_candidates_excluding(
            tx,
            &input.customer_id,
            input.amount_paise,
            &tx_date,
            &ref_no,
            input.receipt_attachment_id.as_deref(),
            Some(&tx_id),
        )?;
        if dup.has_potential_duplicate {
            let summary = dup
                .candidates
                .first()
                .map(|c| format!("{} ({})", c.match_reason, c.tx_date))
                .unwrap_or_else(|| "Matching recent payment found".to_string());
            return Err(AppError::Conflict(format!(
                "Potential duplicate payment blocked: {}. Confirm duplicate override to proceed.",
                summary
            )));
        }
    }

    let (old_paid_inc, old_due_delta) = payment_customer_deltas(&old_ttype, old_amount);
    let (new_paid_inc, new_due_delta) = payment_customer_deltas(&input.payment_type, input.amount_paise);
    replace_customer_posting_in_tx(
        tx,
        &old_cust_id,
        &input.customer_id,
        (0, old_paid_inc, old_due_delta),
        (0, new_paid_inc, new_due_delta),
        &now,
    )?;

    let updated = tx.execute(
        "UPDATE transactions
         SET customer_id = ?1, tx_date = ?2, tx_date_epoch_ms = ?3,
             transaction_type = ?4, amount_paise = ?5, paid_amount_paise = ?5,
             payment_method = ?6, reference_no = ?7, notes = ?8, receipt_attachment_id = ?9,
             updated_at = ?10, revision = revision + 1
         WHERE id = ?11 AND revision = ?12",
        params![
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.payment_type,
            input.amount_paise,
            method,
            ref_no,
            notes,
            input.receipt_attachment_id,
            now,
            tx_id,
            input.expected_revision
        ],
    )?;
    if updated == 0 {
        return Err(AppError::Conflict(
            "This payment transaction was modified concurrently. Please refresh and try again.".into(),
        ));
    }

    let cash_acc = cash_or_bank_account(Some(&method));
    let gl_lines = if input.payment_type == "received" {
        vec![
            JournalLineInput::debit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
            JournalLineInput::credit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
        ]
    } else {
        vec![
            JournalLineInput::debit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
            JournalLineInput::credit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
        ]
    };
    supersede_and_post_journal_for_edit_in_tx(
        tx,
        "PAYMENT",
        &tx_id,
        &old_tx_date,
        old_tx_epoch_ms,
        Some(PostJournalInput {
            entry_date: tx_date.clone(),
            entry_date_epoch_ms: tx_date_epoch_ms,
            source_type: "PAYMENT".to_string(),
            source_id: Some(tx_id.clone()),
            narration: format!("Payment {} (Edited) — {}", input.payment_type, new_cust_name),
            is_complete_cost: true,
            idempotency_key: None,
            lines: gl_lines,
        }),
    )?;

    let audit_details = json!({
        "before": {
            "customerId": old_cust_id,
            "txDate": old_tx_date,
            "paymentType": old_ttype,
            "amountPaise": old_amount,
            "paymentMethod": old_pm,
            "referenceNo": old_ref,
            "notes": old_notes,
            "receiptAttachmentId": old_att_id,
        },
        "after": {
            "customerId": input.customer_id,
            "txDate": tx_date,
            "paymentType": input.payment_type,
            "amountPaise": input.amount_paise,
            "paymentMethod": method,
            "referenceNo": ref_no,
            "notes": notes,
            "receiptAttachmentId": input.receipt_attachment_id,
        }
    });
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('TX_EDITED', 'transaction', ?1, ?2, ?3)",
        params![tx_id, audit_details.to_string(), now],
    )?;

    get_transaction_by_id(tx, &tx_id)
}

pub fn build_transaction_where_clause(
    filter: &TransactionFilter,
) -> AppResult<(String, Vec<SqlValue>)> {
    let mut clauses = Vec::new();
    let mut bind_vals: Vec<SqlValue> = Vec::new();

    if !filter.include_reversed.unwrap_or(true) {
        clauses.push("t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'".to_string());
    }

    if let Some(ref cid) = filter.customer_id {
        let trimmed = cid.trim();
        if !trimmed.is_empty() {
            let idx = bind_vals.len() + 1;
            clauses.push(format!("t.customer_id = ?{idx}"));
            bind_vals.push(SqlValue::Text(trimmed.to_string()));
        }
    }

    if let Some(ref pid) = filter.product_id {
        let trimmed = pid.trim();
        if !trimmed.is_empty() {
            let idx = bind_vals.len() + 1;
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM transaction_items ti WHERE ti.transaction_id = t.id AND ti.product_id = ?{idx})"
            ));
            bind_vals.push(SqlValue::Text(trimmed.to_string()));
        }
    } else if let Some(ref pname) = filter.product_name {
        let trimmed = pname.trim();
        if !trimmed.is_empty() {
            let idx = bind_vals.len() + 1;
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM transaction_items ti WHERE ti.transaction_id = t.id AND LOWER(ti.name) = LOWER(?{idx}))"
            ));
            bind_vals.push(SqlValue::Text(trimmed.to_string()));
        }
    }

    if filter.only_payments.unwrap_or(false) {
        clauses.push("t.category = 'PAYMENT'".to_string());
    } else if let Some(ref cat) = filter.category {
        match cat.trim().to_uppercase().as_str() {
            "SALE" => clauses.push("t.category = 'SALE'".to_string()),
            "PAYMENT" => clauses.push("t.category = 'PAYMENT'".to_string()),
            "PAYMENT_OR_INLINE" => {
                clauses.push(
                    "(t.category = 'PAYMENT' OR (t.category = 'SALE' AND t.paid_amount_paise > 0))"
                        .to_string(),
                );
            }
            "OPENING" => clauses.push("t.category = 'OPENING'".to_string()),
            "ADJUSTMENT" => clauses.push("t.category = 'ADJUSTMENT'".to_string()),
            _ => {}
        }
    }

    if let Some(ref tt) = filter.transaction_type {
        match tt.trim().to_lowercase().as_str() {
            "sent" | "product_sent" | "sale_sent" => {
                clauses.push("t.category = 'SALE' AND t.transaction_type = 'sent'".to_string());
            }
            "received" | "product_received" | "sale_received" => {
                clauses.push("t.category = 'SALE' AND t.transaction_type = 'received'".to_string());
            }
            "payment_received" => {
                clauses.push("t.category = 'PAYMENT' AND t.transaction_type = 'received'".to_string());
            }
            "payment_given" | "payment_paid" | "paid" => {
                clauses.push("t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent')".to_string());
            }
            "opening" | "opening_balance" => clauses.push("t.category = 'OPENING'".to_string()),
            "adjustment" => clauses.push("t.category = 'ADJUSTMENT'".to_string()),
            "" | "all" => (),
            _ => return Err(AppError::Validation("Unknown transaction type".into())),
        }
    }

    if let Some(ref pm) = filter.payment_method {
        let trimmed = pm.trim().to_lowercase();
        if !trimmed.is_empty() && trimmed != "all" {
            let idx = bind_vals.len() + 1;
            clauses.push(format!("LOWER(COALESCE(t.payment_method, '')) = ?{idx}"));
            bind_vals.push(SqlValue::Text(trimmed));
        }
    }

    if let Some(ref s) = filter.search {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            let pat = format!("%{}%", trimmed.to_lowercase());
            let idx = bind_vals.len() + 1;
            let item_match = if filter.customer_id.as_deref().is_some_and(|id| !id.trim().is_empty()) {
                format!("EXISTS (SELECT 1 FROM transaction_items ti INDEXED BY idx_tx_items_tx
                                  WHERE ti.transaction_id = t.id AND LOWER(ti.name) LIKE ?{idx})")
            } else {
                format!("t.id IN (SELECT transaction_id FROM transaction_items WHERE LOWER(name) LIKE ?{idx})")
            };
            clauses.push(format!(
                "(t.customer_id IN (SELECT id FROM customers WHERE name_lower LIKE ?{idx})
                  OR LOWER(t.notes) LIKE ?{idx} OR LOWER(t.reference_no) LIKE ?{idx}
                  OR {item_match})"
            ));
            bind_vals.push(SqlValue::Text(pat));
        }
    }

    let start_str = filter.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let end_str = filter.end_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let (Some(s), Some(e)) = (start_str, end_str) {
        if s > e {
            return Err(AppError::Validation("Start date cannot be after end date".into()));
        }
    }
    if let Some(s) = start_str {
        let ms = ist_start_of_day_epoch_ms(s)?;
        let idx = bind_vals.len() + 1;
        clauses.push(format!("t.tx_date_epoch_ms >= ?{idx}"));
        bind_vals.push(SqlValue::Integer(ms));
    }
    if let Some(e) = end_str {
        let ms = ist_end_exclusive_epoch_ms(e)?;
        let idx = bind_vals.len() + 1;
        clauses.push(format!("t.tx_date_epoch_ms < ?{idx}"));
        bind_vals.push(SqlValue::Integer(ms));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    Ok((where_sql, bind_vals))
}

fn map_tx_row(r: &rusqlite::Row) -> rusqlite::Result<TransactionRecord> {
    Ok(TransactionRecord {
        id: r.get(0)?,
        customer_id: r.get(1)?,
        customer_name: r.get(2)?,
        tx_date: r.get(3)?,
        category: r.get(4)?,
        transaction_type: r.get(5)?,
        doc_kind: r.get(6)?,
        received_kind: r.get(26)?,
        amount_paise: r.get(7)?,
        paid_amount_paise: r.get(8)?,
        transportation_cost_paise: r.get(9)?,
        discount_paise: r.get(10)?,
        cgst_paise: r.get(11)?,
        sgst_paise: r.get(12)?,
        igst_paise: r.get(13)?,
        subtotal_paise: r.get(14)?,
        payment_method: r.get(15)?,
        reference_no: r.get(16)?,
        notes: r.get(17)?,
        receipt_attachment_id: r.get(18)?,
        is_reversed: r.get::<_, i64>(19)? != 0,
        reversal_of_tx_id: r.get(20)?,
        total_direct_cost_paise: r.get(21)?,
        gross_profit_paise: r.get(22)?,
        cost_status: r.get(23)?,
        linked_invoice_number: r.get(24)?,
        items: Vec::new(),
        created_at: r.get(25)?,
        revision: r.get(27)?,
    })
}

const TX_SELECT_COLS: &str = "
    t.id, t.customer_id, c.name, t.tx_date, t.category, t.transaction_type, t.doc_kind,
    t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise, t.discount_paise,
    t.cgst_paise, t.sgst_paise, t.igst_paise, t.subtotal_paise,
    t.payment_method, t.reference_no, t.notes, t.receipt_attachment_id,
    t.is_reversed, t.reversal_of_tx_id, t.total_direct_cost_paise, t.gross_profit_paise,
    t.cost_status,
    (SELECT i.invoice_number FROM invoices i WHERE i.linked_sale_tx_id = t.id ORDER BY i.created_at DESC LIMIT 1),
    t.created_at,
    t.received_kind,
    t.revision,
    t.tx_date_epoch_ms";

// The active Payments predicate exactly matches the existing covering index.
// Prefer it for full-register scans; a party-specific lookup can use its own index.
fn transaction_from(filter: &TransactionFilter) -> &'static str {
    if !filter.include_reversed.unwrap_or(true)
        && !filter.only_payments.unwrap_or(false)
        && filter.category.as_deref().is_some_and(|category| category.eq_ignore_ascii_case("PAYMENT_OR_INLINE"))
        && filter.customer_id.as_deref().is_none_or(|id| id.trim().is_empty())
    {
        "FROM transactions t INDEXED BY idx_tx_active_payments_view"
    } else if filter.customer_id.as_deref().is_some_and(|id| !id.trim().is_empty()) {
        "FROM transactions t INDEXED BY idx_tx_cust_date"
    } else {
        "FROM transactions t"
    }
}

fn active_sales_only(filter: &TransactionFilter) -> bool {
    filter.category.as_deref() == Some("SALE")
        && !filter.include_reversed.unwrap_or(true)
        && !filter.only_payments.unwrap_or(false)
}

/// Start with an indexed item lookup so selective product filters never scan
/// unrelated payment or sale rows. A sale can contain the same item more than once.
fn transaction_input(
    filter: &TransactionFilter,
    prefer_sales_order: bool,
) -> AppResult<(String, String, Vec<SqlValue>)> {
    let active_payments = filter.category.as_deref() == Some("PAYMENT_OR_INLINE")
        && !filter.include_reversed.unwrap_or(true)
        && !filter.only_payments.unwrap_or(false);
    let product = if let Some(id) = filter.product_id.as_deref() {
        Some(("product_id", id.trim()))
    } else {
        filter.product_name.as_deref().map(|name| ("LOWER(name)", name.trim()))
    };
    if let Some((column, product)) = product.filter(|(_, value)| !value.is_empty()) {
        let mut row_filter = filter.clone();
        row_filter.product_id = None;
        row_filter.product_name = None;
        let (where_sql, mut binds) = build_transaction_where_clause(&row_filter)?;
        binds.push(SqlValue::Text(product.to_owned()));
        let index = binds.len();
        let value = if column == "product_id" {
            format!("?{index}")
        } else {
            format!("LOWER(?{index})")
        };
        let items = format!(
            "SELECT DISTINCT transaction_id FROM transaction_items WHERE {column} = {value}"
        );
        if active_sales_only(filter) && prefer_sales_order {
            // A broad product matches many sales. Read ordered page keys using
            // the date index, then hydrate only the chosen rows.
            return Ok((
                "FROM transactions t INDEXED BY idx_tx_active_cat_sort".to_owned(),
                format!("{where_sql} AND t.id IN ({items})"),
                binds,
            ));
        }
        let transactions = if active_sales_only(filter) {
            "transactions t INDEXED BY idx_tx_active_sale_search_total"
        } else if active_payments {
            "transactions t INDEXED BY idx_tx_active_payment_id"
        } else {
            "transactions t"
        };
        let from_sql = format!(
            "FROM ({items}) AS items CROSS JOIN {transactions} ON t.id = items.transaction_id"
        );
        Ok((from_sql, where_sql, binds))
    } else {
        let (where_sql, binds) = build_transaction_where_clause(filter)?;
        Ok((transaction_from(filter).to_owned(), where_sql, binds))
    }
}

pub fn list_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    query_transactions(conn, filter, false, None, None)
}

pub(crate) fn first_customer_workspace_page(
    conn: &Connection,
    customer_id: String,
    active_count: i64,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    query_transactions(conn, &TransactionFilter {
        customer_id: Some(customer_id),
        include_reversed: Some(false),
        ..Default::default()
    }, false, Some(active_count), None)
}

/// The dashboard only displays the newest ten rows and never uses pagination metadata.
pub(super) fn recent_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<Vec<TransactionRecord>> {
    Ok(query_transactions(conn, filter, false, Some(0), None)?.data)
}

fn posting_ids_from_sql(parameter_index: usize) -> String {
    // This path has the posting IDs already. A scan of transactions for every
    // json_each row is catastrophic on a populated ledger.
    format!(
        "FROM json_each(?{parameter_index}) matches
         CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1
           ON t.id = matches.value"
    )
}

fn query_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
    known_total: Option<i64>,
    matching_ids: Option<&str>,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    // Report downloads select the full result. The public listing stays paginated (default 50, max 200).
    let (page, limit, offset) = if all_matches {
        (1, -1, 0)
    } else {
        let page = filter.page.unwrap_or(1).max(1);
        let limit = filter.limit.unwrap_or(50).clamp(1, 200);
        (page, limit, crate::services::calc_page_offset(page, limit)?)
    };

    let is_date_sort = matches!(filter.sort_by.as_deref(), None | Some("") | Some("date"));
    let prefer_sales_order = is_date_sort && known_total.is_some_and(|total| total > 4096);
    let (from_sql, where_sql, bind_vals) = if let Some(ids) = matching_ids {
        let (where_sql, mut binds) = build_transaction_where_clause(filter)?;
        binds.push(SqlValue::Text(ids.to_owned()));
        let from_sql = posting_ids_from_sql(binds.len());
        (from_sql, where_sql, binds)
    } else {
        transaction_input(filter, prefer_sales_order)?
    };
    // recent_transactions is the only caller skipping count with a non-empty result.
    let recent = known_total == Some(0) && matching_ids.is_none()
        && !filter.include_reversed.unwrap_or(true) && is_date_sort
        && filter.category.is_none() && filter.customer_id.is_none();
    let from_sql = if recent { "FROM transactions t INDEXED BY idx_tx_active_all_sort".to_owned() } else { from_sql };
    let total: i64 = if let Some(t) = known_total {
        t
    } else {
        let count_sql = format!("SELECT COUNT(*) {from_sql} {where_sql}");
        conn.query_row(
            &count_sql,
            rusqlite::params_from_iter(bind_vals.iter()),
            |r| r.get(0),
        )?
    };

    let is_asc = filter.sort_dir.as_deref() == Some("asc");
    let total_pages = if all_matches || total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    let has_cursor = !all_matches
        && is_date_sort
        && filter.cursor_epoch_ms.is_some()
        && filter
            .cursor_created_at
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        && filter.cursor_id.as_deref().is_some_and(|s| !s.is_empty());

    let mut page_params = bind_vals.clone();
    let mut query_where = where_sql;
    let mut reverse_results = false;

    let (effective_dir, eff_limit, mut eff_offset) = if has_cursor {
        let c_epoch = filter.cursor_epoch_ms.unwrap();
        let c_created = filter.cursor_created_at.as_ref().unwrap().clone();
        let c_id = filter.cursor_id.as_ref().unwrap().clone();
        let nav_prev = filter.cursor_dir.as_deref() == Some("prev");
        let p_ep = page_params.len() + 1;
        let p_cr = page_params.len() + 2;
        let p_id = page_params.len() + 3;
        page_params.push(SqlValue::Integer(c_epoch));
        page_params.push(SqlValue::Text(c_created));
        page_params.push(SqlValue::Text(c_id));

        let seek_lt = (is_asc && nav_prev) || (!is_asc && !nav_prev);
        let cmp = if seek_lt {
            format!(
                "(t.tx_date_epoch_ms < ?{p_ep} OR (t.tx_date_epoch_ms = ?{p_ep} AND (t.created_at < ?{p_cr} OR (t.created_at = ?{p_cr} AND t.id < ?{p_id}))))"
            )
        } else {
            format!(
                "(t.tx_date_epoch_ms > ?{p_ep} OR (t.tx_date_epoch_ms = ?{p_ep} AND (t.created_at > ?{p_cr} OR (t.created_at = ?{p_cr} AND t.id > ?{p_id}))))"
            )
        };
        if query_where.is_empty() {
            query_where = format!("WHERE {cmp}");
        } else {
            query_where = format!("{query_where} AND {cmp}");
        }
        if nav_prev {
            reverse_results = true;
            (if is_asc { "DESC" } else { "ASC" }, limit, 0)
        } else {
            (if is_asc { "ASC" } else { "DESC" }, limit, 0)
        }
    } else if !all_matches && is_date_sort && total > 0 && offset > total / 2 && offset < total {
        let remaining = total - offset;
        let take = limit.min(remaining);
        let rev_offset = (total - offset - take).max(0);
        reverse_results = true;
        (if is_asc { "DESC" } else { "ASC" }, take, rev_offset)
    } else {
        (if is_asc { "ASC" } else { "DESC" }, limit, offset)
    };

    if prefer_sales_order
        && eff_offset > 200
        && offset < total
        && active_sales_only(filter)
        && matching_ids.is_none()
        && [
            &filter.customer_id,
            &filter.product_id,
            &filter.product_name,
            &filter.search,
            &filter.transaction_type,
            &filter.payment_method,
            &filter.start_date,
            &filter.end_date,
        ]
        .iter()
        .all(|value| value.as_deref().is_none_or(|value| value.trim().is_empty()))
    {
        // Skip whole IST days before applying the remaining offset in the date index.
        let mut buckets = conn.prepare_cached(&format!(
            "SELECT bucket_epoch_ms, sale_count FROM sales_register_daily_totals
             ORDER BY bucket_epoch_ms {effective_dir}"
        ))?;
        let mut rows = buckets.query([])?;
        let mut remaining = eff_offset;
        while let Some(row) = rows.next()? {
            let count: i64 = row.get(1)?;
            if remaining < count {
                let day: i64 = row.get(0)?;
                let (operator, bound) = if effective_dir == "ASC" {
                    (">=", day)
                } else {
                    ("<", day + 86_400_000)
                };
                page_params.push(SqlValue::Integer(bound));
                query_where.push_str(&format!(
                    " AND t.tx_date_epoch_ms {operator} ?{}",
                    page_params.len()
                ));
                eff_offset = remaining;
                break;
            }
            remaining -= count;
        }
    }

    let order_sql = match filter.sort_by.as_deref() {
        Some("amount") => format!("t.amount_paise {effective_dir}, t.tx_date_epoch_ms DESC, t.id DESC"),
        Some("type") => format!("t.category {effective_dir}, t.transaction_type {effective_dir}, t.tx_date_epoch_ms DESC"),
        _ => format!("t.tx_date_epoch_ms {effective_dir}, t.created_at {effective_dir}, t.id {effective_dir}"),
    };

    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(eff_limit));
    page_params.push(SqlValue::Integer(eff_offset));

    let has_product = [&filter.product_id, &filter.product_name]
        .iter().any(|value| value.as_deref().is_some_and(|value| !value.trim().is_empty()));
    let query_sql = if is_date_sort
        && (eff_offset > 0 || has_product)
        && (!has_product || prefer_sales_order)
        && matching_ids.is_none()
        && active_sales_only(filter)
        && [&filter.customer_id, &filter.search, &filter.payment_method]
            .iter().all(|value| value.as_deref().is_none_or(|value| value.trim().is_empty()))
    {
        // On deep chronological pages, consume the offset in the covering Sales
        // index before reading full postings, party records and invoice links.
        format!(
            "WITH page_ids AS MATERIALIZED (
                SELECT t.id FROM transactions t INDEXED BY idx_tx_active_cat_sort
                {query_where}
                ORDER BY {order_sql}
                LIMIT ?{lim_idx} OFFSET ?{off_idx}
             )
             SELECT {TX_SELECT_COLS}
             FROM page_ids p CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1
               ON t.id = p.id
             CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
             ORDER BY {order_sql}"
        )
    } else {
        let customer_join = if recent || matching_ids.is_some()
            || filter.customer_id.as_deref().is_some_and(|id| !id.trim().is_empty())
        {
            "CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id"
        } else {
            "JOIN customers c ON c.id = t.customer_id"
        };
        format!(
            "SELECT {TX_SELECT_COLS}
             {from_sql}
             {customer_join}
             {query_where}
             ORDER BY {order_sql}
             LIMIT ?{lim_idx} OFFSET ?{off_idx}"
        )
    };
    let mut stmt = conn.prepare(&query_sql)?;
    let mut rows_with_epoch: Vec<(TransactionRecord, i64)> = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok((map_tx_row(r)?, r.get::<_, i64>(28)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if reverse_results {
        rows_with_epoch.reverse();
    }

    let mut records: Vec<TransactionRecord> = Vec::with_capacity(rows_with_epoch.len());
    let mut first_cursor: Option<LedgerPageCursor> = None;
    let mut last_cursor: Option<LedgerPageCursor> = None;
    for (rec, epoch_ms) in rows_with_epoch {
        if first_cursor.is_none() {
            first_cursor = Some(LedgerPageCursor {
                epoch_ms,
                created_at: rec.created_at.clone(),
                id: rec.id.clone(),
            });
        }
        last_cursor = Some(LedgerPageCursor {
            epoch_ms,
            created_at: rec.created_at.clone(),
            id: rec.id.clone(),
        });
        records.push(rec);
    }

    // Eliminate N+1 item queries by batch-loading SALE items in one query.
    let sale_ids: Vec<String> = records
        .iter()
        .filter(|r| r.category == "SALE")
        .map(|r| r.id.clone())
        .collect();
    if !sale_ids.is_empty() {
        let mut items_map = load_transaction_items_batch(conn, &sale_ids)?;
        for rec in &mut records {
            if rec.category == "SALE" {
                if let Some(items) = items_map.remove(&rec.id) {
                    rec.items = items;
                }
            }
        }
    }

    let next_cursor = if !all_matches && is_date_sort && page < total_pages {
        last_cursor
    } else {
        None
    };
    let prev_cursor = if !all_matches && is_date_sort && page > 1 {
        first_cursor
    } else {
        None
    };

    Ok(PaginatedResponse {
        data: records,
        total,
        page,
        limit,
        total_pages,
        next_cursor,
        prev_cursor,
    })
}

pub fn list_sales_register(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<SalesRegisterResponse> {
    if conn.is_autocommit() {
        let snapshot = conn.unchecked_transaction()?;
        let result = sales_register(&snapshot, filter, false, true)?;
        snapshot.commit()?;
        Ok(result)
    } else {
        sales_register(conn, filter, false, false)
    }
}

pub(crate) fn list_sales_register_in_authorized_snapshot(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<SalesRegisterResponse> {
    sales_register(conn, filter, false, true)
}

pub(crate) fn sales_register_for_export(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<SalesRegisterResponse> {
    sales_register(conn, filter, true, false)
}

#[derive(Clone, Copy)]
enum ActiveRegister {
    Sales,
    Payments,
}

#[derive(Clone)]
struct ActiveSearchPage {
    ids: String,
    count: i64,
    first_total: i64,
    second_total: i64,
    first_count: i64,
    second_count: i64,
}

type ActiveSearchCacheKey = (i64, u64, u8, String, String, i64, Option<String>);
type ActiveSearchCache = (ActiveSearchCacheKey, Option<ActiveSearchPage>);
const ACTIVE_SEARCH_CACHE: &std::ffi::CStr = c"hisab.active_register_search";

fn cached_active_search(
    conn: &Connection,
    key: &ActiveSearchCacheKey,
) -> Option<Option<ActiveSearchPage>> {
    // The entry is immutable and its lifetime is owned by this SQLite connection.
    // Connection is not Sync, so access cannot race replacement or destruction.
    unsafe {
        let entry = rusqlite::ffi::sqlite3_get_clientdata(conn.handle(), ACTIVE_SEARCH_CACHE.as_ptr())
            .cast::<ActiveSearchCache>();
        entry.as_ref().filter(|(previous, _)| previous == key).map(|(_, value)| value.clone())
    }
}

fn cache_active_search(conn: &Connection, entry: ActiveSearchCache) {
    unsafe extern "C" fn drop_entry(entry: *mut std::ffi::c_void) {
        // SQLite calls this once, including when allocating its client-data slot fails.
        drop(unsafe { Box::from_raw(entry.cast::<ActiveSearchCache>()) });
    }

    // The SQLite handle owns the box after this call, including on allocation failure.
    // Reopening or restoring a database necessarily creates a fresh, empty cache.
    unsafe {
        rusqlite::ffi::sqlite3_set_clientdata(
            conn.handle(),
            ACTIVE_SEARCH_CACHE.as_ptr(),
            Box::into_raw(Box::new(entry)).cast(),
            Some(drop_entry),
        );
    }
}

const MAX_SHARED_MATCHES: i64 = 4096;

/// Public page size and the bounded internal ID set serve different purposes.
/// Only hydrate a direction or export from IDs when the entire set fits.
fn active_search_page(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
    register: ActiveRegister,
    cache_allowed: bool,
) -> AppResult<Option<ActiveSearchPage>> {
    if filter.search.as_deref().is_none_or(|term| term.trim().is_empty()) {
        return Ok(None);
    }
    // Direction is applied by query_transactions when it hydrates these IDs.
    // Keep both directions in the candidate set only if it is complete, since
    // filtering a truncated page would silently omit eligible sales.
    if matches!(register, ActiveRegister::Sales) {
        let direction = filter.transaction_type.as_deref().unwrap_or("").trim();
        if matches!(direction, "sent" | "received") {
            let mut both = filter.clone();
            both.transaction_type = None;
            let Some(mut page) = active_search_page(conn, &both, true, register, cache_allowed)? else {
                return Ok(None);
            };
            if direction == "sent" {
                page.count = page.first_count;
                page.second_count = 0;
                page.second_total = 0;
            } else {
                page.count = page.second_count;
                page.first_count = 0;
                page.first_total = 0;
            }
            return Ok(Some(page));
        }
    }
    if !all_matches && filter.page.unwrap_or(1) <= 1 && filter.cursor_epoch_ms.is_none() {
        let limit = filter.limit.unwrap_or(50).clamp(1, 200);
        return indexed_candidates(conn, filter, register, cache_allowed, limit);
    }

    // Probe with a public page first. Asking every matching party for 4096
    // IDs up front would penalize broad queries that must fall back anyway.
    let mut first = filter.clone();
    // Only reset the probe. query_transactions seeks within the complete set
    // using the original page, cursor, order and direction.
    first.page = Some(1);
    first.cursor_epoch_ms = None;
    first.cursor_created_at = None;
    first.cursor_id = None;
    first.cursor_dir = None;
    let Some(page) = indexed_candidates(conn, &first, register, cache_allowed, 200)? else {
        return Ok(None);
    };
    if page.count <= 200 {
        return Ok(Some(page));
    }
    if page.count > MAX_SHARED_MATCHES {
        return Ok(None);
    }
    // Recheck the second query's own count in case the snapshot changed.
    let limit = page.count;
    Ok(indexed_candidates(conn, &first, register, cache_allowed, limit)?
        .filter(|result| result.count <= limit))
}

fn indexed_candidates(
    conn: &Connection,
    filter: &TransactionFilter,
    register: ActiveRegister,
    cache_allowed: bool,
    limit: i64,
) -> AppResult<Option<ActiveSearchPage>> {
    let Some(term) = filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let amount_sort = matches!(register, ActiveRegister::Sales) && filter.sort_by.as_deref() == Some("amount");
    let payment_method = filter.payment_method.as_deref()
        .map(str::trim)
        .filter(|method| !method.is_empty() && !method.eq_ignore_ascii_case("all"))
        .map(str::to_lowercase);
    if filter.include_reversed.unwrap_or(true)
        || filter.only_payments.unwrap_or(false)
        || filter.page.unwrap_or(1) > 1
        || filter.cursor_epoch_ms.is_some()
        || (!amount_sort && !matches!(filter.sort_by.as_deref(), None | Some("") | Some("date")))
        || term.contains('\0')
        || [
            &filter.customer_id,
            &filter.product_id,
            &filter.product_name,
            &filter.start_date,
            &filter.end_date,
            &filter.transaction_type,
        ]
        .iter()
        .any(|value| value.as_deref().is_some_and(|value| !value.trim().is_empty()))
        || (matches!(register, ActiveRegister::Sales)
            && filter.payment_method.as_deref().is_some_and(|method| !method.trim().is_empty()))
    {
        return Ok(None);
    }

    let dir = if filter.sort_dir.as_deref() == Some("asc") { "ASC" } else { "DESC" };
    let ctes = include_str!("active_register_search.sql");
    let sql = match register {
        ActiveRegister::Sales => {
            let (page, order) = if amount_sort {
                (include_str!("indexed_sales_party_amount.sql"),
                 format!("amount_paise {dir}, tx_date_epoch_ms DESC, id DESC"))
            } else {
                (include_str!("indexed_sales_party_date.sql"),
                 format!("tx_date_epoch_ms {dir}, created_at {dir}, id {dir}"))
            };
            include_str!("indexed_sales_search.sql")
                .replace("{party_page}", page)
                .replace("{order}", &order)
                .replace("{dir}", dir)
        }
        ActiveRegister::Payments => format!(
            "{ctes}, postings AS MATERIALIZED (
                 SELECT t.id, t.tx_date_epoch_ms, t.created_at, t.category,
                        t.transaction_type, t.amount_paise, t.paid_amount_paise
                 FROM bounded CROSS JOIN matches m
                 CROSS JOIN transactions t INDEXED BY idx_tx_active_payment_id ON t.id = m.id
                 WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
                   AND (t.category = 'PAYMENT' OR (t.category = 'SALE' AND t.paid_amount_paise > 0))
                   AND (?4 IS NULL OR LOWER(COALESCE(t.payment_method, '')) = ?4)
             ), totals AS (
                 SELECT COUNT(*) AS match_count,
                    COALESCE(SUM(CASE
                        WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise
                        WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise ELSE 0 END), 0),
                    COALESCE(SUM(CASE
                        WHEN category = 'PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise
                        WHEN category = 'SALE' AND transaction_type = 'received' THEN paid_amount_paise ELSE 0 END), 0),
                    0, 0
                 FROM postings
             )
             SELECT (
                 SELECT json_group_array(id) FROM (
                     SELECT id FROM postings
                     ORDER BY tx_date_epoch_ms {dir}, created_at {dir}, id {dir}
                     LIMIT ?2
                 )
             ), totals.*
             FROM bounded CROSS JOIN totals"
        ),
    };
    let folded = term.to_lowercase();
    let narrow_reference = folded.contains(' ')
        || (!folded.contains(['%', '_']) && folded.chars().count() >= 20);
    // Parameter 3 selects exactly one reference source in active_register_search.sql.
    let reference_source = if narrow_reference { 1 }
        else if folded.split(['%', '_']).any(|part| part.chars().count() >= 3) { 0 }
        else { 2 };
    let pattern = format!("%{folded}%");
    let reg_kind: u8 = match register {
        ActiveRegister::Sales if amount_sort => 3,
        ActiveRegister::Sales => 1,
        ActiveRegister::Payments => 2,
    };
    let data_version = || conn.pragma_query_value(None, "data_version", |r| r.get::<_, i64>(0));
    let cache_key = if cache_allowed {
        Some((data_version()?, conn.total_changes(), reg_kind, pattern.clone(), dir.to_string(), limit, payment_method.clone()))
    } else {
        None
    };
    if let Some(cached) = cache_key.as_ref().and_then(|key| cached_active_search(conn, key)) {
        return Ok(cached);
    }

    let mut statement = conn.prepare(&sql)?;
    let binds = [
        SqlValue::Text(pattern),
        SqlValue::Integer(limit),
        SqlValue::Integer(reference_source),
        payment_method.map(SqlValue::Text).unwrap_or(SqlValue::Null),
    ];
    let parameter_count = statement.parameter_count();
    let result = statement.query_row(rusqlite::params_from_iter(binds.iter().take(parameter_count)), |r| {
        Ok(ActiveSearchPage {
            ids: r.get(0)?,
            count: r.get(1)?,
            first_total: r.get(2)?,
            second_total: r.get(3)?,
            first_count: r.get(4)?,
            second_count: r.get(5)?,
        })
    }).optional()?;
    if let Some(key) = cache_key {
        if data_version()? == key.0 {
            cache_active_search(conn, (key, result.clone()));
        }
    }
    Ok(result)
}

type ActiveSalesTotals = (i64, i64, i64, i64, i64);

fn daily_sales_register_totals(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<Option<ActiveSalesTotals>> {
    if filter.include_reversed.unwrap_or(true)
        || filter.only_payments.unwrap_or(false)
        || [&filter.customer_id, &filter.product_id, &filter.product_name, &filter.search]
            .iter().any(|value| value.as_deref().is_some_and(|value| !value.trim().is_empty()))
        || filter.payment_method.as_deref().is_some_and(|value| {
            !value.trim().is_empty() && !value.trim().eq_ignore_ascii_case("all")
        })
    {
        return Ok(None);
    }
    let direction = filter.transaction_type.as_deref().map(str::trim).map(str::to_lowercase);
    if matches!(direction.as_deref(), Some("payment_received" | "payment_given" | "paid" | "opening" | "adjustment")) {
        return Ok(None);
    }
    let start = filter.start_date.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let end = filter.end_date.as_deref().map(str::trim).filter(|value| !value.is_empty());
    if let (Some(start), Some(end)) = (start, end) {
        if start > end {
            return Err(AppError::Validation("Start date cannot be after end date".into()));
        }
    }
    let start_epoch = start.map(ist_start_of_day_epoch_ms).transpose()?;
    let end_epoch = end.map(ist_end_exclusive_epoch_ms).transpose()?;
    let totals: ActiveSalesTotals = conn.query_row(
        "SELECT COALESCE(SUM(sale_count), 0),
                COALESCE(SUM(sent_paise), 0),
                COALESCE(SUM(received_paise), 0),
                COALESCE(SUM(sent_count), 0),
                COALESCE(SUM(received_count), 0)
         FROM sales_register_daily_totals
         WHERE (?1 IS NULL OR bucket_epoch_ms >= ?1) AND (?2 IS NULL OR bucket_epoch_ms < ?2)",
        params![start_epoch, end_epoch],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    let (_, sent, received, sent_count, received_count) = totals;
    Ok(Some(match direction.as_deref() {
        Some("sent" | "product_sent") => (sent_count, sent, 0, sent_count, 0),
        Some("received" | "product_received") => (received_count, 0, received, 0, received_count),
        _ => totals,
    }))
}

// A LIKE pattern consisting only of percent wildcards matches every non-null
// note, including an empty note. Notes have been NOT NULL since Schema v1.
fn matches_all_notes(search: Option<&str>) -> bool {
    search.map(str::trim).is_some_and(|term| {
        !term.is_empty() && term.bytes().all(|character| character == b'%')
    })
}

fn sales_register(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
    cache_allowed: bool,
) -> AppResult<SalesRegisterResponse> {
    let mut sale_filter = filter.clone();
    sale_filter.category = Some("SALE".to_string());
    if matches_all_notes(sale_filter.search.as_deref()) {
        sale_filter.search = None;
    }

    let include_reversed = sale_filter.include_reversed.unwrap_or(true);
    let (known_total, sent_total_paise, received_total_paise, sent_count, received_count, matching_ids) =
        if let Some(page) = active_search_page(conn, &sale_filter, all_matches, ActiveRegister::Sales, cache_allowed)? {
            sale_filter.search = None;
            (Some(page.count), page.first_total, page.second_total, page.first_count, page.second_count, Some(page.ids))
        } else if !all_matches && sale_filter.search.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            // Retain a bounded ID set while computing exact totals in the same scan.
            // Large searches only retain their totals and use SQL pagination as before.
            let (where_sql, binds) = build_transaction_where_clause(&sale_filter)?;
            let (total, sent, received, sent_count, received_count, ids):
                (i64, i64, i64, i64, i64, Option<String>) = conn.query_row(
                &format!(
                    "SELECT COUNT(*),
                            COALESCE(SUM(amount_paise) FILTER (WHERE active AND transaction_type = 'sent'), 0),
                            COALESCE(SUM(amount_paise) FILTER (WHERE active AND transaction_type = 'received'), 0),
                            COUNT(*) FILTER (WHERE active AND transaction_type = 'sent'),
                            COUNT(*) FILTER (WHERE active AND transaction_type = 'received'),
                            CASE WHEN COUNT(*) <= {MAX_SHARED_MATCHES}
                                 THEN json_group_array(id) FILTER (WHERE ordinal <= {MAX_SHARED_MATCHES}) END
                     FROM (
                         SELECT t.id, t.amount_paise, t.transaction_type,
                                t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AS active,
                                ROW_NUMBER() OVER () AS ordinal
                         FROM transactions t {where_sql}
                     )"
                ),
                rusqlite::params_from_iter(binds.iter()),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?;
            if ids.is_some() {
                sale_filter.search = None;
            }
            (Some(total), sent, received, sent_count, received_count, ids)
        } else if let Some((total, sent, received, sent_count, received_count)) =
            daily_sales_register_totals(conn, &sale_filter)?
        {
            (Some(total), sent, received, sent_count, received_count, None)
        } else {
            let mut sum_filter = sale_filter.clone();
            sum_filter.include_reversed = Some(false);
            let (sum_from, sum_where_sql, sum_binds) = transaction_input(&sum_filter, false)?;
            let (active_count, sent, received, sent_count, received_count): (i64, i64, i64, i64, i64) = conn.query_row(
                &format!(
                    "SELECT
                        COUNT(*),
                        COALESCE(SUM(CASE WHEN t.transaction_type = 'sent' THEN t.amount_paise ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN t.transaction_type = 'received' THEN t.amount_paise ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN t.transaction_type = 'sent' THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN t.transaction_type = 'received' THEN 1 ELSE 0 END), 0)
                     {sum_from}
                     {sum_where_sql}"
                ),
                rusqlite::params_from_iter(sum_binds.iter()),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            ((!include_reversed).then_some(active_count), sent, received, sent_count, received_count, None)
        };

    let paged = query_transactions(conn, &sale_filter, all_matches, known_total, matching_ids.as_deref())?;

    let (
        historical_sent_total_paise,
        historical_received_total_paise,
        historical_sent_count,
        historical_received_count,
    ): (i64, i64, i64, i64) = if filter
        .customer_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty())
        || filter
            .search
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty())
        || filter
            .payment_method
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty() && !v.eq_ignore_ascii_case("ALL"))
    {
        (0, 0, 0, 0)
    } else {
        let mut h_clauses = vec!["1=1".to_string()];
        let mut h_binds: Vec<i64> = Vec::new();
        if let Some(ref s) = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            h_binds.push(ist_start_of_day_epoch_ms(s)?);
            h_clauses.push(format!("summary_date_epoch_ms >= ?{}", h_binds.len()));
        }
        if let Some(ref e) = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            h_binds.push(ist_end_exclusive_epoch_ms(e)?);
            h_clauses.push(format!("summary_date_epoch_ms < ?{}", h_binds.len()));
        }
        let (st, rt, sc, rc): (i64, i64, i64, i64) = conn.query_row(
            &format!(
                "SELECT
                    COALESCE(SUM(sales_sent_amount_paise), 0),
                    COALESCE(SUM(products_received_amount_paise), 0),
                    COALESCE(SUM(sales_sent_count), 0),
                    COALESCE(SUM(products_received_count), 0)
                 FROM historical_tx_daily_summaries WHERE {}",
                h_clauses.join(" AND ")
            ),
            rusqlite::params_from_iter(h_binds.iter()),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        match filter.transaction_type.as_deref().map(str::trim) {
            Some("sent") => (st, 0, sc, 0),
            Some("received") => (0, rt, 0, rc),
            _ => (st, rt, sc, rc),
        }
    };

    Ok(SalesRegisterResponse {
        data: paged.data,
        sent_total_paise,
        received_total_paise,
        sent_count,
        received_count,
        historical_sent_total_paise,
        historical_received_total_paise,
        historical_sent_count,
        historical_received_count,
        total: paged.total,
        page: paged.page,
        limit: paged.limit,
        total_pages: paged.total_pages,
        next_cursor: paged.next_cursor,
        prev_cursor: paged.prev_cursor,
    })
}

pub fn list_payments_with_summary(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaymentsPageResponse> {
    if conn.is_autocommit() {
        let snapshot = conn.unchecked_transaction()?;
        let result = payments_register(&snapshot, filter, false, None, true)?;
        snapshot.commit()?;
        Ok(result)
    } else {
        payments_register(conn, filter, false, None, false)
    }
}

pub(crate) fn list_payments_in_authorized_snapshot(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaymentsPageResponse> {
    payments_register(conn, filter, false, None, true)
}

pub(crate) fn payments_register_for_export(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaymentsPageResponse> {
    payments_register(conn, filter, true, None, false)
}

#[derive(Default)]
pub(crate) struct PaymentTotalsCache {
    entry: Option<(String, String, Vec<SqlValue>, (i64, i64, i64))>,
}

pub(crate) fn list_payments_cached(
    conn: &Connection,
    filter: &TransactionFilter,
    cache: &mut PaymentTotalsCache,
) -> AppResult<PaymentsPageResponse> {
    payments_register(conn, filter, false, Some(cache), true)
}

fn payment_rollup_supports(filter: &TransactionFilter) -> AppResult<bool> {
    if [&filter.customer_id, &filter.search, &filter.product_id, &filter.product_name]
        .into_iter()
        .any(|value| value.as_deref().is_some_and(|text| !text.trim().is_empty()))
    {
        return Ok(false);
    }
    let start = filter.start_date.as_deref().map(str::trim).filter(|text| !text.is_empty());
    let end = filter.end_date.as_deref().map(str::trim).filter(|text| !text.is_empty());
    let bounds = [
        start.map(ist_start_of_day_epoch_ms).transpose()?,
        end.map(ist_end_exclusive_epoch_ms).transpose()?,
    ];
    Ok(bounds.into_iter().flatten().all(|epoch| epoch.rem_euclid(86_400_000) == 66_600_000))
}

fn payments_register(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
    cache: Option<&mut PaymentTotalsCache>,
    cache_allowed: bool,
) -> AppResult<PaymentsPageResponse> {
    let mut pay_filter = filter.clone();
    pay_filter.only_payments = Some(false);
    pay_filter.category = Some("PAYMENT_OR_INLINE".to_string());
    if matches_all_notes(pay_filter.search.as_deref()) {
        pay_filter.search = None;
    }

    let search_page = active_search_page(conn, &pay_filter, all_matches, ActiveRegister::Payments, cache_allowed)?;
    let include_reversed = pay_filter.include_reversed.unwrap_or(true);
    let mut sum_filter = pay_filter.clone();
    sum_filter.include_reversed = Some(false);
    let (sum_from, sum_where_sql, sum_binds) = transaction_input(&sum_filter, false)?;
    let load_totals = || {
        if payment_rollup_supports(&sum_filter)? {
            return Ok::<_, AppError>(conn.query_row(
                &format!(
                    "SELECT COALESCE(SUM(row_count), 0), COALESCE(SUM(receipt_paise), 0),
                            COALESCE(SUM(disbursement_paise), 0)
                     FROM (SELECT *, bucket_epoch_ms AS tx_date_epoch_ms,
                                  0 AS is_reversed, 'PAYMENT' AS doc_kind, 1 AS paid_amount_paise
                           FROM payment_daily_rollups) t {sum_where_sql}"
                ),
                rusqlite::params_from_iter(sum_binds.iter()),
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?);
        }
        Ok(conn.query_row(
        &format!(
            "SELECT
                COUNT(*),
                COALESCE(SUM(CASE
                    WHEN t.category = 'PAYMENT' AND t.transaction_type = 'received' THEN t.amount_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.paid_amount_paise
                    ELSE 0 END), 0),
                COALESCE(SUM(CASE
                    WHEN t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent') THEN t.amount_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'received' THEN t.paid_amount_paise
                    ELSE 0 END), 0)
             {sum_from}
             {sum_where_sql}"
        ),
        rusqlite::params_from_iter(sum_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    };
    let (active_count, total_receipts_paise, total_disbursements_paise) = if let Some(page) = &search_page {
        (page.count, page.first_total, page.second_total)
    } else if let Some(cache) = cache {
        match &cache.entry {
            Some((from, sql, binds, totals))
                if *from == sum_from && *sql == sum_where_sql && *binds == sum_binds => *totals,
            _ => {
                let totals = load_totals()?;
                cache.entry = Some((sum_from, sum_where_sql, sum_binds, totals));
                totals
            }
        }
    } else {
        load_totals()?
    };
    let known_total = if !include_reversed {
        Some(active_count)
    } else {
        None
    };
    let page_ids = if let Some(page) = &search_page {
        pay_filter.search = None;
        Some(page.ids.as_str())
    } else {
        (known_total == Some(0)).then_some("[]")
    };
    let paged = query_transactions(conn, &pay_filter, all_matches, known_total, page_ids)?;

    let (historical_receipts_paise, historical_disbursements_paise): (i64, i64) = if filter
        .customer_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|v| !v.is_empty())
        || filter
            .search
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty())
    {
        (0, 0)
    } else {
        let mut h_clauses = vec!["1=1".to_string()];
        let mut h_binds: Vec<SqlValue> = Vec::new();
        if let Some(ref s) = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            h_binds.push(SqlValue::Integer(ist_start_of_day_epoch_ms(s)?));
            h_clauses.push(format!("summary_date_epoch_ms >= ?{}", h_binds.len()));
        }
        if let Some(ref e) = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            h_binds.push(SqlValue::Integer(ist_end_exclusive_epoch_ms(e)?));
            h_clauses.push(format!("summary_date_epoch_ms < ?{}", h_binds.len()));
        }
        if let Some(ref pm) = filter.payment_method.as_deref().map(str::trim).filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("ALL")) {
            h_binds.push(SqlValue::Text(pm.to_lowercase()));
            h_clauses.push(format!("LOWER(payment_method) = ?{}", h_binds.len()));
        }
        let (hr, hd): (i64, i64) = conn.query_row(
            &format!(
                "SELECT
                    COALESCE(SUM(payments_received_paise + sales_sent_paid_paise), 0),
                    COALESCE(SUM(payments_given_paise + products_received_paid_paise), 0)
                 FROM historical_tx_daily_summaries WHERE {}",
                h_clauses.join(" AND ")
            ),
            rusqlite::params_from_iter(h_binds.iter()),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        match filter.transaction_type.as_deref().map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("received") | Some("payment_received") => (hr, 0),
            Some("paid") | Some("sent") | Some("payment_given") => (0, hd),
            _ => (hr, hd),
        }
    };

    let combined_receipts = total_receipts_paise + historical_receipts_paise;
    let combined_disbursements = total_disbursements_paise + historical_disbursements_paise;

    Ok(PaymentsPageResponse {
        data: paged.data,
        summary: PaymentSummaryStats {
            total_receipts_paise,
            total_disbursements_paise,
            net_cashflow_paise: combined_receipts - combined_disbursements,
            historical_receipts_paise,
            historical_disbursements_paise,
        },
        total: paged.total,
        page: paged.page,
        limit: paged.limit,
        total_pages: paged.total_pages,
        next_cursor: paged.next_cursor,
        prev_cursor: paged.prev_cursor,
    })
}

pub fn attach_receipt_to_transaction(
    conn: &mut Connection,
    tx_id: &str,
    attachment_id: &str,
) -> AppResult<()> {
    let exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM transactions WHERE id = ?1",
        [tx_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::NotFound("Transaction not found".into()));
    }
    let att_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
        [attachment_id],
        |r| r.get(0),
    )?;
    if !att_exists {
        return Err(AppError::NotFound("Attachment not found".into()));
    }
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE attachments SET status = 'COMMITTED' WHERE id = ?1",
        [attachment_id],
    )?;
    tx.execute(
        "UPDATE transactions SET receipt_attachment_id = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3",
        params![attachment_id, Utc::now().to_rfc3339(), tx_id],
    )?;
    tx.commit()?;
    Ok(())
}

fn transaction_by_id_sql() -> String {
    format!(
        "SELECT {TX_SELECT_COLS}
                 FROM transactions t INDEXED BY sqlite_autoindex_transactions_1
                 CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
                 WHERE t.id = ?1"
    )
}

pub fn get_transaction_by_id(conn: &Connection, id: &str) -> AppResult<TransactionRecord> {
    let mut rec = conn
        .query_row(
            &transaction_by_id_sql(),
            [id],
            map_tx_row,
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Transaction not found".into()))?;
    if rec.category == "SALE" {
        rec.items = load_transaction_items(conn, &rec.id)?;
    }
    Ok(rec)
}

fn short_weekday_ist(d: NaiveDate) -> &'static str {
    match d.weekday() {
        chrono::Weekday::Mon => "Mon",
        chrono::Weekday::Tue => "Tue",
        chrono::Weekday::Wed => "Wed",
        chrono::Weekday::Thu => "Thu",
        chrono::Weekday::Fri => "Fri",
        chrono::Weekday::Sat => "Sat",
        chrono::Weekday::Sun => "Sun",
    }
}

pub fn get_entry_activity(
    conn: &Connection,
    filter: &EntryActivityFilter,
) -> AppResult<EntryActivityResponse> {
    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();
    get_entry_activity_as_of(conn, filter, today_ist)
}

pub fn get_entry_activity_as_of(
    conn: &Connection,
    filter: &EntryActivityFilter,
    today_ist: NaiveDate,
) -> AppResult<EntryActivityResponse> {
    purge_expired_entry_activity_at(conn, today_ist)?;
    read_entry_activity_as_of(conn, filter, today_ist)
}

pub(crate) fn read_entry_activity(
    conn: &Connection,
    filter: &EntryActivityFilter,
) -> AppResult<EntryActivityResponse> {
    read_entry_activity_as_of(conn, filter, Utc::now().with_timezone(&Kolkata).date_naive())
}

const ENTRY_DAILY_TOTALS_SQL: &str = "WITH daily AS MATERIALIZED (
                 SELECT e.entry_date_ist AS day, COUNT(*) AS entries,
                     COALESCE(SUM(CASE WHEN t.category = 'SALE' AND t.transaction_type = 'sent'
                         THEN t.amount_paise END) FILTER (WHERE e.entry_date_ist BETWEEN ?3 AND ?4), 0) AS sold,
                     COALESCE(SUM(CASE
                         WHEN t.category = 'PAYMENT' AND t.transaction_type = 'received' THEN t.amount_paise
                         WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.paid_amount_paise
                     END) FILTER (WHERE e.entry_date_ist BETWEEN ?3 AND ?4), 0) AS paid_in,
                     COALESCE(SUM(CASE WHEN t.category = 'SALE' AND t.transaction_type = 'received'
                         THEN t.amount_paise END) FILTER (WHERE e.entry_date_ist BETWEEN ?3 AND ?4), 0) AS purchased,
                     COALESCE(SUM(CASE
                         WHEN t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent') THEN t.amount_paise
                         WHEN t.category = 'SALE' AND t.transaction_type = 'received' THEN t.paid_amount_paise
                     END) FILTER (WHERE e.entry_date_ist BETWEEN ?3 AND ?4), 0) AS paid_out
                 FROM entry_activity_log e INDEXED BY idx_entry_activity_date_seq
                 CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = e.tx_id
                 WHERE e.entry_date_ist BETWEEN ?1 AND ?2 AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
                 GROUP BY e.entry_date_ist
             ), summary AS (
                 SELECT COALESCE(SUM(sold), 0), COALESCE(SUM(paid_in), 0),
                        COALESCE(SUM(purchased), 0), COALESCE(SUM(paid_out), 0),
                        COALESCE(SUM(entries), 0)
                 FROM daily WHERE day BETWEEN ?3 AND ?4
             )
             SELECT daily.day, daily.entries, summary.*
             FROM summary LEFT JOIN daily ON TRUE";

fn read_entry_activity_as_of(
    conn: &Connection,
    filter: &EntryActivityFilter,
    today_ist: NaiveDate,
) -> AppResult<EntryActivityResponse> {
    let t0 = Instant::now();
    let window_start = today_ist - Duration::days(6);
    let window_start_ist = window_start.format("%Y-%m-%d").to_string();
    let window_end_ist = today_ist.format("%Y-%m-%d").to_string();

    let mode = match filter
        .mode
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("week") => "week".to_string(),
        _ => "day".to_string(),
    };

    let selected_date = match filter
        .date_ist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let parsed = NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
                AppError::Validation("Invalid entry date format. Expected YYYY-MM-DD.".into())
            })?;
            if parsed < window_start || parsed > today_ist {
                today_ist
            } else {
                parsed
            }
        }
        None => today_ist,
    };
    let selected_date_ist = selected_date.format("%Y-%m-%d").to_string();

    let (query_start, query_end) = if mode == "week" {
        (&window_start_ist, &window_end_ist)
    } else {
        (&selected_date_ist, &selected_date_ist)
    };

    // Read the active Entry window once. The day tabs count every active
    // posting in the window, while amounts cover the selected day or week.
    let mut day_counts: HashMap<String, i64> = HashMap::with_capacity(7);
    let (product_sent_paise, payment_received_paise, product_received_paise, payment_given_paise, total) = {
        let mut stmt = conn.prepare(ENTRY_DAILY_TOTALS_SQL)?;
        let mut rows = stmt.query(params![&window_start_ist, &window_end_ist, query_start, query_end])?;
        let mut totals = (0, 0, 0, 0, 0);
        while let Some(row) = rows.next()? {
            if let Some(day) = row.get::<_, Option<String>>(0)? {
                day_counts.insert(day, row.get(1)?);
            }
            totals = (row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?);
        }
        totals
    };

    let mut available_days = Vec::with_capacity(7);
    for offset in (0..=6).rev() {
        let d = today_ist - Duration::days(offset);
        let date_str = d.format("%Y-%m-%d").to_string();
        let label = if offset == 0 {
            "Today".to_string()
        } else if offset == 1 {
            "Yesterday".to_string()
        } else {
            d.format("%d-%m-%Y").to_string()
        };
        available_days.push(EntryDayTab {
            count: day_counts.get(&date_str).copied().unwrap_or(0),
            date_ist: date_str,
            label,
            weekday: short_weekday_ist(d).to_string(),
        });
    }

    let is_asc = filter
        .sort_dir
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("asc"));
    let limit = filter.limit.unwrap_or(200).clamp(1, 500);
    let page = filter.page.unwrap_or(1).max(1);
    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    // Load closed financial periods once (in memory) to evaluate edit eligibility with zero N+1 queries
    let closed_periods: Vec<(String, String, String)> = {
        let mut cp_st = conn.prepare(
            "SELECT label, start_date, end_date FROM closed_financial_periods ORDER BY end_date DESC",
        )?;
        let rows = cp_st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let (cursor_clause, binds, offset) = match filter.cursor_seq {
        Some(cseq) => {
            let op = if is_asc { ">" } else { "<" };
            (
                format!("AND e.entry_seq {op} ?3"),
                vec![
                    SqlValue::Text(query_start.clone()),
                    SqlValue::Text(query_end.clone()),
                    SqlValue::Integer(cseq),
                    SqlValue::Integer(limit + 1),
                ],
                None,
            )
        }
        None => {
            let off = crate::services::calc_page_offset(page, limit)?;
            (
                String::new(),
                vec![
                    SqlValue::Text(query_start.clone()),
                    SqlValue::Text(query_end.clone()),
                    SqlValue::Integer(limit + 1),
                    SqlValue::Integer(off),
                ],
                Some(off),
            )
        }
    };

    let order_sql = if mode == "week" {
        let dir = if is_asc { "ASC" } else { "DESC" };
        format!("e.entry_date_ist {dir}, e.entry_seq {dir}")
    } else if is_asc {
        "e.entry_seq ASC".to_string()
    } else {
        "e.entry_seq DESC".to_string()
    };

    let limit_offset_sql = if offset.is_some() {
        "LIMIT ?3 OFFSET ?4"
    } else {
        "LIMIT ?4"
    };

    // Single indexed join query for Entry items (no N+1 customer/invoice queries)
    let page_sql = format!(
        "SELECT {TX_SELECT_COLS}, e.entry_seq, e.entry_date_ist, e.entered_at, c.legal_hold
         FROM entry_activity_log e INDEXED BY idx_entry_activity_date_seq
         CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = e.tx_id
         CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
         WHERE e.entry_date_ist >= ?1 AND e.entry_date_ist <= ?2
           AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
           {cursor_clause}
         ORDER BY {order_sql}
         {limit_offset_sql}"
    );

    let mut page_stmt = conn.prepare(&page_sql)?;
    let mut fetched: Vec<(i64, String, String, i64, TransactionRecord)> = page_stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            let rec = map_tx_row(r)?;
            let entry_seq: i64 = r.get(29)?;
            let entry_date_ist: String = r.get(30)?;
            let entered_at: String = r.get(31)?;
            let legal_hold: i64 = r.get(32)?;
            Ok((entry_seq, entry_date_ist, entered_at, legal_hold, rec))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let has_more = (fetched.len() as i64) > limit;
    if has_more {
        fetched.truncate(limit as usize);
    }

    // Query 4: Batch-load all SALE transaction_items in one query
    let sale_ids: Vec<String> = fetched
        .iter()
        .filter(|(_, _, _, _, r)| r.category == "SALE")
        .map(|(_, _, _, _, r)| r.id.clone())
        .collect();
    let mut items_map = load_transaction_items_batch(conn, &sale_ids)?;

    let mut items = Vec::with_capacity(fetched.len());
    for (entry_seq, entry_date_ist, entered_at, legal_hold, mut rec) in fetched {
        if rec.category == "SALE" {
            if let Some(lines) = items_map.remove(&rec.id) {
                rec.items = lines;
            }
        }
        let edit_disabled_reason = if rec.is_reversed || rec.doc_kind == "REVERSAL" {
            Some("Reversed transactions cannot be edited".to_string())
        } else if !matches!(rec.category.as_str(), "SALE" | "PAYMENT") {
            Some("Adjustments and opening balances must be reversed instead of edited".to_string())
        } else if let Some(ref inv) = rec.linked_invoice_number {
            Some(format!("Linked to statutory invoice {inv}"))
        } else if legal_hold != 0 {
            Some("Customer is under Legal Hold".to_string())
        } else if let Some((label, _, _)) = closed_periods
            .iter()
            .find(|(_, start, end)| rec.tx_date >= *start && rec.tx_date <= *end)
        {
            Some(format!("Locked inside closed period '{label}'"))
        } else {
            None
        };
        let can_edit = edit_disabled_reason.is_none();
        items.push(EntryActivityItem {
            entry_seq,
            entry_date_ist,
            entered_at,
            can_edit,
            edit_disabled_reason,
            tx: rec,
        });
    }

    let next_cursor_seq = if has_more {
        items.last().map(|it| it.entry_seq)
    } else {
        None
    };

    Ok(EntryActivityResponse {
        mode,
        selected_date_ist,
        window_start_ist,
        window_end_ist,
        available_days,
        summary: EntryActivitySummary {
            product_sent_paise,
            payment_received_paise,
            product_received_paise,
            payment_given_paise,
            total_entries: total,
        },
        data: items,
        total,
        page,
        limit,
        total_pages,
        next_cursor_seq,
        has_more,
        query_elapsed_us: t0.elapsed().as_micros() as i64,
    })
}


#[cfg(test)]
mod page_hydration_plan_tests {
    use super::*;

    #[test]
    fn point_hydration_and_entry_use_key_seeks_with_stale_statistics() {
        let temp = tempfile::tempdir().unwrap();
        let paths = crate::db::DbPaths::from_data_dir(temp.path().join("db")).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        crate::db::seed_defaults(&conn, "unused").unwrap();
        conn.execute_batch("ANALYZE;").unwrap();
        let point_sql = format!("EXPLAIN QUERY PLAN {}", transaction_by_id_sql());
        let totals_sql = format!("EXPLAIN QUERY PLAN {ENTRY_DAILY_TOTALS_SQL}");
        let read_plan = |sql: &str, bound: &[&str]| {
            conn.prepare(sql).unwrap()
                .query_map(rusqlite::params_from_iter(bound.iter()), |row| row.get::<_, String>(3))
                .unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap().join("\n")
        };
        for stale in [false, true] {
            if stale {
                conn.execute_batch(
                    "DELETE FROM sqlite_stat1 WHERE tbl IN ('transactions','customers','entry_activity_log');
                     INSERT INTO sqlite_stat1 VALUES
                       ('transactions','idx_tx_cust_date','1 1 1 1 1'),
                       ('transactions','sqlite_autoindex_transactions_1','1 1'),
                       ('customers','sqlite_autoindex_customers_1','1 1'),
                       ('entry_activity_log','idx_entry_activity_date_seq','290 42 1 1');
                     ANALYZE sqlite_schema;",
                ).unwrap();
            }
            let point = read_plan(&point_sql, &["synthetic-posting"]);
            assert!(point.contains("SEARCH t USING INDEX sqlite_autoindex_transactions_1"), "{point}");
            assert!(point.contains("SEARCH c USING INDEX sqlite_autoindex_customers_1"), "{point}");
            let totals = read_plan(&totals_sql, &["2026-04-01", "2026-04-07", "2026-04-01", "2026-04-07"]);
            assert!(totals.contains("SEARCH e USING COVERING INDEX idx_entry_activity_date_seq"), "{totals}");
            assert!(totals.contains("SEARCH t USING INDEX sqlite_autoindex_transactions_1"), "{totals}");
            assert!(!totals.lines().any(|line| line.starts_with("SCAN t")), "{totals}");
        }
    }

    #[test]
    fn selected_postings_are_loaded_by_primary_key() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::HISAB_INITIAL_SQL).unwrap();
        let sql = format!(
            "EXPLAIN QUERY PLAN SELECT t.id, c.name {} CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id",
            posting_ids_from_sql(1)
        );
        let plan = conn.prepare(&sql).unwrap()
            .query_map(["[]"], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains("SEARCH t USING INDEX sqlite_autoindex_transactions_1") || step.contains("SEARCH t USING COVERING INDEX sqlite_autoindex_transactions_1")), "{plan:?}");
        assert!(plan.iter().any(|step| step.contains("SEARCH c USING INDEX sqlite_autoindex_customers_1")), "{plan:?}");
        assert!(!plan.iter().any(|step| step == "SCAN t" || step.starts_with("SCAN t ")), "{plan:?}");
    }
}

#[cfg(test)]
mod filter_contract {
    use super::*;
    #[test]
    fn opening_alias_never_broadens_the_ledger() {
        let clause = |kind: &str| build_transaction_where_clause(&TransactionFilter {
            transaction_type: Some(kind.into()), ..Default::default()
        });
        assert_eq!(clause("opening").unwrap(), clause("opening_balance").unwrap());
        assert!(clause("opening_balance").unwrap().0.contains("OPENING"));
        assert!(clause("unknown_kind").is_err());
    }
}

#[cfg(test)]
mod bounded_register_tests {
    use super::*;

    #[test]
    fn complete_direction_and_export_cross_public_page_boundary() {
        let temp = tempfile::tempdir().unwrap();
        let paths = crate::db::DbPaths::from_data_dir(temp.path().join("profile")).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        crate::db::seed_defaults(&conn, "unused").unwrap();
        conn.execute("INSERT INTO customers(id,name,name_lower,created_at_epoch_ms,created_at,updated_at) VALUES ('p','Boundary party','boundary party',0,'2026-01-01','2026-01-01')", []).unwrap();
        let filter = TransactionFilter {
            search: Some("Boundary party".into()), include_reversed: Some(false),
            transaction_type: Some("received".into()), ..Default::default()
        };
        let tx = conn.transaction().unwrap();
        for i in 0..=4096 {
            tx.execute("INSERT INTO transactions(id,customer_id,tx_date,tx_date_epoch_ms,category,transaction_type,
                amount_paise,paid_amount_paise,created_at,updated_at)
                VALUES (?1,'p','2026-01-01',?2,'SALE',?3,105,19,'2026-01-01','2026-01-01')",
                rusqlite::params![format!("t{i}"), i as i64, if i < 201 { "received" } else { "sent" }]).unwrap();
            if matches!(i, 199 | 200 | 4095 | 4096) {
                if i == 200 {
                    let next = TransactionFilter {
                        category: Some("PAYMENT_OR_INLINE".into()),
                        transaction_type: None,
                        page: Some(2),
                        limit: Some(50),
                        cursor_epoch_ms: Some(151),
                        cursor_created_at: Some("2026-01-01".into()),
                        cursor_id: Some("t151".into()),
                        cursor_dir: Some("next".into()),
                        ..filter.clone()
                    };
                    assert!(active_search_page(&tx, &next, false, ActiveRegister::Payments, false)
                        .unwrap().is_some());
                    let second = list_payments_with_summary(&tx, &next).unwrap();
                    assert_eq!(second.data.len(), 50);
                    assert_eq!(second.data[0].id, "t150");
                    assert_eq!(second.data[49].id, "t101");
                    let back = TransactionFilter {
                        page: Some(1),
                        cursor_epoch_ms: Some(150),
                        cursor_id: Some("t150".into()),
                        cursor_dir: Some("prev".into()),
                        ..next
                    };
                    let first = list_payments_with_summary(&tx, &back).unwrap();
                    assert_eq!(first.data.len(), 50);
                    assert_eq!(first.data[0].id, "t200");
                    assert_eq!(first.data[49].id, "t151");
                }
                let indexed = active_search_page(&tx, &filter, true, ActiveRegister::Sales, false).unwrap();
                assert_eq!(indexed.is_some(), i < 4096, "candidate count {}", i + 1);
                let export = sales_register_for_export(&tx, &filter).unwrap();
                let n = (i + 1).min(201);
                assert_eq!(export.data.len(), n);
                assert_eq!(export.received_total_paise, n as i64 * 105);
                assert_eq!(export.sent_total_paise, 0);
                for (rank, row) in export.data.iter().enumerate() {
                    assert_eq!(row.id, format!("t{}", n - rank - 1));
                }
            }
        }
    }
}
