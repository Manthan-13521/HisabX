//! Complete Customer Business History Exports (PDF via `pdf-writer` & Excel via `rust_xlsxwriter`).
//!
//! Strictly read-only: computes exact chronological financial ledger history, custom date-range
//! opening/closing balances, separated pending vs completed orders/dispatches, line-item breakdowns,
//! sales returns/adjustments, and optional supplier activity for dual-role (`BOTH`) parties without
//! mutating any business records or mixing other customers' data.

use crate::error::{AppError, AppResult};
use crate::models::{
    BusinessProfile, CustomerFinancials, CustomerHistoryExportFilter, CustomerRecord, ExportResult,
};
use crate::services::business::get_business_profile;
use crate::services::customers::get_customer_detail;
use crate::services::orders::{get_order_detail, OrderRecord};
use crate::services::pdf::{PdfDoc, PdfFont, PdfLayer};
use crate::services::{format_inr_plain, ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use rusqlite::{types::Value as SqlValue, Connection};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet, XlsxError};

#[derive(Debug, Clone)]
struct ExportItemLine {
    name: String,
    qty_milli: i64,
    unit: String,
    price_paise: i64,
    discount_paise: i64,
    hsn_code: String,
    line_total_paise: i64,
}

#[derive(Debug, Clone)]
struct CustomerLedgerEntry {
    tx_id: String,
    tx_date: String,
    category: String,
    transaction_type: String,
    doc_kind: String,
    order_no: Option<String>,
    invoice_number: Option<String>,
    payment_method: Option<String>,
    amount_paise: i64,
    paid_amount_paise: i64,
    freight_paise: i64,
    discount_paise: i64,
    tax_paise: i64,
    debit_paise: i64,
    credit_paise: i64,
    running_balance_paise: i64,
    notes: String,
    items: Vec<ExportItemLine>,
}

#[derive(Debug, Clone)]
struct SupplierLedgerEntry {
    tx_id: String,
    tx_date: String,
    category: String,
    transaction_type: String,
    doc_kind: String,
    payment_method: Option<String>,
    amount_paise: i64,
    paid_amount_paise: i64,
    debit_paise: i64,
    credit_paise: i64,
    running_payable_paise: i64,
    notes: String,
    items: Vec<ExportItemLine>,
}

#[derive(Debug, Clone)]
struct CustomerOrderSummary {
    order: OrderRecord,
    applied_advance_paise: i64,
    unapplied_advance_paise: i64,
    remaining_value_paise: i64,
    in_date_range: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct CustomerHistoryReportData {
    business: BusinessProfile,
    customer: CustomerRecord,
    all_time_financials: CustomerFinancials,
    start_date: Option<String>,
    end_date: Option<String>,
    generated_at: String,
    opening_balance_paise: i64,
    closing_balance_paise: i64,
    period_sales_paise: i64,
    period_product_received_paise: i64,
    period_payments_received_paise: i64,
    period_payments_given_paise: i64,
    period_sales_returns_paise: i64,
    period_debit_total_paise: i64,
    period_credit_total_paise: i64,
    excluded_reversed_count: i64,
    ledger_entries: Vec<CustomerLedgerEntry>,
    pending_orders: Vec<CustomerOrderSummary>,
    completed_orders: Vec<CustomerOrderSummary>,
    pending_orders_total_paise: i64,
    pending_orders_remaining_paise: i64,
    pending_orders_unapplied_advance_paise: i64,
    opening_supplier_payable_paise: i64,
    closing_supplier_payable_paise: i64,
    supplier_entries: Vec<SupplierLedgerEntry>,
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

fn is_pending_order_status(status: &str) -> bool {
    matches!(status, "PENDING" | "CONFIRMED" | "PARTIALLY_DISPATCHED")
}

/// Receivable effect (`debit`, `credit`, `net_delta`) matching `customers::compute_customer_financials`.
fn receivable_effect(category: &str, tx_type: &str, amount: i64, paid: i64) -> (i64, i64, i64) {
    match (category, tx_type) {
        ("SALE", "sent") => (amount, paid, amount - paid),
        ("SALE", "received") => (paid, amount, paid - amount),
        ("SALES_RETURN", "return_in") => (0, amount, -amount),
        ("PAYMENT", "received") => (0, amount, -amount),
        ("PAYMENT", "paid") | ("PAYMENT", "sent") => (amount, 0, amount),
        _ => (0, 0, 0),
    }
}

/// Payable effect (`debit_ap`, `credit_ap`, `net_delta`) matching `customers::compute_customer_financials`.
/// Increases supplier payable (`+`) on `PURCHASE/purchase_in`, decreases (`-`) on inline paid, `purchase_out`, and `return_out`.
fn payable_effect(category: &str, tx_type: &str, amount: i64, paid: i64) -> (i64, i64, i64) {
    match (category, tx_type) {
        ("PURCHASE", "purchase_in") => (amount, paid, amount - paid),
        ("PURCHASE", "purchase_out") => (0, amount, -amount),
        ("PURCHASE_RETURN", "return_out") => (0, amount, -amount),
        _ => (0, 0, 0),
    }
}

fn load_tx_items(conn: &Connection, tx_id: &str) -> AppResult<Vec<ExportItemLine>> {
    let mut stmt = conn.prepare_cached(
        "SELECT ti.name, ti.qty_milli, COALESCE(ii.unit, ''), ti.price_paise, ti.discount_paise, ti.hsn_code
         FROM transaction_items ti
         LEFT JOIN inventory_items ii ON ii.id = ti.item_id
         WHERE ti.transaction_id = ?1
         ORDER BY ti.line_order ASC, ti.id ASC",
    )?;
    let rows = stmt
        .query_map([tx_id], |r| {
            let qty_milli: i64 = r.get(1)?;
            let price_paise: i64 = r.get(3)?;
            let discount_paise: i64 = r.get(4)?;
            let gross = ((qty_milli as i128 * price_paise as i128) + 500) / 1000;
            let net = (gross as i64 - discount_paise).max(0);
            Ok(ExportItemLine {
                name: r.get(0)?,
                qty_milli,
                unit: r.get(2)?,
                price_paise,
                discount_paise,
                hsn_code: r.get(5)?,
                line_total_paise: net,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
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

    // 1. Exact Opening Balance (prior to start_ms, or 0 for lifetime)
    let mut opening_balance_paise = 0i64;
    let mut opening_supplier_payable_paise = 0i64;
    if let Some(sms) = start_ms {
        let mut pre_stmt = conn.prepare(
            "SELECT category, transaction_type, amount_paise, paid_amount_paise
             FROM transactions
             WHERE customer_id = ?1
               AND is_reversed = 0 AND doc_kind != 'REVERSAL'
               AND tx_date_epoch_ms < ?2",
        )?;
        let pre_rows = pre_stmt.query_map(rusqlite::params![cid, sms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in pre_rows {
            let (cat, ttype, amt, paid) = row?;
            let (_, _, recv_delta) = receivable_effect(&cat, &ttype, amt, paid);
            opening_balance_paise = opening_balance_paise
                .checked_add(recv_delta)
                .ok_or_else(|| AppError::Internal("Opening balance overflow".into()))?;
            let (_, _, sup_delta) = payable_effect(&cat, &ttype, amt, paid);
            opening_supplier_payable_paise = opening_supplier_payable_paise
                .checked_add(sup_delta)
                .ok_or_else(|| AppError::Internal("Opening payable overflow".into()))?;
        }
    }

    // 2. Date-filtered active customer receivable & supplier rows in chronological ASC order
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
                t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                t.outward_freight_paise, t.discount_paise,
                (t.cgst_paise + t.sgst_paise + t.igst_paise) AS tax_paise,
                t.payment_method, t.notes,
                o.order_no,
                (SELECT i.invoice_number FROM invoices i WHERE i.sale_transaction_id = t.id ORDER BY i.created_at DESC LIMIT 1) AS inv_no
         FROM transactions t
         LEFT JOIN orders o ON o.id = t.source_order_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms ASC, t.created_at ASC, t.id ASC"
    );

    let mut stmt = conn.prepare(&ledger_sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;

    let mut running_balance = opening_balance_paise;
    let mut running_payable = opening_supplier_payable_paise;
    let mut period_sales = 0i64;
    let mut period_product_received = 0i64;
    let mut period_payments_received = 0i64;
    let mut period_payments_given = 0i64;
    let mut period_sales_returns = 0i64;
    let mut period_debit_total = 0i64;
    let mut period_credit_total = 0i64;

    let mut ledger_entries = Vec::new();
    let mut supplier_entries = Vec::new();

    while let Some(r) = rows.next()? {
        let tx_id: String = r.get(0)?;
        let tx_date: String = r.get(1)?;
        let category: String = r.get(2)?;
        let tx_type: String = r.get(3)?;
        let doc_kind: String = r.get(4)?;
        let amount: i64 = r.get(5)?;
        let paid: i64 = r.get(6)?;
        let transport: i64 = r.get(7)?;
        let outward_freight: i64 = r.get(8)?;
        let discount: i64 = r.get(9)?;
        let tax: i64 = r.get(10)?;
        let payment_method: Option<String> = r.get(11)?;
        let notes: String = r.get(12)?;
        let order_no: Option<String> = r.get(13)?;
        let invoice_number: Option<String> = r.get(14)?;

        let items = load_tx_items(conn, &tx_id)?;
        let freight = outward_freight.max(transport);

        if matches!(category.as_str(), "PURCHASE" | "PURCHASE_RETURN") {
            let (dr, cr, delta) = payable_effect(&category, &tx_type, amount, paid);
            running_payable = running_payable
                .checked_add(delta)
                .ok_or_else(|| AppError::Internal("Supplier payable overflow".into()))?;
            supplier_entries.push(SupplierLedgerEntry {
                tx_id,
                tx_date,
                category,
                transaction_type: tx_type,
                doc_kind,
                payment_method,
                amount_paise: amount,
                paid_amount_paise: paid,
                debit_paise: dr,
                credit_paise: cr,
                running_payable_paise: running_payable,
                notes,
                items,
            });
            continue;
        }

        match (category.as_str(), tx_type.as_str()) {
            ("SALE", "sent") => {
                period_sales += amount;
                period_payments_received += paid;
            }
            ("SALE", "received") => {
                period_product_received += amount;
                period_payments_given += paid;
            }
            ("SALES_RETURN", "return_in") => {
                period_sales_returns += amount;
            }
            ("PAYMENT", "received") => {
                period_payments_received += amount;
            }
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => {
                period_payments_given += amount;
            }
            _ => {}
        }

        let (debit, credit, delta) = receivable_effect(&category, &tx_type, amount, paid);
        period_debit_total = period_debit_total
            .checked_add(debit)
            .ok_or_else(|| AppError::Internal("Debit total overflow".into()))?;
        period_credit_total = period_credit_total
            .checked_add(credit)
            .ok_or_else(|| AppError::Internal("Credit total overflow".into()))?;
        running_balance = running_balance
            .checked_add(delta)
            .ok_or_else(|| AppError::Internal("Running balance overflow".into()))?;

        ledger_entries.push(CustomerLedgerEntry {
            tx_id,
            tx_date,
            category,
            transaction_type: tx_type,
            doc_kind,
            order_no,
            invoice_number,
            payment_method,
            amount_paise: amount,
            paid_amount_paise: paid,
            freight_paise: freight,
            discount_paise: discount,
            tax_paise: tax,
            debit_paise: debit,
            credit_paise: credit,
            running_balance_paise: running_balance,
            notes,
            items,
        });
    }

    // 3. Orders & Dispatches strictly for this customer, separated into Pending vs Completed/Cancelled
    let mut ord_stmt = conn.prepare(
        "SELECT o.id, o.order_date_epoch_ms,
                COALESCE((
                    SELECT SUM(t.amount_paise)
                    FROM transactions t
                    WHERE t.source_order_id = o.id
                      AND t.customer_id = ?1
                      AND t.category = 'PAYMENT'
                      AND t.doc_kind = 'CLEARING_SETTLEMENT'
                      AND t.is_reversed = 0
                ), 0) AS applied_adv
         FROM orders o
         WHERE o.customer_id = ?1
         ORDER BY o.order_date_epoch_ms ASC, o.created_at ASC, o.id ASC",
    )?;
    let ord_rows = ord_stmt
        .query_map([cid], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut pending_orders = Vec::new();
    let mut completed_orders = Vec::new();
    let mut pending_orders_total_paise = 0i64;
    let mut pending_orders_remaining_paise = 0i64;
    let mut pending_orders_unapplied_advance_paise = 0i64;

    for (oid, o_epoch_ms, applied_adv) in ord_rows {
        let ord = get_order_detail(conn, &oid)?;
        let in_range = start_ms.map_or(true, |s| o_epoch_ms >= s)
            && end_ms.map_or(true, |e| o_epoch_ms < e);
        let remaining_value_paise = if ord.status == "CANCELLED" {
            0
        } else {
            (ord.total_amount_paise - ord.dispatched_amount_paise).max(0)
        };
        let unapplied_advance_paise = if ord.status == "CANCELLED" {
            0
        } else {
            (ord.advance_paid_paise - applied_adv).max(0)
        };
        let summary = CustomerOrderSummary {
            order: ord,
            applied_advance_paise: applied_adv,
            unapplied_advance_paise,
            remaining_value_paise,
            in_date_range: in_range,
        };
        if is_pending_order_status(&summary.order.status) {
            pending_orders_total_paise += summary.order.total_amount_paise;
            pending_orders_remaining_paise += summary.remaining_value_paise;
            pending_orders_unapplied_advance_paise += summary.unapplied_advance_paise;
            pending_orders.push(summary);
        } else if in_range {
            completed_orders.push(summary);
        }
    }

    Ok(CustomerHistoryReportData {
        business,
        customer: detail.customer,
        all_time_financials: detail.financials,
        start_date,
        end_date,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        opening_balance_paise,
        closing_balance_paise: running_balance,
        period_sales_paise: period_sales,
        period_product_received_paise: period_product_received,
        period_payments_received_paise: period_payments_received,
        period_payments_given_paise: period_payments_given,
        period_sales_returns_paise: period_sales_returns,
        period_debit_total_paise: period_debit_total,
        period_credit_total_paise: period_credit_total,
        excluded_reversed_count,
        ledger_entries,
        pending_orders,
        completed_orders,
        pending_orders_total_paise,
        pending_orders_remaining_paise,
        pending_orders_unapplied_advance_paise,
        opening_supplier_payable_paise,
        closing_supplier_payable_paise: running_payable,
        supplier_entries,
    })
}

fn format_period_label(start: Option<&str>, end: Option<&str>) -> String {
    match (start, end) {
        (None, None) => "Complete Lifetime History".to_string(),
        (Some(s), Some(e)) => format!("{} to {}", s, e),
        (Some(s), None) => format!("From {} to Present", s),
        (None, Some(e)) => format!("Inception up to {}", e),
    }
}

fn format_doc_badge_lines(e: &CustomerLedgerEntry) -> Vec<String> {
    let label = match (e.category.as_str(), e.transaction_type.as_str(), e.doc_kind.as_str()) {
        ("SALE", "sent", "FREE_SAMPLE") => "FREE SAMPLE".to_string(),
        ("SALE", "sent", "REPAIR_OUT") => "REPAIR OUT".to_string(),
        ("SALE", "sent", "WARRANTY_SWAP") => "WARRANTY SWAP".to_string(),
        ("SALE", "sent", _) if e.order_no.is_some() => "ORDER DISPATCH".to_string(),
        ("SALE", "sent", _) => "SALE (SENT)".to_string(),
        ("SALE", "received", _) => "SALE (RECV)".to_string(),
        ("SALES_RETURN", _, "SALES_RETURN_DAMAGED") => "RET (DAMAGED)".to_string(),
        ("SALES_RETURN", _, _) => "SALES RETURN".to_string(),
        ("PAYMENT", "received", "CLEARING_SETTLEMENT") => "ADV APPLIED".to_string(),
        ("PAYMENT", "received", _) => "PAY RECV".to_string(),
        ("PAYMENT", "paid" | "sent", _) => "PAY GIVEN".to_string(),
        _ => format!("{} ({})", e.category, e.transaction_type),
    };
    let mut lines = vec![label];
    if let Some(ref m) = e.payment_method {
        if !m.trim().is_empty() && !matches!(e.category.as_str(), "SALES_RETURN") {
            lines.push(format!("Method: {}", m.trim().to_uppercase()));
        }
    }
    lines
}

fn format_items_summary(items: &[ExportItemLine]) -> String {
    if items.is_empty() {
        return String::new();
    }
    items
        .iter()
        .map(|it| {
            let unit = if it.unit.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", it.unit.trim())
            };
            if it.discount_paise > 0 {
                format!(
                    "{}: {:.2}{} @ {} (-{} disc)",
                    it.name,
                    it.qty_milli as f64 / 1000.0,
                    unit,
                    format_inr_plain(it.price_paise),
                    format_inr_plain(it.discount_paise)
                )
            } else {
                format!(
                    "{}: {:.2}{} @ {}",
                    it.name,
                    it.qty_milli as f64 / 1000.0,
                    unit,
                    format_inr_plain(it.price_paise)
                )
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn format_num_inr(paise: i64) -> String {
    let neg = paise < 0;
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let rem = abs % 100;
    let int_part = crate::services::format_indian_integer(rupees);
    if neg {
        format!("-{int_part}.{rem:02}")
    } else {
        format!("{int_part}.{rem:02}")
    }
}

fn format_dr_cr(paise: i64) -> String {
    if paise > 0 {
        format!("{} Dr", format_num_inr(paise))
    } else if paise < 0 {
        format!("{} Cr", format_num_inr(-paise))
    } else {
        "0.00".to_string()
    }
}

fn wrap_chars(text: &str, max_chars: usize) -> Vec<String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;

    for word in clean.split_whitespace() {
        let wlen = word.chars().count();
        if current_len == 0 {
            if wlen <= max_chars {
                current.push_str(word);
                current_len = wlen;
            } else {
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if chunk.chars().count() >= max_chars {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                }
                if !chunk.is_empty() {
                    current_len = chunk.chars().count();
                    current = chunk;
                }
            }
        } else if current_len + 1 + wlen <= max_chars {
            current.push(' ');
            current.push_str(word);
            current_len += 1 + wlen;
        } else {
            lines.push(current);
            if wlen <= max_chars {
                current = word.to_string();
                current_len = wlen;
            } else {
                current = String::new();
                current_len = 0;
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if chunk.chars().count() >= max_chars {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                }
                if !chunk.is_empty() {
                    current_len = chunk.chars().count();
                    current = chunk;
                }
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub fn export_customer_history_pdf(
    conn: &Connection,
    filter: &CustomerHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_customer_history_report(conn, filter)?;
    let period_label = format_period_label(data.start_date.as_deref(), data.end_date.as_deref());

    let mut doc = PdfDoc::new(format!("Customer Business History - {}", data.customer.name));
    let mut layer = PdfLayer::new();
    let mut page_no = 1usize;

    let stamp_footer = |layer: &mut PdfLayer, page: usize| {
        layer.draw_line(12.0, 14.5, 198.0, 14.5);
        layer.write_text(
            PdfFont::Regular,
            7.5,
            12.0,
            10.5,
            &format!(
                "Page {} | {} | {} | Generated {} | Read-only export",
                page, data.customer.name, period_label, data.generated_at
            ),
        );
    };

    let next_page = |doc: &mut PdfDoc, mut cur: PdfLayer, page: &mut usize| -> (PdfLayer, f32) {
        stamp_footer(&mut cur, *page);
        *page += 1;
        let mut fresh = doc.finish_page_and_next(cur);
        fresh.write_text(
            PdfFont::Bold,
            9.5,
            12.0,
            283.0,
            &format!(
                "{} - Customer Business History ({})",
                data.customer.name, period_label
            ),
        );
        fresh.draw_line(12.0, 280.0, 198.0, 280.0);
        (fresh, 274.0)
    };

    let draw_ledger_header = |layer: &mut PdfLayer, y: &mut f32| {
        layer.write_text(PdfFont::Bold, 7.8, 12.0, *y, "Date");
        layer.write_text(PdfFont::Bold, 7.8, 30.0, *y, "Type / Method");
        layer.write_text(PdfFont::Bold, 7.8, 57.0, *y, "Particulars / Items / References");
        layer.write_text(PdfFont::Bold, 7.8, 129.0, *y, "Debit (Rs.)");
        layer.write_text(PdfFont::Bold, 7.8, 152.0, *y, "Credit (Rs.)");
        layer.write_text(PdfFont::Bold, 7.8, 175.0, *y, "Balance (Rs.)");
        layer.draw_line(12.0, *y - 2.0, 198.0, *y - 2.0);
        *y -= 6.0;
    };

    // Header & Business/Customer Info Box
    layer.write_text(PdfFont::Bold, 14.5, 12.0, 283.0, &data.business.name);
    layer.write_text(
        PdfFont::Bold,
        10.5,
        12.0,
        277.0,
        "CUSTOMER COMPLETE BUSINESS HISTORY & LEDGER STATEMENT",
    );
    layer.write_text(
        PdfFont::Regular,
        8.0,
        12.0,
        272.0,
        &format!(
            "Period: {} | Generated: {} | Biz GSTIN: {}",
            period_label,
            data.generated_at,
            if data.business.gst_number.is_empty() {
                "N/A"
            } else {
                &data.business.gst_number
            }
        ),
    );
    layer.draw_line(12.0, 269.0, 198.0, 269.0);

    let mut y = 263.5f32;
    layer.write_text(PdfFont::Bold, 9.0, 12.0, y, "Customer Profile");
    layer.write_text(PdfFont::Bold, 9.0, 110.0, y, "Period Financial Summary");
    y -= 4.8;

    let cust_role = if data.customer.party_role.trim().is_empty() {
        "CUSTOMER"
    } else {
        data.customer.party_role.as_str()
    };
    let prof_lines = vec![
        format!("Name: {} ({})", data.customer.name, cust_role),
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
            "Live Ledger Due: {} | Reversed Excluded: {}",
            format_inr_plain(data.all_time_financials.current_balance_paise),
            data.excluded_reversed_count
        ),
    ];

    let summary_lines = vec![
        format!("Opening Balance: {}", format_inr_plain(data.opening_balance_paise)),
        format!("Total Sales (Sent): {}", format_inr_plain(data.period_sales_paise)),
        format!(
            "Payments Received: {}",
            format_inr_plain(data.period_payments_received_paise)
        ),
        format!(
            "Sales Returns: {} | Given/Prod Recv: {} / {}",
            format_inr_plain(data.period_sales_returns_paise),
            format_inr_plain(data.period_payments_given_paise),
            format_inr_plain(data.period_product_received_paise)
        ),
        format!(
            "Closing Balance: {} ({})",
            format_inr_plain(data.closing_balance_paise),
            if data.closing_balance_paise > 0 {
                "Receivable"
            } else if data.closing_balance_paise < 0 {
                "Credit"
            } else {
                "Settled"
            }
        ),
    ];

    for i in 0..5 {
        if let Some(pl) = prof_lines.get(i) {
            let truncated: String = pl.chars().take(58).collect();
            layer.write_text(PdfFont::Regular, 7.8, 12.0, y, &truncated);
        }
        if let Some(sl) = summary_lines.get(i) {
            let font = if i == 4 { PdfFont::Bold } else { PdfFont::Regular };
            layer.write_text(font, 7.8, 110.0, y, sl);
        }
        y -= 4.4;
    }

    layer.write_text(
        PdfFont::Regular,
        7.3,
        12.0,
        y - 0.5,
        "Interest Entries: Not configured in AquaSync V1.4 schema (no interest adjustments).",
    );
    y -= 4.5;
    layer.draw_line(12.0, y, 198.0, y);
    y -= 5.5;

    // Section 1: Chronological Financial Ledger
    layer.write_text(
        PdfFont::Bold,
        9.5,
        12.0,
        y,
        &format!(
            "1. Chronological Financial Ledger ({} posted entries)",
            data.ledger_entries.len()
        ),
    );
    y -= 5.0;
    draw_ledger_header(&mut layer, &mut y);

    // Opening Balance B/F row
    layer.write_text(
        PdfFont::Bold,
        7.5,
        12.0,
        y,
        data.start_date.as_deref().unwrap_or("INCEPTION"),
    );
    layer.write_text(PdfFont::Bold, 7.5, 30.0, y, "OPENING B/F");
    layer.write_text(
        PdfFont::Regular,
        7.5,
        57.0,
        y,
        "Opening receivable balance brought forward",
    );
    layer.write_text(PdfFont::Regular, 7.5, 129.0, y, "-");
    layer.write_text(PdfFont::Regular, 7.5, 152.0, y, "-");
    layer.write_text(
        PdfFont::Bold,
        7.5,
        175.0,
        y,
        &format_dr_cr(data.opening_balance_paise),
    );
    y -= 5.0;

    for entry in &data.ledger_entries {
        let mut details = Vec::new();
        if let Some(ref inv) = entry.invoice_number {
            details.push(format!("Invoice: {}", inv));
        }
        if let Some(ref ord) = entry.order_no {
            details.push(format!("Order: {}", ord));
        }
        let items_str = format_items_summary(&entry.items);
        if !items_str.is_empty() {
            details.push(items_str);
        }
        if entry.freight_paise > 0 {
            details.push(format!("Freight: {}", format_inr_plain(entry.freight_paise)));
        }
        if entry.discount_paise > 0 {
            details.push(format!("Discount: {}", format_inr_plain(entry.discount_paise)));
        }
        if entry.tax_paise > 0 {
            details.push(format!("GST: {}", format_inr_plain(entry.tax_paise)));
        }
        if entry.category == "SALE" && entry.paid_amount_paise > 0 {
            details.push(format!(
                "Inline Paid: {}",
                format_inr_plain(entry.paid_amount_paise)
            ));
        }
        if !entry.notes.trim().is_empty() {
            details.push(format!("Note: {}", entry.notes.trim()));
        }
        let combined = if details.is_empty() {
            format!("{} {}", entry.category, entry.transaction_type)
        } else {
            details.join(" | ")
        };
        let wrapped = wrap_chars(&combined, 42);
        let badge_lines = format_doc_badge_lines(entry);
        let row_lines = wrapped.len().max(badge_lines.len()).max(1);
        let row_height = row_lines as f32 * 3.8 + 1.6;

        if y - row_height < 20.0 {
            let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
            layer = new_layer;
            y = new_y;
            draw_ledger_header(&mut layer, &mut y);
        }

        layer.write_text(PdfFont::Regular, 7.5, 12.0, y, &entry.tx_date);
        for (bi, bl) in badge_lines.iter().enumerate() {
            layer.write_text(PdfFont::Regular, 7.2, 30.0, y - (bi as f32 * 3.8), bl);
        }
        layer.write_text(
            PdfFont::Regular,
            7.5,
            129.0,
            y,
            if entry.debit_paise > 0 {
                format_num_inr(entry.debit_paise)
            } else {
                "-".to_string()
            }
            .as_str(),
        );
        layer.write_text(
            PdfFont::Regular,
            7.5,
            152.0,
            y,
            if entry.credit_paise > 0 {
                format_num_inr(entry.credit_paise)
            } else {
                "-".to_string()
            }
            .as_str(),
        );
        layer.write_text(
            PdfFont::Bold,
            7.4,
            175.0,
            y,
            &format_dr_cr(entry.running_balance_paise),
        );

        for (idx, line) in wrapped.iter().enumerate() {
            layer.write_text(PdfFont::Regular, 7.3, 57.0, y - (idx as f32 * 3.8), line);
        }
        y -= row_height;
    }

    // Closing Balance C/F row
    if y < 28.0 {
        let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
        layer = new_layer;
        y = new_y;
        draw_ledger_header(&mut layer, &mut y);
    }
    layer.draw_line(12.0, y + 2.5, 198.0, y + 2.5);
    layer.write_text(
        PdfFont::Bold,
        7.6,
        12.0,
        y - 1.5,
        data.end_date.as_deref().unwrap_or("CLOSING"),
    );
    layer.write_text(PdfFont::Bold, 7.6, 30.0, y - 1.5, "CLOSING C/F");
    layer.write_text(
        PdfFont::Bold,
        7.6,
        57.0,
        y - 1.5,
        "Period totals and closing outstanding balance",
    );
    layer.write_text(
        PdfFont::Bold,
        7.6,
        129.0,
        y - 1.5,
        &format_num_inr(data.period_debit_total_paise),
    );
    layer.write_text(
        PdfFont::Bold,
        7.6,
        152.0,
        y - 1.5,
        &format_num_inr(data.period_credit_total_paise),
    );
    layer.write_text(
        PdfFont::Bold,
        7.6,
        175.0,
        y - 1.5,
        &format_dr_cr(data.closing_balance_paise),
    );
    y -= 9.5;

    // Section 2: Pending & Open Customer Orders (Non-Posted Commitments)
    if y < 38.0 {
        let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
        layer = new_layer;
        y = new_y;
    }
    layer.write_text(
        PdfFont::Bold,
        9.5,
        12.0,
        y,
        &format!(
            "2. Pending / Open Customer Orders ({} orders | Order Total: {} | Non-Posted Commitments)",
            data.pending_orders.len(),
            format_inr_plain(data.pending_orders_total_paise)
        ),
    );
    y -= 4.3;
    layer.write_text(
        PdfFont::Regular,
        7.3,
        12.0,
        y,
        "Separated from Posted Financial Ledger: Pending orders do NOT alter receivable balance until dispatched as a Sale.",
    );
    y -= 5.0;

    if data.pending_orders.is_empty() {
        layer.write_text(
            PdfFont::Regular,
            7.8,
            12.0,
            y,
            "No pending or partially dispatched orders for this customer.",
        );
        y -= 7.0;
    } else {
        for o in &data.pending_orders {
            let item_txt = o
                .order
                .items
                .iter()
                .map(|it| {
                    format!(
                        "{}: ord {:.2}, disp {:.2}, rem {:.2} @ {}",
                        it.name,
                        it.ordered_qty_milli as f64 / 1000.0,
                        it.dispatched_qty_milli as f64 / 1000.0,
                        it.remaining_qty_milli as f64 / 1000.0,
                        format_inr_plain(it.agreed_price_paise)
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            let header_line = format!(
                "{} | Date: {} | Status: {} | Total: {} | Adv Paid: {} (App: {}, Unapp: {}) | Rem Val: {}{}",
                o.order.order_no,
                o.order.order_date,
                o.order.status,
                format_inr_plain(o.order.total_amount_paise),
                format_inr_plain(o.order.advance_paid_paise),
                format_inr_plain(o.applied_advance_paise),
                format_inr_plain(o.unapplied_advance_paise),
                format_inr_plain(o.remaining_value_paise),
                if o.in_date_range { "" } else { " [Outside Date Window]" }
            );
            let wrapped_hdr = wrap_chars(&header_line, 96);
            let wrapped_items = wrap_chars(&format!("Items: {}", item_txt), 95);
            let block_h = wrapped_hdr.len() as f32 * 4.0 + wrapped_items.len() as f32 * 3.8 + 2.5;
            if y - block_h < 20.0 {
                let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
                layer = new_layer;
                y = new_y;
            }
            for hline in wrapped_hdr {
                layer.write_text(PdfFont::Bold, 7.6, 12.0, y, &hline);
                y -= 4.0;
            }
            for line in wrapped_items {
                layer.write_text(PdfFont::Regular, 7.3, 15.0, y, &line);
                y -= 3.8;
            }
            y -= 1.8;
        }
    }

    // Section 3: Completed / Cancelled Orders & Dispatches
    if !data.completed_orders.is_empty() {
        if y < 34.0 {
            let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
            layer = new_layer;
            y = new_y;
        }
        layer.write_text(
            PdfFont::Bold,
            9.5,
            12.0,
            y,
            &format!(
                "3. Completed & Cancelled Orders / Dispatches ({} orders)",
                data.completed_orders.len()
            ),
        );
        y -= 4.8;
        for o in &data.completed_orders {
            let disp_summary = if o.order.dispatches.is_empty() {
                "No dispatch records".to_string()
            } else {
                o.order
                    .dispatches
                    .iter()
                    .map(|d| {
                        format!(
                            "{} ({}, freight {})",
                            d.dispatch_date,
                            d.delivery_status,
                            format_inr_plain(d.outward_freight_paise)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            let line = format!(
                "{} | {} | Status: {} | Total: {} | Dispatched: {} | Dispatches: {}",
                o.order.order_no,
                o.order.order_date,
                o.order.status,
                format_inr_plain(o.order.total_amount_paise),
                format_inr_plain(o.order.dispatched_amount_paise),
                disp_summary
            );
            let wrapped = wrap_chars(&line, 98);
            let need = wrapped.len() as f32 * 3.8 + 1.6;
            if y - need < 20.0 {
                let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
                layer = new_layer;
                y = new_y;
            }
            for w in wrapped {
                layer.write_text(PdfFont::Regular, 7.4, 12.0, y, &w);
                y -= 3.8;
            }
            y -= 1.2;
        }
    }

    // Section 4: Supplier Activity if party is BOTH (kept strictly separate from Customer Receivable)
    if !data.supplier_entries.is_empty() || data.opening_supplier_payable_paise != 0 {
        if y < 34.0 {
            let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
            layer = new_layer;
            y = new_y;
        }
        layer.write_text(
            PdfFont::Bold,
            9.5,
            12.0,
            y,
            &format!(
                "4. Supplier Activity (Separate AP Ledger - Payable Closing: {})",
                format_inr_plain(data.closing_supplier_payable_paise)
            ),
        );
        y -= 4.8;
        for se in &data.supplier_entries {
            let line = format!(
                "{} | {} ({}) | Amt: {} | Paid: {} | Running Payable: {} | {}",
                se.tx_date,
                se.category,
                se.transaction_type,
                format_inr_plain(se.amount_paise),
                format_inr_plain(se.paid_amount_paise),
                format_inr_plain(se.running_payable_paise),
                format_items_summary(&se.items)
            );
            for w in wrap_chars(&line, 98) {
                if y < 20.0 {
                    let (new_layer, new_y) = next_page(&mut doc, layer, &mut page_no);
                    layer = new_layer;
                    y = new_y;
                }
                layer.write_text(PdfFont::Regular, 7.4, 12.0, y, &w);
                y -= 3.8;
            }
            y -= 1.0;
        }
    }

    stamp_footer(&mut layer, page_no);
    let bytes = doc.finish(layer);
    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "aquasync_customer_history_{}_{}.pdf",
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
    let period_label = format_period_label(data.start_date.as_deref(), data.end_date.as_deref());

    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let money_fmt = Format::new().set_num_format("#,##0.00");
    let money_bold_fmt = Format::new().set_bold().set_num_format("#,##0.00");
    let qty_fmt = Format::new().set_num_format("0.000");
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");

    // ── Sheet 1: Summary & Profile ──────────────────────────────────────────
    let ws1 = wb.add_worksheet();
    ws1.set_name("Summary & Profile").map_err(xlsx_err)?;
    ws1.write_string_with_format(0, 0, "Customer Complete Business History", &bold)
        .map_err(xlsx_err)?;
    ws1.write_string(1, 0, "Business").map_err(xlsx_err)?;
    ws1.write_string(1, 1, &data.business.name).map_err(xlsx_err)?;
    ws1.write_string(2, 0, "Period").map_err(xlsx_err)?;
    ws1.write_string(2, 1, &period_label).map_err(xlsx_err)?;
    ws1.write_string(3, 0, "Generated At").map_err(xlsx_err)?;
    ws1.write_string(3, 1, &data.generated_at).map_err(xlsx_err)?;
    ws1.write_string(4, 0, "Interest Support").map_err(xlsx_err)?;
    ws1.write_string(
        4,
        1,
        "Not configured in AquaSync V1.4 schema (no interest entries)",
    )
    .map_err(xlsx_err)?;

    ws1.write_string_with_format(6, 0, "Customer Information", &bold)
        .map_err(xlsx_err)?;
    let profile_rows = [
        ("Customer ID", data.customer.id.as_str()),
        ("Customer Name", data.customer.name.as_str()),
        ("Business Name", data.customer.business_name.as_str()),
        ("Phone", data.customer.phone.as_str()),
        ("GSTIN", data.customer.gst_number.as_str()),
        ("Address", data.customer.address.as_str()),
        (
            "Party Role",
            if data.customer.party_role.trim().is_empty() {
                "CUSTOMER"
            } else {
                data.customer.party_role.as_str()
            },
        ),
    ];
    for (idx, (k, v)) in profile_rows.iter().enumerate() {
        let r = 7 + idx as u32;
        ws1.write_string_with_format(r, 0, *k, &bold).map_err(xlsx_err)?;
        ws1.write_string(r, 1, *v).map_err(xlsx_err)?;
    }

    ws1.write_string_with_format(15, 0, "Financial Summary (INR)", &bold)
        .map_err(xlsx_err)?;
    let metric_rows = [
        ("Opening Balance (INR)", data.opening_balance_paise, false),
        ("Total Sales / Product Sent (INR)", data.period_sales_paise, false),
        ("Payments Received (INR)", data.period_payments_received_paise, false),
        ("Sales Returns (INR)", data.period_sales_returns_paise, false),
        ("Product Received (INR)", data.period_product_received_paise, false),
        ("Payments Given (INR)", data.period_payments_given_paise, false),
        ("Period Total Debits (INR)", data.period_debit_total_paise, false),
        ("Period Total Credits (INR)", data.period_credit_total_paise, false),
        ("Closing Outstanding Balance (INR)", data.closing_balance_paise, true),
        (
            "All-Time Live Ledger Balance (INR)",
            data.all_time_financials.current_balance_paise,
            false,
        ),
        (
            "Pending Orders Remaining Value (Non-Posted) (INR)",
            data.pending_orders_remaining_paise,
            false,
        ),
        (
            "Pending Orders Unapplied Advance (INR)",
            data.pending_orders_unapplied_advance_paise,
            false,
        ),
    ];
    for (idx, (label, paise, is_bold)) in metric_rows.iter().enumerate() {
        let r = 16 + idx as u32;
        ws1.write_string_with_format(r, 0, *label, &bold)
            .map_err(xlsx_err)?;
        let fmt = if *is_bold { &money_bold_fmt } else { &money_fmt };
        ws1.write_number_with_format(r, 1, *paise as f64 / 100.0, fmt)
            .map_err(xlsx_err)?;
    }
    ws1.write_string_with_format(28, 0, "Posted Entries Count", &bold)
        .map_err(xlsx_err)?;
    ws1.write_number(28, 1, data.ledger_entries.len() as f64)
        .map_err(xlsx_err)?;
    ws1.write_string_with_format(29, 0, "Pending Orders Count", &bold)
        .map_err(xlsx_err)?;
    ws1.write_number(29, 1, data.pending_orders.len() as f64)
        .map_err(xlsx_err)?;
    ws1.write_string_with_format(30, 0, "Excluded Reversed Entries", &bold)
        .map_err(xlsx_err)?;
    ws1.write_number(30, 1, data.excluded_reversed_count as f64)
        .map_err(xlsx_err)?;

    // ── Sheet 2: Financial Ledger ───────────────────────────────────────────
    let ws2 = wb.add_worksheet();
    ws2.set_name("Financial Ledger").map_err(xlsx_err)?;
    let l_headers = [
        "Seq",
        "Date",
        "Category",
        "Type",
        "Doc Kind",
        "Invoice / Order Ref",
        "Payment Method",
        "Items & Particulars",
        "Amount (INR)",
        "Inline Paid (INR)",
        "Debit +Due (INR)",
        "Credit -Due (INR)",
        "Running Balance (INR)",
        "Freight (INR)",
        "Notes",
        "Transaction ID",
    ];
    for (col, h) in l_headers.iter().enumerate() {
        ws2.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }

    // Row 1: Opening Balance B/F
    ws2.write_number(1, 0, 0.0).map_err(xlsx_err)?;
    if let Some(ref sd) = data.start_date {
        write_iso_date_cell(ws2, 1, 1, sd, &date_fmt)?;
    } else {
        ws2.write_string(1, 1, "INCEPTION").map_err(xlsx_err)?;
    }
    ws2.write_string_with_format(1, 2, "OPENING", &bold)
        .map_err(xlsx_err)?;
    ws2.write_string(1, 3, "B/F").map_err(xlsx_err)?;
    ws2.write_string(1, 4, "OPENING_BALANCE").map_err(xlsx_err)?;
    ws2.write_string(1, 7, "Opening receivable balance brought forward")
        .map_err(xlsx_err)?;
    ws2.write_number_with_format(1, 12, data.opening_balance_paise as f64 / 100.0, &money_bold_fmt)
        .map_err(xlsx_err)?;

    let mut row_idx = 2u32;
    for (idx, entry) in data.ledger_entries.iter().enumerate() {
        let refs = match (&entry.invoice_number, &entry.order_no) {
            (Some(inv), Some(ord)) => format!("{} / {}", inv, ord),
            (Some(inv), None) => inv.clone(),
            (None, Some(ord)) => ord.clone(),
            (None, None) => String::new(),
        };
        let items_summary = format_items_summary(&entry.items);
        ws2.write_number(row_idx, 0, (idx + 1) as f64)
            .map_err(xlsx_err)?;
        write_iso_date_cell(ws2, row_idx, 1, &entry.tx_date, &date_fmt)?;
        ws2.write_string(row_idx, 2, &entry.category)
            .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 3, &entry.transaction_type)
            .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 4, &entry.doc_kind)
            .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 5, &refs).map_err(xlsx_err)?;
        ws2.write_string(row_idx, 6, entry.payment_method.as_deref().unwrap_or(""))
            .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 7, &items_summary)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 8, entry.amount_paise as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(
            row_idx,
            9,
            entry.paid_amount_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 10, entry.debit_paise as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(row_idx, 11, entry.credit_paise as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws2.write_number_with_format(
            row_idx,
            12,
            entry.running_balance_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws2.write_number_with_format(
            row_idx,
            13,
            entry.freight_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 14, &entry.notes)
            .map_err(xlsx_err)?;
        ws2.write_string(row_idx, 15, &entry.tx_id)
            .map_err(xlsx_err)?;
        row_idx += 1;
    }

    // Closing Balance C/F
    if let Some(ref ed) = data.end_date {
        write_iso_date_cell(ws2, row_idx, 1, ed, &date_fmt)?;
    } else {
        ws2.write_string(row_idx, 1, "CLOSING").map_err(xlsx_err)?;
    }
    ws2.write_string_with_format(row_idx, 2, "CLOSING", &bold)
        .map_err(xlsx_err)?;
    ws2.write_string(row_idx, 3, "C/F").map_err(xlsx_err)?;
    ws2.write_string(row_idx, 4, "CLOSING_BALANCE")
        .map_err(xlsx_err)?;
    ws2.write_string_with_format(row_idx, 7, "Period Totals & Closing Balance", &bold)
        .map_err(xlsx_err)?;
    ws2.write_number_with_format(
        row_idx,
        10,
        data.period_debit_total_paise as f64 / 100.0,
        &money_bold_fmt,
    )
    .map_err(xlsx_err)?;
    ws2.write_number_with_format(
        row_idx,
        11,
        data.period_credit_total_paise as f64 / 100.0,
        &money_bold_fmt,
    )
    .map_err(xlsx_err)?;
    ws2.write_number_with_format(
        row_idx,
        12,
        data.closing_balance_paise as f64 / 100.0,
        &money_bold_fmt,
    )
    .map_err(xlsx_err)?;

    // ── Sheet 3: Line Items ─────────────────────────────────────────────────
    let ws3 = wb.add_worksheet();
    ws3.set_name("Line Items").map_err(xlsx_err)?;
    let i_headers = [
        "Date",
        "Category",
        "Doc Kind",
        "Order / Invoice Ref",
        "Product / Item Name",
        "HSN Code",
        "Quantity",
        "Unit",
        "Unit Rate (INR)",
        "Discount (INR)",
        "Line Total (INR)",
        "Transaction ID",
    ];
    for (col, h) in i_headers.iter().enumerate() {
        ws3.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }
    let mut item_row = 1u32;
    for entry in &data.ledger_entries {
        let refs = match (&entry.invoice_number, &entry.order_no) {
            (Some(inv), Some(ord)) => format!("{} / {}", inv, ord),
            (Some(inv), None) => inv.clone(),
            (None, Some(ord)) => ord.clone(),
            (None, None) => String::new(),
        };
        for it in &entry.items {
            write_iso_date_cell(ws3, item_row, 0, &entry.tx_date, &date_fmt)?;
            ws3.write_string(item_row, 1, &entry.category)
                .map_err(xlsx_err)?;
            ws3.write_string(item_row, 2, &entry.doc_kind)
                .map_err(xlsx_err)?;
            ws3.write_string(item_row, 3, &refs).map_err(xlsx_err)?;
            ws3.write_string(item_row, 4, &it.name).map_err(xlsx_err)?;
            ws3.write_string(item_row, 5, &it.hsn_code)
                .map_err(xlsx_err)?;
            ws3.write_number_with_format(item_row, 6, it.qty_milli as f64 / 1000.0, &qty_fmt)
                .map_err(xlsx_err)?;
            ws3.write_string(item_row, 7, &it.unit).map_err(xlsx_err)?;
            ws3.write_number_with_format(item_row, 8, it.price_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws3.write_number_with_format(
                item_row,
                9,
                it.discount_paise as f64 / 100.0,
                &money_fmt,
            )
            .map_err(xlsx_err)?;
            ws3.write_number_with_format(
                item_row,
                10,
                it.line_total_paise as f64 / 100.0,
                &money_fmt,
            )
            .map_err(xlsx_err)?;
            ws3.write_string(item_row, 11, &entry.tx_id)
                .map_err(xlsx_err)?;
            item_row += 1;
        }
    }

    // ── Sheet 4: Orders & Pending ───────────────────────────────────────────
    let ws4 = wb.add_worksheet();
    ws4.set_name("Orders & Pending").map_err(xlsx_err)?;
    let o_headers = [
        "Accounting Group (Non-Posted vs Closed)",
        "Order No",
        "Order Date",
        "Expected Delivery",
        "Status",
        "Order Total (INR)",
        "Advance Paid (INR)",
        "Advance Method",
        "Unapplied Advance (INR)",
        "Dispatched Value (INR)",
        "Pending Remaining (INR)",
        "Items Ordered / Dispatched / Remaining",
        "Dispatch History",
        "Notes",
    ];
    for (col, h) in o_headers.iter().enumerate() {
        ws4.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }
    let mut o_row = 1u32;
    let all_orders = data
        .pending_orders
        .iter()
        .map(|o| ("PENDING_NON_POSTED", o))
        .chain(
            data.completed_orders
                .iter()
                .map(|o| ("COMPLETED_OR_CANCELLED", o)),
        );
    for (group, os) in all_orders {
        let items_txt = os
            .order
            .items
            .iter()
            .map(|it| {
                format!(
                    "{}: ord {:.2}, disp {:.2}, rem {:.2} @ {}",
                    it.name,
                    it.ordered_qty_milli as f64 / 1000.0,
                    it.dispatched_qty_milli as f64 / 1000.0,
                    it.remaining_qty_milli as f64 / 1000.0,
                    format_inr_plain(it.agreed_price_paise)
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        let dispatches_txt = {
            let base = os
                .order
                .dispatches
                .iter()
                .map(|d| {
                    format!(
                        "{} ({}, sale_tx={})",
                        d.dispatch_date,
                        d.delivery_status,
                        d.sale_transaction_id.as_deref().unwrap_or("-")
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            if os.applied_advance_paise > 0 {
                format!("{} [Applied Adv: {}]", base, format_inr_plain(os.applied_advance_paise))
            } else {
                base
            }
        };

        ws4.write_string(o_row, 0, group).map_err(xlsx_err)?;
        ws4.write_string(o_row, 1, &os.order.order_no)
            .map_err(xlsx_err)?;
        write_iso_date_cell(ws4, o_row, 2, &os.order.order_date, &date_fmt)?;
        if os.order.expected_delivery_date.trim().is_empty() {
            ws4.write_string(o_row, 3, "").map_err(xlsx_err)?;
        } else {
            write_iso_date_cell(ws4, o_row, 3, &os.order.expected_delivery_date, &date_fmt)?;
        }
        ws4.write_string(o_row, 4, &os.order.status)
            .map_err(xlsx_err)?;
        ws4.write_number_with_format(
            o_row,
            5,
            os.order.total_amount_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws4.write_number_with_format(
            o_row,
            6,
            os.order.advance_paid_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws4.write_string(
            o_row,
            7,
            os.order.advance_payment_method.as_deref().unwrap_or(""),
        )
        .map_err(xlsx_err)?;
        ws4.write_number_with_format(
            o_row,
            8,
            os.unapplied_advance_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws4.write_number_with_format(
            o_row,
            9,
            os.order.dispatched_amount_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws4.write_number_with_format(
            o_row,
            10,
            os.remaining_value_paise as f64 / 100.0,
            &money_fmt,
        )
        .map_err(xlsx_err)?;
        ws4.write_string(o_row, 11, &items_txt).map_err(xlsx_err)?;
        ws4.write_string(o_row, 12, &dispatches_txt)
            .map_err(xlsx_err)?;
        ws4.write_string(o_row, 13, &os.order.notes)
            .map_err(xlsx_err)?;
        o_row += 1;
    }

    // ── Sheet 5: Supplier Activity (only if present on dual-role party) ──────
    if !data.supplier_entries.is_empty() || data.opening_supplier_payable_paise != 0 {
        let ws5 = wb.add_worksheet();
        ws5.set_name("Supplier Activity").map_err(xlsx_err)?;
        let s_headers = [
            "Date",
            "Category",
            "Type",
            "Doc Kind",
            "Payment Method",
            "Items",
            "Amount (INR)",
            "Paid (INR)",
            "Debit AP (INR)",
            "Credit AP (INR)",
            "Running Payable (INR)",
            "Notes",
            "Transaction ID",
        ];
        for (col, h) in s_headers.iter().enumerate() {
            ws5.write_string_with_format(0, col as u16, *h, &bold)
                .map_err(xlsx_err)?;
        }
        let mut sr = 1u32;
        for se in &data.supplier_entries {
            write_iso_date_cell(ws5, sr, 0, &se.tx_date, &date_fmt)?;
            ws5.write_string(sr, 1, &se.category).map_err(xlsx_err)?;
            ws5.write_string(sr, 2, &se.transaction_type)
                .map_err(xlsx_err)?;
            ws5.write_string(sr, 3, &se.doc_kind).map_err(xlsx_err)?;
            ws5.write_string(sr, 4, se.payment_method.as_deref().unwrap_or(""))
                .map_err(xlsx_err)?;
            ws5.write_string(sr, 5, &format_items_summary(&se.items))
                .map_err(xlsx_err)?;
            ws5.write_number_with_format(sr, 6, se.amount_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws5.write_number_with_format(sr, 7, se.paid_amount_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws5.write_number_with_format(sr, 8, se.debit_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws5.write_number_with_format(sr, 9, se.credit_paise as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws5.write_number_with_format(
                sr,
                10,
                se.running_payable_paise as f64 / 100.0,
                &money_fmt,
            )
            .map_err(xlsx_err)?;
            ws5.write_string(sr, 11, &se.notes).map_err(xlsx_err)?;
            ws5.write_string(sr, 12, &se.tx_id).map_err(xlsx_err)?;
            sr += 1;
        }
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    let slug = sanitize_filename_slug(&data.customer.name);
    let filename = format!(
        "aquasync_customer_history_{}_{}.xlsx",
        slug,
        Utc::now().format("%Y%m%d")
    );
    Ok(to_export_result(
        filename,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}
