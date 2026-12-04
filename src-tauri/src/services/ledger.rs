use crate::error::{AppError, AppResult};
use crate::models::{
    CreatePaymentInput, CreateSaleInput, PaginatedResponse, PaymentSummaryStats,
    PaymentsPageResponse, TransactionFilter, TransactionItemDto, TransactionItemLinkInfo,
    TransactionRecord,
};
use crate::services::{
    calc_line_amount_paise, ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date,
};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};

fn load_transaction_items(
    conn: &Connection,
    tx_id: &str,
) -> AppResult<(Vec<TransactionItemDto>, Vec<TransactionItemLinkInfo>)> {
    let mut stmt = conn.prepare(
        "SELECT name, qty_milli, price_paise, item_id, hsn_code, discount_paise,
                unit_cost_paise, cogs_paise, returned_qty_milli, id
         FROM transaction_items
         WHERE transaction_id = ?1 ORDER BY line_order ASC",
    )?;
    let mut items = Vec::new();
    let mut links = Vec::new();
    let rows = stmt
        .query_map([tx_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for (name, qty_milli, price_paise, item_id, hsn_code, discount_paise, unit_cost_paise, cogs_paise, returned_qty_milli, line_id) in rows {
        items.push(TransactionItemDto {
            name: name.clone(),
            qty_milli,
            price_paise,
        });
        links.push(TransactionItemLinkInfo {
            line_id,
            item_id,
            name,
            qty_milli,
            price_paise,
            hsn_code,
            discount_paise,
            unit_cost_paise,
            cogs_paise,
            returned_qty_milli,
        });
    }
    Ok((items, links))
}

pub fn get_transaction_by_id(conn: &Connection, tx_id: &str) -> AppResult<TransactionRecord> {
    let row = conn
        .query_row(
            "SELECT t.id, t.customer_id, c.name, t.tx_date, t.category, t.transaction_type,
                    t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                    t.payment_method, t.notes, t.receipt_attachment_id, t.created_at,
                    t.doc_kind, t.is_reversed, t.reversal_of_tx_id, t.linked_sale_tx_id,
                    t.subtotal_paise, t.discount_paise, t.outward_freight_paise,
                    t.inward_freight_paise, t.total_cogs_paise, t.gross_profit_paise, t.cost_status
             FROM transactions t
             JOIN customers c ON c.id = t.customer_id
             WHERE t.id = ?1",
            [tx_id],
            |r| {
                Ok(TransactionRecord {
                    id: r.get(0)?,
                    customer_id: r.get(1)?,
                    customer_name: r.get(2)?,
                    tx_date: r.get(3)?,
                    category: r.get(4)?,
                    transaction_type: r.get(5)?,
                    amount_paise: r.get(6)?,
                    paid_amount_paise: r.get(7)?,
                    transportation_cost_paise: r.get(8)?,
                    payment_method: r.get(9)?,
                    notes: r.get(10)?,
                    receipt_attachment_id: r.get(11)?,
                    items: Vec::new(),
                    created_at: r.get(12)?,
                    doc_kind: r.get(13)?,
                    is_reversed: r.get::<_, i64>(14)? != 0,
                    reversal_of_tx_id: r.get(15)?,
                    linked_sale_tx_id: r.get(16)?,
                    subtotal_paise: r.get(17)?,
                    discount_paise: r.get(18)?,
                    outward_freight_paise: r.get(19)?,
                    inward_freight_paise: r.get(20)?,
                    total_cogs_paise: r.get(21)?,
                    gross_profit_paise: r.get(22)?,
                    cost_status: r.get(23)?,
                    item_links: Vec::new(),
                })
            },
        )
        .optional()?;

    let Some(mut tx) = row else {
        return Err(AppError::NotFound("Transaction not found".into()));
    };
    if tx.category != "PAYMENT" {
        let (items, links) = load_transaction_items(conn, &tx.id)?;
        tx.items = items;
        tx.item_links = links;
    }
    Ok(tx)
}

pub fn create_sale(conn: &mut Connection, input: CreateSaleInput) -> AppResult<(TransactionRecord, bool)> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (created, is_new) = create_sale_in_tx(&tx, input)?;
    tx.commit()?;
    Ok((created, is_new))
}

pub fn create_sale_in_tx(
    conn: &Connection,
    input: CreateSaleInput,
) -> AppResult<(TransactionRecord, bool)> {
    if input.idempotency_key.trim().len() < 8 || input.idempotency_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key is required for financial writes".into(),
        ));
    }
    if !matches!(input.sale_type.as_str(), "sent" | "received") {
        return Err(AppError::Validation(
            "saleType must be 'sent' or 'received'".into(),
        ));
    }
    if input.items.is_empty() || input.items.len() > 100 {
        return Err(AppError::Validation(
            "Between 1 and 100 line items are required".into(),
        ));
    }
    if input.transportation_cost_paise < 0 || input.paid_amount_paise < 0 {
        return Err(AppError::Validation(
            "Transportation cost and paid amount cannot be negative".into(),
        ));
    }

    let mut subtotal_paise: i64 = 0;
    let mut cleaned_items = Vec::with_capacity(input.items.len());
    for item in &input.items {
        let name = item.name.trim().to_string();
        if name.is_empty() || name.len() > 200 {
            return Err(AppError::Validation(
                "Each item must have a valid name (1-200 chars)".into(),
            ));
        }
        if item.qty_milli <= 0 || item.price_paise <= 0 {
            return Err(AppError::Validation(
                "Each item must have positive quantity and price".into(),
            ));
        }
        let line_paise = calc_line_amount_paise(item.qty_milli, item.price_paise)?;
        subtotal_paise = subtotal_paise
            .checked_add(line_paise)
            .ok_or_else(|| AppError::Validation("Sale total overflow".into()))?;
        cleaned_items.push(TransactionItemDto {
            name,
            qty_milli: item.qty_milli,
            price_paise: item.price_paise,
        });
    }

    let total_paise = subtotal_paise
        .checked_add(input.transportation_cost_paise)
        .ok_or_else(|| AppError::Validation("Sale total overflow".into()))?;
    if input.paid_amount_paise > total_paise {
        return Err(AppError::Validation(
            "Paid amount cannot exceed sale amount".into(),
        ));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let idem_key = input.idempotency_key.trim().to_string();

    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM transactions WHERE idempotency_key = ?1",
            [&idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        let existing = get_transaction_by_id(conn, &existing_id)?;
        return Ok((existing, false));
    }

    let party_role: Option<String> = conn
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            [&input.customer_id],
            |r| r.get(0),
        )
        .optional()?;
    match party_role.as_deref() {
        None => return Err(AppError::NotFound("Customer not found".into())),
        Some("SUPPLIER") => {
            return Err(AppError::Validation(
                "Selected party is marked as Supplier only. Use Supplier Payment instead.".into(),
            ));
        }
        _ => {}
    }

    if let Some(ref att_id) = input.receipt_attachment_id {
        let att_exists: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            [att_id],
            |r| r.get(0),
        )?;
        if !att_exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
    }

    let tx_id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    let payment_method = if input.paid_amount_paise > 0 {
        Some("cash")
    } else {
        None
    };

    conn.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
            amount_paise, paid_amount_paise, transportation_cost_paise, outward_freight_paise,
            subtotal_paise, payment_method, notes, receipt_attachment_id, idempotency_key,
            doc_kind, cost_status, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, 'SALE', ?5, ?6, ?7, ?8, ?8, ?9, ?10, '', ?11, ?12, 'SALE', 'MISSING_COST', ?13, ?13)",
        params![
            tx_id,
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.sale_type,
            total_paise,
            input.paid_amount_paise,
            input.transportation_cost_paise,
            subtotal_paise,
            payment_method,
            input.receipt_attachment_id,
            idem_key,
            now_str
        ],
    )?;

    for (idx, item) in cleaned_items.iter().enumerate() {
        conn.execute(
            "INSERT INTO transaction_items (transaction_id, line_order, name, qty_milli, price_paise)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![tx_id, idx as i64, item.name, item.qty_milli, item.price_paise],
        )?;
    }

    let delta = total_paise - input.paid_amount_paise;
    let (inc_purchase, inc_paid, inc_due) = if input.sale_type == "received" {
        (0i64, 0i64, -delta)
    } else {
        (total_paise, input.paid_amount_paise, delta)
    };

    conn.execute(
        "UPDATE customers SET
            total_purchase_paise = total_purchase_paise + ?1,
            total_paid_paise = total_paid_paise + ?2,
            current_due_paise = current_due_paise + ?3,
            updated_at = ?4
         WHERE id = ?5",
        params![inc_purchase, inc_paid, inc_due, now_str, input.customer_id],
    )?;

    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('SALE_CREATED', 'transactions', ?1, ?2, ?3)",
        params![
            tx_id,
            serde_json::json!({
                "customerId": input.customer_id,
                "amountPaise": total_paise,
                "paidAmountPaise": input.paid_amount_paise,
                "saleType": input.sale_type
            })
            .to_string(),
            now_str
        ],
    )?;

    // Post balanced Double-Entry GL journal entry (legacy create_sale path)
    let cash_acc = crate::services::accounting::cash_or_bank_account(payment_method.as_deref());
    let mut gl_lines = Vec::new();
    if input.sale_type == "sent" {
        let ar_delta = (total_paise - input.paid_amount_paise).max(0);
        if input.paid_amount_paise > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(
                cash_acc,
                Some(input.customer_id.clone()),
                input.paid_amount_paise,
            ));
        }
        if ar_delta > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(
                crate::services::accounting::ACC_AR,
                Some(input.customer_id.clone()),
                ar_delta,
            ));
        }
        if subtotal_paise > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                crate::services::accounting::ACC_SALES,
                None,
                subtotal_paise,
            ));
        }
        if input.transportation_cost_paise > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                crate::services::accounting::ACC_FREIGHT_RECOVERED,
                None,
                input.transportation_cost_paise,
            ));
        }
    } else {
        let ar_delta = (total_paise - input.paid_amount_paise).max(0);
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_INVENTORY,
            None,
            total_paise,
        ));
        if input.paid_amount_paise > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                cash_acc,
                Some(input.customer_id.clone()),
                input.paid_amount_paise,
            ));
        }
        if ar_delta > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                crate::services::accounting::ACC_AR,
                Some(input.customer_id.clone()),
                ar_delta,
            ));
        }
    }
    if total_paise > 0 && gl_lines.len() >= 2 {
        crate::services::accounting::post_journal_entry_in_tx(
            conn,
            crate::services::accounting::PostJournalInput {
                entry_date: tx_date,
                entry_date_epoch_ms: tx_date_epoch_ms,
                source_type: if input.sale_type == "sent" {
                    "SALE".into()
                } else {
                    "PURCHASE".into()
                },
                source_id: Some(tx_id.clone()),
                narration: format!("Sale ({})", input.sale_type),
                is_complete_cost: input.sale_type != "sent",
                idempotency_key: Some(format!("gl_sale_leg_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    let created = get_transaction_by_id(conn, &tx_id)?;
    Ok((created, true))
}

pub fn create_payment(
    conn: &mut Connection,
    input: CreatePaymentInput,
) -> AppResult<(TransactionRecord, bool)> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (created, is_new) = create_payment_in_tx(&tx, input)?;
    tx.commit()?;
    Ok((created, is_new))
}

pub fn create_payment_in_tx(
    conn: &Connection,
    input: CreatePaymentInput,
) -> AppResult<(TransactionRecord, bool)> {
    if input.idempotency_key.trim().len() < 8 || input.idempotency_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key is required for financial writes".into(),
        ));
    }
    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Payment amount must be positive".into(),
        ));
    }
    if !matches!(input.payment_method.as_str(), "cash" | "upi" | "bank") {
        return Err(AppError::Validation(
            "Payment method must be 'cash', 'upi', or 'bank'".into(),
        ));
    }
    if !matches!(input.payment_type.as_str(), "received" | "paid" | "sent") {
        return Err(AppError::Validation(
            "Payment type must be 'received', 'paid', or 'sent'".into(),
        ));
    }

    let notes = input
        .notes
        .unwrap_or_default()
        .trim()
        .chars()
        .take(500)
        .collect::<String>();
    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let idem_key = input.idempotency_key.trim().to_string();

    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM transactions WHERE idempotency_key = ?1",
            [&idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        let existing = get_transaction_by_id(conn, &existing_id)?;
        return Ok((existing, false));
    }

    let party_role: Option<String> = conn
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            [&input.customer_id],
            |r| r.get(0),
        )
        .optional()?;
    match party_role.as_deref() {
        None => return Err(AppError::NotFound("Customer not found".into())),
        Some("SUPPLIER") => {
            return Err(AppError::Validation(
                "Selected party is marked as Supplier only. Use Supplier Payment instead.".into(),
            ));
        }
        _ => {}
    }

    if let Some(ref att_id) = input.receipt_attachment_id {
        let att_exists: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            [att_id],
            |r| r.get(0),
        )?;
        if !att_exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
    }

    let tx_id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    let doc_kind = if input.payment_type == "received" {
        "PAYMENT_RECEIVED"
    } else {
        "PAYMENT_MADE"
    };

    conn.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
            amount_paise, paid_amount_paise, transportation_cost_paise, payment_method,
            notes, receipt_attachment_id, idempotency_key,
            doc_kind, cost_status, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, 'PAYMENT', ?5, ?6, 0, 0, ?7, ?8, ?9, ?10, ?11, 'NOT_APPLICABLE', ?12, ?12)",
        params![
            tx_id,
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.payment_type,
            input.amount_paise,
            input.payment_method,
            notes,
            input.receipt_attachment_id,
            idem_key,
            doc_kind,
            now_str
        ],
    )?;

    let (inc_paid, inc_due) = if input.payment_type == "received" {
        (input.amount_paise, -input.amount_paise)
    } else {
        (-input.amount_paise, input.amount_paise)
    };

    conn.execute(
        "UPDATE customers SET
            total_paid_paise = total_paid_paise + ?1,
            current_due_paise = current_due_paise + ?2,
            updated_at = ?3
         WHERE id = ?4",
        params![inc_paid, inc_due, now_str, input.customer_id],
    )?;

    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('PAYMENT_CREATED', 'transactions', ?1, ?2, ?3)",
        params![
            tx_id,
            serde_json::json!({
                "customerId": input.customer_id,
                "amountPaise": input.amount_paise,
                "paymentType": input.payment_type,
                "method": input.payment_method
            })
            .to_string(),
            now_str
        ],
    )?;

    // Post balanced Double-Entry GL journal entry
    let cash_acc = crate::services::accounting::cash_or_bank_account(Some(&input.payment_method));
    let gl_lines = if input.payment_type == "received" {
        vec![
            crate::services::accounting::JournalLineInput::debit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
            crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
        ]
    } else {
        vec![
            crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
            crate::services::accounting::JournalLineInput::credit(cash_acc, Some(input.customer_id.clone()), input.amount_paise),
        ]
    };
    crate::services::accounting::post_journal_entry_in_tx(
        conn,
        crate::services::accounting::PostJournalInput {
            entry_date: tx_date,
            entry_date_epoch_ms: tx_date_epoch_ms,
            source_type: "PAYMENT".into(),
            source_id: Some(tx_id.clone()),
            narration: if input.payment_type == "received" {
                "Customer payment received".into()
            } else {
                "Customer payment / refund paid".into()
            },
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_pay_{}", tx_id)),
            lines: gl_lines,
        },
    )?;

    let created = get_transaction_by_id(conn, &tx_id)?;
    Ok((created, true))
}

pub fn attach_receipt_to_transaction(
    conn: &Connection,
    tx_id: &str,
    attachment_id: &str,
) -> AppResult<TransactionRecord> {
    let att_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
        [attachment_id],
        |r| r.get(0),
    )?;
    if !att_exists {
        return Err(AppError::NotFound("Attachment not found".into()));
    }

    let now_str = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE transactions SET receipt_attachment_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![attachment_id, now_str, tx_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("Transaction not found".into()));
    }
    get_transaction_by_id(conn, tx_id)
}

pub fn build_transaction_where_clause(filter: &TransactionFilter) -> AppResult<(String, Vec<SqlValue>)> {
    let mut clauses = Vec::new();
    let mut bind_vals: Vec<SqlValue> = Vec::new();

    if let Some(ref cid) = filter.customer_id {
        if !cid.trim().is_empty() {
            let idx = bind_vals.len() + 1;
            clauses.push(format!("t.customer_id = ?{idx}"));
            bind_vals.push(SqlValue::Text(cid.trim().to_string()));
        }
    }

    if filter.only_payments.unwrap_or(false) {
        clauses.push("t.category = 'PAYMENT'".to_string());
    } else if let Some(ref cat) = filter.category {
        match cat.as_str() {
            "SALE" => clauses.push("t.category = 'SALE'".to_string()),
            "PURCHASE" => clauses.push("t.category = 'PURCHASE'".to_string()),
            "SALES_RETURN" => clauses.push("t.category = 'SALES_RETURN'".to_string()),
            "PURCHASE_RETURN" => clauses.push("t.category = 'PURCHASE_RETURN'".to_string()),
            "PAYMENT" => clauses.push("t.category = 'PAYMENT'".to_string()),
            "PAYMENT_OR_SPLIT" => {
                clauses.push(
                    "(t.category = 'PAYMENT' OR (t.category IN ('SALE','PURCHASE') AND t.paid_amount_paise > 0))"
                        .to_string(),
                );
            }
            _ => {}
        }
    }

    let start_str = filter
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let end_str = filter
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let (Some(s), Some(e)) = (start_str, end_str) {
        if s > e {
            return Err(AppError::Validation(
                "Start date cannot be after end date".into(),
            ));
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

pub fn list_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    let page = filter.page.unwrap_or(1).max(1);
    let limit = filter.limit.unwrap_or(25).clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals) = build_transaction_where_clause(filter)?;
    let count_sql = format!("SELECT COUNT(*) FROM transactions t {where_sql}");
    let total: i64 = conn.query_row(
        &count_sql,
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let query_sql = format!(
        "SELECT t.id, t.customer_id, c.name, t.tx_date, t.category, t.transaction_type,
                t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                t.payment_method, t.notes, t.receipt_attachment_id, t.created_at,
                t.doc_kind, t.is_reversed, t.reversal_of_tx_id, t.linked_sale_tx_id,
                t.subtotal_paise, t.discount_paise, t.outward_freight_paise,
                t.inward_freight_paise, t.total_cogs_paise, t.gross_profit_paise, t.cost_status
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );

    let mut stmt = conn.prepare(&query_sql)?;
    let mut records = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok(TransactionRecord {
                id: r.get(0)?,
                customer_id: r.get(1)?,
                customer_name: r.get(2)?,
                tx_date: r.get(3)?,
                category: r.get(4)?,
                transaction_type: r.get(5)?,
                amount_paise: r.get(6)?,
                paid_amount_paise: r.get(7)?,
                transportation_cost_paise: r.get(8)?,
                payment_method: r.get(9)?,
                notes: r.get(10)?,
                receipt_attachment_id: r.get(11)?,
                items: Vec::new(),
                created_at: r.get(12)?,
                doc_kind: r.get(13)?,
                is_reversed: r.get::<_, i64>(14)? != 0,
                reversal_of_tx_id: r.get(15)?,
                linked_sale_tx_id: r.get(16)?,
                subtotal_paise: r.get(17)?,
                discount_paise: r.get(18)?,
                outward_freight_paise: r.get(19)?,
                inward_freight_paise: r.get(20)?,
                total_cogs_paise: r.get(21)?,
                gross_profit_paise: r.get(22)?,
                cost_status: r.get(23)?,
                item_links: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for rec in &mut records {
        if rec.category != "PAYMENT" {
            let (items, links) = load_transaction_items(conn, &rec.id)?;
            rec.items = items;
            rec.item_links = links;
        }
    }

    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    Ok(PaginatedResponse {
        data: records,
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn list_payments_with_summary(
    conn: &Connection,
    customer_id: Option<&str>,
    page: i64,
    limit: i64,
) -> AppResult<PaymentsPageResponse> {
    let filter = TransactionFilter {
        customer_id: customer_id.map(str::to_string),
        start_date: None,
        end_date: None,
        only_payments: Some(false),
        category: Some("PAYMENT_OR_SPLIT".to_string()),
        page: Some(page),
        limit: Some(limit),
    };
    let paginated = list_transactions(conn, &filter)?;

    let (receipts_paise, disbursements_paise): (i64, i64) =
        match customer_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(cid) => conn.query_row(
                "SELECT
                    COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type='received' THEN amount_paise
                                      WHEN category='SALE' AND transaction_type='sent' THEN paid_amount_paise ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise
                                      WHEN category='SALE' AND transaction_type='received' THEN paid_amount_paise
                                      WHEN category='PURCHASE' AND transaction_type='purchase_in' THEN paid_amount_paise
                                      WHEN category='PURCHASE' AND transaction_type='purchase_out' THEN amount_paise ELSE 0 END), 0)
                 FROM transactions WHERE customer_id = ?1 AND is_reversed = 0 AND doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')",
                [cid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?,
            None => conn.query_row(
                "SELECT
                    COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type='received' THEN amount_paise
                                      WHEN category='SALE' AND transaction_type='sent' THEN paid_amount_paise ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise
                                      WHEN category='SALE' AND transaction_type='received' THEN paid_amount_paise
                                      WHEN category='PURCHASE' AND transaction_type='purchase_in' THEN paid_amount_paise
                                      WHEN category='PURCHASE' AND transaction_type='purchase_out' THEN amount_paise ELSE 0 END), 0)
                 FROM transactions WHERE is_reversed = 0 AND doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?,
        };

    Ok(PaymentsPageResponse {
        data: paginated.data,
        summary: PaymentSummaryStats {
            total_receipts_paise: receipts_paise,
            total_disbursements_paise: disbursements_paise,
            net_cashflow_paise: receipts_paise - disbursements_paise,
        },
        total: paginated.total,
        page: paginated.page,
        limit: paginated.limit,
        total_pages: paginated.total_pages,
    })
}
