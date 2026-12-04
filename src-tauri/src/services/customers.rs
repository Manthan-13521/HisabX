use crate::error::{AppError, AppResult};
use crate::models::{
    CreateCustomerInput, CreatePartyInput, CustomerActivitySummary, CustomerDetailResponse,
    CustomerFinancials, CustomerListFilter, CustomerRecord, PaginatedResponse,
    UpdateCustomerInput, UpdatePartyRoleInput,
};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, validate_gst_number};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};

pub fn build_customer_where_clause(filter: &CustomerListFilter) -> AppResult<(String, Vec<SqlValue>)> {
    build_party_where_clause(filter, None)
}

pub fn build_party_where_clause(
    filter: &CustomerListFilter,
    role_filter: Option<&str>,
) -> AppResult<(String, Vec<SqlValue>)> {
    let mut clauses = Vec::new();
    let mut bind_vals: Vec<SqlValue> = Vec::new();

    if let Some(role) = role_filter {
        match role {
            "CUSTOMER" => clauses.push("party_role IN ('CUSTOMER', 'BOTH')".to_string()),
            "SUPPLIER" => clauses.push("party_role IN ('SUPPLIER', 'BOTH')".to_string()),
            "BOTH" => clauses.push("party_role = 'BOTH'".to_string()),
            _ => {}
        }
    }

    if filter.has_due.unwrap_or(false) {
        if role_filter == Some("SUPPLIER") {
            clauses.push("supplier_payable_paise > 0".to_string());
        } else {
            clauses.push("current_due_paise > 0".to_string());
        }
    }

    if let Some(ref s) = filter.search {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            let prefix = format!("{}%", trimmed.to_lowercase());
            let phone_prefix = format!("{}%", trimmed);
            let p1 = bind_vals.len() + 1;
            let p2 = bind_vals.len() + 2;
            let p3 = bind_vals.len() + 3;
            clauses.push(format!(
                "(name_lower LIKE ?{p1} OR phone LIKE ?{p2} OR business_name_lower LIKE ?{p3})"
            ));
            bind_vals.push(SqlValue::Text(prefix.clone()));
            bind_vals.push(SqlValue::Text(phone_prefix));
            bind_vals.push(SqlValue::Text(prefix));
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

pub fn list_customers(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<PaginatedResponse<CustomerRecord>> {
    list_parties(conn, filter, None)
}

pub fn list_parties(
    conn: &Connection,
    filter: &CustomerListFilter,
    role_filter: Option<&str>,
) -> AppResult<PaginatedResponse<CustomerRecord>> {
    let selector = filter.selector.unwrap_or(false);
    let page = filter.page.unwrap_or(1).max(1);
    let max_limit = if selector { 1000 } else { 100 };
    let limit = filter.limit.unwrap_or(25).clamp(1, max_limit);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals) = build_party_where_clause(filter, role_filter)?;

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
        "SELECT id, name, phone, business_name, gst_number, address,
                total_purchase_paise, total_paid_paise, current_due_paise,
                party_role, supplier_total_purchase_paise, supplier_total_paid_paise, supplier_payable_paise,
                created_at, updated_at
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
                total_purchase_paise: r.get(6)?,
                total_paid_paise: r.get(7)?,
                current_due_paise: r.get(8)?,
                party_role: r.get(9)?,
                supplier_total_purchase_paise: r.get(10)?,
                supplier_total_paid_paise: r.get(11)?,
                supplier_payable_paise: r.get(12)?,
                created_at: r.get(13)?,
                updated_at: r.get(14)?,
                last_sale: None,
                last_payment: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if !selector {
        for cust in &mut records {
            let (ls, lp) = fetch_last_activity(conn, &cust.id)?;
            cust.last_sale = ls;
            cust.last_payment = lp;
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

pub fn create_customer(conn: &mut Connection, input: CreateCustomerInput) -> AppResult<CustomerRecord> {
    let tx = conn.transaction()?;
    let rec = create_customer_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_customer_in_tx(conn: &Connection, input: CreateCustomerInput) -> AppResult<CustomerRecord> {
    create_party_in_tx(
        conn,
        CreatePartyInput {
            name: input.name,
            phone: input.phone,
            business_name: input.business_name,
            gst_number: input.gst_number,
            address: input.address,
            party_role: Some("CUSTOMER".to_string()),
        },
    )
}

pub fn create_party(conn: &mut Connection, input: CreatePartyInput) -> AppResult<CustomerRecord> {
    let tx = conn.transaction()?;
    let rec = create_party_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_party_in_tx(conn: &Connection, input: CreatePartyInput) -> AppResult<CustomerRecord> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err(AppError::Validation(
            "Party name is required and must be at most 100 characters".into(),
        ));
    }
    let party_role = match input
        .party_role
        .as_deref()
        .unwrap_or("CUSTOMER")
        .trim()
        .to_uppercase()
        .as_str()
    {
        "CUSTOMER" => "CUSTOMER".to_string(),
        "SUPPLIER" => "SUPPLIER".to_string(),
        "BOTH" => "BOTH".to_string(),
        other => {
            return Err(AppError::Validation(format!(
                "Invalid party role '{}'. Expected CUSTOMER, SUPPLIER, or BOTH.",
                other
            )))
        }
    };

    let phone = input
        .phone
        .unwrap_or_default()
        .trim()
        .chars()
        .take(15)
        .collect::<String>();
    let business_name = input
        .business_name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let gst_raw = input.gst_number.unwrap_or_default();
    let gst_number = if gst_raw.trim().is_empty() {
        String::new()
    } else {
        validate_gst_number(&gst_raw)?
    };
    let address = input
        .address
        .unwrap_or_default()
        .trim()
        .chars()
        .take(500)
        .collect::<String>();

    let id = uuid::Uuid::new_v4().to_string();
    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let now_ms = now.timestamp_millis();

    conn.execute(
        "INSERT INTO customers (
            id, name, name_lower, phone, business_name, business_name_lower,
            gst_number, address, total_purchase_paise, total_paid_paise, current_due_paise,
            party_role, supplier_total_purchase_paise, supplier_total_paid_paise, supplier_payable_paise,
            created_at, created_at_epoch_ms, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, 0, ?9, 0, 0, 0, ?10, ?11, ?10)",
        params![
            id,
            name,
            name.to_lowercase(),
            phone,
            business_name,
            business_name.to_lowercase(),
            gst_number,
            address,
            party_role,
            now_str,
            now_ms
        ],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('CUSTOMER_CREATED', 'customers', ?1, ?2, ?3)",
        params![
            id,
            serde_json::json!({ "name": name, "phone": phone, "role": party_role }).to_string(),
            now_str
        ],
    )?;

    Ok(CustomerRecord {
        id,
        name,
        phone,
        business_name,
        gst_number,
        address,
        total_purchase_paise: 0,
        total_paid_paise: 0,
        current_due_paise: 0,
        party_role,
        supplier_total_purchase_paise: 0,
        supplier_total_paid_paise: 0,
        supplier_payable_paise: 0,
        created_at: now_str.clone(),
        updated_at: now_str,
        last_sale: None,
        last_payment: None,
    })
}

pub fn update_customer(conn: &Connection, input: UpdateCustomerInput) -> AppResult<CustomerRecord> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.len() > 100 {
        return Err(AppError::Validation(
            "Customer name is required and must be at most 100 characters".into(),
        ));
    }
    let phone = input
        .phone
        .unwrap_or_default()
        .trim()
        .chars()
        .take(15)
        .collect::<String>();
    let business_name = input
        .business_name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let gst_raw = input.gst_number.unwrap_or_default();
    let gst_number = if gst_raw.trim().is_empty() {
        String::new()
    } else {
        validate_gst_number(&gst_raw)?
    };
    let address = input
        .address
        .unwrap_or_default()
        .trim()
        .chars()
        .take(500)
        .collect::<String>();

    let now_str = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE customers SET
            name = ?1, name_lower = ?2, phone = ?3,
            business_name = ?4, business_name_lower = ?5,
            gst_number = ?6, address = ?7, updated_at = ?8
         WHERE id = ?9",
        params![
            name,
            name.to_lowercase(),
            phone,
            business_name,
            business_name.to_lowercase(),
            gst_number,
            address,
            now_str,
            input.id
        ],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("Customer not found".into()));
    }
    Ok(get_customer_detail(conn, &input.id)?.customer)
}

pub fn update_party_role(conn: &Connection, input: UpdatePartyRoleInput) -> AppResult<CustomerRecord> {
    let norm = match input.party_role.trim().to_uppercase().as_str() {
        "CUSTOMER" => "CUSTOMER",
        "SUPPLIER" => "SUPPLIER",
        "BOTH" => "BOTH",
        other => {
            return Err(AppError::Validation(format!(
                "Invalid party role '{}'. Expected CUSTOMER, SUPPLIER, or BOTH.",
                other
            )))
        }
    };
    let changed = conn.execute(
        "UPDATE customers SET party_role = ?1, updated_at = ?2 WHERE id = ?3",
        params![norm, Utc::now().to_rfc3339(), input.id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("Party not found".into()));
    }
    Ok(get_customer_detail(conn, &input.id)?.customer)
}

pub fn compute_customer_financials(conn: &Connection, customer_id: &str) -> AppResult<CustomerFinancials> {
    let mut stmt = conn.prepare(
        "SELECT category, transaction_type,
                COALESCE(SUM(amount_paise), 0),
                COALESCE(SUM(paid_amount_paise), 0)
         FROM transactions
         WHERE customer_id = ?1
           AND is_reversed = 0 AND doc_kind != 'REVERSAL'
         GROUP BY category, transaction_type",
    )?;
    let mut product_sent: i64 = 0;
    let mut product_received: i64 = 0;
    let mut payment_received: i64 = 0;
    let mut payment_given: i64 = 0;
    let mut sales_return: i64 = 0;
    let mut supplier_purchase: i64 = 0;
    let mut supplier_paid: i64 = 0;
    let mut supplier_return: i64 = 0;

    let rows = stmt
        .query_map([customer_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for (cat, tx_type, total, paid_total) in rows {
        match (cat.as_str(), tx_type.as_str()) {
            ("SALE", "sent") => {
                product_sent += total;
                payment_received += paid_total;
            }
            ("SALE", "received") => {
                product_received += total;
                payment_given += paid_total;
            }
            ("SALES_RETURN", "return_in") => {
                sales_return += total;
            }
            ("PAYMENT", "received") => {
                payment_received += total;
            }
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => {
                payment_given += total;
            }
            ("PURCHASE", "purchase_in") => {
                supplier_purchase += total;
                supplier_paid += paid_total;
            }
            ("PURCHASE", "purchase_out") => {
                supplier_paid += total;
            }
            ("PURCHASE_RETURN", "return_out") => {
                supplier_return += total;
            }
            _ => {}
        }
    }

    let current_balance = (product_sent - product_received - sales_return) - (payment_received - payment_given);
    let supplier_payable = (supplier_purchase - supplier_return) - supplier_paid;
    Ok(CustomerFinancials {
        product_sent_paise: product_sent,
        product_received_paise: product_received,
        payment_received_paise: payment_received,
        payment_given_paise: payment_given,
        current_balance_paise: current_balance,
        sales_return_paise: sales_return,
        supplier_purchase_paise: supplier_purchase,
        supplier_paid_paise: supplier_paid,
        supplier_return_paise: supplier_return,
        supplier_payable_paise: supplier_payable,
    })
}

pub fn get_customer_detail(conn: &Connection, customer_id: &str) -> AppResult<CustomerDetailResponse> {
    let customer: Option<CustomerRecord> = conn
        .query_row(
            "SELECT id, name, phone, business_name, gst_number, address,
                    total_purchase_paise, total_paid_paise, current_due_paise,
                    party_role, supplier_total_purchase_paise, supplier_total_paid_paise, supplier_payable_paise,
                    created_at, updated_at
             FROM customers WHERE id = ?1",
            [customer_id],
            |r| {
                Ok(CustomerRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    phone: r.get(2)?,
                    business_name: r.get(3)?,
                    gst_number: r.get(4)?,
                    address: r.get(5)?,
                    total_purchase_paise: r.get(6)?,
                    total_paid_paise: r.get(7)?,
                    current_due_paise: r.get(8)?,
                    party_role: r.get(9)?,
                    supplier_total_purchase_paise: r.get(10)?,
                    supplier_total_paid_paise: r.get(11)?,
                    supplier_payable_paise: r.get(12)?,
                    created_at: r.get(13)?,
                    updated_at: r.get(14)?,
                    last_sale: None,
                    last_payment: None,
                })
            },
        )
        .optional()?;

    let Some(mut customer) = customer else {
        return Err(AppError::NotFound("Customer not found".into()));
    };

    let (ls, lp) = fetch_last_activity(conn, &customer.id)?;
    customer.last_sale = ls;
    customer.last_payment = lp;
    let financials = compute_customer_financials(conn, &customer.id)?;

    Ok(CustomerDetailResponse {
        customer,
        financials,
    })
}

/// Counts parties whose cached `current_due_paise` OR `supplier_payable_paise` diverges
/// from the recomputed ledger balance.
pub fn count_balance_mismatches(conn: &Connection) -> AppResult<i64> {
    let mismatches: i64 = conn.query_row(
        "WITH agg AS (
            SELECT customer_id,
                COALESCE(SUM(CASE WHEN category='SALE' AND transaction_type='sent' THEN amount_paise ELSE 0 END), 0) AS ps,
                COALESCE(SUM(CASE WHEN category='SALE' AND transaction_type='received' THEN amount_paise ELSE 0 END), 0) AS pr,
                COALESCE(SUM(CASE WHEN category='SALES_RETURN' AND transaction_type='return_in' THEN amount_paise ELSE 0 END), 0) AS sr,
                COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type='received' THEN amount_paise
                                  WHEN category='SALE' AND transaction_type='sent' THEN paid_amount_paise ELSE 0 END), 0) AS pay_rec,
                COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise
                                  WHEN category='SALE' AND transaction_type='received' THEN paid_amount_paise ELSE 0 END), 0) AS pay_giv,
                COALESCE(SUM(CASE WHEN category='PURCHASE' AND transaction_type='purchase_in' THEN amount_paise ELSE 0 END), 0) AS sup_pur,
                COALESCE(SUM(CASE WHEN category='PURCHASE' AND transaction_type='purchase_in' THEN paid_amount_paise
                                  WHEN category='PURCHASE' AND transaction_type='purchase_out' THEN amount_paise ELSE 0 END), 0) AS sup_paid,
                COALESCE(SUM(CASE WHEN category='PURCHASE_RETURN' AND transaction_type='return_out' THEN amount_paise ELSE 0 END), 0) AS sup_ret
            FROM transactions
            WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'
            GROUP BY customer_id
        )
        SELECT COUNT(*)
        FROM customers c
        LEFT JOIN agg a ON a.customer_id = c.id
        WHERE c.current_due_paise != ((COALESCE(a.ps,0) - COALESCE(a.pr,0) - COALESCE(a.sr,0)) - (COALESCE(a.pay_rec,0) - COALESCE(a.pay_giv,0)))
           OR c.supplier_payable_paise != ((COALESCE(a.sup_pur,0) - COALESCE(a.sup_ret,0)) - COALESCE(a.sup_paid,0))",
        [],
        |r| r.get(0),
    )?;
    Ok(mismatches)
}
