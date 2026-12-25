//! Customer management & unified ledger balance summaries for Hisab.
//! Every customer supports both Product Sent / Payment Received (receivable)
//! and Product Received / Payment Given (payable) without separate profiles.

use crate::error::{AppError, AppResult};
use crate::models::{
    CreateCustomerInput, CustomerActivitySummary, CustomerDetailResponse, CustomerFinancials,
    CustomerListFilter, CustomerRecord, PaginatedResponse, UpdateCustomerInput,
};
use crate::services::accounting::{
    post_journal_entry_in_tx, JournalLineInput, PostJournalInput, ACC_AR, ACC_OPENING_EQUITY,
};
use crate::services::{
    ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date, validate_gst_number,
};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, TransactionBehavior};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) fn apply_customer_posting_in_tx(
    conn: &Connection,
    customer_id: &str,
    posting: (i64, i64, i64),
    previous: (i64, i64, i64),
    now: &str,
) -> AppResult<()> {
    let (purchase, paid, due): (i64, i64, i64) = conn.query_row(
        "SELECT total_purchase_paise, total_paid_paise, current_due_paise FROM customers WHERE id = ?1",
        [customer_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let checked_amount = |balance: i64, added: i64, removed: i64| {
        let total = i128::from(balance) + i128::from(added) - i128::from(removed);
        i64::try_from(total).ok().filter(|amount| *amount != i64::MIN)
            .ok_or_else(|| AppError::Validation("Customer balance or posting total is out of range".into()))
    };
    conn.execute(
        "UPDATE customers
         SET total_purchase_paise = ?1, total_paid_paise = ?2, current_due_paise = ?3, updated_at = ?4
         WHERE id = ?5",
        params![
            checked_amount(purchase, posting.0, previous.0)?,
            checked_amount(paid, posting.1, previous.1)?,
            checked_amount(due, posting.2, previous.2)?,
            now,
            customer_id,
        ],
    )?;
    Ok(())
}

pub(crate) fn replace_customer_posting_in_tx(
    conn: &Connection,
    old_customer: &str,
    new_customer: &str,
    old_posting: (i64, i64, i64),
    new_posting: (i64, i64, i64),
    now: &str,
) -> AppResult<()> {
    if old_customer == new_customer {
        return apply_customer_posting_in_tx(conn, new_customer, new_posting, old_posting, now);
    }
    apply_customer_posting_in_tx(conn, old_customer, (0, 0, 0), old_posting, now)?;
    apply_customer_posting_in_tx(conn, new_customer, new_posting, (0, 0, 0), now)
}

pub fn build_customer_where_clause(
    filter: &CustomerListFilter,
) -> AppResult<(String, Vec<SqlValue>)> {
    let mut clauses = Vec::new();
    let mut bind_vals: Vec<SqlValue> = Vec::new();

    if filter.has_due.unwrap_or(false) {
        clauses.push("current_due_paise > 0".to_string());
    }
    if let Some(ref bt) = filter.balance_type {
        match bt.trim().to_uppercase().as_str() {
            "RECEIVABLE" => clauses.push("current_due_paise > 0".to_string()),
            "PAYABLE" => clauses.push("current_due_paise < 0".to_string()),
            "SETTLED" => clauses.push("current_due_paise = 0".to_string()),
            _ => {}
        }
    }

    if let Some(ref s) = filter.search {
        let trimmed = s.trim();
        if let Some(code) = trimmed.strip_prefix('#').filter(|v| v.bytes().all(|b| b.is_ascii_digit())) {
            clauses.push("id = (SELECT customer_id FROM customer_codes WHERE code = ?1)".into());
            bind_vals.push(SqlValue::Text(code.to_owned()));
        } else if !trimmed.is_empty() {
            let pat = format!("%{}%", trimmed.to_lowercase());
            let phone_pat = format!("%{}%", trimmed);
            let p1 = bind_vals.len() + 1;
            let p2 = bind_vals.len() + 2;
            let p3 = bind_vals.len() + 3;
            let matches = format!("name_lower LIKE ?{p1} OR phone LIKE ?{p2} OR business_name_lower LIKE ?{p3}");
            bind_vals.push(SqlValue::Text(pat.clone()));
            bind_vals.push(SqlValue::Text(phone_pat));
            bind_vals.push(SqlValue::Text(pat));
            if trimmed.len() == 5 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                clauses.push(format!("(id = (SELECT customer_id FROM customer_codes WHERE code = ?4)
                    OR (NOT EXISTS (SELECT 1 FROM customer_codes WHERE code = ?4) AND ({matches})))"));
                bind_vals.push(SqlValue::Text(trimmed.to_owned()));
            } else {
                clauses.push(format!("({matches})"));
            }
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
        let start_ms = ist_start_of_day_epoch_ms(s)?;
        let idx = bind_vals.len() + 1;
        clauses.push(format!("created_at_epoch_ms >= ?{idx}"));
        bind_vals.push(SqlValue::Integer(start_ms));
    }
    if let Some(e) = end_str {
        let end_ms = ist_end_exclusive_epoch_ms(e)?;
        let idx = bind_vals.len() + 1;
        clauses.push(format!("created_at_epoch_ms < ?{idx}"));
        bind_vals.push(SqlValue::Integer(end_ms));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    Ok((where_sql, bind_vals))
}

fn fetch_last_activity(
    conn: &Connection,
    customer_id: &str,
) -> AppResult<(Option<CustomerActivitySummary>, Option<CustomerActivitySummary>)> {
    let last_sale: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT id, tx_date, amount_paise FROM transactions
             WHERE customer_id = ?1 AND category = 'SALE' AND is_reversed = 0 AND doc_kind != 'REVERSAL'
             ORDER BY tx_date_epoch_ms DESC, created_at DESC LIMIT 1",
            [customer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let last_sale_summary = match last_sale {
        Some((tx_id, date, amount_paise)) => {
            let first_item: Option<String> = conn
                .query_row(
                    "SELECT name FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC LIMIT 1",
                    [&tx_id],
                    |r| r.get(0),
                )
                .optional()?;
            Some(CustomerActivitySummary {
                date,
                amount_paise,
                first_item_name: first_item,
            })
        }
        None => None,
    };

    let last_payment: Option<(String, i64)> = conn
        .query_row(
            "SELECT tx_date, amount_paise FROM transactions
             WHERE customer_id = ?1 AND category = 'PAYMENT' AND is_reversed = 0 AND doc_kind != 'REVERSAL'
             ORDER BY tx_date_epoch_ms DESC, created_at DESC LIMIT 1",
            [customer_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let last_payment_summary = last_payment.map(|(date, amount_paise)| CustomerActivitySummary {
        date,
        amount_paise,
        first_item_name: None,
    });

    Ok((last_sale_summary, last_payment_summary))
}

fn latest_activity_sql(placeholders: &str, sale: bool) -> String {
    let (category, tie_break, first_item) = if sale {
        (
            "SALE",
            ", t2.id DESC",
            ", (SELECT ti.name FROM transaction_items ti WHERE ti.transaction_id = t.id ORDER BY ti.line_order ASC LIMIT 1)",
        )
    } else {
        ("PAYMENT", "", "")
    };
    // A direct join to the correlated expression can scan transactions once per customer.
    // Materialize the bounded IDs for this page, then seek through the existing primary key.
    format!(
        "WITH latest AS MATERIALIZED (
             SELECT c.id, (
                 SELECT t2.id FROM transactions t2 INDEXED BY idx_tx_cust_date
                 WHERE t2.customer_id = c.id AND t2.category = '{category}'
                   AND t2.is_reversed = 0 AND t2.doc_kind != 'REVERSAL'
                 ORDER BY t2.tx_date_epoch_ms DESC, t2.created_at DESC{tie_break}
                 LIMIT 1
             ) AS transaction_id
             FROM customers c WHERE c.id IN ({placeholders})
         )
         SELECT latest.id, t.tx_date, t.amount_paise{first_item}
         FROM latest
         CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1
           ON t.id = latest.transaction_id"
    )
}

fn fetch_last_activity_batch(
    conn: &Connection,
    customer_ids: &[String],
) -> AppResult<(
    HashMap<String, CustomerActivitySummary>,
    HashMap<String, CustomerActivitySummary>,
)> {
    let mut sales_map = HashMap::new();
    let mut payments_map = HashMap::new();
    if customer_ids.is_empty() {
        return Ok((sales_map, payments_map));
    }
    let placeholders: Vec<String> = (1..=customer_ids.len()).map(|i| format!("?{i}")).collect();
    let in_clause = placeholders.join(", ");

    let sale_sql = latest_activity_sql(&in_clause, true);
    let mut sale_stmt = conn.prepare(&sale_sql)?;
    let sale_rows = sale_stmt.query_map(rusqlite::params_from_iter(customer_ids.iter()), |r| {
        Ok((
            r.get::<_, String>(0)?,
            CustomerActivitySummary {
                date: r.get(1)?,
                amount_paise: r.get(2)?,
                first_item_name: r.get(3)?,
            },
        ))
    })?;
    for row in sale_rows {
        let (cid, summary) = row?;
        sales_map.insert(cid, summary);
    }

    let pay_sql = latest_activity_sql(&in_clause, false);
    let mut pay_stmt = conn.prepare(&pay_sql)?;
    let pay_rows = pay_stmt.query_map(rusqlite::params_from_iter(customer_ids.iter()), |r| {
        Ok((
            r.get::<_, String>(0)?,
            CustomerActivitySummary {
                date: r.get(1)?,
                amount_paise: r.get(2)?,
                first_item_name: None,
            },
        ))
    })?;
    for row in pay_rows {
        let (cid, summary) = row?;
        payments_map.insert(cid, summary);
    }

    Ok((sales_map, payments_map))
}

pub fn list_customers(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<PaginatedResponse<CustomerRecord>> {
    if conn.is_autocommit() {
        let snapshot = conn.unchecked_transaction()?;
        let result = list_customers_in_snapshot(&snapshot, filter)?;
        snapshot.commit()?;
        return Ok(result);
    }
    list_customers_in_snapshot(conn, filter)
}

fn list_customers_in_snapshot(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<PaginatedResponse<CustomerRecord>> {
    let selector = filter.selector.unwrap_or(false);
    let page = filter.page.unwrap_or(1).max(1);
    let max_limit = if selector { 1000 } else { 200 };
    let limit = filter.limit.unwrap_or(50).clamp(1, max_limit);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals) = build_customer_where_clause(filter)?;
    let count_sql = format!("SELECT COUNT(*) FROM customers {where_sql}");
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
        "SELECT id, name, phone, business_name, gst_number, address, notes,
                opening_balance_paise, total_purchase_paise, total_paid_paise, current_due_paise,
                created_at, updated_at, revision,
                (SELECT city FROM customer_codes WHERE customer_id=customers.id),
                (SELECT code FROM customer_codes WHERE customer_id=customers.id)
         FROM customers
         {where_sql}
         ORDER BY name_lower ASC, id ASC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );

    let mut stmt = conn.prepare(&query_sql)?;
    let mut records = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok(CustomerRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                phone: r.get(2)?,
                business_name: r.get(3)?,
                gst_number: r.get(4)?,
                address: r.get(5)?,
                notes: r.get(6)?,
                opening_balance_paise: r.get(7)?,
                total_purchase_paise: r.get(8)?,
                total_paid_paise: r.get(9)?,
                current_due_paise: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
                revision: r.get(13)?,
                city: r.get::<_, Option<String>>(14)?.unwrap_or_default(),
                customer_code: r.get(15)?,
                last_sale: None,
                last_payment: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if !selector && !records.is_empty() {
        let ids: Vec<String> = records.iter().map(|c| c.id.clone()).collect();
        let (mut sales_map, mut payments_map) = fetch_last_activity_batch(conn, &ids)?;
        for cust in &mut records {
            cust.last_sale = sales_map.remove(&cust.id);
            cust.last_payment = payments_map.remove(&cust.id);
        }
    }

    let total_pages = if total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(PaginatedResponse {
        data: records,
        total,
        page,
        limit,
        total_pages,
        next_cursor: None,
        prev_cursor: None,
    })
}

pub fn create_customer(conn: &mut Connection, input: CreateCustomerInput) -> AppResult<CustomerRecord> {
    create_customer_with_city(conn, input, "")
}

pub fn create_customer_with_city(conn: &mut Connection, input: CreateCustomerInput, city: &str) -> AppResult<CustomerRecord> {
    let tx = conn.transaction()?;
    let rec = create_in_city(&tx, input, city)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_customer_in_tx(conn: &Connection, input: CreateCustomerInput) -> AppResult<CustomerRecord> {
    create_in_city(conn, input, "")
}

fn create_in_city(conn: &Connection, input: CreateCustomerInput, city: &str) -> AppResult<CustomerRecord> {
    let city = super::customer_codes::normalize(city)?;
    let name: String = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 200 {
        return Err(AppError::Validation(
            "Customer name must be between 1 and 200 characters".into(),
        ));
    }
    let name_lower = name.to_lowercase();
    let phone: String = input
        .phone
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | ' '))
        .take(20)
        .collect();
    let business_name: String = input
        .business_name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect();
    let business_name_lower = business_name.to_lowercase();
    let gst_number = validate_gst_number(&input.gst_number.unwrap_or_default())?;
    let address: String = input.address.unwrap_or_default().trim().chars().take(500).collect();
    let notes: String = input.notes.unwrap_or_default().trim().chars().take(500).collect();
    let opening_balance_paise = input.opening_balance_paise.unwrap_or(0);
    let opening_magnitude = opening_balance_paise.checked_abs()
        .ok_or_else(|| AppError::Validation("Opening balance is out of range".into()))?;

    let dup: Option<String> = conn
        .query_row(
            "SELECT id FROM customers WHERE name_lower = ?1 AND phone = ?2",
            params![name_lower, phone],
            |r| r.get(0),
        )
        .optional()?;
    if dup.is_some() {
        return Err(AppError::Conflict(format!(
            "A customer named '{}' with the same phone already exists",
            name
        )));
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let now_epoch = now.timestamp_millis();

    conn.execute(
        "INSERT INTO customers (
            id, name, name_lower, phone, business_name, business_name_lower,
            gst_number, address, notes, opening_balance_paise,
            total_purchase_paise, total_paid_paise, current_due_paise,
            created_at, created_at_epoch_ms, updated_at
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,0,?10,?11,?12,?11)",
        params![
            id,
            name,
            name_lower,
            phone,
            business_name,
            business_name_lower,
            gst_number,
            address,
            notes,
            opening_balance_paise,
            now_iso,
            now_epoch,
        ],
    )?;

    super::customer_codes::assign(conn, &id, &city)?;

    if opening_balance_paise != 0 {
        let (op_date, op_epoch) = parse_tx_date(input.opening_date.as_deref())?;
        crate::services::ensure_date_not_in_closed_period(conn, &op_date)?;
        let tx_id = Uuid::new_v4().to_string();
        let abs_amt = opening_magnitude;
        let doc_kind = if opening_balance_paise > 0 {
            "OPENING_RECEIVABLE"
        } else {
            "OPENING_PAYABLE"
        };
        let note_str = if opening_balance_paise > 0 {
            "Opening receivable balance"
        } else {
            "Opening payable balance"
        };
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
                'OPENING','opening',?5,0,
                0,0,0,
                0,0,0,0,
                NULL,'',?6,NULL,
                ?7,?8,0,NULL,
                0,0,'NOT_APPLICABLE',
                ?9,?9
            )",
            params![
                tx_id,
                id,
                op_date,
                op_epoch,
                abs_amt,
                note_str,
                format!("opening_{}", id),
                doc_kind,
                now_iso
            ],
        )?;

        let gl_lines = if opening_balance_paise > 0 {
            vec![
                JournalLineInput::debit(ACC_AR, Some(id.clone()), abs_amt),
                JournalLineInput::credit(ACC_OPENING_EQUITY, Some(id.clone()), abs_amt),
            ]
        } else {
            vec![
                JournalLineInput::debit(ACC_OPENING_EQUITY, Some(id.clone()), abs_amt),
                JournalLineInput::credit(ACC_AR, Some(id.clone()), abs_amt),
            ]
        };
        post_journal_entry_in_tx(
            conn,
            PostJournalInput {
                entry_date: op_date,
                entry_date_epoch_ms: op_epoch,
                source_type: "OPENING".to_string(),
                source_id: Some(tx_id),
                narration: format!("Opening balance for {}", name),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_opening_{}", id)),
                lines: gl_lines,
            },
        )?;
    }

    get_customer_by_id(conn, &id)
}

pub fn update_customer(conn: &mut Connection, input: UpdateCustomerInput) -> AppResult<CustomerRecord> {
    update_customer_with_city(conn, input, None)
}

pub fn update_customer_with_city(conn: &mut Connection, input: UpdateCustomerInput, city: Option<&str>) -> AppResult<CustomerRecord> {
    if input.expected_revision < 1 {
        return Err(AppError::Validation("Valid customer revision token is required".into()));
    }
    let name: String = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 200 {
        return Err(AppError::Validation(
            "Customer name must be between 1 and 200 characters".into(),
        ));
    }
    let name_lower = name.to_lowercase();
    let phone: String = input
        .phone
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | ' '))
        .take(20)
        .collect();
    let business_name: String = input
        .business_name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect();
    let business_name_lower = business_name.to_lowercase();
    let gst_number = validate_gst_number(&input.gst_number.unwrap_or_default())?;
    let address: String = input.address.unwrap_or_default().trim().chars().take(500).collect();
    let notes: String = input.notes.unwrap_or_default().trim().chars().take(500).collect();

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing: Option<i64> = tx
        .query_row("SELECT revision FROM customers WHERE id = ?1", [&input.id], |r| r.get(0))
        .optional()?;
    let Some(current_rev) = existing else {
        return Err(AppError::NotFound("Customer not found".into()));
    };
    if current_rev != input.expected_revision {
        return Err(AppError::Conflict(
            "This customer record was modified since you opened it. Please refresh and try again.".into(),
        ));
    }

    let dup: Option<String> = tx
        .query_row(
            "SELECT id FROM customers WHERE name_lower = ?1 AND phone = ?2 AND id != ?3",
            params![name_lower, phone, input.id],
            |r| r.get(0),
        )
        .optional()?;
    if dup.is_some() {
        return Err(AppError::Conflict(format!(
            "Another customer named '{}' with the same phone already exists",
            name
        )));
    }

    let now = Utc::now().to_rfc3339();
    let updated = tx.execute(
        "UPDATE customers SET
            name = ?1, name_lower = ?2, phone = ?3, business_name = ?4,
            business_name_lower = ?5, gst_number = ?6, address = ?7, notes = ?8,
            updated_at = ?9, revision = revision + 1
         WHERE id = ?10 AND revision = ?11",
        params![
            name,
            name_lower,
            phone,
            business_name,
            business_name_lower,
            gst_number,
            address,
            notes,
            now,
            input.id,
            input.expected_revision
        ],
    )?;
    if updated == 0 {
        return Err(AppError::Conflict(
            "This customer record was modified concurrently. Please refresh and try again.".into(),
        ));
    }
    if let Some(city) = city {
        let city = super::customer_codes::normalize(city)?;
        if tx.execute("UPDATE customer_codes SET city=?1 WHERE customer_id=?2", params![city, input.id])? == 0 {
            super::customer_codes::assign(&tx, &input.id, &city)?;
        }
    }
    let rec = get_customer_by_id(&tx, &input.id)?;
    tx.commit()?;
    Ok(rec)
}

pub fn get_customer_by_id(conn: &Connection, id: &str) -> AppResult<CustomerRecord> {
    let mut rec = conn
        .query_row(
            "SELECT id, name, phone, business_name, gst_number, address, notes,
                    opening_balance_paise, total_purchase_paise, total_paid_paise, current_due_paise,
                    created_at, updated_at, revision,
                (SELECT city FROM customer_codes WHERE customer_id=customers.id),
                (SELECT code FROM customer_codes WHERE customer_id=customers.id)
             FROM customers WHERE id = ?1",
            [id],
            |r| {
                Ok(CustomerRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    business_name: r.get(3)?,
                    gst_number: r.get(4)?,
                    address: r.get(5)?,
                    notes: r.get(6)?,
                    opening_balance_paise: r.get(7)?,
                    total_purchase_paise: r.get(8)?,
                    total_paid_paise: r.get(9)?,
                    current_due_paise: r.get(10)?,
                    created_at: r.get(11)?,
                    updated_at: r.get(12)?,
                    revision: r.get(13)?,
                    city: r.get::<_, Option<String>>(14)?.unwrap_or_default(),
                    customer_code: r.get(15)?,
                    last_sale: None,
                    last_payment: None,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Customer not found".into()))?;
    let (ls, lp) = fetch_last_activity(conn, id)?;
    rec.last_sale = ls;
    rec.last_payment = lp;
    Ok(rec)
}

pub fn compute_customer_financials(conn: &Connection, customer_id: &str) -> AppResult<CustomerFinancials> {
    let (
        retained_sent,
        retained_recv,
        retained_pay_in,
        retained_pay_out,
    ): (i64, i64, i64, i64) = conn
        .query_row(
            "SELECT retained_product_sent_paise, retained_product_received_paise,
                    retained_payment_received_paise, retained_payment_given_paise
             FROM customers WHERE id = ?1",
            [customer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .unwrap_or((0, 0, 0, 0));

    let (
        active_sent,
        active_recv,
        standalone_received,
        inline_received,
        standalone_given,
        inline_given,
        opening_net,
        adjustments_net_paise,
    ): (i64, i64, i64, i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'PAYMENT' AND transaction_type IN ('paid', 'sent') THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' THEN paid_amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'OPENING' AND doc_kind = 'OPENING_RECEIVABLE' THEN amount_paise
                              WHEN category = 'OPENING' AND doc_kind = 'OPENING_PAYABLE' THEN -amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category = 'ADJUSTMENT' AND doc_kind = 'ADJ_RECEIVABLE' THEN amount_paise
                              WHEN category = 'ADJUSTMENT' AND doc_kind = 'ADJ_PAYABLE' THEN -amount_paise ELSE 0 END), 0)
         FROM transactions
         WHERE customer_id = ?1 AND is_reversed = 0 AND doc_kind != 'REVERSAL'",
        [customer_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    )?;

    let active_pay_in = standalone_received + inline_received;
    let active_pay_out = standalone_given + inline_given;
    let current_balance_paise =
        opening_net + adjustments_net_paise + (active_sent - active_pay_in) - (active_recv - active_pay_out);

    Ok(CustomerFinancials {
        product_sent_paise: retained_sent + active_sent,
        product_received_paise: retained_recv + active_recv,
        payment_received_paise: retained_pay_in + active_pay_in,
        payment_given_paise: retained_pay_out + active_pay_out,
        opening_balance_paise: opening_net,
        adjustments_net_paise,
        current_balance_paise,
    })
}

pub(crate) fn get_customer_workspace_detail(
    conn: &Connection,
    customer_id: &str,
) -> AppResult<(CustomerDetailResponse, i64)> {
    let customer = get_customer_by_id(conn, customer_id)?;
    let (count, sent, received, payment_in, payment_out, opening, adjustments, rs, rr, ri, ro):
        (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT COALESCE(p.posting_count, 0), COALESCE(p.sent_paise, 0),
                COALESCE(p.received_paise, 0), COALESCE(p.payment_in_paise, 0),
                COALESCE(p.payment_out_paise, 0), COALESCE(p.opening_paise, 0),
                COALESCE(p.adjustments_paise, 0),
                c.retained_product_sent_paise, c.retained_product_received_paise,
                c.retained_payment_received_paise, c.retained_payment_given_paise
         FROM customers c INDEXED BY sqlite_autoindex_customers_1
         LEFT JOIN customer_active_postings p ON p.customer_id = c.id
         WHERE c.id = ?1",
        [customer_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?)),
    )?;
    let financials = CustomerFinancials {
        product_sent_paise: rs + sent,
        product_received_paise: rr + received,
        payment_received_paise: ri + payment_in,
        payment_given_paise: ro + payment_out,
        opening_balance_paise: opening,
        adjustments_net_paise: adjustments,
        current_balance_paise: opening + adjustments + (sent - payment_in) - (received - payment_out),
    };
    Ok((CustomerDetailResponse { customer, financials }, count))
}

pub fn get_customer_detail(conn: &Connection, customer_id: &str) -> AppResult<CustomerDetailResponse> {
    let customer = get_customer_by_id(conn, customer_id)?;
    let financials = compute_customer_financials(conn, customer_id)?;
    Ok(CustomerDetailResponse {
        customer,
        financials,
    })
}


#[cfg(test)]
mod query_plan_tests {
    use super::*;

    #[test]
    fn customer_page_activity_uses_customer_and_posting_index_seeks() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::HISAB_INITIAL_SQL).unwrap();
        let ids: Vec<String> = (0..50).map(|index| format!("party-{index}")).collect();
        let placeholders = (1..=ids.len()).map(|index| format!("?{index}"))
            .collect::<Vec<_>>().join(", ");
        for sale in [true, false] {
            let plan_sql = format!("EXPLAIN QUERY PLAN {}", latest_activity_sql(&placeholders, sale));
            let plan = conn.prepare(&plan_sql).unwrap()
                .query_map(rusqlite::params_from_iter(&ids), |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            assert!(plan.iter().any(|step| step.contains("SEARCH t2 USING INDEX idx_tx_cust_date")), "{plan:?}");
            assert!(plan.iter().any(|step| step.contains("SEARCH t USING INDEX sqlite_autoindex_transactions_1")), "{plan:?}");
            assert!(!plan.iter().any(|step| step.starts_with("SCAN t ") || step == "SCAN t"), "{plan:?}");
        }
    }
}
