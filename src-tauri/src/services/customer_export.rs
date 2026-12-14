//! Complete Customer History & Ledger Exports (PDF via `pdf-writer` & Excel via `rust_xlsxwriter`).
//!
//! Strictly read-only: computes exact chronological financial ledger history, combinable filters
//! (date range, product, transaction type, payment method), Opening B/F -> Closing C/F balances,
//! and item-level breakdowns (`Date | Transaction Type | Particulars / Product | Qty | Unit Price | Total`)
//! without duplicating multi-product transaction totals.

use crate::error::{AppError, AppResult};
use crate::models::{
    BusinessProfile, CustomerFinancials, CustomerHistoryExportFilter, CustomerRecord, ExportResult,
};
use crate::services::business::get_business_profile;
use crate::services::customers::get_customer_workspace_detail;
use crate::services::exports::friendly_tx_label_ext;
use crate::services::pdf::{wrap_text, PdfFont};
use crate::services::report_layout::{ReportPdf, LEFT};
use crate::services::{format_inr_plain, ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::{NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, types::Value as SqlValue, Connection};
use rust_xlsxwriter::{
    Color, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError,
};

#[derive(Debug, Clone)]
struct ExportItemLine {
    product_id: Option<String>,
    name: String,
    qty_milli: i64,
    unit: String,
    price_paise: i64,
    discount_paise: i64,
    line_total_paise: i64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct CustomerLedgerEntry {
    tx_id: String,
    tx_date: String,
    category: String,
    transaction_type: String,
    doc_kind: String,
    friendly_label: String,
    invoice_number: Option<String>,
    payment_method: Option<String>,
    reference_no: String,
    amount_paise: i64,
    paid_amount_paise: i64,
    freight_paise: i64,
    discount_paise: i64,
    tax_paise: i64,
    balance_delta_paise: i64,
    running_balance_paise: i64,
    notes: String,
    items: Vec<ExportItemLine>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct CustomerHistoryReportData {
    business: BusinessProfile,
    customer: CustomerRecord,
    all_time_financials: CustomerFinancials,
    start_date: Option<String>,
    end_date: Option<String>,
    filter_summary: String,
    has_non_date_filters: bool,
    generated_at: String,
    opening_balance_paise: i64,
    closing_balance_paise: i64,
    filtered_product_sent_paise: i64,
    filtered_product_received_paise: i64,
    filtered_payment_received_paise: i64,
    filtered_payment_given_paise: i64,
    filtered_adjustments_net_paise: i64,
    excluded_reversed_count: i64,
    ledger_entries: Vec<CustomerLedgerEntry>,
}

fn xlsx_err(e: XlsxError) -> AppError {
    AppError::Internal(format!("XLSX generation failed: {e}"))
}

fn to_export_result(filename: String, mime_type: &str, bytes: Vec<u8>) -> ExportResult {
    ExportResult {
        filename,
        mime_type: mime_type.to_string(),
        size_bytes: bytes.len(),
        data_b64: BASE64.encode(&bytes),
    }
}

fn sanitize_filename_slug(name: &str) -> String {
    let mut slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        "customer".to_string()
    } else {
        trimmed.chars().take(28).collect()
    }
}

fn format_num_inr(paise: i64) -> String {
    let sign = if paise < 0 { "-" } else { "" };
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let dec = abs % 100;
    let s = rupees.to_string();
    let grouped = if s.len() <= 3 {
        s
    } else {
        let last3 = &s[s.len() - 3..];
        let mut rest = &s[..s.len() - 3];
        let mut groups = Vec::new();
        while rest.len() > 2 {
            let split = rest.len() - 2;
            groups.push(&rest[split..]);
            rest = &rest[..split];
        }
        if !rest.is_empty() {
            groups.push(rest);
        }
        groups.reverse();
        format!("{},{}", groups.join(","), last3)
    };
    format!("{sign}{grouped}.{dec:02}")
}

fn format_qty(milli: i64, unit: &str) -> String {
    let whole = milli / 1000;
    let frac = milli.unsigned_abs() % 1000;
    let q = if frac == 0 {
        format!("{whole}")
    } else if frac % 10 == 0 {
        format!("{whole}.{:02}", frac / 10)
    } else {
        format!("{whole}.{frac:03}")
    };
    let u = unit.trim();
    if u.is_empty() {
        q
    } else {
        format!("{q} {u}")
    }
}

fn balance_status_text(bal_paise: i64) -> &'static str {
    if bal_paise > 0 {
        "Receivable"
    } else if bal_paise < 0 {
        "Payable"
    } else {
        "Settled"
    }
}

fn format_balance_badge(bal_paise: i64) -> String {
    if bal_paise > 0 {
        format!("{} (Receivable)", format_inr_plain(bal_paise))
    } else if bal_paise < 0 {
        format!("{} (Payable)", format_inr_plain(bal_paise.abs()))
    } else {
        "Rs. 0.00 (Settled)".to_string()
    }
}

pub fn build_balance_settlement_note(customer_name: &str, closing_balance_paise: i64) -> String {
    let trimmed = customer_name.trim();
    let name = if trimmed.is_empty() { "Customer" } else { trimmed };
    let amt = format!("₹{}", format_num_inr(closing_balance_paise.abs()));
    if closing_balance_paise > 0 {
        format!(
            "Dear {name}, we kindly request you to settle the outstanding balance of {amt} at your convenience. Thank you for your continued business."
        )
    } else if closing_balance_paise < 0 {
        format!(
            "Dear {name}, your account reflects a balance of {amt} payable to you. Thank you for your continued trust and support."
        )
    } else {
        format!(
            "Dear {name}, your account is fully settled with no outstanding balance. Thank you for your continued business."
        )
    }
}

fn format_period_label(start: Option<&str>, end: Option<&str>) -> String {
    match (
        start.map(str::trim).filter(|s| !s.is_empty()),
        end.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(s), Some(e)) => format!("{s} to {e}"),
        (Some(s), None) => format!("From {s}"),
        (None, Some(e)) => format!("Up to {e}"),
        (None, None) => "All Time".to_string(),
    }
}

/// Receivable-positive signed delta: + increases receivable, - reduces receivable / increases payable.
fn signed_customer_delta(
    category: &str,
    tx_type: &str,
    doc_kind: &str,
    amount: i64,
    paid: i64,
) -> i64 {
    match doc_kind {
        "OPENING_RECEIVABLE" | "ADJ_RECEIVABLE" => amount,
        "OPENING_PAYABLE" | "ADJ_PAYABLE" => -amount,
        _ => match (category, tx_type) {
            ("SALE", "sent") => amount - paid,
            ("SALE", "received") => paid - amount,
            ("PAYMENT", "received") => -amount,
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => amount,
            _ => 0,
        },
    }
}

fn load_tx_items_batch(
    conn: &Connection,
    tx_ids: &[String],
) -> AppResult<std::collections::HashMap<String, Vec<ExportItemLine>>> {
    let mut map: std::collections::HashMap<String, Vec<ExportItemLine>> =
        std::collections::HashMap::new();
    if tx_ids.is_empty() {
        return Ok(map);
    }
    for chunk in tx_ids.chunks(400) {
        let placeholders = (1..=chunk.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT transaction_id, product_id, name, qty_milli, unit, price_paise, discount_paise
             FROM transaction_items
             WHERE transaction_id IN ({placeholders})
             ORDER BY transaction_id ASC, line_order ASC, id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            let tid: String = r.get(0)?;
            let qty_milli: i64 = r.get(3)?;
            let price_paise: i64 = r.get(5)?;
            let discount_paise: i64 = r.get(6)?;
            let gross = ((qty_milli as i128 * price_paise as i128) + 500) / 1000;
            let net = (gross as i64 - discount_paise).max(0);
            Ok((
                tid,
                ExportItemLine {
                    product_id: r.get(1)?,
                    name: r.get(2)?,
                    qty_milli,
                    unit: r.get(4)?,
                    price_paise,
                    discount_paise,
                    line_total_paise: net,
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

fn entry_matches_filters(
    category: &str,
    tx_type: &str,
    doc_kind: &str,
    payment_method: Option<&str>,
    items: &[ExportItemLine],
    filter: &CustomerHistoryExportFilter,
) -> bool {
    if filter.only_payments == Some(true) && category != "PAYMENT" {
        return false;
    }
    if let Some(ref tt) = filter.transaction_type {
        let t = tt.trim().to_ascii_uppercase();
        if !t.is_empty() {
            let matches = match t.as_str() {
                "SENT" | "PRODUCT_SENT" | "SALE_SENT" => category == "SALE" && tx_type == "sent",
                "RECEIVED" | "PRODUCT_RECEIVED" | "SALE_RECEIVED" => {
                    category == "SALE" && tx_type == "received"
                }
                "PAYMENT_RECEIVED" => category == "PAYMENT" && tx_type == "received",
                "PAYMENT_GIVEN" | "PAYMENT_PAID" | "PAID" => {
                    category == "PAYMENT" && (tx_type == "paid" || tx_type == "sent")
                }
                "OPENING" | "OPENING_BALANCE" => {
                    matches!(doc_kind, "OPENING_RECEIVABLE" | "OPENING_PAYABLE")
                }
                "ADJUSTMENT" => matches!(doc_kind, "ADJ_RECEIVABLE" | "ADJ_PAYABLE"),
                _ => tx_type.eq_ignore_ascii_case(&t) || doc_kind.eq_ignore_ascii_case(&t),
            };
            if !matches {
                return false;
            }
        }
    }
    if let Some(ref pm) = filter.payment_method {
        let p = pm.trim().to_ascii_lowercase();
        if !p.is_empty() {
            let actual = payment_method.unwrap_or("").to_ascii_lowercase();
            if actual != p {
                return false;
            }
        }
    }
    if let Some(ref pid) = filter.product_id {
        let pid_t = pid.trim();
        if !pid_t.is_empty()
            && !items
                .iter()
                .any(|it| it.product_id.as_deref() == Some(pid_t))
        {
            return false;
        }
    }
    if let Some(ref pname) = filter.product_name {
        let pn = pname.trim().to_ascii_lowercase();
        if !pn.is_empty()
            && !items
                .iter()
                .any(|it| it.name.to_ascii_lowercase() == pn)
        {
            return false;
        }
    }
    true
}

pub(crate) fn build_customer_history_report(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<CustomerHistoryReportData> {
    let cid = filter.customer_id.trim();
    if cid.is_empty() {
        return Err(AppError::Validation("Customer ID is required".into()));
    }

    let (detail, active_posting_count) = get_customer_workspace_detail(conn, cid)?;
    let business = get_business_profile(conn)?;
    let all_time_financials = detail.financials;

    let start_date = filter
        .start_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let end_date = filter
        .end_date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let (Some(s), Some(e)) = (&start_date, &end_date) {
        if s.as_str() > e.as_str() {
            return Err(AppError::Validation(
                "Start date cannot be after end date".into(),
            ));
        }
    }
    let start_ms = match &start_date {
        Some(s) => Some(ist_start_of_day_epoch_ms(s)?),
        None => None,
    };
    let end_ms = match &end_date {
        Some(e) => Some(ist_end_exclusive_epoch_ms(e)?),
        None => None,
    };

    // Exact opening balance before start_ms
    let mut opening_balance_paise = 0i64;
    if let Some(sms) = start_ms {
        let mut pre_stmt = conn.prepare(
            "SELECT category, transaction_type, doc_kind, amount_paise, paid_amount_paise
             FROM transactions
             WHERE customer_id = ?1
               AND is_reversed = 0 AND doc_kind != 'REVERSAL'
               AND tx_date_epoch_ms < ?2",
        )?;
        let pre_rows = pre_stmt.query_map(params![cid, sms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for r in pre_rows {
            let (cat, tt, dk, amt, paid) = r?;
            opening_balance_paise = opening_balance_paise
                .checked_add(signed_customer_delta(&cat, &tt, &dk, amt, paid))
                .ok_or_else(|| AppError::Internal("Opening balance overflow".into()))?;
        }
    }

    let mut clauses = vec![
        "t.customer_id = ?1".to_string(),
        "t.is_reversed = 0".to_string(),
        "t.doc_kind != 'REVERSAL'".to_string(),
    ];
    let mut bind_vals: Vec<SqlValue> = vec![SqlValue::Text(cid.to_string())];
    if let Some(sms) = start_ms {
        bind_vals.push(SqlValue::Integer(sms));
        clauses.push(format!("t.tx_date_epoch_ms >= ?{}", bind_vals.len()));
    }
    if let Some(ems) = end_ms {
        bind_vals.push(SqlValue::Integer(ems));
        clauses.push(format!("t.tx_date_epoch_ms < ?{}", bind_vals.len()));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let excluded_reversed_count = if start_ms.is_none() && end_ms.is_none() {
        // The chronological index covers the all-time count. The projection
        // and ledger rows come from the same report snapshot.
        let all_postings: i64 = conn.query_row(
            "SELECT COUNT(*) FROM transactions INDEXED BY idx_tx_cust_date WHERE customer_id = ?1",
            [cid],
            |r| r.get(0),
        )?;
        all_postings - active_posting_count
    } else {
        let rev_count_sql = format!(
            "SELECT COUNT(*) FROM transactions t WHERE t.customer_id = ?1 AND (t.is_reversed = 1 OR t.doc_kind = 'REVERSAL'){}{}",
            if start_ms.is_some() { " AND t.tx_date_epoch_ms >= ?2" } else { "" },
            match (start_ms, end_ms) {
                (Some(_), Some(_)) => " AND t.tx_date_epoch_ms < ?3",
                (None, Some(_)) => " AND t.tx_date_epoch_ms < ?2",
                _ => "",
            }
        );
        conn.query_row(&rev_count_sql, rusqlite::params_from_iter(bind_vals.iter()), |r| r.get(0))?
    };

    let ledger_sql = format!(
        "SELECT t.id, t.tx_date, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.paid_amount_paise, t.outward_freight_paise,
                t.discount_paise, (t.cgst_paise + t.sgst_paise + t.igst_paise) AS tax_paise,
                t.payment_method, t.reference_no, t.notes,
                (SELECT i.invoice_number FROM invoices i WHERE i.linked_sale_tx_id = t.id ORDER BY i.created_at DESC LIMIT 1) AS inv_no,
                t.received_kind
         FROM transactions t
         {where_sql}
         ORDER BY t.tx_date_epoch_ms ASC, t.created_at ASC, t.id ASC"
    );

    let mut stmt = conn.prepare(&ledger_sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;

    let has_non_date_filters = filter.only_payments == Some(true)
        || filter.product_id.as_deref().map(str::trim).is_some_and(|s| !s.is_empty())
        || filter.product_name.as_deref().map(str::trim).is_some_and(|s| !s.is_empty())
        || filter.transaction_type.as_deref().map(str::trim).is_some_and(|s| !s.is_empty())
        || filter.payment_method.as_deref().map(str::trim).is_some_and(|s| !s.is_empty());

    let mut running_balance = opening_balance_paise;
    let mut filtered_product_sent_paise = 0i64;
    let mut filtered_product_received_paise = 0i64;
    let mut filtered_payment_received_paise = 0i64;
    let mut filtered_payment_given_paise = 0i64;
    let mut filtered_adjustments_net_paise = 0i64;
    let mut ledger_entries = Vec::new();

    struct RawLedgerRow {
        tx_id: String,
        tx_date: String,
        category: String,
        tx_type: String,
        doc_kind: String,
        amount: i64,
        paid: i64,
        freight: i64,
        discount: i64,
        tax: i64,
        payment_method: Option<String>,
        reference_no: String,
        notes: String,
        invoice_number: Option<String>,
        received_kind: Option<String>,
        delta: i64,
        running_balance: i64,
    }

    let mut chunk: Vec<RawLedgerRow> = Vec::with_capacity(400);
    let mut flush_chunk = |batch: &mut Vec<RawLedgerRow>| -> AppResult<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let sale_ids: Vec<String> = batch
            .iter()
            .filter(|row| row.category == "SALE")
            .map(|row| row.tx_id.clone())
            .collect();
        let mut items_map = load_tx_items_batch(conn, &sale_ids)?;
        for row in batch.drain(..) {
            let items = if row.category == "SALE" {
                items_map.remove(&row.tx_id).unwrap_or_default()
            } else {
                Vec::new()
            };
            if !entry_matches_filters(
                &row.category,
                &row.tx_type,
                &row.doc_kind,
                row.payment_method.as_deref(),
                &items,
                filter,
            ) {
                continue;
            }
            match (row.category.as_str(), row.tx_type.as_str(), row.doc_kind.as_str()) {
                ("SALE", "sent", _) => {
                    filtered_product_sent_paise += row.amount;
                    filtered_payment_received_paise += row.paid;
                }
                ("SALE", "received", _) => {
                    filtered_product_received_paise += row.amount;
                    filtered_payment_given_paise += row.paid;
                }
                ("PAYMENT", "received", _) => {
                    filtered_payment_received_paise += row.amount;
                }
                ("PAYMENT", "paid" | "sent", _) => {
                    filtered_payment_given_paise += row.amount;
                }
                (_, _, "ADJ_RECEIVABLE") => {
                    filtered_adjustments_net_paise += row.amount;
                }
                (_, _, "ADJ_PAYABLE") => {
                    filtered_adjustments_net_paise -= row.amount;
                }
                _ => {}
            }

            let friendly_label = if matches!(row.doc_kind.as_str(), "OPENING_RECEIVABLE" | "OPENING_PAYABLE")
                && row.notes.contains("Balance Carried Forward")
            {
                "Balance Carried Forward".to_string()
            } else {
                friendly_tx_label_ext(
                    &row.category,
                    &row.tx_type,
                    &row.doc_kind,
                    row.received_kind.as_deref(),
                )
                .to_string()
            };

            ledger_entries.push(CustomerLedgerEntry {
                tx_id: row.tx_id,
                tx_date: row.tx_date,
                category: row.category,
                transaction_type: row.tx_type,
                doc_kind: row.doc_kind,
                friendly_label,
                invoice_number: row.invoice_number,
                payment_method: row.payment_method,
                reference_no: row.reference_no,
                amount_paise: row.amount,
                paid_amount_paise: row.paid,
                freight_paise: row.freight,
                discount_paise: row.discount,
                tax_paise: row.tax,
                balance_delta_paise: row.delta,
                running_balance_paise: row.running_balance,
                notes: row.notes,
                items,
            });
        }
        Ok(())
    };

    while let Some(r) = rows.next()? {
        let tx_id: String = r.get(0)?;
        let tx_date: String = r.get(1)?;
        let category: String = r.get(2)?;
        let tx_type: String = r.get(3)?;
        let doc_kind: String = r.get(4)?;
        let amount: i64 = r.get(5)?;
        let paid: i64 = r.get(6)?;
        let freight: i64 = r.get(7)?;
        let discount: i64 = r.get(8)?;
        let tax: i64 = r.get(9)?;
        let payment_method: Option<String> = r.get(10)?;
        let reference_no: String = r.get(11)?;
        let notes: String = r.get(12)?;
        let invoice_number: Option<String> = r.get(13)?;
        let received_kind: Option<String> = r.get(14)?;

        let delta = signed_customer_delta(&category, &tx_type, &doc_kind, amount, paid);
        running_balance = running_balance
            .checked_add(delta)
            .ok_or_else(|| AppError::Internal("Running balance overflow".into()))?;

        chunk.push(RawLedgerRow {
            tx_id,
            tx_date,
            category,
            tx_type,
            doc_kind,
            amount,
            paid,
            freight,
            discount,
            tax,
            payment_method,
            reference_no,
            notes,
            invoice_number,
            received_kind,
            delta,
            running_balance,
        });
        if chunk.len() >= 400 {
            flush_chunk(&mut chunk)?;
        }
    }
    flush_chunk(&mut chunk)?;

    let mut filter_parts = vec![format!(
        "Period: {}",
        format_period_label(start_date.as_deref(), end_date.as_deref())
    )];
    if let Some(ref tt) = filter.transaction_type {
        if !tt.trim().is_empty() {
            filter_parts.push(format!("Type: {}", tt.trim()));
        }
    }
    if let Some(ref pn) = filter.product_name {
        if !pn.trim().is_empty() {
            filter_parts.push(format!("Product: {}", pn.trim()));
        }
    }
    if let Some(ref pm) = filter.payment_method {
        if !pm.trim().is_empty() {
            filter_parts.push(format!("Method: {}", pm.trim().to_ascii_uppercase()));
        }
    }
    if filter.only_payments == Some(true) {
        filter_parts.push("Payments Only".to_string());
    }

    Ok(CustomerHistoryReportData {
        business,
        customer: detail.customer,
        all_time_financials,
        start_date,
        end_date,
        filter_summary: filter_parts.join(" | "),
        has_non_date_filters,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        opening_balance_paise,
        closing_balance_paise: running_balance,
        filtered_product_sent_paise,
        filtered_product_received_paise,
        filtered_payment_received_paise,
        filtered_payment_given_paise,
        filtered_adjustments_net_paise,
        excluded_reversed_count,
        ledger_entries,
    })
}

fn format_date_dmy(iso: &str) -> String {
    NaiveDate::parse_from_str(iso.trim(), "%Y-%m-%d")
        .map(|d| d.format("%d-%m-%Y").to_string())
        .unwrap_or_else(|_| iso.trim().to_string())
}

fn format_period_dmy(start: Option<&str>, end: Option<&str>) -> String {
    let s = start.map(str::trim).filter(|v| !v.is_empty()).map(format_date_dmy);
    let e = end.map(str::trim).filter(|v| !v.is_empty()).map(format_date_dmy);
    match (s, e) {
        (Some(s), Some(e)) => format!("{s} TO {e}"),
        (Some(s), None) => format!("FROM {s}"),
        (None, Some(e)) => format!("UP TO {e}"),
        (None, None) => "ALL TIME".to_string(),
    }
}

fn today_ist_dmy() -> String {
    Utc::now()
        .with_timezone(&Kolkata)
        .date_naive()
        .format("%d-%m-%Y")
        .to_string()
}

fn build_entry_details(entry: &CustomerLedgerEntry) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(ref inv) = entry.invoice_number {
        parts.push(format!("Invoice: {inv}"));
    }
    if entry.freight_paise > 0 {
        parts.push(format!("Transport {}", format_num_inr(entry.freight_paise)));
    }
    if entry.discount_paise > 0 {
        parts.push(format!("Discount -{}", format_num_inr(entry.discount_paise)));
    }
    if entry.tax_paise > 0 {
        parts.push(format!("GST {}", format_num_inr(entry.tax_paise)));
    }
    if entry.paid_amount_paise > 0 && entry.category == "SALE" {
        let pm = entry
            .payment_method
            .as_deref()
            .unwrap_or("cash")
            .to_ascii_uppercase();
        parts.push(format!("Paid ({pm}) {}", format_num_inr(entry.paid_amount_paise)));
    }
    if !entry.reference_no.trim().is_empty() {
        parts.push(format!("Ref: {}", entry.reference_no.trim()));
    }
    if !entry.notes.trim().is_empty() && entry.notes.trim() != entry.friendly_label {
        parts.push(format!("Note: {}", entry.notes.trim()));
    }
    parts
}

fn build_multi_summary_text(entry: &CustomerLedgerEntry) -> String {
    let items_subtotal: i64 = entry.items.iter().map(|it| it.line_total_paise).sum();
    let mut parts = vec![format!("Subtotal {}", format_num_inr(items_subtotal))];
    if entry.freight_paise > 0 {
        parts.push(format!("Transport {}", format_num_inr(entry.freight_paise)));
    }
    if entry.discount_paise > 0 {
        parts.push(format!("Discount -{}", format_num_inr(entry.discount_paise)));
    }
    if entry.tax_paise > 0 {
        parts.push(format!("GST {}", format_num_inr(entry.tax_paise)));
    }
    if entry.paid_amount_paise > 0 && entry.category == "SALE" {
        let pm = entry
            .payment_method
            .as_deref()
            .unwrap_or("cash")
            .to_ascii_uppercase();
        parts.push(format!("Paid ({pm}) {}", format_num_inr(entry.paid_amount_paise)));
    }
    if let Some(ref inv) = entry.invoice_number {
        parts.push(format!("Invoice: {inv}"));
    }
    if !entry.reference_no.trim().is_empty() {
        parts.push(format!("Ref: {}", entry.reference_no.trim()));
    }
    if !entry.notes.trim().is_empty() && entry.notes.trim() != entry.friendly_label {
        parts.push(format!("Note: {}", entry.notes.trim()));
    }
    parts.join(" | ")
}

struct PdfColSpec {
    label: &'static str,
    width: f32,
    right: bool,
}

struct PdfLedgerGrid {
    cols: Vec<PdfColSpec>,
    painted_page: usize,
    row_index: usize,
}

impl PdfLedgerGrid {
    const PAD_X: f32 = 2.0;
    const PAD_Y: f32 = 2.0;
    const LINE_H: f32 = 3.85;
    const HEADER_H: f32 = 7.5;
    const OUTER_GRAY: f32 = 0.35;
    const OUTER_W: f32 = 0.65;
    const INNER_GRAY: f32 = 0.74;
    const INNER_W: f32 = 0.35;
    const SHADE_GRAY: f32 = 0.955;

    fn new(show_balance: bool) -> Self {
        let cols = if show_balance {
            vec![
                PdfColSpec { label: "Date", width: 20.0, right: false },
                PdfColSpec { label: "Type", width: 30.5, right: false },
                PdfColSpec { label: "Product / details", width: 52.5, right: false },
                PdfColSpec { label: "Qty", width: 15.5, right: true },
                PdfColSpec { label: "Rate", width: 19.5, right: true },
                PdfColSpec { label: "Amount", width: 22.0, right: true },
                PdfColSpec { label: "Balance", width: 22.0, right: true },
            ]
        } else {
            vec![
                PdfColSpec { label: "Date", width: 21.0, right: false },
                PdfColSpec { label: "Type", width: 31.0, right: false },
                PdfColSpec { label: "Product / details", width: 68.0, right: false },
                PdfColSpec { label: "Qty", width: 17.0, right: true },
                PdfColSpec { label: "Rate", width: 21.0, right: true },
                PdfColSpec { label: "Amount", width: 24.0, right: true },
            ]
        };
        Self {
            cols,
            painted_page: 0,
            row_index: 0,
        }
    }

    fn col_left(&self, idx: usize) -> f32 {
        LEFT + self.cols.iter().take(idx).map(|c| c.width).sum::<f32>()
    }

    fn ensure_header(&mut self, report: &mut ReportPdf, needed_h: f32) {
        let header_if_needed = if self.painted_page == report.page_num() {
            0.0
        } else {
            Self::HEADER_H
        };
        if report.available_height() < needed_h + header_if_needed {
            report.next_page();
        }
        if self.painted_page != report.page_num() {
            self.draw_header(report);
        }
    }

    fn draw_header(&mut self, report: &mut ReportPdf) {
        let top = report.y;
        let bot = top - Self::HEADER_H;
        report.layer.fill_gray(LEFT, bot, report.right - LEFT, Self::HEADER_H, Self::SHADE_GRAY);

        let text_y = top - 5.1;
        let mut x = LEFT;
        for (i, col) in self.cols.iter().enumerate() {
            if col.right {
                report.layer.write_right(PdfFont::Bold, 8.5, x + col.width - Self::PAD_X, text_y, col.label);
            } else {
                report.layer.write_text(PdfFont::Bold, 8.5, x + Self::PAD_X, text_y, col.label);
            }
            if i > 0 {
                report.layer.draw_line_styled(x, top, x, bot, Self::INNER_GRAY, Self::INNER_W);
            }
            x += col.width;
        }
        report.layer.draw_line_styled(LEFT, top, report.right, top, Self::OUTER_GRAY, Self::OUTER_W);
        report.layer.draw_line_styled(LEFT, bot, report.right, bot, Self::OUTER_GRAY, Self::OUTER_W);
        report.layer.draw_line_styled(LEFT, top, LEFT, bot, Self::OUTER_GRAY, Self::OUTER_W);
        report.layer.draw_line_styled(report.right, top, report.right, bot, Self::OUTER_GRAY, Self::OUTER_W);

        report.y = bot;
        self.painted_page = report.page_num();
    }

    fn draw_single_row(
        &mut self,
        report: &mut ReportPdf,
        date_text: &str,
        type_lines: &[String],
        main_title: &str,
        sub_lines: &[String],
        qty: &str,
        rate: &str,
        amount: &str,
        balance: Option<&str>,
        shaded: bool,
        bold_row: bool,
    ) {
        let title_font = if bold_row { PdfFont::Bold } else { PdfFont::Regular };
        let w_type = self.cols[1].width - 2.0 * Self::PAD_X;
        let w_prod = self.cols[2].width - 2.0 * Self::PAD_X;

        let wrapped_type: Vec<String> = type_lines
            .iter()
            .flat_map(|t| wrap_text(title_font, 8.5, w_type, t))
            .collect();
        let wrapped_main = wrap_text(title_font, 8.8, w_prod, main_title);
        let wrapped_sub: Vec<String> = sub_lines
            .iter()
            .flat_map(|s| wrap_text(PdfFont::Regular, 7.8, w_prod, s))
            .collect();

        let prod_count = wrapped_main.len() + wrapped_sub.len();
        let max_lines = prod_count.max(wrapped_type.len()).max(1);
        let height = (max_lines as f32 * Self::LINE_H + 2.0 * Self::PAD_Y).max(8.5);

        self.ensure_header(report, height);
        let top = report.y;
        let bot = top - height;

        if shaded {
            report.layer.fill_gray(LEFT, bot, report.right - LEFT, height, Self::SHADE_GRAY);
        } else if self.row_index % 2 == 1 {
            report.layer.fill_gray(LEFT, bot, report.right - LEFT, height, 0.985);
        }

        let first_y = top - Self::PAD_Y - 3.0;
        let font_cell = if bold_row { PdfFont::Bold } else { PdfFont::Regular };

        report.layer.write_text(font_cell, 8.5, self.col_left(0) + Self::PAD_X, first_y, date_text);
        for (idx, line) in wrapped_type.iter().enumerate() {
            report.layer.write_text(
                font_cell,
                8.5,
                self.col_left(1) + Self::PAD_X,
                first_y - idx as f32 * Self::LINE_H,
                line,
            );
        }
        for (idx, line) in wrapped_main.iter().enumerate() {
            report.layer.write_text(
                title_font,
                8.8,
                self.col_left(2) + Self::PAD_X,
                first_y - idx as f32 * Self::LINE_H,
                line,
            );
        }
        for (idx, line) in wrapped_sub.iter().enumerate() {
            let y = first_y - (wrapped_main.len() + idx) as f32 * Self::LINE_H;
            report.layer.write_text_gray(
                PdfFont::Regular,
                7.8,
                self.col_left(2) + Self::PAD_X,
                y,
                0.38,
                line,
            );
        }

        report.layer.write_right(font_cell, 8.5, self.col_left(4) - Self::PAD_X, first_y, qty);
        report.layer.write_right(font_cell, 8.5, self.col_left(5) - Self::PAD_X, first_y, rate);
        report.layer.write_right(font_cell, 8.5, self.col_left(6) - Self::PAD_X, first_y, amount);
        if let Some(bal) = balance {
            if self.cols.len() == 7 {
                report.layer.write_right(PdfFont::Bold, 8.5, report.right - Self::PAD_X, first_y, bal);
            }
        }

        let mut x = LEFT;
        for (i, col) in self.cols.iter().enumerate() {
            if i > 0 {
                report.layer.draw_line_styled(x, top, x, bot, Self::INNER_GRAY, Self::INNER_W);
            }
            x += col.width;
        }
        report.layer.draw_line_styled(LEFT, top, LEFT, bot, Self::OUTER_GRAY, Self::OUTER_W);
        report.layer.draw_line_styled(report.right, top, report.right, bot, Self::OUTER_GRAY, Self::OUTER_W);
        report.layer.draw_line_styled(LEFT, bot, report.right, bot, Self::OUTER_GRAY, Self::OUTER_W);

        report.y = bot;
        self.row_index += 1;
    }

    fn draw_multi_block(&mut self, report: &mut ReportPdf, entry: &CustomerLedgerEntry) {
        let show_balance = self.cols.len() == 7;
        let w_type = self.cols[1].width - 2.0 * Self::PAD_X;
        let w_prod = self.cols[2].width - 2.0 * Self::PAD_X;
        let w_summary = self.cols[2].width + self.cols[3].width + self.cols[4].width - 2.0 * Self::PAD_X;

        struct PreparedItem {
            lines: Vec<String>,
            disc_line: Option<String>,
            qty: String,
            rate: String,
            amount: String,
            height: f32,
        }

        let mut items_prep = Vec::with_capacity(entry.items.len());
        for it in &entry.items {
            let mut lines = wrap_text(PdfFont::Regular, 8.3, w_prod, &it.name);
            let disc_line = if it.discount_paise > 0 {
                Some(format!("Disc: -{}", format_num_inr(it.discount_paise)))
            } else {
                None
            };
            if let Some(ref dl) = disc_line {
                lines.extend(wrap_text(PdfFont::Regular, 7.6, w_prod, dl));
            }
            let cnt = lines.len().max(1);
            let h = (cnt as f32 * 3.7 + 3.2).max(8.2);
            items_prep.push(PreparedItem {
                lines,
                disc_line,
                qty: format_qty(it.qty_milli, &it.unit),
                rate: format_num_inr(it.price_paise),
                amount: format_num_inr(it.line_total_paise),
                height: h,
            });
        }

        let summary_text = build_multi_summary_text(entry);
        let summary_lines = wrap_text(PdfFont::Regular, 8.3, w_summary, &summary_text);
        let summary_h = (summary_lines.len().max(1) as f32 * 3.85 + 3.6).max(8.0);

        let total_items_h: f32 = items_prep.iter().map(|p| p.height).sum();
        let total_block_h = total_items_h + summary_h;

        let header_if_needed = if self.painted_page == report.page_num() {
            0.0
        } else {
            Self::HEADER_H
        };

        // Keep multi-product block together on one page whenever it fits within a page
        if total_block_h <= report.body_capacity() - Self::HEADER_H {
            if report.available_height() < total_block_h + header_if_needed {
                report.next_page();
            }
            if self.painted_page != report.page_num() {
                self.draw_header(report);
            }
        } else {
            self.ensure_header(report, items_prep[0].height);
        }

        let date_str = format_date_dmy(&entry.tx_date);
        let mut type_raw = vec![entry.friendly_label.clone()];
        if let Some(ref pm) = entry.payment_method {
            type_raw.push(format!("Method: {}", pm.to_ascii_uppercase()));
        }
        let type_wrapped: Vec<String> = type_raw
            .iter()
            .flat_map(|t| wrap_text(PdfFont::Regular, 8.5, w_type, t))
            .collect();

        let col0_x = self.col_left(0);
        let col1_x = self.col_left(1);
        let col2_x = self.col_left(2);
        let col3_x = self.col_left(3);
        let col4_x = self.col_left(4);
        let col5_x = self.col_left(5);
        let col6_x = self.col_left(6);
        let col1_w = self.cols[1].width;
        let amt_right_x = col6_x;

        let mut chunk_top = report.y;
        let draw_chunk_frame = |report: &mut ReportPdf, c_top: f32, c_bot: f32, draw_date_type: bool, close_bottom: bool, summary_top_opt: Option<f32>| {
            if draw_date_type {
                let h = c_top - c_bot;
                let mid_y = c_bot + h / 2.0 - 1.0;
                let date_y = if h < 20.0 { c_top - 5.0 } else { mid_y };
                report.layer.write_text(PdfFont::Regular, 8.5, col0_x + Self::PAD_X, date_y, &date_str);
                let type_block_h = type_wrapped.len() as f32 * Self::LINE_H;
                let type_start_y = if h < 20.0 {
                    c_top - 5.0
                } else {
                    c_bot + (h + type_block_h) / 2.0 - 3.0
                };
                for (ti, tl) in type_wrapped.iter().enumerate() {
                    report.layer.write_text(
                        PdfFont::Regular,
                        8.5,
                        col1_x + Self::PAD_X,
                        type_start_y - ti as f32 * Self::LINE_H,
                        tl,
                    );
                }
            }

            // Full-height dividers for Date|Type, Type|Product, Amount|Balance
            report.layer.draw_line_styled(col2_x - col1_w, c_top, col2_x - col1_w, c_bot, Self::INNER_GRAY, Self::INNER_W);
            report.layer.draw_line_styled(col2_x, c_top, col2_x, c_bot, Self::INNER_GRAY, Self::INNER_W);
            if show_balance {
                report.layer.draw_line_styled(col6_x, c_top, col6_x, c_bot, Self::INNER_GRAY, Self::INNER_W);
            }
            // Item-area vertical dividers (Qty | Rate | Amount) stop cleanly above the summary row
            let item_bot = summary_top_opt.unwrap_or(c_bot);
            if c_top > item_bot {
                report.layer.draw_line_styled(col3_x, c_top, col3_x, item_bot, Self::INNER_GRAY, Self::INNER_W);
                report.layer.draw_line_styled(col4_x, c_top, col4_x, item_bot, Self::INNER_GRAY, Self::INNER_W);
                report.layer.draw_line_styled(col5_x, c_top, col5_x, item_bot, Self::INNER_GRAY, Self::INNER_W);
            } else if summary_top_opt.is_some() {
                // Summary row also separates Amount from Qty/Rate
                report.layer.draw_line_styled(col5_x, c_top, col5_x, c_bot, Self::INNER_GRAY, Self::INNER_W);
            }
            if summary_top_opt.is_some() && c_top > item_bot {
                // On the summary row band itself, draw divider between Summary text and Amount
                report.layer.draw_line_styled(col5_x, item_bot, col5_x, c_bot, Self::INNER_GRAY, Self::INNER_W);
            }

            report.layer.draw_line_styled(LEFT, c_top, LEFT, c_bot, Self::OUTER_GRAY, Self::OUTER_W);
            report.layer.draw_line_styled(report.right, c_top, report.right, c_bot, Self::OUTER_GRAY, Self::OUTER_W);
            if close_bottom {
                report.layer.draw_line_styled(LEFT, c_bot, report.right, c_bot, Self::OUTER_GRAY, Self::OUTER_W);
            }
        };

        let mut drew_dt_on_any_chunk = false;
        let is_alt = self.row_index % 2 == 1;
        for (idx, item) in items_prep.iter().enumerate() {
            if report.available_height() < item.height {
                draw_chunk_frame(report, chunk_top, report.y, !drew_dt_on_any_chunk, true, None);
                drew_dt_on_any_chunk = true;
                report.next_page();
                self.draw_header(report);
                chunk_top = report.y;
            }
            let it_top = report.y;
            let it_bot = it_top - item.height;
            if is_alt {
                report.layer.fill_gray(LEFT, it_bot, report.right - LEFT, item.height, 0.985);
            }
            let text_y = it_top - 4.8;
            let has_disc_at_end = item.disc_line.is_some();
            for (li, line) in item.lines.iter().enumerate() {
                let y = text_y - li as f32 * 3.7;
                if has_disc_at_end && li == item.lines.len() - 1 {
                    report.layer.write_text_gray(PdfFont::Regular, 7.6, col2_x + Self::PAD_X, y, 0.40, line);
                } else {
                    report.layer.write_text(PdfFont::Regular, 8.3, col2_x + Self::PAD_X, y, line);
                }
            }
            report.layer.write_right(PdfFont::Regular, 8.3, col4_x - Self::PAD_X, text_y, &item.qty);
            report.layer.write_right(PdfFont::Regular, 8.3, col5_x - Self::PAD_X, text_y, &item.rate);
            report.layer.write_right(PdfFont::Regular, 8.3, amt_right_x - Self::PAD_X, text_y, &item.amount);

            if idx + 1 < items_prep.len() {
                report.layer.draw_line_styled(col2_x, it_bot, amt_right_x, it_bot, 0.82, 0.30);
            }
            report.y = it_bot;
        }

        if report.available_height() < summary_h {
            draw_chunk_frame(report, chunk_top, report.y, !drew_dt_on_any_chunk, true, None);
            drew_dt_on_any_chunk = true;
            report.next_page();
            self.draw_header(report);
            chunk_top = report.y;
        }

        let sum_top = report.y;
        let sum_bot = sum_top - summary_h;
        report.layer.fill_gray(col2_x, sum_bot, report.right - col2_x, summary_h, Self::SHADE_GRAY);
        report.layer.draw_line_styled(col2_x, sum_top, report.right, sum_top, 0.72, 0.35);

        let sum_y = sum_top - 4.9;
        for (li, line) in summary_lines.iter().enumerate() {
            report.layer.write_text(
                PdfFont::Regular,
                8.3,
                col2_x + Self::PAD_X,
                sum_y - li as f32 * Self::LINE_H,
                line,
            );
        }
        report.layer.write_right(
            PdfFont::Bold,
            8.8,
            amt_right_x - Self::PAD_X,
            sum_y,
            &format_num_inr(entry.amount_paise),
        );
        if show_balance {
            report.layer.write_right(
                PdfFont::Bold,
                8.8,
                report.right - Self::PAD_X,
                sum_y,
                &format_num_inr(entry.running_balance_paise),
            );
        }
        report.y = sum_bot;

        draw_chunk_frame(report, chunk_top, sum_bot, !drew_dt_on_any_chunk, true, Some(sum_top));
        self.row_index += 1;
    }
}

pub fn export_customer_history_pdf(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;
    let (filename, bytes) = render_customer_history_pdf(&data);
    Ok(to_export_result(filename, "application/pdf", bytes))
}

pub(crate) fn render_customer_history_pdf(data: &CustomerHistoryReportData) -> (String, Vec<u8>) {
    let period_dmy = format_period_dmy(data.start_date.as_deref(), data.end_date.as_deref());
    let stmt_date = today_ist_dmy();
    let mut report = ReportPdf::new(&data.business.name, "Customer Statement", &period_dmy, false);

    // 1. Clean centered business title + period subtitle matching sample PDF
    report.y -= 2.0;
    let center_x = (LEFT + report.right) / 2.0;
    report.layer.write_center(PdfFont::Bold, 16.5, center_x, report.y, &data.business.name);
    report.y -= 7.5;
    report.layer.write_text_gray(
        PdfFont::Regular,
        8.5,
        LEFT,
        report.y,
        0.42,
        &format!("CUSTOMER STATEMENT / {period_dmy}"),
    );
    if !data.business.gst_number.trim().is_empty() {
        report.layer.write_right_rgb(
            PdfFont::Regular,
            8.0,
            report.right,
            report.y,
            [0.42, 0.42, 0.42],
            &format!("GSTIN: {}", data.business.gst_number.trim()),
        );
    }
    report.y -= 2.5;
    report.layer.draw_line_styled(LEFT, report.y, report.right, report.y, 0.80, 0.35);
    report.y -= 6.5;

    // 2. Customer identity + contact + statement date
    for line in wrap_text(PdfFont::Bold, 13.5, report.right - LEFT, &data.customer.name) {
        report.layer.write_text(PdfFont::Bold, 13.5, LEFT, report.y, &line);
        report.y -= 5.2;
    }
    let mut meta_parts = Vec::new();
    if !data.customer.business_name.trim().is_empty() {
        meta_parts.push(data.customer.business_name.trim().to_string());
    }
    if !data.customer.phone.trim().is_empty() {
        meta_parts.push(format!("Phone: {}", data.customer.phone.trim()));
    }
    if !data.customer.gst_number.trim().is_empty() {
        meta_parts.push(format!("GSTIN: {}", data.customer.gst_number.trim()));
    }
    let meta_left = if meta_parts.is_empty() {
        format!("Statement date: {stmt_date}")
    } else {
        format!("{} | Statement date: {stmt_date}", meta_parts.join(" | "))
    };
    for line in wrap_text(PdfFont::Regular, 9.0, report.right - LEFT, &meta_left) {
        report.layer.write_text_gray(PdfFont::Regular, 9.0, LEFT, report.y, 0.25, &line);
        report.y -= 4.2;
    }
    if !data.customer.address.trim().is_empty() {
        for line in wrap_text(PdfFont::Regular, 8.5, report.right - LEFT, data.customer.address.trim()) {
            report.layer.write_text_gray(PdfFont::Regular, 8.5, LEFT, report.y, 0.40, &line);
            report.y -= 3.8;
        }
    }
    if data.has_non_date_filters {
        for line in wrap_text(PdfFont::Regular, 8.5, report.right - LEFT, &format!("Filters: {}", data.filter_summary)) {
            report.layer.write_text_gray(PdfFont::Regular, 8.5, LEFT, report.y, 0.35, &line);
            report.y -= 3.8;
        }
    }
    report.y -= 2.5;

    // 3. Outlined 4-column Summary Grid matching sample PDF
    let box_w = report.right - LEFT;
    let col_w = box_w / 4.0;
    let lbl_h = 6.5;
    let val_h = 8.0;
    let sum_h = lbl_h + val_h;
    report.reserve(sum_h + 6.0);
    let box_top = report.y;
    let box_mid = box_top - lbl_h;
    let box_bot = box_top - sum_h;

    report.layer.fill_gray(LEFT, box_mid, box_w, lbl_h, 0.955);
    report.layer.outline_rect_styled(LEFT, box_bot, box_w, sum_h, 0.62, 0.55);
    report.layer.draw_line_styled(LEFT, box_mid, report.right, box_mid, 0.74, 0.35);

    let summary_cells = [
        ("Product sent", format_inr_plain(data.filtered_product_sent_paise)),
        ("Product received", format_inr_plain(data.filtered_product_received_paise)),
        ("Payment received", format_inr_plain(data.filtered_payment_received_paise)),
        ("Payment given", format_inr_plain(data.filtered_payment_given_paise)),
    ];
    for (ci, (lbl, val)) in summary_cells.iter().enumerate() {
        let cx = LEFT + ci as f32 * col_w;
        if ci > 0 {
            report.layer.draw_line_styled(cx, box_top, cx, box_bot, 0.74, 0.35);
        }
        report.layer.write_text_gray(PdfFont::Bold, 8.5, cx + 2.5, box_top - 4.4, 0.25, lbl);
        report.layer.write_text(PdfFont::Bold, 10.0, cx + 2.5, box_mid - 5.4, val);
    }
    report.y = box_bot - 6.5;

    // 4. Transactions Table
    report.reserve(18.0);
    let heading = format!("Transactions ({})", data.ledger_entries.len());
    report.layer.write_text(PdfFont::Bold, 12.5, LEFT, report.y, &heading);
    if data.excluded_reversed_count > 0 {
        report.layer.write_right_rgb(
            PdfFont::Regular,
            8.0,
            report.right,
            report.y,
            [0.45, 0.45, 0.45],
            &format!("{} reversed entries excluded", data.excluded_reversed_count),
        );
    }
    report.y -= 4.0;

    if data.ledger_entries.is_empty() && data.has_non_date_filters {
        report.paragraph(PdfFont::Regular, 10.0, "No transactions matched the active filters.");
    } else {
        let show_balance = !data.has_non_date_filters;
        let mut grid = PdfLedgerGrid::new(show_balance);
        if show_balance && (data.opening_balance_paise != 0 || data.start_date.is_some()) {
            let op_date = data.start_date.as_deref().map(format_date_dmy).unwrap_or_default();
            let op_desc = format!(
                "Opening balance brought forward ({})",
                balance_status_text(data.opening_balance_paise)
            );
            let op_bal = format_num_inr(data.opening_balance_paise);
            grid.draw_single_row(
                &mut report,
                &op_date,
                &["Opening".to_string()],
                &op_desc,
                &[],
                "-",
                "-",
                "-",
                Some(&op_bal),
                true,
                true,
            );
        }

        for entry in &data.ledger_entries {
            let mut type_lines = vec![entry.friendly_label.clone()];
            if let Some(ref pm) = entry.payment_method {
                if !entry.items.is_empty() {
                    type_lines.push(format!("Method: {}", pm.to_ascii_uppercase()));
                }
            }
            let details = build_entry_details(entry);
            let amt_str = format_num_inr(entry.amount_paise);
            let bal_str = format_num_inr(entry.running_balance_paise);
            let bal_opt = if show_balance { Some(bal_str.as_str()) } else { None };

            if entry.items.is_empty() {
                let mut main_title = entry.friendly_label.clone();
                let mut sub = Vec::new();
                if let Some(ref pm) = entry.payment_method {
                    main_title = pm.to_ascii_uppercase();
                    sub.extend(details);
                } else if !details.is_empty() {
                    sub.extend(details);
                }
                grid.draw_single_row(
                    &mut report,
                    &format_date_dmy(&entry.tx_date),
                    &type_lines,
                    &main_title,
                    &sub,
                    "-",
                    "-",
                    &amt_str,
                    bal_opt,
                    false,
                    false,
                );
            } else if entry.items.len() == 1 {
                let it = &entry.items[0];
                let mut sub = Vec::new();
                if it.discount_paise > 0 {
                    sub.push(format!("Item Disc: -{}", format_num_inr(it.discount_paise)));
                }
                sub.extend(details);
                grid.draw_single_row(
                    &mut report,
                    &format_date_dmy(&entry.tx_date),
                    &type_lines,
                    &it.name,
                    &sub,
                    &format_qty(it.qty_milli, &it.unit),
                    &format_num_inr(it.price_paise),
                    &amt_str,
                    bal_opt,
                    false,
                    false,
                );
            } else {
                grid.draw_multi_block(&mut report, entry);
            }
        }
    }

    // 5. Closing Balance Footer Card, Settlement Note & Footnote
    report.y -= 5.0;
    if !data.has_non_date_filters {
        let closing = data.closing_balance_paise;
        let settlement_note = build_balance_settlement_note(&data.customer.name, closing);
        let note_lines = wrap_text(PdfFont::Regular, 8.5, report.right - LEFT - 6.0, &settlement_note);
        let note_line_h = 4.1;
        let note_box_h = note_lines.len().max(1) as f32 * note_line_h + 4.4;
        report.reserve(14.0 + note_box_h + 6.0);

        let c_label = format!(
            "Closing balance ({})",
            balance_status_text(closing).to_ascii_lowercase()
        );
        let c_val = format_inr_plain(closing.abs());
        let bar_h = 8.5;
        let bar_top = report.y;
        let bar_bot = bar_top - bar_h;
        let right_box_w = 44.0;
        let split_x = report.right - right_box_w;

        report.layer.fill_gray(LEFT, bar_bot, report.right - LEFT, bar_h, 0.955);
        report.layer.outline_rect_styled(LEFT, bar_bot, report.right - LEFT, bar_h, 0.55, 0.55);
        report.layer.draw_line_styled(split_x, bar_top, split_x, bar_bot, 0.72, 0.35);
        report.layer.write_text(PdfFont::Bold, 9.5, LEFT + 2.5, bar_top - 5.7, &c_label);
        report.layer.write_right(PdfFont::Bold, 9.5, report.right - 2.5, bar_top - 5.7, &c_val);

        let note_top = bar_bot - 3.0;
        let note_bot = note_top - note_box_h;
        report.layer.fill_gray(LEFT, note_bot, report.right - LEFT, note_box_h, 0.985);
        report.layer.outline_rect_styled(LEFT, note_bot, report.right - LEFT, note_box_h, 0.80, 0.30);
        for (li, line) in note_lines.iter().enumerate() {
            let line_y = note_top - 4.7 - (li as f32 * note_line_h);
            report.layer.write_text_gray(PdfFont::Regular, 8.5, LEFT + 3.0, line_y, 0.16, line);
        }
        report.y = note_bot - 4.2;
    } else {
        report.reserve(10.0);
    }

    let mut foot_notes = vec![format!(
        "Opening balance: {}. All table amounts are in INR.",
        format_balance_badge(data.opening_balance_paise)
    )];
    if data.filtered_adjustments_net_paise != 0 {
        foot_notes.push(format!(
            "Adjustments net: {}.",
            format_inr_plain(data.filtered_adjustments_net_paise)
        ));
    }
    let foot = foot_notes.join(" ");
    for line in wrap_text(PdfFont::Regular, 8.0, report.right - LEFT, &foot) {
        report.reserve(4.5);
        report.layer.write_text_gray(PdfFont::Regular, 8.0, LEFT, report.y, 0.42, &line);
        report.y -= 3.8;
    }

    let bytes = report.finish();
    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "hisab_customer_ledger_{}_{}.pdf",
        slug,
        Utc::now().format("%Y%m%d")
    );
    (filename, bytes)
}

fn write_iso_date_cell(
    ws: &mut Worksheet,
    row: u32,
    col: u16,
    date_str: &str,
    date_fmt: &Format,
) -> AppResult<()> {
    let parts: Vec<&str> = date_str.trim().split('-').collect();
    if parts.len() == 3 {
        if let (Ok(y), Ok(m), Ok(d)) = (
            parts[0].parse::<u16>(),
            parts[1].parse::<u8>(),
            parts[2].parse::<u8>(),
        ) {
            if let Ok(dt) = ExcelDateTime::from_ymd(y, m, d) {
                ws.write_datetime_with_format(row, col, &dt, date_fmt)
                    .map_err(xlsx_err)?;
                return Ok(());
            }
        }
    }
    ws.write_string_with_format(row, col, &format_date_dmy(date_str), date_fmt)
        .map_err(xlsx_err)?;
    Ok(())
}

pub fn export_customer_history_xlsx(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;
    let (filename, mut workbook) = build_customer_history_workbook(&data)?;
    Ok(to_export_result(filename, XLSX_MIME, workbook.save_to_buffer().map_err(xlsx_err)?))
}

pub(crate) const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

pub(crate) fn build_customer_history_workbook(
    data: &CustomerHistoryReportData,
) -> AppResult<(String, Workbook)> {
    let stmt_date = today_ist_dmy();
    let period_dmy = format_period_dmy(data.start_date.as_deref(), data.end_date.as_deref());

    let mut wb = Workbook::new();
    let border_col = Color::RGB(0xCBD5E1);
    let strong_col = Color::RGB(0x475569);
    let shade_col = Color::RGB(0xF1F5F9);
    let alt_col = Color::RGB(0xF8FAFC);

    let title_fmt = Format::new().set_bold().set_font_size(13);
    let section_fmt = Format::new().set_bold().set_font_size(10.5);
    let bold_tbl = Format::new()
        .set_bold()
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col)
        .set_background_color(shade_col);
    let label_fmt = Format::new()
        .set_bold()
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col);
    let val_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col);
    let money_tbl = Format::new()
        .set_num_format("#,##0.00")
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col);
    let money_bold_tbl = Format::new()
        .set_bold()
        .set_num_format("#,##0.00")
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col)
        .set_background_color(shade_col);

    // Sheet 1: Summary & Profile
    let ws1 = wb.add_worksheet();
    ws1.set_name("Summary & Profile").map_err(xlsx_err)?;
    ws1.set_column_width(0, 32.0).map_err(xlsx_err)?;
    ws1.set_column_width(1, 44.0).map_err(xlsx_err)?;
    ws1.write_string_with_format(0, 0, &format!("{} — Customer Statement", data.business.name), &title_fmt)
        .map_err(xlsx_err)?;
    ws1.write_string_with_format(1, 0, "Period", &label_fmt).map_err(xlsx_err)?;
    ws1.write_string_with_format(1, 1, &period_dmy, &val_fmt).map_err(xlsx_err)?;
    ws1.write_string_with_format(2, 0, "Filters Applied", &label_fmt).map_err(xlsx_err)?;
    ws1.write_string_with_format(2, 1, &data.filter_summary, &val_fmt).map_err(xlsx_err)?;
    ws1.write_string_with_format(3, 0, "Statement Date", &label_fmt).map_err(xlsx_err)?;
    ws1.write_string_with_format(3, 1, &stmt_date, &val_fmt).map_err(xlsx_err)?;

    ws1.write_string_with_format(5, 0, "Customer Information", &section_fmt).map_err(xlsx_err)?;
    let profile_rows = [
        ("Customer Name", data.customer.name.as_str()),
        ("Business Name", data.customer.business_name.as_str()),
        ("Phone", data.customer.phone.as_str()),
        ("GSTIN", data.customer.gst_number.as_str()),
        ("Address", data.customer.address.as_str()),
        (
            "Current Balance Status",
            balance_status_text(data.all_time_financials.current_balance_paise),
        ),
    ];
    for (idx, (k, v)) in profile_rows.iter().enumerate() {
        let r = 6 + idx as u32;
        ws1.write_string_with_format(r, 0, *k, &bold_tbl).map_err(xlsx_err)?;
        ws1.write_string_with_format(r, 1, *v, &val_fmt).map_err(xlsx_err)?;
    }

    ws1.write_string_with_format(13, 0, "Financial Summary (INR)", &section_fmt).map_err(xlsx_err)?;
    let metric_rows = [
        ("Opening Balance (Period)", data.opening_balance_paise, false),
        ("Product Sent", data.filtered_product_sent_paise, false),
        ("Product Received", data.filtered_product_received_paise, false),
        ("Payment Received", data.filtered_payment_received_paise, false),
        ("Payment Given", data.filtered_payment_given_paise, false),
        ("Adjustments Net", data.filtered_adjustments_net_paise, false),
        ("Closing Period Balance", data.closing_balance_paise, true),
        ("All-Time Current Balance", data.all_time_financials.current_balance_paise, true),
    ];
    for (idx, (label, paise, is_bold)) in metric_rows.iter().enumerate() {
        let r = 14 + idx as u32;
        ws1.write_string_with_format(r, 0, *label, &bold_tbl).map_err(xlsx_err)?;
        let fmt = if *is_bold { &money_bold_tbl } else { &money_tbl };
        ws1.write_number_with_format(r, 1, *paise as f64 / 100.0, fmt)
            .map_err(xlsx_err)?;
    }

    let summary_note = build_balance_settlement_note(&data.customer.name, data.closing_balance_paise);
    let note_fmt = Format::new()
        .set_font_size(9.5)
        .set_font_color(Color::RGB(0x1E293B))
        .set_background_color(alt_col)
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col)
        .set_align(FormatAlign::VerticalCenter)
        .set_text_wrap();
    ws1.set_row_height(23, 36.0).map_err(xlsx_err)?;
    ws1.merge_range(23, 0, 23, 1, &summary_note, &note_fmt).map_err(xlsx_err)?;

    // Sheet 2: Customer Ledger matching PDF structure & clean 7-column grid
    let ws2 = wb.add_worksheet();
    ws2.set_name("Customer Ledger").map_err(xlsx_err)?;
    ws2.set_paper_size(9); // A4
    ws2.set_print_fit_to_pages(1, 0);
    ws2.set_repeat_rows(0, 0).map_err(xlsx_err)?;

    let show_balance = !data.has_non_date_filters;
    let widths: &[f64] = if show_balance {
        &[13.0, 20.0, 44.0, 14.0, 14.0, 16.0, 17.0]
    } else {
        &[13.0, 20.0, 52.0, 15.0, 15.0, 17.0]
    };
    for (ci, w) in widths.iter().enumerate() {
        ws2.set_column_width(ci as u16, *w).map_err(xlsx_err)?;
    }

    let hdr_fmt = Format::new()
        .set_bold()
        .set_font_size(10)
        .set_background_color(shade_col)
        .set_border(FormatBorder::Thin)
        .set_border_color(border_col)
        .set_border_bottom(FormatBorder::Medium)
        .set_border_bottom_color(strong_col);
    let hdr_right = hdr_fmt.clone().set_align(FormatAlign::Right);

    let mut l_headers = vec![
        ("Date", false),
        ("Type", false),
        ("Product / Details", false),
        ("Qty", true),
        ("Rate", true),
        ("Amount", true),
    ];
    if show_balance {
        l_headers.push(("Balance", true));
    }
    for (col, (h, right)) in l_headers.iter().enumerate() {
        let f = if *right { &hdr_right } else { &hdr_fmt };
        ws2.write_string_with_format(0, col as u16, *h, f).map_err(xlsx_err)?;
    }
    ws2.set_row_height(0, 21.0).map_err(xlsx_err)?;

    let make_row_fmts = |bg: Option<Color>, bottom: FormatBorder, bottom_col: Color, font_sz: f64, bold_bal: bool| {
        let base = |align: Option<FormatAlign>, is_bold: bool| {
            let mut f = Format::new()
                .set_font_size(font_sz)
                .set_text_wrap()
                .set_align(FormatAlign::Top)
                .set_border(FormatBorder::Thin)
                .set_border_color(border_col)
                .set_border_bottom(bottom)
                .set_border_bottom_color(bottom_col);
            if let Some(bgc) = bg {
                f = f.set_background_color(bgc);
            }
            if let Some(al) = align {
                f = f.set_align(al);
            }
            if is_bold {
                f = f.set_bold();
            }
            f
        };
        let date_f = base(None, false).set_num_format("dd-mm-yyyy");
        let text_f = base(None, false);
        let text_bold_f = base(None, true);
        let qty_f = base(Some(FormatAlign::Right), false);
        let num_f = base(Some(FormatAlign::Right), false).set_num_format("#,##0.00");
        let num_bold_f = base(Some(FormatAlign::Right), true).set_num_format("#,##0.00");
        let bal_f = base(Some(FormatAlign::Right), bold_bal).set_num_format("#,##0.00");
        (date_f, text_f, text_bold_f, qty_f, num_f, num_bold_f, bal_f)
    };

    let (op_date, op_txt, op_txt_b, op_qty, op_num, _, op_bal) =
        make_row_fmts(Some(shade_col), FormatBorder::Medium, strong_col, 10.0, true);
    let (s_date, s_txt, _, s_qty, s_num, _, s_bal) =
        make_row_fmts(None, FormatBorder::Medium, strong_col, 10.0, true);
    let (sa_date, sa_txt, _, sa_qty, sa_num, _, sa_bal) =
        make_row_fmts(Some(alt_col), FormatBorder::Medium, strong_col, 10.0, true);

    let (m_date, m_txt, _, m_qty, m_num, _, m_bal) =
        make_row_fmts(None, FormatBorder::Hair, border_col, 9.5, false);
    let (sum_date, sum_txt, sum_txt_b, sum_qty, _, sum_num_b, sum_bal_b) =
        make_row_fmts(Some(shade_col), FormatBorder::Medium, strong_col, 9.5, true);

    let mut row_idx = 1u32;

    if show_balance && (data.opening_balance_paise != 0 || data.start_date.is_some()) {
        if let Some(ref sd) = data.start_date {
            write_iso_date_cell(ws2, row_idx, 0, sd, &op_date)?;
        } else {
            ws2.write_string_with_format(row_idx, 0, "", &op_txt_b).map_err(xlsx_err)?;
        }
        ws2.write_string_with_format(row_idx, 1, "Opening", &op_txt_b).map_err(xlsx_err)?;
        ws2.write_string_with_format(
            row_idx,
            2,
            &format!("Opening balance brought forward ({})", balance_status_text(data.opening_balance_paise)),
            &op_txt,
        )
        .map_err(xlsx_err)?;
        ws2.write_string_with_format(row_idx, 3, "-", &op_qty).map_err(xlsx_err)?;
        ws2.write_string_with_format(row_idx, 4, "-", &op_qty).map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 5, data.opening_balance_paise as f64 / 100.0, &op_num)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 6, data.opening_balance_paise as f64 / 100.0, &op_bal)
            .map_err(xlsx_err)?;
        row_idx += 1;
    }

    for (tx_idx, entry) in data.ledger_entries.iter().enumerate() {
        let alt = tx_idx % 2 == 1;
        let (rf_date, rf_txt, rf_qty, rf_num, rf_bal) = if alt {
            (&sa_date, &sa_txt, &sa_qty, &sa_num, &sa_bal)
        } else {
            (&s_date, &s_txt, &s_qty, &s_num, &s_bal)
        };
        let details = build_entry_details(entry);

        if entry.items.is_empty() {
            let mut lines = Vec::new();
            if let Some(ref pm) = entry.payment_method {
                lines.push(pm.to_ascii_uppercase());
            }
            lines.extend(details);
            if lines.is_empty() {
                lines.push(entry.friendly_label.clone());
            }
            let body_text = lines.join("\n");
            let line_cnt = body_text.lines().map(|l| (l.len() / 42).max(0) + 1).sum::<usize>().max(1);
            if line_cnt > 1 {
                ws2.set_row_height(row_idx, (line_cnt as f64) * 14.5 + 4.0).map_err(xlsx_err)?;
            }
            write_iso_date_cell(ws2, row_idx, 0, &entry.tx_date, rf_date)?;
            ws2.write_string_with_format(row_idx, 1, &entry.friendly_label, rf_txt).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 2, &body_text, rf_txt).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 3, "-", rf_qty).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 4, "-", rf_qty).map_err(xlsx_err)?;
            ws2.write_number_with_format(row_idx, 5, entry.amount_paise as f64 / 100.0, rf_num).map_err(xlsx_err)?;
            if show_balance {
                ws2.write_number_with_format(row_idx, 6, entry.running_balance_paise as f64 / 100.0, rf_bal)
                    .map_err(xlsx_err)?;
            }
            row_idx += 1;
        } else if entry.items.len() == 1 {
            let it = &entry.items[0];
            let mut lines = vec![it.name.clone()];
            if it.discount_paise > 0 {
                lines.push(format!("Item Disc: -{}", format_num_inr(it.discount_paise)));
            }
            lines.extend(details);
            let body_text = lines.join("\n");
            let line_cnt = body_text.lines().map(|l| (l.len() / 42).max(0) + 1).sum::<usize>().max(1);
            if line_cnt > 1 {
                ws2.set_row_height(row_idx, (line_cnt as f64) * 14.5 + 4.0).map_err(xlsx_err)?;
            }
            write_iso_date_cell(ws2, row_idx, 0, &entry.tx_date, rf_date)?;
            ws2.write_string_with_format(row_idx, 1, &entry.friendly_label, rf_txt).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 2, &body_text, rf_txt).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 3, &format_qty(it.qty_milli, &it.unit), rf_qty).map_err(xlsx_err)?;
            ws2.write_number_with_format(row_idx, 4, it.price_paise as f64 / 100.0, rf_num).map_err(xlsx_err)?;
            ws2.write_number_with_format(row_idx, 5, entry.amount_paise as f64 / 100.0, rf_num).map_err(xlsx_err)?;
            if show_balance {
                ws2.write_number_with_format(row_idx, 6, entry.running_balance_paise as f64 / 100.0, rf_bal)
                    .map_err(xlsx_err)?;
            }
            row_idx += 1;
        } else {
            for (idx, it) in entry.items.iter().enumerate() {
                if idx == 0 {
                    write_iso_date_cell(ws2, row_idx, 0, &entry.tx_date, &m_date)?;
                    ws2.write_string_with_format(row_idx, 1, &entry.friendly_label, &m_txt).map_err(xlsx_err)?;
                } else {
                    ws2.write_blank(row_idx, 0, &m_txt).map_err(xlsx_err)?;
                    ws2.write_blank(row_idx, 1, &m_txt).map_err(xlsx_err)?;
                }
                let item_text = if it.discount_paise > 0 {
                    format!("{}\nDisc: -{}", it.name, format_num_inr(it.discount_paise))
                } else {
                    it.name.clone()
                };
                ws2.write_string_with_format(row_idx, 2, &item_text, &m_txt).map_err(xlsx_err)?;
                ws2.write_string_with_format(row_idx, 3, &format_qty(it.qty_milli, &it.unit), &m_qty).map_err(xlsx_err)?;
                ws2.write_number_with_format(row_idx, 4, it.price_paise as f64 / 100.0, &m_num).map_err(xlsx_err)?;
                ws2.write_number_with_format(row_idx, 5, it.line_total_paise as f64 / 100.0, &m_num).map_err(xlsx_err)?;
                if show_balance {
                    ws2.write_blank(row_idx, 6, &m_bal).map_err(xlsx_err)?;
                }
                row_idx += 1;
            }
            // Lightly shaded Bill Total summary row below last product
            let sum_txt_str = build_multi_summary_text(entry);
            let sum_lines = sum_txt_str.lines().map(|l| (l.len() / 42).max(0) + 1).sum::<usize>().max(1);
            if sum_lines > 1 {
                ws2.set_row_height(row_idx, (sum_lines as f64) * 14.0 + 5.0).map_err(xlsx_err)?;
            }
            ws2.write_blank(row_idx, 0, &sum_date).map_err(xlsx_err)?;
            ws2.write_blank(row_idx, 1, &sum_txt).map_err(xlsx_err)?;
            ws2.write_string_with_format(row_idx, 2, &sum_txt_str, &sum_txt_b).map_err(xlsx_err)?;
            ws2.write_blank(row_idx, 3, &sum_qty).map_err(xlsx_err)?;
            ws2.write_blank(row_idx, 4, &sum_qty).map_err(xlsx_err)?;
            ws2.write_number_with_format(row_idx, 5, entry.amount_paise as f64 / 100.0, &sum_num_b).map_err(xlsx_err)?;
            if show_balance {
                ws2.write_number_with_format(row_idx, 6, entry.running_balance_paise as f64 / 100.0, &sum_bal_b)
                    .map_err(xlsx_err)?;
            }
            row_idx += 1;
        }
    }

    // Bottom Closing Balance row & polite Balance Settlement Note
    if show_balance {
        let c_label = format!(
            "Closing balance ({})",
            balance_status_text(data.closing_balance_paise).to_ascii_lowercase()
        );
        ws2.write_blank(row_idx, 0, &op_txt_b).map_err(xlsx_err)?;
        ws2.write_string_with_format(row_idx, 1, "Closing", &op_txt_b).map_err(xlsx_err)?;
        ws2.write_string_with_format(row_idx, 2, &c_label, &op_txt_b).map_err(xlsx_err)?;
        ws2.write_blank(row_idx, 3, &op_qty).map_err(xlsx_err)?;
        ws2.write_blank(row_idx, 4, &op_qty).map_err(xlsx_err)?;
        ws2.write_blank(row_idx, 5, &op_num).map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 6, data.closing_balance_paise as f64 / 100.0, &op_bal)
            .map_err(xlsx_err)?;

        row_idx += 1;
        let settlement_note =
            build_balance_settlement_note(&data.customer.name, data.closing_balance_paise);
        ws2.set_row_height(row_idx, 28.0).map_err(xlsx_err)?;
        ws2.merge_range(row_idx, 0, row_idx, 6, &settlement_note, &note_fmt)
            .map_err(xlsx_err)?;
    }

    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "hisab_customer_ledger_{}_{}.xlsx",
        slug,
        Utc::now().format("%Y%m%d")
    );
    Ok((filename, wb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn customer_export_counts_reversals_in_full_and_dated_statements() {
        let temp = tempfile::tempdir().unwrap();
        let paths = crate::db::DbPaths::from_data_dir(temp.path().join("profile")).unwrap();
        let mut conn = crate::db::open_connection(&paths.db_path).unwrap();
        crate::db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        crate::db::seed_defaults(&conn, "unused").unwrap();
        conn.execute(
            "INSERT INTO customers(id,name,name_lower,created_at,created_at_epoch_ms,updated_at)
             VALUES('party','Statement Party','statement party','2026-04-01',0,'2026-04-01')",
            [],
        ).unwrap();
        for (id, date, doc, reversed) in [
            ("active", "2026-04-01", "SALE", false),
            ("original", "2026-04-01", "SALE", true),
            ("correction", "2026-04-02", "REVERSAL", false),
        ] {
            conn.execute(
                "INSERT INTO transactions(id,customer_id,tx_date,tx_date_epoch_ms,category,transaction_type,
                    amount_paise,doc_kind,is_reversed,created_at,updated_at)
                 VALUES (?1,'party',?2,?3,'SALE','sent',1001,?4,?5,?2,?2)",
                params![id, date, ist_start_of_day_epoch_ms(date).unwrap(), doc, reversed],
            ).unwrap();
        }
        let filter = CustomerHistoryExportFilter { customer_id: "party".into(), ..Default::default() };
        let full = build_customer_history_report(&conn, &filter).unwrap();
        assert_eq!(full.excluded_reversed_count, 2);
        assert_eq!(full.ledger_entries.len(), 1);
        assert_eq!(full.all_time_financials.product_sent_paise, 1001);
        assert_eq!(full.closing_balance_paise, 1001);
        let dated = build_customer_history_report(&conn, &CustomerHistoryExportFilter {
            start_date: Some("2026-04-01".into()),
            end_date: Some("2026-04-01".into()),
            ..filter
        }).unwrap();
        assert_eq!(dated.excluded_reversed_count, 1);
        assert_eq!(dated.closing_balance_paise, full.closing_balance_paise);
    }

    #[test]
    fn settlement_note_formats_receivable_payable_and_zero() {
        assert_eq!(
            build_balance_settlement_note("Manthan", 5_000_000),
            "Dear Manthan, we kindly request you to settle the outstanding balance of ₹50,000.00 at your convenience. Thank you for your continued business."
        );
        assert_eq!(
            build_balance_settlement_note("Manthan", -5_000_000),
            "Dear Manthan, your account reflects a balance of ₹50,000.00 payable to you. Thank you for your continued trust and support."
        );
        assert_eq!(
            build_balance_settlement_note("Manthan", 0),
            "Dear Manthan, your account is fully settled with no outstanding balance. Thank you for your continued business."
        );
        assert_eq!(
            build_balance_settlement_note("  Apex Traders  ", 12_345_678),
            "Dear Apex Traders, we kindly request you to settle the outstanding balance of ₹1,23,456.78 at your convenience. Thank you for your continued business."
        );
    }
}
