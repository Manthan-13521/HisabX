//! Hisab Ledger, Sales Register, and Payments Register service.

use crate::error::{AppError, AppResult};
use crate::models::{
    CreatePaymentInput, PaginatedResponse, PaymentSummaryStats, PaymentsPageResponse,
    SalesRegisterResponse, TransactionFilter, TransactionItemDto, TransactionRecord,
};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, JournalLineInput, PostJournalInput, ACC_AR,
};
use crate::services::engine::normalize_payment_method;
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use uuid::Uuid;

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

    let (paid_inc, due_delta) = if input.payment_type == "received" {
        (input.amount_paise, -input.amount_paise)
    } else {
        (0, input.amount_paise)
    };
    conn.execute(
        "UPDATE customers
         SET total_paid_paise = total_paid_paise + ?1,
             current_due_paise = current_due_paise + ?2,
             updated_at = ?3
         WHERE id = ?4",
        params![paid_inc, due_delta, now, input.customer_id],
    )?;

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

    Ok((get_transaction_by_id(conn, &tx_id)?, true))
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
            "sent" | "product_sent" => {
                clauses.push("t.category = 'SALE' AND t.transaction_type = 'sent'".to_string());
            }
            "received" | "product_received" => {
                clauses.push("t.category = 'SALE' AND t.transaction_type = 'received'".to_string());
            }
            "payment_received" => {
                clauses.push("t.category = 'PAYMENT' AND t.transaction_type = 'received'".to_string());
            }
            "payment_given" | "paid" => {
                clauses.push("t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent')".to_string());
            }
            "opening" => clauses.push("t.category = 'OPENING'".to_string()),
            "adjustment" => clauses.push("t.category = 'ADJUSTMENT'".to_string()),
            _ => {}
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
            clauses.push(format!(
                "(LOWER(c.name) LIKE ?{idx} OR LOWER(t.notes) LIKE ?{idx} OR LOWER(t.reference_no) LIKE ?{idx}
                  OR EXISTS (SELECT 1 FROM transaction_items ti WHERE ti.transaction_id = t.id AND LOWER(ti.name) LIKE ?{idx}))"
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
    t.received_kind";

pub fn list_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    query_transactions(conn, filter, false)
}

fn query_transactions(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
) -> AppResult<PaginatedResponse<TransactionRecord>> {
    // Report downloads select the full result. The public listing stays paginated.
    let (page, limit, offset) = if all_matches {
        (1, -1, 0)
    } else {
        let page = filter.page.unwrap_or(1).max(1);
        let limit = filter.limit.unwrap_or(25).clamp(1, 200);
        (page, limit, crate::services::calc_page_offset(page, limit)?)
    };

    let (where_sql, bind_vals) = build_transaction_where_clause(filter)?;
    let count_sql = format!(
        "SELECT COUNT(*) FROM transactions t JOIN customers c ON c.id = t.customer_id {where_sql}"
    );
    let total: i64 = conn.query_row(
        &count_sql,
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let dir = if filter.sort_dir.as_deref() == Some("asc") {
        "ASC"
    } else {
        "DESC"
    };
    let order_sql = match filter.sort_by.as_deref() {
        Some("amount") => format!("t.amount_paise {dir}, t.tx_date_epoch_ms DESC, t.id DESC"),
        Some("type") => format!("t.category {dir}, t.transaction_type {dir}, t.tx_date_epoch_ms DESC"),
        _ => format!("t.tx_date_epoch_ms {dir}, t.created_at {dir}, t.id {dir}"),
    };

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let query_sql = format!(
        "SELECT {TX_SELECT_COLS}
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY {order_sql}
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );
    let mut stmt = conn.prepare(&query_sql)?;
    let mut records = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), map_tx_row)?
        .collect::<Result<Vec<_>, _>>()?;

    for rec in &mut records {
        if rec.category == "SALE" {
            rec.items = load_transaction_items(conn, &rec.id)?;
        }
    }

    let total_pages = if all_matches || total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(PaginatedResponse {
        data: records,
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn list_sales_register(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<SalesRegisterResponse> {
    sales_register(conn, filter, false)
}

pub(crate) fn sales_register_for_export(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<SalesRegisterResponse> {
    sales_register(conn, filter, true)
}

fn sales_register(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
) -> AppResult<SalesRegisterResponse> {
    let mut sale_filter = filter.clone();
    sale_filter.category = Some("SALE".to_string());
    let paged = query_transactions(conn, &sale_filter, all_matches)?;

    let mut sum_filter = sale_filter;
    sum_filter.include_reversed = Some(false);
    let (where_sql, bind_vals) = build_transaction_where_clause(&sum_filter)?;
    let (sent_total_paise, received_total_paise, sent_count, received_count): (i64, i64, i64, i64) =
        conn.query_row(
            &format!(
                "SELECT
                    COALESCE(SUM(CASE WHEN t.transaction_type = 'sent' THEN t.amount_paise ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN t.transaction_type = 'received' THEN t.amount_paise ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN t.transaction_type = 'sent' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN t.transaction_type = 'received' THEN 1 ELSE 0 END), 0)
                 FROM transactions t
                 JOIN customers c ON c.id = t.customer_id
                 {where_sql}"
            ),
            rusqlite::params_from_iter(bind_vals.iter()),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;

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
    })
}

pub fn list_payments_with_summary(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaymentsPageResponse> {
    payments_register(conn, filter, false)
}

pub(crate) fn payments_register_for_export(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<PaymentsPageResponse> {
    payments_register(conn, filter, true)
}

fn payments_register(
    conn: &Connection,
    filter: &TransactionFilter,
    all_matches: bool,
) -> AppResult<PaymentsPageResponse> {
    let mut pay_filter = filter.clone();
    pay_filter.only_payments = Some(false);
    pay_filter.category = Some("PAYMENT_OR_INLINE".to_string());
    let paged = query_transactions(conn, &pay_filter, all_matches)?;

    let mut sum_filter = pay_filter;
    sum_filter.include_reversed = Some(false);
    let (where_sql, bind_vals) = build_transaction_where_clause(&sum_filter)?;
    let (total_receipts_paise, total_disbursements_paise): (i64, i64) = conn.query_row(
        &format!(
            "SELECT
                COALESCE(SUM(CASE
                    WHEN t.category = 'PAYMENT' AND t.transaction_type = 'received' THEN t.amount_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.paid_amount_paise
                    ELSE 0 END), 0),
                COALESCE(SUM(CASE
                    WHEN t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent') THEN t.amount_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'received' THEN t.paid_amount_paise
                    ELSE 0 END), 0)
             FROM transactions t
             JOIN customers c ON c.id = t.customer_id
             {where_sql}"
        ),
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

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
        "UPDATE transactions SET receipt_attachment_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![attachment_id, Utc::now().to_rfc3339(), tx_id],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn get_transaction_by_id(conn: &Connection, id: &str) -> AppResult<TransactionRecord> {
    let mut rec = conn
        .query_row(
            &format!(
                "SELECT {TX_SELECT_COLS}
                 FROM transactions t
                 JOIN customers c ON c.id = t.customer_id
                 WHERE t.id = ?1"
            ),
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
