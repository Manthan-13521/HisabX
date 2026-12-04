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
use crate::services::customers::{compute_customer_financials, get_customer_detail};
use crate::services::exports::friendly_tx_label;
use crate::services::pdf::{PdfDoc, PdfFont, PdfLayer};
use crate::services::{format_inr_plain, ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet, XlsxError};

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

fn load_tx_items(conn: &Connection, tx_id: &str) -> AppResult<Vec<ExportItemLine>> {
    let mut stmt = conn.prepare_cached(
        "SELECT product_id, name, qty_milli, unit, price_paise, discount_paise
         FROM transaction_items
         WHERE transaction_id = ?1
         ORDER BY line_order ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([tx_id], |r| {
            let qty_milli: i64 = r.get(2)?;
            let price_paise: i64 = r.get(4)?;
            let discount_paise: i64 = r.get(5)?;
            let gross = ((qty_milli as i128 * price_paise as i128) + 500) / 1000;
            let net = (gross as i64 - discount_paise).max(0);
            Ok(ExportItemLine {
                product_id: r.get(0)?,
                name: r.get(1)?,
                qty_milli,
                unit: r.get(3)?,
                price_paise,
                discount_paise,
                line_total_paise: net,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn wrap_chars(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            if word.chars().count() > max_chars {
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if chunk.chars().count() >= max_chars {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                }
                if !chunk.is_empty() {
                    current = chunk;
                }
            } else {
                current.push_str(word);
            }
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current);
            current = word.chars().take(max_chars).collect();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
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

fn build_customer_history_report(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<CustomerHistoryReportData> {
    let cid = filter.customer_id.trim();
    if cid.is_empty() {
        return Err(AppError::Validation("Customer ID is required".into()));
    }

    let detail = get_customer_detail(conn, cid)?;
    let business = get_business_profile(conn)?;
    let all_time_financials = compute_customer_financials(conn, cid)?;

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

    let rev_count_sql = format!(
        "SELECT COUNT(*) FROM transactions t WHERE t.customer_id = ?1 AND (t.is_reversed = 1 OR t.doc_kind = 'REVERSAL'){}{}",
        if start_ms.is_some() { " AND t.tx_date_epoch_ms >= ?2" } else { "" },
        match (start_ms, end_ms) {
            (Some(_), Some(_)) => " AND t.tx_date_epoch_ms < ?3",
            (None, Some(_)) => " AND t.tx_date_epoch_ms < ?2",
            _ => "",
        }
    );
    let excluded_reversed_count: i64 = conn.query_row(
        &rev_count_sql,
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let ledger_sql = format!(
        "SELECT t.id, t.tx_date, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.paid_amount_paise, t.outward_freight_paise,
                t.discount_paise, (t.cgst_paise + t.sgst_paise + t.igst_paise) AS tax_paise,
                t.payment_method, t.reference_no, t.notes,
                (SELECT i.invoice_number FROM invoices i WHERE i.linked_sale_tx_id = t.id ORDER BY i.created_at DESC LIMIT 1) AS inv_no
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

        let delta = signed_customer_delta(&category, &tx_type, &doc_kind, amount, paid);
        running_balance = running_balance
            .checked_add(delta)
            .ok_or_else(|| AppError::Internal("Running balance overflow".into()))?;

        let items = load_tx_items(conn, &tx_id)?;
        if !entry_matches_filters(
            &category,
            &tx_type,
            &doc_kind,
            payment_method.as_deref(),
            &items,
            filter,
        ) {
            continue;
        }

        match (category.as_str(), tx_type.as_str(), doc_kind.as_str()) {
            ("SALE", "sent", _) => {
                filtered_product_sent_paise += amount;
                filtered_payment_received_paise += paid;
            }
            ("SALE", "received", _) => {
                filtered_product_received_paise += amount;
                filtered_payment_given_paise += paid;
            }
            ("PAYMENT", "received", _) => {
                filtered_payment_received_paise += amount;
            }
            ("PAYMENT", "paid" | "sent", _) => {
                filtered_payment_given_paise += amount;
            }
            (_, _, "ADJ_RECEIVABLE") => {
                filtered_adjustments_net_paise += amount;
            }
            (_, _, "ADJ_PAYABLE") => {
                filtered_adjustments_net_paise -= amount;
            }
            _ => {}
        }

        ledger_entries.push(CustomerLedgerEntry {
            tx_id,
            tx_date,
            category: category.clone(),
            transaction_type: tx_type.clone(),
            doc_kind: doc_kind.clone(),
            friendly_label: friendly_tx_label(&category, &tx_type, &doc_kind).to_string(),
            invoice_number,
            payment_method,
            reference_no,
            amount_paise: amount,
            paid_amount_paise: paid,
            freight_paise: freight,
            discount_paise: discount,
            tax_paise: tax,
            balance_delta_paise: delta,
            running_balance_paise: running_balance,
            notes,
            items,
        });
    }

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

fn stamp_footer(layer: &mut PdfLayer, page_no: usize) {
    layer.draw_line(12.0, 14.5, 198.0, 14.5);
    layer.write_text(
        PdfFont::Regular,
        7.5,
        12.0,
        10.5,
        &format!(
            "Page {}  |  Hisab — Business Made Simple  |  Read-only financial statement",
            page_no
        ),
    );
}

fn next_page(doc: &mut PdfDoc, mut current: PdfLayer, page_no: &mut usize) -> (PdfLayer, f32) {
    stamp_footer(&mut current, *page_no);
    *page_no += 1;
    let next = doc.finish_page_and_next(current);
    (next, 282.0)
}

fn draw_ledger_header(layer: &mut PdfLayer, y: &mut f32) {
    layer.draw_line(12.0, *y + 3.8, 198.0, *y + 3.8);
    layer.write_text(PdfFont::Bold, 8.0, 12.0, *y, "Date");
    layer.write_text(PdfFont::Bold, 8.0, 30.0, *y, "Transaction Type");
    layer.write_text(PdfFont::Bold, 8.0, 62.0, *y, "Particulars / Product");
    layer.write_text(PdfFont::Bold, 8.0, 126.0, *y, "Qty");
    layer.write_text(PdfFont::Bold, 8.0, 147.0, *y, "Unit Price");
    layer.write_text(PdfFont::Bold, 8.0, 174.0, *y, "Total (Rs.)");
    layer.draw_line(12.0, *y - 2.0, 198.0, *y - 2.0);
    *y -= 5.8;
}

pub fn export_customer_history_pdf(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;

    let mut doc = PdfDoc::new(format!("Hisab Customer Statement - {}", data.customer.name));
    let mut layer = PdfLayer::new();
    let mut page_no = 1usize;

    // Header
    layer.write_text(PdfFont::Bold, 14.0, 12.0, 283.0, &data.business.name);
    layer.write_text(
        PdfFont::Bold,
        11.0,
        12.0,
        277.0,
        "CUSTOMER STATEMENT & ACCOUNT LEDGER",
    );
    let mut biz_meta = Vec::new();
    if !data.business.phone.trim().is_empty() {
        biz_meta.push(format!("Ph: {}", data.business.phone));
    }
    if !data.business.gst_number.trim().is_empty() {
        biz_meta.push(format!("GSTIN: {}", data.business.gst_number));
    }
    if !biz_meta.is_empty() {
        layer.write_text(PdfFont::Regular, 8.0, 12.0, 272.0, &biz_meta.join(" | "));
    }
    layer.write_text(PdfFont::Regular, 7.8, 128.0, 277.0, &data.filter_summary);
    layer.write_text(
        PdfFont::Regular,
        7.8,
        128.0,
        272.0,
        &format!("Generated: {}", data.generated_at),
    );
    layer.draw_line(12.0, 268.5, 198.0, 268.5);

    // Profile & Summary block
    let mut y = 263.5f32;
    layer.write_text(PdfFont::Bold, 9.0, 12.0, y, "Customer Profile");
    layer.write_text(PdfFont::Bold, 9.0, 108.0, y, "Account Summary");
    y -= 4.8;

    let prof_lines = [
        format!("Name: {}", data.customer.name),
        format!(
            "Business: {}",
            if data.customer.business_name.is_empty() {
                "-"
            } else {
                &data.customer.business_name
            }
        ),
        format!(
            "Phone: {} | GSTIN: {}",
            if data.customer.phone.is_empty() {
                "-"
            } else {
                &data.customer.phone
            },
            if data.customer.gst_number.is_empty() {
                "-"
            } else {
                &data.customer.gst_number
            }
        ),
        format!(
            "Address: {}",
            if data.customer.address.is_empty() {
                "-"
            } else {
                &data.customer.address
            }
        ),
        format!(
            "Live Balance: {} | Rev Excl: {}",
            format_balance_badge(data.all_time_financials.current_balance_paise),
            data.excluded_reversed_count
        ),
    ];

    let summary_lines = [
        format!(
            "Product Sent: {} | Recv: {}",
            format_inr_plain(data.filtered_product_sent_paise),
            format_inr_plain(data.filtered_product_received_paise)
        ),
        format!(
            "Payment Received: {} | Given: {}",
            format_inr_plain(data.filtered_payment_received_paise),
            format_inr_plain(data.filtered_payment_given_paise)
        ),
        format!(
            "Opening Balance (Period): {}",
            format_balance_badge(data.opening_balance_paise)
        ),
        format!(
            "Adjustments Net: {}",
            format_inr_plain(data.filtered_adjustments_net_paise)
        ),
        format!(
            "Closing Balance: {}",
            format_balance_badge(data.closing_balance_paise)
        ),
    ];

    for i in 0..5 {
        let p_trunc: String = prof_lines[i].chars().take(54).collect();
        layer.write_text(PdfFont::Regular, 7.8, 12.0, y, &p_trunc);
        let font = if i == 4 { PdfFont::Bold } else { PdfFont::Regular };
        layer.write_text(font, 7.8, 108.0, y, &summary_lines[i]);
        y -= 4.4;
    }

    layer.draw_line(12.0, y - 0.5, 198.0, y - 0.5);
    y -= 5.5;

    layer.write_text(
        PdfFont::Bold,
        9.5,
        12.0,
        y,
        &format!(
            "Account Ledger ({} posted transactions)",
            data.ledger_entries.len()
        ),
    );
    y -= 5.0;
    draw_ledger_header(&mut layer, &mut y);

    // Opening B/F Row (only when showing full period without item/type subset, or clearly marked)
    if !data.has_non_date_filters {
        layer.write_text(
            PdfFont::Bold,
            7.5,
            12.0,
            y,
            data.start_date.as_deref().unwrap_or("INCEPTION"),
        );
        layer.write_text(PdfFont::Bold, 7.5, 30.0, y, "Opening Balance");
        layer.write_text(
            PdfFont::Regular,
            7.5,
            62.0,
            y,
            &format!(
                "Brought forward ({})",
                balance_status_text(data.opening_balance_paise)
            ),
        );
        layer.write_text(PdfFont::Regular, 7.5, 126.0, y, "-");
        layer.write_text(PdfFont::Regular, 7.5, 147.0, y, "-");
        layer.write_text(
            PdfFont::Bold,
            7.5,
            174.0,
            y,
            &format_num_inr(data.opening_balance_paise),
        );
        y -= 5.2;
    }

    for entry in &data.ledger_entries {
        if entry.items.is_empty() {
            // Payment-only, Opening Balance, or Adjustment row
            let mut desc_parts = Vec::new();
            if let Some(ref pm) = entry.payment_method {
                desc_parts.push(pm.to_ascii_uppercase());
            }
            if !entry.reference_no.trim().is_empty() {
                desc_parts.push(format!("Ref: {}", entry.reference_no.trim()));
            }
            if !entry.notes.trim().is_empty() {
                desc_parts.push(entry.notes.trim().to_string());
            }
            let combined = if desc_parts.is_empty() {
                entry.friendly_label.clone()
            } else {
                desc_parts.join(" | ")
            };
            let wrapped = wrap_chars(&combined, 34);
            let row_h = wrapped.len().max(1) as f32 * 3.8 + 1.8;
            if y - row_h < 22.0 {
                let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                layer = nl;
                y = ny;
                draw_ledger_header(&mut layer, &mut y);
            }
            layer.write_text(PdfFont::Regular, 7.5, 12.0, y, &entry.tx_date);
            layer.write_text(PdfFont::Regular, 7.5, 30.0, y, &entry.friendly_label);
            for (li, line) in wrapped.iter().enumerate() {
                layer.write_text(PdfFont::Regular, 7.4, 62.0, y - li as f32 * 3.8, line);
            }
            layer.write_text(PdfFont::Regular, 7.5, 126.0, y, "-");
            layer.write_text(PdfFont::Regular, 7.5, 147.0, y, "-");
            layer.write_text(
                PdfFont::Bold,
                7.5,
                174.0,
                y,
                &format_num_inr(entry.amount_paise),
            );
            y -= row_h;
        } else {
            // Single or multi-product sale row without duplicating total amount
            let is_single = entry.items.len() == 1;
            let mut charge_parts = Vec::new();
            if entry.freight_paise > 0 {
                charge_parts.push(format!("Transport {}", format_inr_plain(entry.freight_paise)));
            }
            if entry.discount_paise > 0 {
                charge_parts.push(format!("Disc -{}", format_inr_plain(entry.discount_paise)));
            }
            if entry.tax_paise > 0 {
                charge_parts.push(format!("GST {}", format_inr_plain(entry.tax_paise)));
            }
            if let Some(ref inv) = entry.invoice_number {
                charge_parts.push(format!("Inv {}", inv));
            }
            if entry.paid_amount_paise > 0 {
                charge_parts.push(format!("Paid {}", format_inr_plain(entry.paid_amount_paise)));
            }

            for (idx, it) in entry.items.iter().enumerate() {
                let mut part_text = it.name.clone();
                if idx == 0 && is_single && !charge_parts.is_empty() {
                    part_text.push_str(&format!(" ({})", charge_parts.join(", ")));
                } else if it.discount_paise > 0 {
                    part_text.push_str(&format!(" (Disc -{})", format_inr_plain(it.discount_paise)));
                }
                let wrapped = wrap_chars(&part_text, 34);
                let row_h = wrapped.len().max(1) as f32 * 3.8 + 1.6;
                if y - row_h < 22.0 {
                    let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                    layer = nl;
                    y = ny;
                    draw_ledger_header(&mut layer, &mut y);
                }
                if idx == 0 {
                    layer.write_text(PdfFont::Regular, 7.5, 12.0, y, &entry.tx_date);
                    layer.write_text(PdfFont::Regular, 7.5, 30.0, y, &entry.friendly_label);
                }
                for (li, line) in wrapped.iter().enumerate() {
                    layer.write_text(PdfFont::Regular, 7.4, 62.0, y - li as f32 * 3.8, line);
                }
                layer.write_text(
                    PdfFont::Regular,
                    7.4,
                    126.0,
                    y,
                    &format_qty(it.qty_milli, &it.unit),
                );
                layer.write_text(
                    PdfFont::Regular,
                    7.4,
                    147.0,
                    y,
                    &format_num_inr(it.price_paise),
                );
                let row_tot = if is_single {
                    entry.amount_paise
                } else {
                    it.line_total_paise
                };
                layer.write_text(PdfFont::Bold, 7.4, 174.0, y, &format_num_inr(row_tot));
                y -= row_h;
            }

            // For multi-product transactions with bill-level transport/disc/tax/notes, show summary sub-line
            if !is_single && !charge_parts.is_empty() {
                if y - 5.0 < 22.0 {
                    let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                    layer = nl;
                    y = ny;
                    draw_ledger_header(&mut layer, &mut y);
                }
                let sub = format!(
                    "Charges / Summary ({}): Bill Total {}",
                    charge_parts.join(", "),
                    format_inr_plain(entry.amount_paise)
                );
                layer.write_text(PdfFont::Regular, 7.1, 62.0, y, &sub.chars().take(72).collect::<String>());
                y -= 4.2;
            }
        }
    }

    // Bottom Summary Totals
    if y < 32.0 {
        let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
        layer = nl;
        y = ny;
    }
    layer.draw_line(12.0, y + 2.0, 198.0, y + 2.0);
    y -= 2.5;
    layer.write_text(
        PdfFont::Bold,
        8.2,
        12.0,
        y,
        &format!(
            "TOTALS  |  Sent: {}  |  Recv: {}  |  Pay In: {}  |  Pay Out: {}",
            format_inr_plain(data.filtered_product_sent_paise),
            format_inr_plain(data.filtered_product_received_paise),
            format_inr_plain(data.filtered_payment_received_paise),
            format_inr_plain(data.filtered_payment_given_paise),
        ),
    );
    y -= 5.0;
    layer.write_text(
        PdfFont::Bold,
        8.5,
        12.0,
        y,
        &format!(
            "Closing Balance: {}",
            format_balance_badge(data.closing_balance_paise)
        ),
    );

    stamp_footer(&mut layer, page_no);
    let bytes = doc.finish(layer);
    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "hisab_customer_ledger_{}_{}.pdf",
        slug,
        Utc::now().format("%Y%m%d")
    );
    Ok(to_export_result(filename, "application/pdf", bytes))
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
    ws.write_string(row, col, date_str).map_err(xlsx_err)?;
    Ok(())
}

pub fn export_customer_history_xlsx(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;

    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let money_fmt = Format::new().set_num_format("#,##0.00");
    let money_bold_fmt = Format::new().set_bold().set_num_format("#,##0.00");
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");

    // Sheet 1: Summary & Profile
    let ws1 = wb.add_worksheet();
    ws1.set_name("Summary & Profile").map_err(xlsx_err)?;
    ws1.set_column_width(0, 34.0).map_err(xlsx_err)?;
    ws1.set_column_width(1, 42.0).map_err(xlsx_err)?;
    ws1.write_string_with_format(0, 0, "Hisab — Customer Account Statement", &bold)
        .map_err(xlsx_err)?;
    ws1.write_string(1, 0, "Business").map_err(xlsx_err)?;
    ws1.write_string(1, 1, &data.business.name).map_err(xlsx_err)?;
    ws1.write_string(2, 0, "Filters Applied").map_err(xlsx_err)?;
    ws1.write_string(2, 1, &data.filter_summary).map_err(xlsx_err)?;
    ws1.write_string(3, 0, "Generated At").map_err(xlsx_err)?;
    ws1.write_string(3, 1, &data.generated_at).map_err(xlsx_err)?;

    ws1.write_string_with_format(5, 0, "Customer Information", &bold)
        .map_err(xlsx_err)?;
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
        ws1.write_string_with_format(r, 0, *k, &bold).map_err(xlsx_err)?;
        ws1.write_string(r, 1, *v).map_err(xlsx_err)?;
    }

    ws1.write_string_with_format(13, 0, "Financial Summary (INR)", &bold)
        .map_err(xlsx_err)?;
    let metric_rows = [
        ("Opening Balance (Period)", data.opening_balance_paise, false),
        ("Product Sent", data.filtered_product_sent_paise, false),
        ("Product Received", data.filtered_product_received_paise, false),
        ("Payment Received", data.filtered_payment_received_paise, false),
        ("Payment Given", data.filtered_payment_given_paise, false),
        ("Adjustments Net", data.filtered_adjustments_net_paise, false),
        ("Closing Period Balance", data.closing_balance_paise, true),
        (
            "All-Time Current Balance",
            data.all_time_financials.current_balance_paise,
            true,
        ),
    ];
    for (idx, (label, paise, is_bold)) in metric_rows.iter().enumerate() {
        let r = 14 + idx as u32;
        ws1.write_string_with_format(r, 0, *label, &bold)
            .map_err(xlsx_err)?;
        let fmt = if *is_bold { &money_bold_fmt } else { &money_fmt };
        ws1.write_number_with_format(r, 1, *paise as f64 / 100.0, fmt)
            .map_err(xlsx_err)?;
    }

    // Sheet 2: Customer Ledger matching UI columns
    let ws2 = wb.add_worksheet();
    ws2.set_name("Customer Ledger").map_err(xlsx_err)?;
    let widths = [13.0, 18.0, 38.0, 14.0, 15.0, 16.0, 16.0, 14.0, 16.0, 26.0];
    for (ci, w) in widths.iter().enumerate() {
        ws2.set_column_width(ci as u16, *w).map_err(xlsx_err)?;
    }
    let l_headers = [
        "Date",
        "Transaction Type",
        "Particulars / Product",
        "Qty",
        "Unit Price (INR)",
        "Total (INR)",
        "Running Balance (INR)",
        "Payment Method",
        "Invoice / Ref",
        "Notes",
    ];
    for (col, h) in l_headers.iter().enumerate() {
        ws2.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }

    let mut row_idx = 1u32;
    if !data.has_non_date_filters {
        if let Some(ref sd) = data.start_date {
            write_iso_date_cell(ws2, row_idx, 0, sd, &date_fmt)?;
        } else {
            ws2.write_string(row_idx, 0, "INCEPTION").map_err(xlsx_err)?;
        }
        ws2.write_string_with_format(row_idx, 1, "Opening Balance", &bold)
            .map_err(xlsx_err)?;
        ws2.write_string(
            row_idx,
            2,
            &format!(
                "Opening balance ({})",
                balance_status_text(data.opening_balance_paise)
            ),
        )
        .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 3, "-").map_err(xlsx_err)?;
        ws2.write_string(row_idx, 4, "-").map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 5, data.opening_balance_paise as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(
            row_idx,
            6,
            data.opening_balance_paise as f64 / 100.0,
            &money_bold_fmt,
        )
        .map_err(xlsx_err)?;
        row_idx += 1;
    }

    for entry in &data.ledger_entries {
        let refs = match (&entry.invoice_number, entry.reference_no.trim()) {
            (Some(inv), "") => inv.clone(),
            (Some(inv), rf) => format!("{inv} / {rf}"),
            (None, rf) => rf.to_string(),
        };
        let pm = entry.payment_method.as_deref().unwrap_or("");

        if entry.items.is_empty() {
            let part = if !pm.is_empty() {
                pm.to_ascii_uppercase()
            } else if !entry.notes.trim().is_empty() {
                entry.notes.trim().to_string()
            } else {
                entry.friendly_label.clone()
            };
            write_iso_date_cell(ws2, row_idx, 0, &entry.tx_date, &date_fmt)?;
            ws2.write_string(row_idx, 1, &entry.friendly_label).map_err(xlsx_err)?;
            ws2.write_string(row_idx, 2, &part).map_err(xlsx_err)?;
            ws2.write_string(row_idx, 3, "-").map_err(xlsx_err)?;
            ws2.write_string(row_idx, 4, "-").map_err(xlsx_err)?;
            ws2.write_number_with_format(row_idx, 5, entry.amount_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws2.write_number_with_format(
                row_idx,
                6,
                entry.running_balance_paise as f64 / 100.0,
                &money_fmt,
            )
            .map_err(xlsx_err)?;
            ws2.write_string(row_idx, 7, pm).map_err(xlsx_err)?;
            ws2.write_string(row_idx, 8, &refs).map_err(xlsx_err)?;
            ws2.write_string(row_idx, 9, &entry.notes).map_err(xlsx_err)?;
            row_idx += 1;
        } else {
            let is_single = entry.items.len() == 1;
            let mut charge_parts = Vec::new();
            if entry.freight_paise > 0 {
                charge_parts.push(format!("Transport: {}", format_inr_plain(entry.freight_paise)));
            }
            if entry.discount_paise > 0 {
                charge_parts.push(format!("Discount: -{}", format_inr_plain(entry.discount_paise)));
            }
            if entry.tax_paise > 0 {
                charge_parts.push(format!("Tax: {}", format_inr_plain(entry.tax_paise)));
            }

            for (idx, it) in entry.items.iter().enumerate() {
                let mut part = it.name.clone();
                if idx == 0 && !charge_parts.is_empty() {
                    part.push_str(&format!(" ({})", charge_parts.join(", ")));
                }
                write_iso_date_cell(ws2, row_idx, 0, &entry.tx_date, &date_fmt)?;
                ws2.write_string(row_idx, 1, &entry.friendly_label).map_err(xlsx_err)?;
                ws2.write_string(row_idx, 2, &part).map_err(xlsx_err)?;
                ws2.write_string(row_idx, 3, &format_qty(it.qty_milli, &it.unit))
                    .map_err(xlsx_err)?;
                ws2.write_number_with_format(row_idx, 4, it.price_paise as f64 / 100.0, &money_fmt)
                    .map_err(xlsx_err)?;
                let line_total = if is_single {
                    entry.amount_paise
                } else {
                    it.line_total_paise
                };
                ws2.write_number_with_format(row_idx, 5, line_total as f64 / 100.0, &money_fmt)
                    .map_err(xlsx_err)?;
                if idx == 0 {
                    ws2.write_number_with_format(
                        row_idx,
                        6,
                        entry.running_balance_paise as f64 / 100.0,
                        &money_fmt,
                    )
                    .map_err(xlsx_err)?;
                }
                ws2.write_string(row_idx, 7, pm).map_err(xlsx_err)?;
                ws2.write_string(row_idx, 8, &refs).map_err(xlsx_err)?;
                ws2.write_string(row_idx, 9, &entry.notes).map_err(xlsx_err)?;
                row_idx += 1;
            }
        }
    }

    // Bottom totals row
    ws2.write_string_with_format(row_idx, 1, "TOTALS", &bold)
        .map_err(xlsx_err)?;
    ws2.write_string_with_format(
        row_idx,
        2,
        &format!(
            "Sent: {} | Recv: {} | Pay In: {} | Pay Out: {}",
            format_inr_plain(data.filtered_product_sent_paise),
            format_inr_plain(data.filtered_product_received_paise),
            format_inr_plain(data.filtered_payment_received_paise),
            format_inr_plain(data.filtered_payment_given_paise),
        ),
        &bold,
    )
    .map_err(xlsx_err)?;
    ws2.write_number_with_format(
        row_idx,
        6,
        data.closing_balance_paise as f64 / 100.0,
        &money_bold_fmt,
    )
    .map_err(xlsx_err)?;

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "hisab_customer_ledger_{}_{}.xlsx",
        slug,
        Utc::now().format("%Y%m%d")
    );
    Ok(to_export_result(
        filename,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}
