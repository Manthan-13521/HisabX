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
use crate::services::exports::friendly_tx_label_ext;
use crate::services::pdf::{text_width, wrap_text, PdfFont};
use crate::services::report_layout::{display_date, period_label, Column, ReportPdf, ReportTable, LEFT};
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

        let friendly_label = if matches!(doc_kind.as_str(), "OPENING_RECEIVABLE" | "OPENING_PAYABLE")
            && notes.contains("Balance Carried Forward")
        {
            "Balance Carried Forward".to_string()
        } else {
            friendly_tx_label_ext(&category, &tx_type, &doc_kind, received_kind.as_deref()).to_string()
        };

        ledger_entries.push(CustomerLedgerEntry {
            tx_id,
            tx_date,
            category: category.clone(),
            transaction_type: tx_type.clone(),
            doc_kind: doc_kind.clone(),
            friendly_label,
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

fn build_entry_details(entry: &CustomerLedgerEntry) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(ref inv) = entry.invoice_number {
        parts.push(format!("Invoice: {inv}"));
    }
    if entry.freight_paise > 0 {
        parts.push(format!("Transport: {}", format_inr_plain(entry.freight_paise)));
    }
    if entry.discount_paise > 0 {
        parts.push(format!("Discount: -{}", format_inr_plain(entry.discount_paise)));
    }
    if entry.tax_paise > 0 {
        parts.push(format!("GST: {}", format_inr_plain(entry.tax_paise)));
    }
    if entry.paid_amount_paise > 0 && entry.category == "SALE" {
        let pm = entry
            .payment_method
            .as_deref()
            .unwrap_or("cash")
            .to_ascii_uppercase();
        parts.push(format!("Paid ({pm}): {}", format_inr_plain(entry.paid_amount_paise)));
    }
    if !entry.reference_no.trim().is_empty() {
        parts.push(format!("Ref: {}", entry.reference_no.trim()));
    }
    if !entry.notes.trim().is_empty() {
        parts.push(format!("Note: {}", entry.notes.trim()));
    }
    parts
}

pub fn export_customer_history_pdf(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;
    let period = period_label(data.start_date.as_deref(), data.end_date.as_deref());
    let mut report = ReportPdf::new(&data.business.name, "Customer Statement", &period, false);
    report.y -= 4.0;
    report.paragraph(PdfFont::Bold, 24.0, &data.business.name);
    report.paragraph(PdfFont::Regular, 11.0, &period);
    if data.has_non_date_filters {
        report.paragraph(PdfFont::Bold, 10.5, &format!("Active Filters: {}", data.filter_summary));
    }
    report.rule();
    if !data.business.gst_number.trim().is_empty() {
        report.paragraph(PdfFont::Regular, 10.0, &format!("Business GSTIN: {}", data.business.gst_number));
    }
    report.paragraph(PdfFont::Regular, 10.0, &format!("Generated {}", data.generated_at));
    report.y -= 3.0;

    // Boxed Customer Profile & Outstanding Due Panel (matching AquaSync layout)
    let padding = 4.0;
    let gap = 5.0;
    let profile_width = 104.0;
    let due_left = LEFT + profile_width + gap;
    let due_width = report.right - due_left;
    let inner_due_width = due_width - 2.0 * padding;

    let mut profile = vec![
        (PdfFont::Bold, 16.0, data.customer.name.clone()),
        (PdfFont::Regular, 11.0, data.customer.business_name.clone()),
        (PdfFont::Regular, 11.0, data.customer.address.clone()),
    ];
    for (label, value) in [("Phone", &data.customer.phone), ("GSTIN", &data.customer.gst_number)] {
        if !value.trim().is_empty() {
            profile.push((PdfFont::Regular, 11.0, format!("{label}: {value}")));
        }
    }
    let profile_lines: Vec<_> = profile
        .into_iter()
        .filter(|(_, _, t)| !t.trim().is_empty())
        .flat_map(|(font, size, text)| {
            wrap_text(font, size, profile_width - 2.0 * padding, &text)
                .into_iter()
                .map(move |line| (font, size, line))
        })
        .collect();

    let bal = if data.has_non_date_filters {
        data.all_time_financials.current_balance_paise
    } else {
        data.closing_balance_paise
    };
    let due_label = if data.has_non_date_filters {
        if bal < 0 {
            "Overall Credit Balance"
        } else if bal > 0 {
            "Overall Balance Due"
        } else {
            "Overall Settled Balance"
        }
    } else if bal < 0 {
        "Customer Credit (Payable)"
    } else if bal > 0 {
        "Outstanding Due (Receivable)"
    } else {
        "Account Settled"
    };
    let secondary_due_line = if data.has_non_date_filters {
        format!(
            "Filtered Sent: {} | Recv: {}",
            format_inr_plain(data.filtered_product_sent_paise),
            format_inr_plain(data.filtered_product_received_paise)
        )
    } else {
        format!("Opening Balance: {}", format_balance_badge(data.opening_balance_paise))
    };

    let opening_lines = wrap_text(PdfFont::Regular, 10.5, inner_due_width, &secondary_due_line);
    let profile_height =
        10.0 + profile_lines.iter().map(|(_, size, _)| size / 2.85 + 1.1).sum::<f32>();
    let due_height = 32.0 + opening_lines.len() as f32 * 4.8;
    let panel_height = profile_height.max(due_height);
    report.reserve(panel_height);
    let panel_top = report.y;
    let panel_bottom = panel_top - panel_height;
    report.layer.outline_rect(LEFT, panel_bottom, profile_width, panel_height);
    report.layer.fill_gray(due_left, panel_bottom, due_width, panel_height, 0.96);
    report.layer.outline_rect(due_left, panel_bottom, due_width, panel_height);

    let mut customer_y = panel_top - 9.5;
    for (font, size, line) in profile_lines {
        report.layer.write_text(font, size, LEFT + padding, customer_y, &line);
        customer_y -= size / 2.85 + 1.1;
    }
    let due_x = due_left + padding;
    report.layer.write_text(PdfFont::Bold, 11.0, due_x, panel_top - 8.0, due_label);
    let balance = format_inr_plain(bal.abs());
    let balance_size = 26.0;
    let balance_width = text_width(PdfFont::Bold, balance_size, &balance);
    let balance_size = balance_size * (inner_due_width / balance_width).min(1.0);
    report.layer.write_text(PdfFont::Bold, balance_size, due_x, panel_top - 20.0, &balance);
    report
        .layer
        .draw_line(due_x, panel_top - 24.5, report.right - padding, panel_top - 24.5);
    for (index, line) in opening_lines.iter().enumerate() {
        report.layer.write_text(
            PdfFont::Regular,
            10.5,
            due_x,
            panel_top - 31.0 - index as f32 * 4.8,
            line,
        );
    }
    report.y = panel_bottom - gap;

    // Outlined Account Summary Metrics Card
    let metrics = vec![
        ("Product Sent", format_inr_plain(data.filtered_product_sent_paise)),
        ("Payment Received", format_inr_plain(data.filtered_payment_received_paise)),
        ("Product Received", format_inr_plain(data.filtered_product_received_paise)),
        ("Payment Given", format_inr_plain(data.filtered_payment_given_paise)),
        ("Adjustments Net", format_inr_plain(data.filtered_adjustments_net_paise)),
        ("Closing Balance", format_balance_badge(data.closing_balance_paise)),
    ];
    let summary_width = report.right - LEFT;
    let metric_width = (summary_width - 2.0 * padding - gap) / 2.0;
    let summary_rows: Vec<_> = metrics
        .chunks(2)
        .map(|pair| {
            pair.iter()
                .map(|(label, formatted)| {
                    let font = if matches!(*label, "Product Sent" | "Closing Balance") {
                        PdfFont::Bold
                    } else {
                        PdfFont::Regular
                    };
                    let value = format!("{label}: {formatted}");
                    (font, wrap_text(font, 11.0, metric_width, &value))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let row_height = |row: &[(PdfFont, Vec<String>)]| {
        row.iter().map(|(_, lines)| lines.len()).max().unwrap_or(1) as f32 * 4.8 + 1.0
    };
    let summary_height = summary_rows.iter().map(|row| row_height(row)).sum::<f32>() + 10.0;
    report.reserve(summary_height);
    let summary_bottom = report.y - summary_height;
    report.layer.outline_rect(LEFT, summary_bottom, summary_width, summary_height);
    let mut metric_y = report.y - 7.5;
    for row in &summary_rows {
        for (index, (font, lines)) in row.iter().enumerate() {
            let x = LEFT + padding + index as f32 * (metric_width + gap);
            for (line_index, line) in lines.iter().enumerate() {
                report.layer.write_text(*font, 11.0, x, metric_y - line_index as f32 * 4.8, line);
            }
        }
        metric_y -= row_height(row);
    }
    report.y = summary_bottom - gap;
    if data.excluded_reversed_count > 0 {
        report.paragraph(
            PdfFont::Regular,
            10.0,
            &format!("Reversed entries excluded: {}", data.excluded_reversed_count),
        );
    }
    report.paragraph(
        PdfFont::Regular,
        10.0,
        if data.has_non_date_filters {
            "Filtered view: totals below reflect matching filtered entries only."
        } else {
            "Transaction amounts appear once per bill. Multi-item sub-rows show each product's quantity, unit price, and line total."
        },
    );
    report.y -= 3.0;

    let heading = format!("Posted transactions ({} posted entries)", data.ledger_entries.len());
    if !data.has_non_date_filters {
        let columns = [
            Column::text("Date", 20.0),
            Column::text("Transaction Type", 34.0),
            Column::text("Particulars / Product", 46.0),
            Column::number("Qty", 14.0),
            Column::number("Unit Price", 22.0),
            Column::number("Total", 23.0),
            Column::number("Balance (Rs.)", 23.0).emphasized(),
        ];
        let mut ledger = ReportTable::new(&heading, &columns);
        ledger.row(
            &mut report,
            &[
                data.start_date.as_deref().map(display_date).unwrap_or_default(),
                "Opening".to_owned(),
                format!(
                    "Opening balance brought forward ({})",
                    balance_status_text(data.opening_balance_paise)
                ),
                "-".to_owned(),
                "-".to_owned(),
                "-".to_owned(),
                format_num_inr(data.opening_balance_paise),
            ],
            true,
        );
        for entry in &data.ledger_entries {
            let mut type_cell = entry.friendly_label.clone();
            if let Some(ref pm) = entry.payment_method {
                type_cell.push_str(&format!("\nMethod: {}", pm.to_ascii_uppercase()));
            }
            let details = build_entry_details(entry);
            let total_cell = format_num_inr(entry.amount_paise);
            let bal_cell = format_num_inr(entry.running_balance_paise);

            if entry.items.is_empty() {
                let mut prod_lines = Vec::new();
                if let Some(ref pm) = entry.payment_method {
                    prod_lines.push(pm.to_ascii_uppercase());
                }
                prod_lines.extend(details);
                if prod_lines.is_empty() {
                    prod_lines.push(entry.friendly_label.clone());
                }
                ledger.row(
                    &mut report,
                    &[
                        display_date(&entry.tx_date),
                        type_cell,
                        prod_lines.join("\n"),
                        "-".to_owned(),
                        "-".to_owned(),
                        total_cell,
                        bal_cell,
                    ],
                    false,
                );
            } else if entry.items.len() == 1 {
                let it = &entry.items[0];
                let mut prod_lines = vec![it.name.clone()];
                if it.discount_paise > 0 {
                    prod_lines.push(format!("Item Disc: -{}", format_inr_plain(it.discount_paise)));
                }
                prod_lines.extend(details);
                ledger.row(
                    &mut report,
                    &[
                        display_date(&entry.tx_date),
                        type_cell,
                        prod_lines.join("\n"),
                        format_qty(it.qty_milli, &it.unit),
                        format_num_inr(it.price_paise),
                        total_cell,
                        bal_cell,
                    ],
                    false,
                );
            } else {
                let mut hdr_lines = vec![format!("{} products", entry.items.len())];
                hdr_lines.extend(details);
                ledger.row(
                    &mut report,
                    &[
                        display_date(&entry.tx_date),
                        type_cell,
                        hdr_lines.join("\n"),
                        String::new(),
                        String::new(),
                        total_cell,
                        bal_cell,
                    ],
                    false,
                );
                for it in &entry.items {
                    let mut name = format!("* {}", it.name);
                    if it.discount_paise > 0 {
                        name.push_str(&format!("\nDisc: -{}", format_inr_plain(it.discount_paise)));
                    }
                    ledger.row(
                        &mut report,
                        &[
                            String::new(),
                            String::new(),
                            name,
                            format_qty(it.qty_milli, &it.unit),
                            format_num_inr(it.price_paise),
                            format_num_inr(it.line_total_paise),
                            String::new(),
                        ],
                        false,
                    );
                }
            }
        }
        ledger.row(
            &mut report,
            &[
                data.end_date.as_deref().map(display_date).unwrap_or_default(),
                "Closing".to_owned(),
                format!(
                    "Closing balance ({})",
                    balance_status_text(data.closing_balance_paise)
                ),
                String::new(),
                String::new(),
                String::new(),
                format_num_inr(data.closing_balance_paise),
            ],
            true,
        );
    } else {
        let columns = [
            Column::text("Date", 20.0),
            Column::text("Transaction Type", 35.0),
            Column::text("Particulars / Product", 59.0),
            Column::number("Qty", 17.0),
            Column::number("Unit Price", 24.0),
            Column::number("Total", 27.0).emphasized(),
        ];
        if data.ledger_entries.is_empty() {
            report.reserve(16.0);
            report.paragraph(PdfFont::Bold, 13.0, &heading);
            report.paragraph(PdfFont::Regular, 11.0, "No transactions matched the active filters.");
        } else {
            let mut ledger = ReportTable::new(&heading, &columns);
            for entry in &data.ledger_entries {
                let mut type_cell = entry.friendly_label.clone();
                if let Some(ref pm) = entry.payment_method {
                    type_cell.push_str(&format!("\nMethod: {}", pm.to_ascii_uppercase()));
                }
                let details = build_entry_details(entry);
                let total_cell = format_num_inr(entry.amount_paise);

                if entry.items.is_empty() {
                    let mut prod_lines = Vec::new();
                    if let Some(ref pm) = entry.payment_method {
                        prod_lines.push(pm.to_ascii_uppercase());
                    }
                    prod_lines.extend(details);
                    if prod_lines.is_empty() {
                        prod_lines.push(entry.friendly_label.clone());
                    }
                    ledger.row(
                        &mut report,
                        &[
                            display_date(&entry.tx_date),
                            type_cell,
                            prod_lines.join("\n"),
                            "-".to_owned(),
                            "-".to_owned(),
                            total_cell,
                        ],
                        false,
                    );
                } else if entry.items.len() == 1 {
                    let it = &entry.items[0];
                    let mut prod_lines = vec![it.name.clone()];
                    if it.discount_paise > 0 {
                        prod_lines.push(format!("Item Disc: -{}", format_inr_plain(it.discount_paise)));
                    }
                    prod_lines.extend(details);
                    ledger.row(
                        &mut report,
                        &[
                            display_date(&entry.tx_date),
                            type_cell,
                            prod_lines.join("\n"),
                            format_qty(it.qty_milli, &it.unit),
                            format_num_inr(it.price_paise),
                            total_cell,
                        ],
                        false,
                    );
                } else {
                    let mut hdr_lines = vec![format!("{} products", entry.items.len())];
                    hdr_lines.extend(details);
                    ledger.row(
                        &mut report,
                        &[
                            display_date(&entry.tx_date),
                            type_cell,
                            hdr_lines.join("\n"),
                            String::new(),
                            String::new(),
                            total_cell,
                        ],
                        false,
                    );
                    for it in &entry.items {
                        let mut name = format!("* {}", it.name);
                        if it.discount_paise > 0 {
                            name.push_str(&format!("\nDisc: -{}", format_inr_plain(it.discount_paise)));
                        }
                        ledger.row(
                            &mut report,
                            &[
                                String::new(),
                                String::new(),
                                name,
                                format_qty(it.qty_milli, &it.unit),
                                format_num_inr(it.price_paise),
                                format_num_inr(it.line_total_paise),
                            ],
                            false,
                        );
                    }
                }
            }
        }
    }

    let bytes = report.finish();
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
