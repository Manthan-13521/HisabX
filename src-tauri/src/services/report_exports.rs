//! Standardized read-only PDF (`pdf-writer`) and Excel (`rust_xlsxwriter`) report exporters
//! across all AquaSync Business Desktop ERP modules.
//!
//! Every exporter executes strictly read-only queries against authoritative backend services and
//! tables, preserves fixed-point integer arithmetic (`paise` / `milli`) prior to final cell/text
//! formatting, supports complete un-paginated datasets, and stamps consistent headers/footers.

use crate::error::{AppError, AppResult};
use crate::models::{
    AccountingExportInput, CustomerListFilter, CustomerRecord, ExportResult,
    InventoryExportFilter, InventoryItemRecord, InventoryMovementExportFilter, OrdersExportFilter,
    ReturnsExportFilter, SupplierHistoryExportFilter, TransactionFilter,
};
use crate::services::accounting::{
    self, DayBookFilter, JournalEntryView,
};
use crate::services::analytics;
use crate::services::business::get_business_profile;
use crate::services::customers::{build_party_where_clause, get_customer_detail};
use crate::services::inventory::get_inventory_page;
use crate::services::ledger::{build_transaction_where_clause, list_payments_with_summary};
use crate::services::orders::{get_order_detail, OrderRecord};
use crate::services::pdf::{PdfDoc, PdfFont, PdfLayer};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use base64::Engine as _;
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet, XlsxError};

// ═══════════════════════════════════════════════════════════════════════════
// SHARED FORMATTING & GENERIC PDF / XLSX LAYOUT ENGINE
// ═══════════════════════════════════════════════════════════════════════════

fn xlsx_err(e: XlsxError) -> AppError {
    AppError::Internal(format!("Excel export error: {e}"))
}

fn to_export_result(filename: String, mime_type: &str, bytes: Vec<u8>) -> ExportResult {
    ExportResult {
        filename,
        mime_type: mime_type.to_string(),
        size_bytes: bytes.len(),
        data_b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
    }
}

fn sanitize_slug(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    let mut prev_us = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
            prev_us = false;
        } else if !prev_us && !s.is_empty() {
            s.push('_');
            prev_us = true;
        }
    }
    let t = s.trim_matches('_');
    if t.is_empty() {
        "report".to_string()
    } else {
        t.chars().take(36).collect()
    }
}

fn format_inr_plain(paise: i64) -> String {
    let sign = if paise < 0 { "-" } else { "" };
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let dec = abs % 100;
    format!("{sign}Rs. {}.{dec:02}", format_indian_u64(rupees))
}

fn format_num_inr(paise: i64) -> String {
    let sign = if paise < 0 { "-" } else { "" };
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let dec = abs % 100;
    format!("{sign}{}.{dec:02}", format_indian_u64(rupees))
}

fn format_indian_u64(n: u64) -> String {
    let s = n.to_string();
    if s.len() <= 3 {
        return s;
    }
    let last3 = &s[s.len() - 3..];
    let mut rest = &s[..s.len() - 3];
    let mut groups: Vec<&str> = Vec::new();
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
}

fn format_qty(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{:02}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:03}")
    }
}

fn format_period_label(start: Option<&str>, end: Option<&str>) -> String {
    let s = start.map(str::trim).filter(|v| !v.is_empty());
    let e = end.map(str::trim).filter(|v| !v.is_empty());
    match (s, e) {
        (Some(a), Some(b)) => format!("{a} to {b}"),
        (Some(a), None) => format!("From {a}"),
        (None, Some(b)) => format!("Up to {b}"),
        (None, None) => "Complete Lifetime / All Dates".to_string(),
    }
}

fn validate_optional_date_range(
    start: Option<&str>,
    end: Option<&str>,
) -> AppResult<(Option<String>, Option<String>, Option<i64>, Option<i64>)> {
    let s = start
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    let e = end
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    if let (Some(a), Some(b)) = (&s, &e) {
        if a.as_str() > b.as_str() {
            return Err(AppError::Validation(
                "Start date cannot be after end date".into(),
            ));
        }
    }
    let s_ms = match &s {
        Some(v) => Some(ist_start_of_day_epoch_ms(v)?),
        None => None,
    };
    let e_ms = match &e {
        Some(v) => Some(ist_end_exclusive_epoch_ms(v)?),
        None => None,
    };
    Ok((s, e, s_ms, e_ms))
}

fn wrap_chars(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(8);
    let clean = text.trim();
    if clean.is_empty() {
        return vec!["-".to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut cur_len = 0usize;
    for word in clean.split_whitespace() {
        let wlen = word.chars().count();
        if wlen > limit {
            if !current.is_empty() {
                lines.push(current);
                current = String::new();
                cur_len = 0;
            }
            let mut chunk = String::new();
            let mut clen = 0usize;
            for ch in word.chars() {
                chunk.push(ch);
                clen += 1;
                if clen >= limit {
                    lines.push(chunk);
                    chunk = String::new();
                    clen = 0;
                }
            }
            if !chunk.is_empty() {
                current = chunk;
                cur_len = clen;
            }
        } else if cur_len == 0 {
            current.push_str(word);
            cur_len = wlen;
        } else if cur_len + 1 + wlen <= limit {
            current.push(' ');
            current.push_str(word);
            cur_len += 1 + wlen;
        } else {
            lines.push(current);
            current = word.to_string();
            cur_len = wlen;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push("-".to_string());
    }
    lines
}

#[derive(Clone)]
struct PdfCol {
    header: &'static str,
    x_mm: f32,
    max_chars: usize,
    bold: bool,
}

struct PdfSection {
    heading: String,
    cols: Vec<PdfCol>,
    rows: Vec<Vec<String>>,
    totals: Option<Vec<String>>,
    empty_note: &'static str,
}

struct PdfReportSpec {
    filename: String,
    biz_name: String,
    biz_gst: String,
    title: String,
    period_label: String,
    generated_at: String,
    summary_lines: Vec<String>,
    sections: Vec<PdfSection>,
}

fn render_pdf_report(spec: PdfReportSpec) -> ExportResult {
    let mut doc = PdfDoc::new(spec.title.clone());
    let mut layer = PdfLayer::new();
    let mut page_no = 1usize;

    let stamp_footer = |layer: &mut PdfLayer, page: usize| {
        layer.draw_line(12.0, 14.5, 198.0, 14.5);
        layer.write_text(
            PdfFont::Regular,
            7.4,
            12.0,
            10.5,
            &format!(
                "Page {} | {} | {} | Generated {} | Read-only export",
                page, spec.title, spec.period_label, spec.generated_at
            ),
        );
    };

    let next_page = |doc: &mut PdfDoc, mut cur: PdfLayer, page: &mut usize| -> (PdfLayer, f32) {
        stamp_footer(&mut cur, *page);
        *page += 1;
        let mut fresh = doc.finish_page_and_next(cur);
        fresh.write_text(
            PdfFont::Bold,
            9.0,
            12.0,
            283.0,
            &format!("{} - {} ({})", spec.biz_name, spec.title, spec.period_label),
        );
        fresh.draw_line(12.0, 280.0, 198.0, 280.0);
        (fresh, 274.0)
    };

    let draw_table_hdr = |layer: &mut PdfLayer, cols: &[PdfCol], y: &mut f32| {
        for c in cols {
            layer.write_text(PdfFont::Bold, 7.4, c.x_mm, *y, c.header);
        }
        layer.draw_line(12.0, *y - 2.0, 198.0, *y - 2.0);
        *y -= 5.4;
    };

    // Title block
    layer.write_text(PdfFont::Bold, 14.5, 12.0, 283.0, &spec.biz_name);
    layer.write_text(PdfFont::Bold, 10.5, 12.0, 277.0, &spec.title);
    layer.write_text(
        PdfFont::Regular,
        7.9,
        12.0,
        272.0,
        &format!(
            "Period / Filter: {} | Generated: {} | Biz GSTIN: {}",
            spec.period_label,
            spec.generated_at,
            if spec.biz_gst.trim().is_empty() {
                "N/A"
            } else {
                spec.biz_gst.trim()
            }
        ),
    );
    layer.draw_line(12.0, 269.0, 198.0, 269.0);

    let mut y = 263.5f32;
    if !spec.summary_lines.is_empty() {
        for sline in &spec.summary_lines {
            for wrapped in wrap_chars(sline, 112) {
                if y < 22.0 {
                    let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                    layer = nl;
                    y = ny;
                }
                layer.write_text(PdfFont::Regular, 8.0, 12.0, y, &wrapped);
                y -= 4.2;
            }
        }
        layer.draw_line(12.0, y + 1.0, 198.0, y + 1.0);
        y -= 4.0;
    }

    for section in &spec.sections {
        if y < 34.0 {
            let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
            layer = nl;
            y = ny;
        }
        layer.write_text(PdfFont::Bold, 9.2, 12.0, y, &section.heading);
        y -= 5.0;

        if section.rows.is_empty() {
            layer.write_text(PdfFont::Regular, 8.0, 12.0, y, section.empty_note);
            y -= 6.0;
            continue;
        }

        draw_table_hdr(&mut layer, &section.cols, &mut y);

        for row in &section.rows {
            let mut wrapped_cols: Vec<Vec<String>> = Vec::with_capacity(section.cols.len());
            let mut max_lines = 1usize;
            for (i, col) in section.cols.iter().enumerate() {
                let raw = row.get(i).map(String::as_str).unwrap_or("-");
                let w = wrap_chars(raw, col.max_chars);
                if w.len() > max_lines {
                    max_lines = w.len();
                }
                wrapped_cols.push(w);
            }
            let row_h = (max_lines as f32) * 3.7 + 1.6;
            if y - row_h < 18.5 {
                let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                layer = nl;
                y = ny;
                layer.write_text(
                    PdfFont::Bold,
                    8.4,
                    12.0,
                    y,
                    &format!("{} (continued)", section.heading),
                );
                y -= 4.6;
                draw_table_hdr(&mut layer, &section.cols, &mut y);
            }

            for li in 0..max_lines {
                let line_y = y - (li as f32) * 3.7;
                for (ci, col) in section.cols.iter().enumerate() {
                    if let Some(txt) = wrapped_cols[ci].get(li) {
                        let font = if col.bold && li == 0 {
                            PdfFont::Bold
                        } else {
                            PdfFont::Regular
                        };
                        layer.write_text(font, 7.2, col.x_mm, line_y, txt);
                    }
                }
            }
            y -= row_h;
        }

        if let Some(totals) = &section.totals {
            if y < 24.0 {
                let (nl, ny) = next_page(&mut doc, layer, &mut page_no);
                layer = nl;
                y = ny;
            }
            layer.draw_line(12.0, y + 1.2, 198.0, y + 1.2);
            y -= 3.2;
            for (ci, col) in section.cols.iter().enumerate() {
                if let Some(val) = totals.get(ci) {
                    if !val.is_empty() {
                        layer.write_text(PdfFont::Bold, 7.5, col.x_mm, y, val);
                    }
                }
            }
            y -= 6.0;
        }
        y -= 2.0;
    }

    stamp_footer(&mut layer, page_no);
    let bytes = doc.finish(layer);
    to_export_result(spec.filename, "application/pdf", bytes)
}

#[derive(Clone)]
enum XlsxCell {
    Text(String),
    InrPaise(i64),
    QtyMilli(i64),
    Float(f64),
    Int(i64),
    Date(String),
}

struct XlsxSheetSpec {
    name: String,
    title: String,
    subtitle: String,
    widths: Vec<f64>,
    headers: Vec<&'static str>,
    rows: Vec<Vec<XlsxCell>>,
    totals: Option<Vec<XlsxCell>>,
    empty_note: &'static str,
}

fn write_iso_date_cell(
    ws: &mut Worksheet,
    row: u32,
    col: u16,
    date_str: &str,
    date_fmt: &Format,
) -> AppResult<()> {
    let trimmed = date_str.trim();
    let date_part = if trimmed.len() >= 10 {
        &trimmed[..10]
    } else {
        trimmed
    };
    let parts: Vec<&str> = date_part.split('-').collect();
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
    ws.write_string(row, col, trimmed).map_err(xlsx_err)?;
    Ok(())
}

fn write_xlsx_cell(
    ws: &mut Worksheet,
    row: u32,
    col: u16,
    cell: &XlsxCell,
    inr_fmt: &Format,
    qty_fmt: &Format,
    int_fmt: &Format,
    date_fmt: &Format,
    text_fmt: Option<&Format>,
) -> AppResult<()> {
    match cell {
        XlsxCell::Text(s) => {
            if let Some(fmt) = text_fmt {
                ws.write_string_with_format(row, col, s, fmt)
                    .map_err(xlsx_err)?;
            } else {
                ws.write_string(row, col, s).map_err(xlsx_err)?;
            }
        }
        XlsxCell::InrPaise(p) => {
            ws.write_number_with_format(row, col, *p as f64 / 100.0, inr_fmt)
                .map_err(xlsx_err)?;
        }
        XlsxCell::QtyMilli(q) => {
            ws.write_number_with_format(row, col, *q as f64 / 1000.0, qty_fmt)
                .map_err(xlsx_err)?;
        }
        XlsxCell::Float(f) => {
            ws.write_number_with_format(row, col, *f, inr_fmt)
                .map_err(xlsx_err)?;
        }
        XlsxCell::Int(n) => {
            ws.write_number_with_format(row, col, *n as f64, int_fmt)
                .map_err(xlsx_err)?;
        }
        XlsxCell::Date(d) => write_iso_date_cell(ws, row, col, d, date_fmt)?,
    }
    Ok(())
}

fn render_xlsx_report(filename: String, sheets: Vec<XlsxSheetSpec>) -> AppResult<ExportResult> {
    let mut wb = Workbook::new();
    let title_fmt = Format::new().set_bold().set_font_size(13);
    let sub_fmt = Format::new().set_font_size(10);
    let hdr_fmt = Format::new().set_bold().set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    let bold_fmt = Format::new().set_bold();
    let inr_fmt = Format::new().set_num_format("#,##0.00");
    let inr_bold = Format::new().set_bold().set_num_format("#,##0.00");
    let qty_fmt = Format::new().set_num_format("0.###");
    let qty_bold = Format::new().set_bold().set_num_format("0.###");
    let int_fmt = Format::new().set_num_format("#,##0");
    let int_bold = Format::new().set_bold().set_num_format("#,##0");
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");

    for sheet in sheets {
        let ws = wb.add_worksheet();
        let clean_name: String = sheet
            .name
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
            .take(31)
            .collect();
        ws.set_name(if clean_name.is_empty() {
            "Report"
        } else {
            &clean_name
        })
        .map_err(xlsx_err)?;

        for (ci, w) in sheet.widths.iter().enumerate() {
            ws.set_column_width(ci as u16, *w).map_err(xlsx_err)?;
        }

        ws.write_string_with_format(0, 0, &sheet.title, &title_fmt)
            .map_err(xlsx_err)?;
        ws.write_string_with_format(1, 0, &sheet.subtitle, &sub_fmt)
            .map_err(xlsx_err)?;

        for (ci, h) in sheet.headers.iter().enumerate() {
            ws.write_string_with_format(3, ci as u16, *h, &hdr_fmt)
                .map_err(xlsx_err)?;
        }

        let mut row_idx = 4u32;
        if sheet.rows.is_empty() {
            ws.write_string(row_idx, 0, sheet.empty_note)
                .map_err(xlsx_err)?;
        } else {
            for r in &sheet.rows {
                for (ci, cell) in r.iter().enumerate() {
                    write_xlsx_cell(
                        ws, row_idx, ci as u16, cell, &inr_fmt, &qty_fmt, &int_fmt, &date_fmt, None,
                    )?;
                }
                row_idx += 1;
            }
            if let Some(totals) = &sheet.totals {
                for (ci, cell) in totals.iter().enumerate() {
                    write_xlsx_cell(
                        ws,
                        row_idx,
                        ci as u16,
                        cell,
                        &inr_bold,
                        &qty_bold,
                        &int_bold,
                        &date_fmt,
                        Some(&bold_fmt),
                    )?;
                }
            }
        }
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        filename,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}

fn load_tx_items_summary(conn: &Connection, tx_id: &str) -> AppResult<String> {
    let mut stmt = conn.prepare_cached(
        "SELECT ti.name, ti.qty_milli, COALESCE(ii.unit, ''), ti.price_paise, ti.discount_paise
         FROM transaction_items ti
         LEFT JOIN inventory_items ii ON ii.id = ti.item_id
         WHERE ti.transaction_id = ?1
         ORDER BY ti.line_order ASC, ti.id ASC",
    )?;
    let parts = stmt
        .query_map([tx_id], |r| {
            let name: String = r.get(0)?;
            let qty: i64 = r.get(1)?;
            let unit: String = r.get(2)?;
            let price: i64 = r.get(3)?;
            let disc: i64 = r.get(4)?;
            let u = if unit.trim().is_empty() {
                "units".to_string()
            } else {
                unit
            };
            let mut s = format!("{} ({} {} @ {})", name, format_qty(qty), u, format_num_inr(price));
            if disc > 0 {
                s.push_str(&format!(" -disc {}", format_num_inr(disc)));
            }
            Ok(s)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(parts.join("; "))
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. SUPPLIERS SUMMARY & COMPLETE INDIVIDUAL SUPPLIER STATEMENT
// ═══════════════════════════════════════════════════════════════════════════

fn fetch_suppliers(conn: &Connection, filter: &CustomerListFilter) -> AppResult<Vec<CustomerRecord>> {
    let (where_sql, bind_vals) = build_party_where_clause(filter, Some("SUPPLIER"))?;
    let sql = format!(
        "SELECT id, name, phone, business_name, gst_number, address,
                total_purchase_paise, total_paid_paise, current_due_paise, created_at, updated_at,
                party_role, supplier_total_purchase_paise, supplier_total_paid_paise, supplier_payable_paise
         FROM customers {where_sql}
         ORDER BY name_lower ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let list = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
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
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
                party_role: r.get(11)?,
                supplier_total_purchase_paise: r.get(12)?,
                supplier_total_paid_paise: r.get(13)?,
                supplier_payable_paise: r.get(14)?,
                last_sale: None,
                last_payment: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list)
}

pub fn export_suppliers_pdf(conn: &Connection, filter: &CustomerListFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let list = fetch_suppliers(conn, filter)?;
    let mut sum_bought = 0i64;
    let mut sum_paid = 0i64;
    let mut sum_payable = 0i64;
    let mut rows = Vec::with_capacity(list.len());
    for s in &list {
        let bought = s.supplier_total_purchase_paise;
        let paid = s.supplier_total_paid_paise;
        let payable = s.supplier_payable_paise;
        sum_bought += bought;
        sum_paid += paid;
        sum_payable += payable;
        rows.push(vec![
            s.name.clone(),
            if s.party_role.is_empty() { "SUPPLIER".into() } else { s.party_role.clone() },
            if s.phone.is_empty() { "-".into() } else { s.phone.clone() },
            if s.business_name.is_empty() { "-".into() } else { s.business_name.clone() },
            format_num_inr(bought),
            format_num_inr(paid),
            format_num_inr(payable),
        ]);
    }
    let gen = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_suppliers_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "SUPPLIER & VENDOR SUMMARY REPORT".into(),
        period_label: period,
        generated_at: gen,
        summary_lines: vec![format!(
            "Suppliers Count: {} | Total Bought: {} | Total Paid: {} | Total Balance To Pay: {}",
            list.len(),
            format_inr_plain(sum_bought),
            format_inr_plain(sum_paid),
            format_inr_plain(sum_payable)
        )],
        sections: vec![PdfSection {
            heading: format!("Suppliers ({} parties)", list.len()),
            cols: vec![
                PdfCol { header: "Supplier", x_mm: 12.0, max_chars: 21, bold: true },
                PdfCol { header: "Role", x_mm: 52.0, max_chars: 9, bold: false },
                PdfCol { header: "Phone", x_mm: 70.0, max_chars: 13, bold: false },
                PdfCol { header: "Company / Business", x_mm: 94.0, max_chars: 18, bold: false },
                PdfCol { header: "Bought (Rs.)", x_mm: 128.0, max_chars: 14, bold: false },
                PdfCol { header: "Paid (Rs.)", x_mm: 152.0, max_chars: 14, bold: false },
                PdfCol { header: "Payable (Rs.)", x_mm: 175.0, max_chars: 14, bold: true },
            ],
            rows,
            totals: Some(vec![
                "TOTAL".into(),
                "".into(),
                "".into(),
                "".into(),
                format_num_inr(sum_bought),
                format_num_inr(sum_paid),
                format_num_inr(sum_payable),
            ]),
            empty_note: "No suppliers matched the selected filters.",
        }],
    }))
}

pub fn export_suppliers_xlsx(conn: &Connection, filter: &CustomerListFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let list = fetch_suppliers(conn, filter)?;
    let mut sum_bought = 0i64;
    let mut sum_paid = 0i64;
    let mut sum_payable = 0i64;
    let mut rows = Vec::with_capacity(list.len());
    for s in &list {
        let bought = s.supplier_total_purchase_paise;
        let paid = s.supplier_total_paid_paise;
        let payable = s.supplier_payable_paise;
        sum_bought += bought;
        sum_paid += paid;
        sum_payable += payable;
        rows.push(vec![
            XlsxCell::Text(s.name.clone()),
            XlsxCell::Text(if s.party_role.is_empty() { "SUPPLIER".into() } else { s.party_role.clone() }),
            XlsxCell::Text(s.phone.clone()),
            XlsxCell::Text(s.business_name.clone()),
            XlsxCell::Text(s.gst_number.clone()),
            XlsxCell::Text(s.address.clone()),
            XlsxCell::InrPaise(bought),
            XlsxCell::InrPaise(paid),
            XlsxCell::InrPaise(payable),
            XlsxCell::Date(s.created_at.clone()),
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_suppliers_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Suppliers".into(),
            title: format!("{} — Supplier & Vendor Summary", biz.name),
            subtitle: format!("Period: {} | Generated: {}", period, Utc::now().format("%Y-%m-%d %H:%M UTC")),
            widths: vec![26.0, 12.0, 15.0, 24.0, 18.0, 26.0, 16.0, 16.0, 16.0, 13.0],
            headers: vec![
                "Supplier Name", "Role", "Phone", "Business Name", "GSTIN", "Address",
                "Total Bought (INR)", "Total Paid (INR)", "Balance To Pay (INR)", "Created At",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(sum_bought),
                XlsxCell::InrPaise(sum_paid),
                XlsxCell::InrPaise(sum_payable),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No suppliers matched the selected filters.",
        }],
    )
}

fn payable_effect(category: &str, tx_type: &str, amount: i64, paid: i64) -> (i64, i64, i64) {
    match (category, tx_type) {
        ("PURCHASE", "purchase_in") => (amount, paid, amount - paid),
        ("PURCHASE", "purchase_out") => (0, amount, -amount),
        ("PURCHASE_RETURN", "return_out") => (0, amount, -amount),
        _ => (0, 0, 0),
    }
}

struct SupplierStmtData {
    biz_name: String,
    biz_gst: String,
    supplier: CustomerRecord,
    live_payable_paise: i64,
    start_date: Option<String>,
    end_date: Option<String>,
    generated_at: String,
    opening_payable_paise: i64,
    closing_payable_paise: i64,
    period_purchases_paise: i64,
    period_paid_paise: i64,
    period_returns_paise: i64,
    excluded_reversed_count: i64,
    entries: Vec<SupplierStmtRow>,
}

struct SupplierStmtRow {
    tx_date: String,
    kind_label: String,
    method: String,
    particulars: String,
    bill_paise: i64,
    paid_or_ret_paise: i64,
    running_payable_paise: i64,
}

fn build_supplier_statement(
    conn: &Connection,
    filter: &SupplierHistoryExportFilter,
) -> AppResult<SupplierStmtData> {
    let sid = filter.supplier_id.trim();
    if sid.is_empty() {
        return Err(AppError::Validation("Supplier ID is required".into()));
    }
    let detail = get_customer_detail(conn, sid)?;
    let biz = get_business_profile(conn)?;
    let (start_date, end_date, start_ms, end_ms) =
        validate_optional_date_range(filter.start_date.as_deref(), filter.end_date.as_deref())?;

    let mut opening_payable = 0i64;
    if let Some(sms) = start_ms {
        let mut pre_stmt = conn.prepare(
            "SELECT category, transaction_type, amount_paise, paid_amount_paise
             FROM transactions
             WHERE customer_id = ?1
               AND is_reversed = 0 AND doc_kind != 'REVERSAL'
               AND category IN ('PURCHASE', 'PURCHASE_RETURN')
               AND tx_date_epoch_ms < ?2",
        )?;
        let rows = pre_stmt.query_map(params![sid, sms], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for r in rows {
            let (cat, tt, amt, paid) = r?;
            let (_, _, delta) = payable_effect(&cat, &tt, amt, paid);
            opening_payable = opening_payable
                .checked_add(delta)
                .ok_or_else(|| AppError::Internal("Supplier opening payable overflow".into()))?;
        }
    }

    let mut clauses = vec![
        "t.customer_id = ?1".to_string(),
        "t.is_reversed = 0".to_string(),
        "t.doc_kind != 'REVERSAL'".to_string(),
        "t.category IN ('PURCHASE', 'PURCHASE_RETURN')".to_string(),
    ];
    let mut bind_vals: Vec<SqlValue> = vec![SqlValue::Text(sid.to_string())];
    if let Some(sms) = start_ms {
        bind_vals.push(SqlValue::Integer(sms));
        clauses.push(format!("t.tx_date_epoch_ms >= ?{}", bind_vals.len()));
    }
    if let Some(ems) = end_ms {
        bind_vals.push(SqlValue::Integer(ems));
        clauses.push(format!("t.tx_date_epoch_ms < ?{}", bind_vals.len()));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let rev_sql = format!(
        "SELECT COUNT(*) FROM transactions t
         WHERE t.customer_id = ?1
           AND t.category IN ('PURCHASE', 'PURCHASE_RETURN')
           AND (t.is_reversed = 1 OR t.doc_kind = 'REVERSAL'){}{}",
        if start_ms.is_some() { " AND t.tx_date_epoch_ms >= ?2" } else { "" },
        match (start_ms, end_ms) {
            (Some(_), Some(_)) => " AND t.tx_date_epoch_ms < ?3",
            (None, Some(_)) => " AND t.tx_date_epoch_ms < ?2",
            _ => "",
        }
    );
    let excluded_reversed_count: i64 =
        conn.query_row(&rev_sql, rusqlite::params_from_iter(bind_vals.iter()), |r| r.get(0))?;

    let sql = format!(
        "SELECT t.id, t.tx_date, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.paid_amount_paise, t.inward_freight_paise,
                t.discount_paise, t.payment_method, t.notes
         FROM transactions t
         {where_sql}
         ORDER BY t.tx_date_epoch_ms ASC, t.created_at ASC, t.id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let raw_rows = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut running = opening_payable;
    let mut period_purchases = 0i64;
    let mut period_paid = 0i64;
    let mut period_returns = 0i64;
    let mut entries = Vec::with_capacity(raw_rows.len());

    for (tx_id, tx_date, cat, tt, _doc, amt, paid, freight, disc, method, notes) in raw_rows {
        let (bill_p, paid_ret_p, delta) = payable_effect(&cat, &tt, amt, paid);
        running = running
            .checked_add(delta)
            .ok_or_else(|| AppError::Internal("Supplier running payable overflow".into()))?;
        match (cat.as_str(), tt.as_str()) {
            ("PURCHASE", "purchase_in") => {
                period_purchases += amt;
                period_paid += paid;
            }
            ("PURCHASE", "purchase_out") => period_paid += amt,
            ("PURCHASE_RETURN", "return_out") => period_returns += amt,
            _ => {}
        }
        let items_txt = load_tx_items_summary(conn, &tx_id)?;
        let kind_label = match (cat.as_str(), tt.as_str()) {
            ("PURCHASE", "purchase_in") => "PURCHASE BILL".to_string(),
            ("PURCHASE", "purchase_out") => "SUPPLIER PAY".to_string(),
            ("PURCHASE_RETURN", "return_out") => "PURCHASE RET".to_string(),
            _ => cat.clone(),
        };
        let mut p_parts = Vec::new();
        if !items_txt.is_empty() {
            p_parts.push(items_txt);
        }
        if freight > 0 {
            p_parts.push(format!("Freight: {}", format_inr_plain(freight)));
        }
        if disc > 0 {
            p_parts.push(format!("Disc: {}", format_inr_plain(disc)));
        }
        if cat == "PURCHASE" && tt == "purchase_in" && paid > 0 {
            p_parts.push(format!("Paid Inline: {}", format_inr_plain(paid)));
        }
        if !notes.trim().is_empty() {
            p_parts.push(format!("Note: {}", notes.trim()));
        }
        if p_parts.is_empty() {
            p_parts.push("-".to_string());
        }
        entries.push(SupplierStmtRow {
            tx_date,
            kind_label,
            method: method.unwrap_or_else(|| "-".into()).to_ascii_uppercase(),
            particulars: p_parts.join(" | "),
            bill_paise: bill_p,
            paid_or_ret_paise: paid_ret_p,
            running_payable_paise: running,
        });
    }

    Ok(SupplierStmtData {
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        supplier: detail.customer,
        live_payable_paise: detail.financials.supplier_payable_paise,
        start_date,
        end_date,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        opening_payable_paise: opening_payable,
        closing_payable_paise: running,
        period_purchases_paise: period_purchases,
        period_paid_paise: period_paid,
        period_returns_paise: period_returns,
        excluded_reversed_count,
        entries,
    })
}

pub fn export_supplier_history_pdf(
    conn: &Connection,
    filter: &SupplierHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_supplier_statement(conn, filter)?;
    let period = format_period_label(data.start_date.as_deref(), data.end_date.as_deref());
    let mut rows = vec![vec![
        "OPENING".into(),
        "OPENING B/F".into(),
        "Opening payable balance brought forward".into(),
        "-".into(),
        "-".into(),
        format_num_inr(data.opening_payable_paise),
    ]];
    for e in &data.entries {
        rows.push(vec![
            e.tx_date.clone(),
            format!("{} ({})", e.kind_label, e.method),
            e.particulars.clone(),
            if e.bill_paise > 0 { format_num_inr(e.bill_paise) } else { "-".into() },
            if e.paid_or_ret_paise > 0 { format_num_inr(e.paid_or_ret_paise) } else { "-".into() },
            format_num_inr(e.running_payable_paise),
        ]);
    }
    let slug = sanitize_slug(&data.supplier.name);
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_supplier_history_{}_{}.pdf", slug, Utc::now().format("%Y%m%d")),
        biz_name: data.biz_name,
        biz_gst: data.biz_gst,
        title: format!("SUPPLIER COMPLETE STATEMENT — {}", data.supplier.name),
        period_label: period,
        generated_at: data.generated_at,
        summary_lines: vec![
            format!(
                "Supplier: {} ({}) | Phone: {} | GSTIN: {} | Reversed Excluded: {}",
                data.supplier.name,
                if data.supplier.party_role.is_empty() { "SUPPLIER" } else { data.supplier.party_role.as_str() },
                if data.supplier.phone.is_empty() { "-" } else { &data.supplier.phone },
                if data.supplier.gst_number.is_empty() { "-" } else { &data.supplier.gst_number },
                data.excluded_reversed_count
            ),
            format!(
                "Opening Payable: {} | Purchases: {} | Payments Made: {} | Purchase Returns: {} | Closing Payable: {} (Live Ledger: {})",
                format_inr_plain(data.opening_payable_paise),
                format_inr_plain(data.period_purchases_paise),
                format_inr_plain(data.period_paid_paise),
                format_inr_plain(data.period_returns_paise),
                format_inr_plain(data.closing_payable_paise),
                format_inr_plain(data.live_payable_paise),
            ),
        ],
        sections: vec![PdfSection {
            heading: format!("Chronological Supplier Payable Ledger ({} entries)", data.entries.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Type / Method", x_mm: 30.0, max_chars: 16, bold: false },
                PdfCol { header: "Particulars / Items / Notes", x_mm: 60.0, max_chars: 40, bold: false },
                PdfCol { header: "Bill (+)", x_mm: 130.0, max_chars: 13, bold: false },
                PdfCol { header: "Paid/Ret (-)", x_mm: 152.0, max_chars: 13, bold: false },
                PdfCol { header: "Payable Bal", x_mm: 175.0, max_chars: 14, bold: true },
            ],
            rows,
            totals: Some(vec![
                "CLOSING".into(),
                "".into(),
                "Closing supplier payable balance".into(),
                format_num_inr(data.period_purchases_paise),
                format_num_inr(data.period_paid_paise + data.period_returns_paise),
                format_num_inr(data.closing_payable_paise),
            ]),
            empty_note: "No supplier entries in period.",
        }],
    }))
}

pub fn export_supplier_history_xlsx(
    conn: &Connection,
    filter: &SupplierHistoryExportFilter,
) -> AppResult<ExportResult> {
    let data = build_supplier_statement(conn, filter)?;
    let period = format_period_label(data.start_date.as_deref(), data.end_date.as_deref());
    let mut rows = vec![vec![
        XlsxCell::Text("OPENING".into()),
        XlsxCell::Text("OPENING B/F".into()),
        XlsxCell::Text("-".into()),
        XlsxCell::Text("Opening payable balance brought forward".into()),
        XlsxCell::InrPaise(0),
        XlsxCell::InrPaise(0),
        XlsxCell::InrPaise(data.opening_payable_paise),
    ]];
    for e in &data.entries {
        rows.push(vec![
            XlsxCell::Date(e.tx_date.clone()),
            XlsxCell::Text(e.kind_label.clone()),
            XlsxCell::Text(e.method.clone()),
            XlsxCell::Text(e.particulars.clone()),
            XlsxCell::InrPaise(e.bill_paise),
            XlsxCell::InrPaise(e.paid_or_ret_paise),
            XlsxCell::InrPaise(e.running_payable_paise),
        ]);
    }
    let slug = sanitize_slug(&data.supplier.name);
    render_xlsx_report(
        format!("aquasync_supplier_history_{}_{}.xlsx", slug, Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "Supplier Summary".into(),
                title: format!("{} — Supplier Summary ({})", data.biz_name, data.supplier.name),
                subtitle: format!("Period: {} | Generated: {}", period, data.generated_at),
                widths: vec![30.0, 22.0],
                headers: vec!["Metric", "Value"],
                rows: vec![
                    vec![XlsxCell::Text("Supplier Name".into()), XlsxCell::Text(data.supplier.name.clone())],
                    vec![XlsxCell::Text("Party Role".into()), XlsxCell::Text(if data.supplier.party_role.is_empty() { "SUPPLIER".into() } else { data.supplier.party_role.clone() })],
                    vec![XlsxCell::Text("Opening Payable (INR)".into()), XlsxCell::InrPaise(data.opening_payable_paise)],
                    vec![XlsxCell::Text("Period Purchases (INR)".into()), XlsxCell::InrPaise(data.period_purchases_paise)],
                    vec![XlsxCell::Text("Period Payments Made (INR)".into()), XlsxCell::InrPaise(data.period_paid_paise)],
                    vec![XlsxCell::Text("Period Purchase Returns (INR)".into()), XlsxCell::InrPaise(data.period_returns_paise)],
                    vec![XlsxCell::Text("Closing Payable (INR)".into()), XlsxCell::InrPaise(data.closing_payable_paise)],
                    vec![XlsxCell::Text("Live All-Time Payable (INR)".into()), XlsxCell::InrPaise(data.live_payable_paise)],
                ],
                totals: None,
                empty_note: "",
            },
            XlsxSheetSpec {
                name: "Supplier Ledger".into(),
                title: format!("{} — {} Payable Ledger", data.biz_name, data.supplier.name),
                subtitle: format!("Period: {} | Reversed Excluded: {}", period, data.excluded_reversed_count),
                widths: vec![13.0, 16.0, 10.0, 48.0, 15.0, 16.0, 16.0],
                headers: vec![
                    "Date", "Type", "Method", "Particulars / Items / Notes",
                    "Bill Amount (INR)", "Paid / Return (INR)", "Running Payable (INR)",
                ],
                rows,
                totals: Some(vec![
                    XlsxCell::Text("CLOSING".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("Totals / Closing Payable".into()),
                    XlsxCell::InrPaise(data.period_purchases_paise),
                    XlsxCell::InrPaise(data.period_paid_paise + data.period_returns_paise),
                    XlsxCell::InrPaise(data.closing_payable_paise),
                ]),
                empty_note: "No supplier transactions in period.",
            },
        ],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. SALES REGISTER, PURCHASES REGISTER & PAYMENTS REGISTER
// ═══════════════════════════════════════════════════════════════════════════

struct RegTxRow {
    tx_date: String,
    party_name: String,
    tx_type: String,
    doc_kind: String,
    subtotal_paise: i64,
    discount_paise: i64,
    tax_paise: i64,
    freight_paise: i64,
    amount_paise: i64,
    paid_paise: i64,
    method: String,
    is_reversed: bool,
    notes: String,
    items_summary: String,
    invoice_no: String,
}

fn fetch_register_rows(conn: &Connection, filter: &TransactionFilter) -> AppResult<Vec<RegTxRow>> {
    let (where_sql, bind_vals) = build_transaction_where_clause(filter)?;
    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.transaction_type, t.doc_kind,
                t.subtotal_paise, t.discount_paise, (t.cgst_paise + t.sgst_paise + t.igst_paise),
                CASE WHEN t.category = 'PURCHASE' THEN MAX(t.inward_freight_paise, t.transportation_cost_paise)
                     ELSE MAX(t.outward_freight_paise, t.transportation_cost_paise) END,
                t.amount_paise, t.paid_amount_paise, t.payment_method, t.is_reversed, t.notes,
                (SELECT inv.invoice_number FROM invoices inv WHERE inv.sale_transaction_id = t.id ORDER BY inv.created_at DESC LIMIT 1)
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let raw = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, Option<String>>(11)?,
                r.get::<_, i64>(12)? != 0,
                r.get::<_, String>(13)?,
                r.get::<_, Option<String>>(14)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(raw.len());
    for (id, tx_date, party, tt, dk, sub, disc, tax, freight, amt, paid, method, rev, notes, inv_no) in raw {
        let items_summary = load_tx_items_summary(conn, &id)?;
        out.push(RegTxRow {
            tx_date,
            party_name: party,
            tx_type: tt,
            doc_kind: dk,
            subtotal_paise: sub,
            discount_paise: disc,
            tax_paise: tax,
            freight_paise: freight,
            amount_paise: amt,
            paid_paise: paid,
            method: method.unwrap_or_default().to_ascii_uppercase(),
            is_reversed: rev,
            notes,
            items_summary,
            invoice_no: inv_no.unwrap_or_default(),
        });
    }
    Ok(out)
}

fn party_label_opt(conn: &Connection, customer_id: Option<&str>) -> AppResult<String> {
    if let Some(cid) = customer_id.map(str::trim).filter(|s| !s.is_empty()) {
        let n: Option<String> = conn
            .query_row("SELECT name FROM customers WHERE id = ?1", [cid], |r| r.get(0))
            .optional()?;
        Ok(n.unwrap_or_else(|| cid.to_string()))
    } else {
        Ok("All Parties".to_string())
    }
}

pub fn export_sales_register_pdf(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let mut f = filter.clone();
    f.category = Some("SALE".into());
    f.only_payments = Some(false);
    let rows = fetch_register_rows(conn, &f)?;
    let party_lbl = party_label_opt(conn, f.customer_id.as_deref())?;

    let mut active_cnt = 0i64;
    let mut rev_cnt = 0i64;
    let (mut tot_sub, mut tot_disc, mut tot_tax, mut tot_fr, mut tot_amt, mut tot_paid) = (0i64, 0, 0, 0, 0, 0);
    let mut pdf_rows = Vec::with_capacity(rows.len());

    for r in &rows {
        if r.is_reversed {
            rev_cnt += 1;
        } else {
            active_cnt += 1;
            let sign = if r.tx_type == "received" { -1 } else { 1 };
            tot_sub += sign * r.subtotal_paise;
            tot_disc += sign * r.discount_paise;
            tot_tax += sign * r.tax_paise;
            tot_fr += sign * r.freight_paise;
            tot_amt += sign * r.amount_paise;
            tot_paid += sign * r.paid_paise;
        }
        let status = if r.is_reversed {
            "REVERSED"
        } else if r.paid_paise >= r.amount_paise {
            "PAID"
        } else if r.paid_paise > 0 {
            "PARTIAL"
        } else {
            "CREDIT"
        };
        let mut details = if r.items_summary.is_empty() {
            r.notes.clone()
        } else {
            r.items_summary.clone()
        };
        if !r.invoice_no.is_empty() {
            details = format!("Inv: {} | {}", r.invoice_no, details);
        }
        if r.freight_paise > 0 {
            details.push_str(&format!(" | Fr: {}", format_num_inr(r.freight_paise)));
        }
        pdf_rows.push(vec![
            r.tx_date.clone(),
            r.party_name.clone(),
            format!("{} ({})", if r.tx_type == "received" { "RECV" } else { "SENT" }, status),
            details,
            format_num_inr(r.amount_paise),
            format_num_inr(r.paid_paise),
            format_num_inr(r.amount_paise - r.paid_paise),
        ]);
    }
    let period = format_period_label(f.start_date.as_deref(), f.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_sales_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("SALES REGISTER — {}", party_lbl),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Active Entries: {} (Reversed Excluded from Totals: {}) | Net Sales: {} | Paid Inline: {} | Balance Delta: {} | Tax: {} | Disc: {}",
            active_cnt, rev_cnt,
            format_inr_plain(tot_amt), format_inr_plain(tot_paid),
            format_inr_plain(tot_amt - tot_paid), format_inr_plain(tot_tax), format_inr_plain(tot_disc)
        )],
        sections: vec![PdfSection {
            heading: format!("Sales Ledger Entries ({} records)", rows.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Customer", x_mm: 30.0, max_chars: 16, bold: true },
                PdfCol { header: "Dir / Status", x_mm: 58.0, max_chars: 13, bold: false },
                PdfCol { header: "Items / Inv / Freight", x_mm: 82.0, max_chars: 32, bold: false },
                PdfCol { header: "Total (Rs.)", x_mm: 136.0, max_chars: 13, bold: false },
                PdfCol { header: "Paid (Rs.)", x_mm: 157.0, max_chars: 12, bold: false },
                PdfCol { header: "Due (Rs.)", x_mm: 177.0, max_chars: 12, bold: true },
            ],
            rows: pdf_rows,
            totals: Some(vec![
                "NET".into(),
                format!("{} active", active_cnt),
                "".into(),
                format!("Sub {} + Fr {}", format_num_inr(tot_sub), format_num_inr(tot_fr)),
                format_num_inr(tot_amt),
                format_num_inr(tot_paid),
                format_num_inr(tot_amt - tot_paid),
            ]),
            empty_note: "No sales matched the selected filters.",
        }],
    }))
}

pub fn export_sales_register_xlsx(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let mut f = filter.clone();
    f.category = Some("SALE".into());
    f.only_payments = Some(false);
    let rows = fetch_register_rows(conn, &f)?;
    let party_lbl = party_label_opt(conn, f.customer_id.as_deref())?;

    let (mut tot_sub, mut tot_disc, mut tot_tax, mut tot_fr, mut tot_amt, mut tot_paid) = (0i64, 0, 0, 0, 0, 0);
    let mut x_rows = Vec::with_capacity(rows.len());
    for r in &rows {
        if !r.is_reversed {
            let sign = if r.tx_type == "received" { -1 } else { 1 };
            tot_sub += sign * r.subtotal_paise;
            tot_disc += sign * r.discount_paise;
            tot_tax += sign * r.tax_paise;
            tot_fr += sign * r.freight_paise;
            tot_amt += sign * r.amount_paise;
            tot_paid += sign * r.paid_paise;
        }
        let status = if r.is_reversed {
            "REVERSED"
        } else if r.paid_paise >= r.amount_paise {
            "PAID"
        } else if r.paid_paise > 0 {
            "PARTIAL"
        } else {
            "CREDIT"
        };
        x_rows.push(vec![
            XlsxCell::Date(r.tx_date.clone()),
            XlsxCell::Text(r.party_name.clone()),
            XlsxCell::Text(r.tx_type.clone()),
            XlsxCell::Text(status.into()),
            XlsxCell::Text(r.invoice_no.clone()),
            XlsxCell::Text(r.items_summary.clone()),
            XlsxCell::InrPaise(r.subtotal_paise),
            XlsxCell::InrPaise(r.discount_paise),
            XlsxCell::InrPaise(r.tax_paise),
            XlsxCell::InrPaise(r.freight_paise),
            XlsxCell::InrPaise(r.amount_paise),
            XlsxCell::InrPaise(r.paid_paise),
            XlsxCell::InrPaise(r.amount_paise - r.paid_paise),
            XlsxCell::Text(r.method.clone()),
            XlsxCell::Text(r.notes.clone()),
        ]);
    }
    let period = format_period_label(f.start_date.as_deref(), f.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_sales_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Sales Register".into(),
            title: format!("{} — Sales Register ({})", biz.name, party_lbl),
            subtitle: format!("Period: {} | Generated: {} (Reversed excluded from totals)", period, Utc::now().format("%Y-%m-%d %H:%M UTC")),
            widths: vec![13.0, 24.0, 10.0, 10.0, 16.0, 42.0, 14.0, 12.0, 12.0, 13.0, 15.0, 14.0, 14.0, 10.0, 24.0],
            headers: vec![
                "Date", "Customer", "Direction", "Status", "Invoice Ref", "Items",
                "Subtotal (INR)", "Discount (INR)", "Tax (INR)", "Freight (INR)",
                "Net Total (INR)", "Paid Inline (INR)", "Due Added (INR)", "Method", "Notes",
            ],
            rows: x_rows,
            totals: Some(vec![
                XlsxCell::Text("NET TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("Active non-reversed entries (Sent - Received)".into()),
                XlsxCell::InrPaise(tot_sub),
                XlsxCell::InrPaise(tot_disc),
                XlsxCell::InrPaise(tot_tax),
                XlsxCell::InrPaise(tot_fr),
                XlsxCell::InrPaise(tot_amt),
                XlsxCell::InrPaise(tot_paid),
                XlsxCell::InrPaise(tot_amt - tot_paid),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No sales matched the selected filters.",
        }],
    )
}

pub fn export_purchases_register_pdf(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let mut f = filter.clone();
    f.category = Some("PURCHASE".into());
    f.only_payments = Some(false);
    let rows = fetch_register_rows(conn, &f)?;

    let (mut active_bills, mut active_pays, mut rev_cnt) = (0i64, 0i64, 0i64);
    let (mut tot_bills, mut tot_paid_all, mut tot_freight, mut tot_tax) = (0i64, 0i64, 0i64, 0i64);
    let mut pdf_rows = Vec::with_capacity(rows.len());

    for r in &rows {
        let is_pay = r.tx_type == "purchase_out" || r.doc_kind == "PAYMENT_MADE";
        if r.is_reversed {
            rev_cnt += 1;
        } else if is_pay {
            active_pays += 1;
            tot_paid_all += r.amount_paise;
        } else {
            active_bills += 1;
            tot_bills += r.amount_paise;
            tot_paid_all += r.paid_paise;
            tot_freight += r.freight_paise;
            tot_tax += r.tax_paise;
        }
        let type_lbl = if r.is_reversed {
            "REVERSED"
        } else if is_pay {
            "Supplier Pay"
        } else {
            "Stock Purchase"
        };
        let mut details = if is_pay {
            if r.notes.is_empty() { "Supplier settlement".into() } else { r.notes.clone() }
        } else if r.items_summary.is_empty() {
            r.notes.clone()
        } else {
            r.items_summary.clone()
        };
        if r.freight_paise > 0 {
            details.push_str(&format!(" | Fr: {}", format_num_inr(r.freight_paise)));
        }
        let bill_col = if is_pay { 0 } else { r.amount_paise };
        let paid_col = if is_pay { r.amount_paise } else { r.paid_paise };
        let due_col = if r.is_reversed || is_pay { 0 } else { r.amount_paise - r.paid_paise };
        pdf_rows.push(vec![
            r.tx_date.clone(),
            r.party_name.clone(),
            format!("{} ({})", type_lbl, if r.method.is_empty() { "-" } else { &r.method }),
            details,
            format_num_inr(bill_col),
            format_num_inr(paid_col),
            format_num_inr(due_col),
        ]);
    }
    let period = format_period_label(f.start_date.as_deref(), f.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_purchases_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "PURCHASES & SUPPLIER PAYMENTS REGISTER".into(),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Purchase Bills: {} | Supplier Payments: {} | Reversed: {} | Total Billed: {} | Total Paid: {} | Net Payable Added: {} | Freight: {} | Tax: {}",
            active_bills, active_pays, rev_cnt,
            format_inr_plain(tot_bills), format_inr_plain(tot_paid_all),
            format_inr_plain(tot_bills - tot_paid_all),
            format_inr_plain(tot_freight), format_inr_plain(tot_tax)
        )],
        sections: vec![PdfSection {
            heading: format!("Purchase Ledger ({} entries)", rows.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Supplier", x_mm: 30.0, max_chars: 16, bold: true },
                PdfCol { header: "Type / Method", x_mm: 58.0, max_chars: 14, bold: false },
                PdfCol { header: "Items / Freight / Notes", x_mm: 84.0, max_chars: 30, bold: false },
                PdfCol { header: "Bill (Rs.)", x_mm: 136.0, max_chars: 13, bold: false },
                PdfCol { header: "Paid (Rs.)", x_mm: 157.0, max_chars: 12, bold: false },
                PdfCol { header: "Bal Added", x_mm: 177.0, max_chars: 12, bold: true },
            ],
            rows: pdf_rows,
            totals: Some(vec![
                "NET".into(),
                format!("{} bills", active_bills),
                format!("{} pays", active_pays),
                "".into(),
                format_num_inr(tot_bills),
                format_num_inr(tot_paid_all),
                format_num_inr(tot_bills - tot_paid_all),
            ]),
            empty_note: "No purchases matched the selected filters.",
        }],
    }))
}

pub fn export_purchases_register_xlsx(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let mut f = filter.clone();
    f.category = Some("PURCHASE".into());
    f.only_payments = Some(false);
    let rows = fetch_register_rows(conn, &f)?;

    let (mut tot_sub, mut tot_disc, mut tot_tax, mut tot_fr, mut tot_bills, mut tot_paid_all) = (0i64, 0, 0, 0, 0, 0);
    let mut x_rows = Vec::with_capacity(rows.len());
    for r in &rows {
        let is_pay = r.tx_type == "purchase_out" || r.doc_kind == "PAYMENT_MADE";
        if !r.is_reversed {
            if is_pay {
                tot_paid_all += r.amount_paise;
            } else {
                tot_sub += r.subtotal_paise;
                tot_disc += r.discount_paise;
                tot_tax += r.tax_paise;
                tot_fr += r.freight_paise;
                tot_bills += r.amount_paise;
                tot_paid_all += r.paid_paise;
            }
        }
        let bill_col = if is_pay { 0 } else { r.amount_paise };
        let paid_col = if is_pay { r.amount_paise } else { r.paid_paise };
        let due_col = if r.is_reversed || is_pay { 0 } else { r.amount_paise - r.paid_paise };
        x_rows.push(vec![
            XlsxCell::Date(r.tx_date.clone()),
            XlsxCell::Text(r.party_name.clone()),
            XlsxCell::Text(if is_pay { "Supplier Payment".into() } else { "Stock Purchase".into() }),
            XlsxCell::Text(if r.is_reversed { "REVERSED".into() } else { "ACTIVE".into() }),
            XlsxCell::Text(r.items_summary.clone()),
            XlsxCell::InrPaise(r.subtotal_paise),
            XlsxCell::InrPaise(r.discount_paise),
            XlsxCell::InrPaise(r.tax_paise),
            XlsxCell::InrPaise(r.freight_paise),
            XlsxCell::InrPaise(bill_col),
            XlsxCell::InrPaise(paid_col),
            XlsxCell::InrPaise(due_col),
            XlsxCell::Text(r.method.clone()),
            XlsxCell::Text(r.notes.clone()),
        ]);
    }
    let period = format_period_label(f.start_date.as_deref(), f.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_purchases_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Purchases Register".into(),
            title: format!("{} — Purchases & Supplier Payments Register", biz.name),
            subtitle: format!("Period: {} | Generated: {} (Reversed excluded from totals)", period, Utc::now().format("%Y-%m-%d %H:%M UTC")),
            widths: vec![13.0, 24.0, 16.0, 10.0, 40.0, 14.0, 12.0, 12.0, 12.0, 15.0, 14.0, 15.0, 10.0, 24.0],
            headers: vec![
                "Date", "Supplier", "Entry Type", "Status", "Items",
                "Subtotal (INR)", "Discount (INR)", "Tax (INR)", "Freight (INR)",
                "Bill Total (INR)", "Paid (INR)", "Payable Added (INR)", "Method", "Notes",
            ],
            rows: x_rows,
            totals: Some(vec![
                XlsxCell::Text("NET TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("Active bills & payments".into()),
                XlsxCell::InrPaise(tot_sub),
                XlsxCell::InrPaise(tot_disc),
                XlsxCell::InrPaise(tot_tax),
                XlsxCell::InrPaise(tot_fr),
                XlsxCell::InrPaise(tot_bills),
                XlsxCell::InrPaise(tot_paid_all),
                XlsxCell::InrPaise(tot_bills - tot_paid_all),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No purchases matched the selected filters.",
        }],
    )
}

struct PaymentExportEntry {
    tx_date: String,
    party_name: String,
    direction: &'static str,
    is_receipt: bool,
    method: String,
    reference: String,
    amount_paise: i64,
    is_excluded: bool,
}

fn fetch_payments_register(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<(Vec<PaymentExportEntry>, i64, i64, Option<(i64, i64, i64)>)> {
    let mut f = filter.clone();
    f.only_payments = Some(false);
    f.category = Some("PAYMENT_OR_SPLIT".into());
    let (where_sql, bind_vals) = build_transaction_where_clause(&f)?;
    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.paid_amount_paise, t.payment_method, t.notes, t.is_reversed
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let raw = stmt
        .query_map(rusqlite::params_from_iter(bind_vals.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, i64>(10)? != 0,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(raw.len());
    let mut tot_in = 0i64;
    let mut tot_out = 0i64;

    for (id, tx_date, party, cat, tt, dk, amt, paid, method, notes, rev) in raw {
        let (is_receipt, direction, cash_amt) = match (cat.as_str(), tt.as_str()) {
            ("PAYMENT", "received") => (true, "Receipt (IN)", amt),
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => (false, "Disbursement (OUT)", amt),
            ("SALE", "sent") => (true, "Inline Sale Receipt (IN)", paid),
            ("SALE", "received") => (false, "Inline Sale Disb (OUT)", paid),
            ("PURCHASE", "purchase_in") => (false, "Inline Purchase Paid (OUT)", paid),
            ("PURCHASE", "purchase_out") => (false, "Supplier Payment (OUT)", amt),
            _ => (false, "Other Cashflow", amt),
        };
        let is_excluded = rev || dk == "REVERSAL" || dk == "CLEARING_SETTLEMENT";
        if !is_excluded {
            if is_receipt {
                tot_in += cash_amt;
            } else {
                tot_out += cash_amt;
            }
        }
        let ref_txt = if notes.trim().is_empty() {
            format!("Ref {}", &id.chars().take(8).collect::<String>())
        } else {
            format!(
                "{} [Ref {}]",
                notes.trim(),
                &id.chars().take(8).collect::<String>()
            )
        };
        out.push(PaymentExportEntry {
            tx_date,
            party_name: party,
            direction,
            is_receipt,
            method: method.unwrap_or_else(|| "SPLIT".into()).to_ascii_uppercase(),
            reference: ref_txt,
            amount_paise: cash_amt,
            is_excluded,
        });
    }

    let is_lifetime = f.start_date.as_deref().map(str::trim).unwrap_or("").is_empty()
        && f.end_date.as_deref().map(str::trim).unwrap_or("").is_empty();
    let lifetime_summary = if is_lifetime {
        let p = list_payments_with_summary(conn, f.customer_id.as_deref(), 1, 1)?;
        Some((
            p.summary.total_receipts_paise,
            p.summary.total_disbursements_paise,
            p.summary.net_cashflow_paise,
        ))
    } else {
        None
    };

    Ok((out, tot_in, tot_out, lifetime_summary))
}

pub fn export_payments_register_pdf(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (entries, tot_in, tot_out, _) = fetch_payments_register(conn, filter)?;
    let party_lbl = party_label_opt(conn, filter.customer_id.as_deref())?;
    let mut rows = Vec::with_capacity(entries.len());
    for e in &entries {
        let dir = if e.is_excluded {
            format!("{} [EXCL]", e.direction)
        } else {
            e.direction.to_string()
        };
        rows.push(vec![
            e.tx_date.clone(),
            e.party_name.clone(),
            dir,
            e.method.clone(),
            e.reference.clone(),
            if e.is_receipt { format_num_inr(e.amount_paise) } else { "-".into() },
            if !e.is_receipt { format_num_inr(e.amount_paise) } else { "-".into() },
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_payments_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("PAYMENTS & CASHFLOW REGISTER — {}", party_lbl),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Entries: {} | Total Receipts (IN): {} | Total Disbursements (OUT): {} | Net Cashflow: {}",
            entries.len(),
            format_inr_plain(tot_in),
            format_inr_plain(tot_out),
            format_inr_plain(tot_in - tot_out)
        )],
        sections: vec![PdfSection {
            heading: format!("Cashflow & Payment Register ({} entries)", entries.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Party", x_mm: 30.0, max_chars: 17, bold: true },
                PdfCol { header: "Direction", x_mm: 62.0, max_chars: 19, bold: false },
                PdfCol { header: "Method", x_mm: 96.0, max_chars: 8, bold: false },
                PdfCol { header: "Reference / Notes", x_mm: 111.0, max_chars: 25, bold: false },
                PdfCol { header: "Incoming (Rs.)", x_mm: 152.0, max_chars: 13, bold: false },
                PdfCol { header: "Outgoing (Rs.)", x_mm: 175.0, max_chars: 13, bold: false },
            ],
            rows,
            totals: Some(vec![
                "NET".into(),
                format!("{} rows", entries.len()),
                format!("Net {}", format_num_inr(tot_in - tot_out)),
                "".into(),
                "Receipts - Disbursements".into(),
                format_num_inr(tot_in),
                format_num_inr(tot_out),
            ]),
            empty_note: "No payment entries matched the selected filters.",
        }],
    }))
}

pub fn export_payments_register_xlsx(conn: &Connection, filter: &TransactionFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (entries, tot_in, tot_out, _) = fetch_payments_register(conn, filter)?;
    let party_lbl = party_label_opt(conn, filter.customer_id.as_deref())?;
    let mut rows = Vec::with_capacity(entries.len());
    for e in &entries {
        rows.push(vec![
            XlsxCell::Date(e.tx_date.clone()),
            XlsxCell::Text(e.party_name.clone()),
            XlsxCell::Text(e.direction.into()),
            XlsxCell::Text(if e.is_excluded { "EXCLUDED_REVERSAL_OR_CLEARING".into() } else { "POSTED".into() }),
            XlsxCell::Text(e.method.clone()),
            XlsxCell::Text(e.reference.clone()),
            XlsxCell::InrPaise(if e.is_receipt { e.amount_paise } else { 0 }),
            XlsxCell::InrPaise(if !e.is_receipt { e.amount_paise } else { 0 }),
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_payments_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Payments Register".into(),
            title: format!("{} — Payments & Cashflow Register ({})", biz.name, party_lbl),
            subtitle: format!("Period: {} | Net Cashflow: {}", period, format_inr_plain(tot_in - tot_out)),
            widths: vec![13.0, 24.0, 24.0, 14.0, 11.0, 36.0, 16.0, 16.0],
            headers: vec![
                "Date", "Party", "Direction", "Status", "Method", "Reference / Notes",
                "Incoming Receipt (INR)", "Outgoing Disbursement (INR)",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text(format!("Net Cashflow: {}", format_inr_plain(tot_in - tot_out))),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(tot_in),
                XlsxCell::InrPaise(tot_out),
            ]),
            empty_note: "No payment entries matched the selected filters.",
        }],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. STOCK SUMMARY / VALUATION & MOVEMENT LEDGER
// ═══════════════════════════════════════════════════════════════════════════

fn fetch_all_inventory(
    conn: &Connection,
    filter: &InventoryExportFilter,
) -> AppResult<(Vec<InventoryItemRecord>, i64)> {
    let first = get_inventory_page(conn, filter.search.as_deref(), Some(1), Some(200))?;
    let mut items = first.items;
    let total_pages = first.total_pages;
    for p in 2..=total_pages {
        let next = get_inventory_page(conn, filter.search.as_deref(), Some(p), Some(200))?;
        items.extend(next.items);
    }
    if let Some(ref itype) = filter.item_type {
        let t = itype.trim();
        if !t.is_empty() {
            items.retain(|i| i.item_type == t);
        }
    }
    Ok((items, first.kpis.total_stock_value_paise))
}

fn stock_health_label(it: &InventoryItemRecord) -> &'static str {
    if it.current_stock_milli <= 0 {
        "OUT_OF_STOCK"
    } else if it.current_stock_milli < it.minimum_stock_milli {
        "LOW_STOCK"
    } else if it.current_stock_milli < (it.minimum_stock_milli * 125 / 100) {
        "NEAR_MIN"
    } else {
        "HEALTHY"
    }
}

pub fn export_inventory_summary_pdf(conn: &Connection, filter: &InventoryExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (items, kpi_val) = fetch_all_inventory(conn, filter)?;
    let filtered_val: i64 = items.iter().map(|i| i.total_stock_value_paise).sum();
    let mut rows = Vec::with_capacity(items.len());
    for it in &items {
        rows.push(vec![
            format!("{} ({})", it.name, it.sku),
            if it.item_type.is_empty() { "FINISHED_GOOD".into() } else { it.item_type.clone() },
            format!("{} {}", format_qty(it.current_stock_milli), it.unit),
            format_qty(it.reserved_stock_milli),
            format_qty(it.available_stock_milli),
            format_num_inr(it.avg_cost_paise),
            format_num_inr(it.total_stock_value_paise),
            stock_health_label(it).into(),
        ]);
    }
    let filter_lbl = match (
        filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        filter.item_type.as_deref().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(s), Some(t)) => format!("Search: '{s}', Type: {t}"),
        (Some(s), None) => format!("Search: '{s}'"),
        (None, Some(t)) => format!("Type: {t}"),
        (None, None) => "All Active Inventory Items".into(),
    };
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_inventory_summary_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "INVENTORY STOCK SUMMARY & VALUATION REPORT".into(),
        period_label: filter_lbl,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Items Listed: {} | Filtered Stock Valuation: {} | Total Warehouse Valuation (KPI): {}",
            items.len(),
            format_inr_plain(filtered_val),
            format_inr_plain(kpi_val)
        )],
        sections: vec![PdfSection {
            heading: format!("Stock & Valuation ({} SKUs)", items.len()),
            cols: vec![
                PdfCol { header: "Product (SKU)", x_mm: 12.0, max_chars: 26, bold: true },
                PdfCol { header: "Type", x_mm: 58.0, max_chars: 13, bold: false },
                PdfCol { header: "Physical", x_mm: 82.0, max_chars: 12, bold: false },
                PdfCol { header: "Reserved", x_mm: 104.0, max_chars: 9, bold: false },
                PdfCol { header: "Avail", x_mm: 122.0, max_chars: 9, bold: false },
                PdfCol { header: "Avg Cost", x_mm: 139.0, max_chars: 12, bold: false },
                PdfCol { header: "Value (Rs.)", x_mm: 159.0, max_chars: 13, bold: true },
                PdfCol { header: "Status", x_mm: 181.0, max_chars: 11, bold: false },
            ],
            rows,
            totals: Some(vec![
                "TOTAL".into(),
                format!("{} SKUs", items.len()),
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                format_num_inr(filtered_val),
                "".into(),
            ]),
            empty_note: "No inventory items matched the selected filters.",
        }],
    }))
}

pub fn export_inventory_summary_xlsx(conn: &Connection, filter: &InventoryExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (items, kpi_val) = fetch_all_inventory(conn, filter)?;
    let filtered_val: i64 = items.iter().map(|i| i.total_stock_value_paise).sum();
    let mut rows = Vec::with_capacity(items.len());
    for it in &items {
        rows.push(vec![
            XlsxCell::Text(it.sku.clone()),
            XlsxCell::Text(it.name.clone()),
            XlsxCell::Text(if it.item_type.is_empty() { "FINISHED_GOOD".into() } else { it.item_type.clone() }),
            XlsxCell::Text(it.category.clone()),
            XlsxCell::Text(it.unit.clone()),
            XlsxCell::QtyMilli(it.current_stock_milli),
            XlsxCell::QtyMilli(it.reserved_stock_milli),
            XlsxCell::QtyMilli(it.available_stock_milli),
            XlsxCell::QtyMilli(it.minimum_stock_milli),
            XlsxCell::InrPaise(it.avg_cost_paise),
            XlsxCell::InrPaise(it.total_stock_value_paise),
            XlsxCell::InrPaise(it.default_sell_price_paise),
            XlsxCell::Text(stock_health_label(it).into()),
        ]);
    }
    render_xlsx_report(
        format!("aquasync_inventory_summary_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Stock Summary".into(),
            title: format!("{} — Inventory Stock Summary & Valuation", biz.name),
            subtitle: format!("Warehouse KPI Value: {} | Generated: {}", format_inr_plain(kpi_val), Utc::now().format("%Y-%m-%d %H:%M UTC")),
            widths: vec![16.0, 26.0, 15.0, 15.0, 8.0, 13.0, 13.0, 13.0, 12.0, 14.0, 16.0, 14.0, 14.0],
            headers: vec![
                "SKU", "Product Name", "Item Type", "Category", "Unit",
                "Physical Qty", "Reserved Qty", "Available Qty", "Min Stock",
                "Avg Cost (INR)", "Stock Value (INR)", "Sell Price (INR)", "Status",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("TOTAL".into()),
                XlsxCell::Text(format!("{} SKUs", items.len())),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(filtered_val),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No inventory items matched.",
        }],
    )
}

struct MovementExportRow {
    tx_date: String,
    txn_code: String,
    item_id: String,
    item_name: String,
    unit: String,
    action: String,
    reason: String,
    qty_milli: i64,
    prev_milli: i64,
    new_milli: i64,
    unit_cost_paise: i64,
    value_delta_paise: i64,
    notes: String,
}

fn fetch_movements_for_export(
    conn: &Connection,
    filter: &InventoryMovementExportFilter,
) -> AppResult<(Vec<MovementExportRow>, Option<(String, i64, i64, i64, i64)>)> {
    let (_, _, start_ms, end_ms) =
        validate_optional_date_range(filter.start_date.as_deref(), filter.end_date.as_deref())?;
    let item_id = filter.item_id.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let mut clauses = Vec::new();
    let mut vals: Vec<SqlValue> = Vec::new();
    if let Some(iid) = item_id {
        vals.push(SqlValue::Text(iid.to_string()));
        clauses.push(format!("it.item_id = ?{}", vals.len()));
    }
    if let Some(sms) = start_ms {
        vals.push(SqlValue::Integer(sms));
        clauses.push(format!("it.tx_date_epoch_ms >= ?{}", vals.len()));
    }
    if let Some(ems) = end_ms {
        vals.push(SqlValue::Integer(ems));
        clauses.push(format!("it.tx_date_epoch_ms < ?{}", vals.len()));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let sql = format!(
        "SELECT COALESCE(NULLIF(it.tx_date, ''), substr(it.created_at, 1, 10)),
                it.txn_code, it.item_id, ii.name, ii.unit, it.action, it.reason,
                it.quantity_milli, it.previous_stock_milli, it.new_stock_milli,
                it.unit_cost_paise, it.value_delta_paise, it.notes
         FROM inventory_transactions it
         JOIN inventory_items ii ON ii.id = it.item_id
         {where_sql}
         ORDER BY it.tx_date_epoch_ms ASC, it.created_at ASC, it.id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), |r| {
            Ok(MovementExportRow {
                tx_date: r.get(0)?,
                txn_code: r.get(1)?,
                item_id: r.get(2)?,
                item_name: r.get(3)?,
                unit: r.get(4)?,
                action: r.get(5)?,
                reason: r.get(6)?,
                qty_milli: r.get(7)?,
                prev_milli: r.get(8)?,
                new_milli: r.get(9)?,
                unit_cost_paise: r.get(10)?,
                value_delta_paise: r.get(11)?,
                notes: r.get(12)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let item_rollup = if let Some(iid) = item_id {
        let name: String = conn.query_row("SELECT name FROM inventory_items WHERE id = ?1", [iid], |r| r.get(0))?;
        let opening: i64 = if let Some(sms) = start_ms {
            conn.query_row(
                "SELECT COALESCE(SUM(CASE WHEN action = 'STOCK_IN' THEN quantity_milli ELSE -quantity_milli END), 0)
                 FROM inventory_transactions WHERE item_id = ?1 AND tx_date_epoch_ms < ?2",
                params![iid, sms],
                |r| r.get(0),
            )?
        } else {
            0
        };
        let inward: i64 = rows.iter().filter(|r| r.action == "STOCK_IN").map(|r| r.qty_milli).sum();
        let outward: i64 = rows.iter().filter(|r| r.action == "STOCK_OUT").map(|r| r.qty_milli).sum();
        let closing = opening + inward - outward;
        Some((name, opening, inward, outward, closing))
    } else {
        None
    };

    Ok((rows, item_rollup))
}

pub fn export_inventory_movements_pdf(
    conn: &Connection,
    filter: &InventoryMovementExportFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (rows, item_rollup) = fetch_movements_for_export(conn, filter)?;
    let tot_in: i64 = rows.iter().filter(|r| r.action == "STOCK_IN").map(|r| r.qty_milli).sum();
    let tot_out: i64 = rows.iter().filter(|r| r.action == "STOCK_OUT").map(|r| r.qty_milli).sum();
    let tot_val_delta: i64 = rows.iter().map(|r| r.value_delta_paise).sum();
    let mut pdf_rows = Vec::with_capacity(rows.len());
    for m in &rows {
        pdf_rows.push(vec![
            m.tx_date.clone(),
            m.item_name.clone(),
            format!("{} / {}", m.action, m.reason),
            format!("{} {}", format_qty(m.qty_milli), m.unit),
            format!("{} -> {}", format_qty(m.prev_milli), format_qty(m.new_milli)),
            format_num_inr(m.value_delta_paise),
            if m.notes.is_empty() { m.txn_code.clone() } else { m.notes.clone() },
        ]);
    }
    let summary_lines = if let Some((ref name, open_q, in_q, out_q, close_q)) = item_rollup {
        vec![format!(
            "Product: {} | Opening: {} | Inward: {} | Outward: {} | Closing: {} | Value Net: {}",
            name,
            format_qty(open_q),
            format_qty(in_q),
            format_qty(out_q),
            format_qty(close_q),
            format_inr_plain(tot_val_delta)
        )]
    } else {
        vec![format!(
            "Movements: {} | Total Inward Qty: {} | Total Outward Qty: {} | Net Valuation Delta: {}",
            rows.len(),
            format_qty(tot_in),
            format_qty(tot_out),
            format_inr_plain(tot_val_delta)
        )]
    };
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_stock_movements_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "INVENTORY PRODUCT MOVEMENT LEDGER".into(),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines,
        sections: vec![PdfSection {
            heading: format!("Stock Movements ({} entries)", rows.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Product", x_mm: 30.0, max_chars: 18, bold: true },
                PdfCol { header: "Action / Reason", x_mm: 62.0, max_chars: 20, bold: false },
                PdfCol { header: "Qty", x_mm: 97.0, max_chars: 10, bold: false },
                PdfCol { header: "Before -> After", x_mm: 115.0, max_chars: 15, bold: false },
                PdfCol { header: "Val Delta", x_mm: 144.0, max_chars: 13, bold: false },
                PdfCol { header: "Notes / Code", x_mm: 168.0, max_chars: 17, bold: false },
            ],
            rows: pdf_rows,
            totals: Some(vec![
                "TOTAL".into(),
                format!("{} moves", rows.len()),
                "".into(),
                format!("+{}/-{}", format_qty(tot_in), format_qty(tot_out)),
                "".into(),
                format_num_inr(tot_val_delta),
                "".into(),
            ]),
            empty_note: "No stock movements matched the selected filters.",
        }],
    }))
}

pub fn export_inventory_movements_xlsx(
    conn: &Connection,
    filter: &InventoryMovementExportFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (rows, item_rollup) = fetch_movements_for_export(conn, filter)?;
    let tot_in: i64 = rows.iter().filter(|r| r.action == "STOCK_IN").map(|r| r.qty_milli).sum();
    let tot_out: i64 = rows.iter().filter(|r| r.action == "STOCK_OUT").map(|r| r.qty_milli).sum();
    let tot_val_delta: i64 = rows.iter().map(|r| r.value_delta_paise).sum();

    let mut x_rows = Vec::with_capacity(rows.len());
    let mut per_item: std::collections::BTreeMap<(String, String), (i64, i64, i64)> =
        std::collections::BTreeMap::new();

    for m in &rows {
        let entry = per_item
            .entry((m.item_id.clone(), m.item_name.clone()))
            .or_insert((0, 0, 0));
        if m.action == "STOCK_IN" {
            entry.0 += m.qty_milli;
        } else {
            entry.1 += m.qty_milli;
        }
        entry.2 += m.value_delta_paise;
        x_rows.push(vec![
            XlsxCell::Date(m.tx_date.clone()),
            XlsxCell::Text(m.txn_code.clone()),
            XlsxCell::Text(m.item_name.clone()),
            XlsxCell::Text(m.action.clone()),
            XlsxCell::Text(m.reason.clone()),
            XlsxCell::QtyMilli(m.qty_milli),
            XlsxCell::Text(m.unit.clone()),
            XlsxCell::QtyMilli(m.prev_milli),
            XlsxCell::QtyMilli(m.new_milli),
            XlsxCell::InrPaise(m.unit_cost_paise),
            XlsxCell::InrPaise(m.value_delta_paise),
            XlsxCell::Text(m.notes.clone()),
        ]);
    }

    let rollup_rows: Vec<Vec<XlsxCell>> = if let Some((name, open_q, in_q, out_q, close_q)) = item_rollup {
        vec![vec![
            XlsxCell::Text(name),
            XlsxCell::QtyMilli(open_q),
            XlsxCell::QtyMilli(in_q),
            XlsxCell::QtyMilli(out_q),
            XlsxCell::QtyMilli(close_q),
            XlsxCell::InrPaise(tot_val_delta),
        ]]
    } else {
        per_item
            .into_iter()
            .map(|((_id, name), (in_q, out_q, val_d))| {
                vec![
                    XlsxCell::Text(name),
                    XlsxCell::QtyMilli(0),
                    XlsxCell::QtyMilli(in_q),
                    XlsxCell::QtyMilli(out_q),
                    XlsxCell::QtyMilli(in_q - out_q),
                    XlsxCell::InrPaise(val_d),
                ]
            })
            .collect()
    };

    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_stock_movements_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "Movement Ledger".into(),
                title: format!("{} — Inventory Movement Ledger", biz.name),
                subtitle: format!("Period: {} | Generated: {}", period, Utc::now().format("%Y-%m-%d %H:%M UTC")),
                widths: vec![13.0, 22.0, 24.0, 12.0, 18.0, 12.0, 8.0, 12.0, 12.0, 14.0, 15.0, 26.0],
                headers: vec![
                    "Date", "Txn Code", "Product", "Action", "Reason",
                    "Qty", "Unit", "Prev Stock", "New Stock",
                    "Unit Cost (INR)", "Value Delta (INR)", "Notes",
                ],
                rows: x_rows,
                totals: Some(vec![
                    XlsxCell::Text("TOTAL".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text(format!("In +{} / Out -{}", format_qty(tot_in), format_qty(tot_out))),
                    XlsxCell::Text("".into()),
                    XlsxCell::QtyMilli(tot_in - tot_out),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::InrPaise(tot_val_delta),
                    XlsxCell::Text("".into()),
                ]),
                empty_note: "No stock movements matched.",
            },
            XlsxSheetSpec {
                name: "Product Rollup".into(),
                title: format!("{} — Product Movement Totals", biz.name),
                subtitle: format!("Period: {}", period),
                widths: vec![28.0, 14.0, 14.0, 14.0, 14.0, 16.0],
                headers: vec!["Product", "Opening Qty", "Inward Qty", "Outward Qty", "Net/Closing Qty", "Net Value Delta (INR)"],
                rows: rollup_rows,
                totals: None,
                empty_note: "No product rollup rows.",
            },
        ],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. ACCOUNTING STATEMENTS (TB, P&L, BS, CASHFLOW, DAYBOOK, GL, COA)
// ═══════════════════════════════════════════════════════════════════════════

fn fetch_all_daybook(conn: &Connection, input: &AccountingExportInput) -> AppResult<Vec<JournalEntryView>> {
    let mut page = 1i64;
    let mut entries = Vec::new();
    loop {
        let resp = accounting::get_day_book(
            conn,
            &DayBookFilter {
                start_date: input.start_date.clone(),
                end_date: input.end_date.clone(),
                source_type: input.source_type.clone(),
                search: input.search.clone(),
                page: Some(page),
                limit: Some(100),
            },
        )?;
        entries.extend(resp.data);
        if page >= resp.total_pages {
            break;
        }
        page += 1;
    }
    Ok(entries)
}

pub fn export_accounting_pdf(conn: &Connection, input: &AccountingExportInput) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let kind = input.report_kind.trim().to_ascii_lowercase();
    let gen = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let sd = input.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let ed = input.end_date.as_deref().map(str::trim).filter(|s| !s.is_empty());

    match kind.as_str() {
        "tb" => {
            let tb = accounting::get_trial_balance(conn, ed)?;
            let rows = tb
                .rows
                .iter()
                .map(|r| {
                    vec![
                        r.code.clone(),
                        r.name.clone(),
                        r.account_type.clone(),
                        format_num_inr(r.debit_paise),
                        format_num_inr(r.credit_paise),
                    ]
                })
                .collect();
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_trial_balance_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "TRIAL BALANCE".into(),
                period_label: format!("As of {}", tb.as_of_date),
                generated_at: gen,
                summary_lines: vec![format!(
                    "Balanced: {} | Total Debits: {} | Total Credits: {} | Difference: {}",
                    if tb.is_balanced { "YES (Debits = Credits)" } else { "NO" },
                    format_inr_plain(tb.total_debits_paise),
                    format_inr_plain(tb.total_credits_paise),
                    format_inr_plain(tb.difference_paise)
                )],
                sections: vec![PdfSection {
                    heading: format!("Accounts ({})", tb.rows.len()),
                    cols: vec![
                        PdfCol { header: "Code", x_mm: 12.0, max_chars: 10, bold: false },
                        PdfCol { header: "Account Name", x_mm: 32.0, max_chars: 42, bold: true },
                        PdfCol { header: "Type", x_mm: 112.0, max_chars: 12, bold: false },
                        PdfCol { header: "Debit (Rs.)", x_mm: 140.0, max_chars: 15, bold: false },
                        PdfCol { header: "Credit (Rs.)", x_mm: 170.0, max_chars: 15, bold: false },
                    ],
                    rows,
                    totals: Some(vec![
                        "TOTAL".into(),
                        "".into(),
                        "".into(),
                        format_num_inr(tb.total_debits_paise),
                        format_num_inr(tb.total_credits_paise),
                    ]),
                    empty_note: "No posted trial balance balances.",
                }],
            }))
        }
        "pnl" => {
            let pnl = accounting::get_profit_and_loss(conn, sd, ed)?;
            let inc_rows = vec![
                vec!["Sales Revenue".into(), format_num_inr(pnl.sales_revenue_paise)],
                vec!["Less: Sales Returns".into(), format_num_inr(-pnl.sales_returns_paise)],
                vec!["Net Revenue".into(), format_num_inr(pnl.net_revenue_paise)],
                vec!["Less: Cost of Sold Goods (COGS)".into(), format_num_inr(-pnl.cogs_paise)],
                vec!["Gross Profit".into(), format_num_inr(pnl.gross_profit_paise)],
                vec!["Other Income (Freight Recovered)".into(), format_num_inr(pnl.other_income_paise)],
            ];
            let mut exp_rows: Vec<Vec<String>> = pnl
                .operating_expenses
                .iter()
                .map(|e| vec![e.name.clone(), format_num_inr(e.amount_paise)])
                .collect();
            exp_rows.push(vec!["Total Operating Expenses".into(), format_num_inr(pnl.total_operating_expenses_paise)]);
            exp_rows.push(vec!["NET PROFIT".into(), format_num_inr(pnl.net_profit_paise)]);
            let mut summary = vec![format!(
                "Net Revenue: {} | COGS: {} | Gross Profit: {} | OpEx: {} | Net Profit: {}",
                format_inr_plain(pnl.net_revenue_paise),
                format_inr_plain(pnl.cogs_paise),
                format_inr_plain(pnl.gross_profit_paise),
                format_inr_plain(pnl.total_operating_expenses_paise),
                format_inr_plain(pnl.net_profit_paise),
            )];
            if let Some(ref w) = pnl.completeness_warning {
                summary.push(format!("Notice: {w}"));
            }
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_profit_and_loss_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "PROFIT & LOSS STATEMENT".into(),
                period_label: format!("{} to {}", pnl.start_date, pnl.end_date),
                generated_at: gen,
                summary_lines: summary,
                sections: vec![
                    PdfSection {
                        heading: "Trading & Gross Profit".into(),
                        cols: vec![
                            PdfCol { header: "Line Item", x_mm: 12.0, max_chars: 72, bold: true },
                            PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
                        ],
                        rows: inc_rows,
                        totals: None,
                        empty_note: "No revenue rows.",
                    },
                    PdfSection {
                        heading: "Operating Expenses & Net Profit".into(),
                        cols: vec![
                            PdfCol { header: "Account / Summary", x_mm: 12.0, max_chars: 72, bold: true },
                            PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
                        ],
                        rows: exp_rows,
                        totals: None,
                        empty_note: "No operating expenses.",
                    },
                ],
            }))
        }
        "bs" => {
            let bs = accounting::get_balance_sheet(conn, ed)?;
            let total_liab_eq_profit = bs.total_liabilities_paise + bs.total_equity_and_profit_paise;
            let assets_rows: Vec<Vec<String>> = bs.assets.iter().map(|a| vec![a.name.clone(), format_num_inr(a.amount_paise)]).collect();
            let mut liab_eq_rows: Vec<Vec<String>> = bs
                .liabilities
                .iter()
                .map(|l| vec![format!("[Liability] {}", l.name), format_num_inr(l.amount_paise)])
                .collect();
            for eq in &bs.equity {
                liab_eq_rows.push(vec![format!("[Equity] {}", eq.name), format_num_inr(eq.amount_paise)]);
            }
            liab_eq_rows.push(vec!["[Profit] Current Period Net Profit".into(), format_num_inr(bs.current_net_profit_paise)]);
            let mut summary = vec![format!(
                "Balanced: {} | Assets: {} | Liabilities + Equity + Profit: {} | Difference: {}",
                if bs.is_balanced { "YES" } else { "NO" },
                format_inr_plain(bs.total_assets_paise),
                format_inr_plain(total_liab_eq_profit),
                format_inr_plain(bs.difference_paise),
            )];
            if let Some(ref w) = bs.completeness_warning {
                summary.push(format!("Notice: {w}"));
            }
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_balance_sheet_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "BALANCE SHEET".into(),
                period_label: format!("As of {}", bs.as_of_date),
                generated_at: gen,
                summary_lines: summary,
                sections: vec![
                    PdfSection {
                        heading: "Assets".into(),
                        cols: vec![
                            PdfCol { header: "Asset Account", x_mm: 12.0, max_chars: 72, bold: true },
                            PdfCol { header: "Balance (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
                        ],
                        rows: assets_rows,
                        totals: Some(vec!["TOTAL ASSETS".into(), format_num_inr(bs.total_assets_paise)]),
                        empty_note: "No assets.",
                    },
                    PdfSection {
                        heading: "Liabilities, Equity & Current Profit".into(),
                        cols: vec![
                            PdfCol { header: "Liability / Equity Account", x_mm: 12.0, max_chars: 72, bold: true },
                            PdfCol { header: "Balance (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
                        ],
                        rows: liab_eq_rows,
                        totals: Some(vec![
                            "TOTAL LIAB + EQUITY + PROFIT".into(),
                            format_num_inr(total_liab_eq_profit),
                        ]),
                        empty_note: "No liabilities or equity.",
                    },
                ],
            }))
        }
        "cashflow" => {
            let cf = accounting::get_cash_flow_statement(conn, sd, ed)?;
            let rows = cf
                .breakdown
                .iter()
                .map(|b| vec![b.name.clone(), format_num_inr(b.amount_paise)])
                .collect();
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_cash_flow_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "CASH FLOW STATEMENT".into(),
                period_label: format!("{} to {}", cf.start_date, cf.end_date),
                generated_at: gen,
                summary_lines: vec![
                    format!(
                        "Inflows: {} | Outflows: {} | Net Cash Flow: {}",
                        format_inr_plain(cf.cash_inflows_paise),
                        format_inr_plain(cf.cash_outflows_paise),
                        format_inr_plain(cf.net_cash_flow_paise)
                    ),
                    format!(
                        "Closing Cash in Hand: {} | Bank & UPI: {} | Total Liquid Balance: {}",
                        format_inr_plain(cf.cash_in_hand_paise),
                        format_inr_plain(cf.bank_and_upi_paise),
                        format_inr_plain(cf.total_cash_and_bank_paise)
                    ),
                ],
                sections: vec![PdfSection {
                    heading: "Cashflow Breakdown by Source".into(),
                    cols: vec![
                        PdfCol { header: "Category / Source", x_mm: 12.0, max_chars: 72, bold: true },
                        PdfCol { header: "Net Flow (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
                    ],
                    rows,
                    totals: Some(vec!["NET CASH FLOW".into(), format_num_inr(cf.net_cash_flow_paise)]),
                    empty_note: "No cashflow movements in period.",
                }],
            }))
        }
        "daybook" => {
            let entries = fetch_all_daybook(conn, input)?;
            let mut tot_dr = 0i64;
            let mut tot_cr = 0i64;
            let mut rows = Vec::new();
            for je in &entries {
                let mut parts = Vec::new();
                for l in &je.lines {
                    if !je.is_reversed {
                        tot_dr += l.debit_paise;
                        tot_cr += l.credit_paise;
                    }
                    let side = if l.debit_paise > 0 {
                        format!("Dr {}", format_num_inr(l.debit_paise))
                    } else {
                        format!("Cr {}", format_num_inr(l.credit_paise))
                    };
                    parts.push(format!("{} {}", l.account_name, side));
                }
                let je_sum: i64 = je.lines.iter().map(|l| l.debit_paise).sum();
                rows.push(vec![
                    je.entry_date.clone(),
                    format!("#{}", je.entry_no),
                    format!("{}{}", je.source_type, if je.is_reversed { " [REV]" } else { "" }),
                    format!("{} | {}", je.narration, parts.join("; ")),
                    format_num_inr(je_sum),
                ]);
            }
            let period = format_period_label(sd, ed);
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_day_book_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "GENERAL DAY BOOK (JOURNAL VOUCHERS)".into(),
                period_label: period,
                generated_at: gen,
                summary_lines: vec![format!(
                    "Journal Entries: {} | Total Debits: {} | Total Credits: {}",
                    entries.len(),
                    format_inr_plain(tot_dr),
                    format_inr_plain(tot_cr)
                )],
                sections: vec![PdfSection {
                    heading: format!("Journal Entries ({})", entries.len()),
                    cols: vec![
                        PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                        PdfCol { header: "Vch", x_mm: 30.0, max_chars: 8, bold: false },
                        PdfCol { header: "Source", x_mm: 46.0, max_chars: 14, bold: false },
                        PdfCol { header: "Narration & Account Postings", x_mm: 74.0, max_chars: 52, bold: false },
                        PdfCol { header: "Amount (Rs.)", x_mm: 170.0, max_chars: 14, bold: true },
                    ],
                    rows,
                    totals: Some(vec![
                        "TOTAL".into(),
                        format!("{} vch", entries.len()),
                        "".into(),
                        "All Dr = All Cr (active vouchers)".into(),
                        format_num_inr(tot_dr),
                    ]),
                    empty_note: "No journal vouchers found.",
                }],
            }))
        }
        "gl" => {
            let acc_id = input
                .account_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("Account ID is required for Account Ledger export".into()))?;
            let gl = accounting::get_general_ledger(conn, acc_id, sd, ed)?;
            let mut tot_dr = 0i64;
            let mut tot_cr = 0i64;
            let mut rows = vec![vec![
                "OPENING".into(),
                "-".into(),
                "OPENING B/F".into(),
                "-".into(),
                "-".into(),
                format_num_inr(gl.opening_balance_paise),
            ]];
            for l in &gl.lines {
                tot_dr += l.debit_paise;
                tot_cr += l.credit_paise;
                rows.push(vec![
                    l.entry_date.clone(),
                    format!("#{}", l.entry_no),
                    format!("{} | {}", l.source_type, l.narration),
                    if l.debit_paise > 0 { format_num_inr(l.debit_paise) } else { "-".into() },
                    if l.credit_paise > 0 { format_num_inr(l.credit_paise) } else { "-".into() },
                    format_num_inr(l.running_balance_paise),
                ]);
            }
            let slug = sanitize_slug(&gl.account.name);
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_account_ledger_{}_{}.pdf", slug, Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: format!("ACCOUNT STATEMENT — {} ({})", gl.account.name, gl.account.code),
                period_label: format_period_label(sd, ed),
                generated_at: gen,
                summary_lines: vec![format!(
                    "Account Type: {} | Opening: {} | Debits: {} | Credits: {} | Closing: {}",
                    gl.account.account_type,
                    format_inr_plain(gl.opening_balance_paise),
                    format_inr_plain(tot_dr),
                    format_inr_plain(tot_cr),
                    format_inr_plain(gl.closing_balance_paise),
                )],
                sections: vec![PdfSection {
                    heading: format!("Account Ledger Entries ({})", gl.lines.len()),
                    cols: vec![
                        PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                        PdfCol { header: "Vch", x_mm: 30.0, max_chars: 7, bold: false },
                        PdfCol { header: "Narration / Source", x_mm: 44.0, max_chars: 46, bold: false },
                        PdfCol { header: "Debit (Rs.)", x_mm: 130.0, max_chars: 13, bold: false },
                        PdfCol { header: "Credit (Rs.)", x_mm: 152.0, max_chars: 13, bold: false },
                        PdfCol { header: "Balance (Rs.)", x_mm: 175.0, max_chars: 14, bold: true },
                    ],
                    rows,
                    totals: Some(vec![
                        "CLOSING".into(),
                        "".into(),
                        "Closing Account Balance".into(),
                        format_num_inr(tot_dr),
                        format_num_inr(tot_cr),
                        format_num_inr(gl.closing_balance_paise),
                    ]),
                    empty_note: "No ledger entries for this account.",
                }],
            }))
        }
        "coa" => {
            let accs = accounting::list_accounts(conn)?;
            let rows = accs
                .iter()
                .map(|a| {
                    vec![
                        a.code.clone(),
                        a.name.clone(),
                        a.account_type.clone(),
                        a.sub_type.clone(),
                        if a.is_system { "System".into() } else { "Custom".into() },
                    ]
                })
                .collect();
            Ok(render_pdf_report(PdfReportSpec {
                filename: format!("aquasync_chart_of_accounts_{}.pdf", Utc::now().format("%Y%m%d")),
                biz_name: biz.name,
                biz_gst: biz.gst_number,
                title: "CHART OF ACCOUNTS".into(),
                period_label: "Current Active Accounts".into(),
                generated_at: gen,
                summary_lines: vec![format!("Total Accounts: {}", accs.len())],
                sections: vec![PdfSection {
                    heading: format!("Accounts ({})", accs.len()),
                    cols: vec![
                        PdfCol { header: "Code", x_mm: 12.0, max_chars: 12, bold: false },
                        PdfCol { header: "Account Name", x_mm: 34.0, max_chars: 44, bold: true },
                        PdfCol { header: "Type", x_mm: 116.0, max_chars: 14, bold: false },
                        PdfCol { header: "Sub Type", x_mm: 144.0, max_chars: 18, bold: false },
                        PdfCol { header: "Origin", x_mm: 178.0, max_chars: 10, bold: false },
                    ],
                    rows,
                    totals: None,
                    empty_note: "No accounts found.",
                }],
            }))
        }
        _ => Err(AppError::Validation(format!(
            "Unsupported accounting reportKind '{}'",
            input.report_kind
        ))),
    }
}

pub fn export_accounting_xlsx(conn: &Connection, input: &AccountingExportInput) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let kind = input.report_kind.trim().to_ascii_lowercase();
    let gen = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let sd = input.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let ed = input.end_date.as_deref().map(str::trim).filter(|s| !s.is_empty());

    match kind.as_str() {
        "tb" => {
            let tb = accounting::get_trial_balance(conn, ed)?;
            let rows = tb
                .rows
                .iter()
                .map(|r| {
                    vec![
                        XlsxCell::Text(r.code.clone()),
                        XlsxCell::Text(r.name.clone()),
                        XlsxCell::Text(r.account_type.clone()),
                        XlsxCell::InrPaise(r.debit_paise),
                        XlsxCell::InrPaise(r.credit_paise),
                    ]
                })
                .collect();
            render_xlsx_report(
                format!("aquasync_trial_balance_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Trial Balance".into(),
                    title: format!("{} — Trial Balance", biz.name),
                    subtitle: format!("As of: {} | Balanced: {} | Generated: {}", tb.as_of_date, tb.is_balanced, gen),
                    widths: vec![12.0, 36.0, 14.0, 18.0, 18.0],
                    headers: vec!["Code", "Account Name", "Type", "Debit (INR)", "Credit (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("TOTAL".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::InrPaise(tb.total_debits_paise),
                        XlsxCell::InrPaise(tb.total_credits_paise),
                    ]),
                    empty_note: "No trial balance balances.",
                }],
            )
        }
        "pnl" => {
            let pnl = accounting::get_profit_and_loss(conn, sd, ed)?;
            let mut rows = vec![
                vec![XlsxCell::Text("Trading".into()), XlsxCell::Text("Sales Revenue".into()), XlsxCell::InrPaise(pnl.sales_revenue_paise)],
                vec![XlsxCell::Text("Trading".into()), XlsxCell::Text("Less: Sales Returns".into()), XlsxCell::InrPaise(-pnl.sales_returns_paise)],
                vec![XlsxCell::Text("Trading".into()), XlsxCell::Text("Net Revenue".into()), XlsxCell::InrPaise(pnl.net_revenue_paise)],
                vec![XlsxCell::Text("Trading".into()), XlsxCell::Text("Less: Cost of Sold Goods (COGS)".into()), XlsxCell::InrPaise(-pnl.cogs_paise)],
                vec![XlsxCell::Text("Trading".into()), XlsxCell::Text("Gross Profit".into()), XlsxCell::InrPaise(pnl.gross_profit_paise)],
                vec![XlsxCell::Text("Other".into()), XlsxCell::Text("Other Income (Freight Recovered)".into()), XlsxCell::InrPaise(pnl.other_income_paise)],
            ];
            for e in &pnl.operating_expenses {
                rows.push(vec![
                    XlsxCell::Text("Operating Expense".into()),
                    XlsxCell::Text(e.name.clone()),
                    XlsxCell::InrPaise(e.amount_paise),
                ]);
            }
            rows.push(vec![
                XlsxCell::Text("Summary".into()),
                XlsxCell::Text("Total Operating Expenses".into()),
                XlsxCell::InrPaise(pnl.total_operating_expenses_paise),
            ]);
            render_xlsx_report(
                format!("aquasync_profit_and_loss_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Profit & Loss".into(),
                    title: format!("{} — Profit & Loss Statement", biz.name),
                    subtitle: format!("Period: {} to {} | Generated: {}", pnl.start_date, pnl.end_date, gen),
                    widths: vec![20.0, 38.0, 18.0],
                    headers: vec!["Section", "Account / Line Item", "Amount (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("NET PROFIT".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::InrPaise(pnl.net_profit_paise),
                    ]),
                    empty_note: "No P&L data.",
                }],
            )
        }
        "bs" => {
            let bs = accounting::get_balance_sheet(conn, ed)?;
            let mut rows: Vec<Vec<XlsxCell>> = bs
                .assets
                .iter()
                .map(|a| vec![XlsxCell::Text("Asset".into()), XlsxCell::Text(a.name.clone()), XlsxCell::InrPaise(a.amount_paise)])
                .collect();
            for l in &bs.liabilities {
                rows.push(vec![XlsxCell::Text("Liability".into()), XlsxCell::Text(l.name.clone()), XlsxCell::InrPaise(l.amount_paise)]);
            }
            for e in &bs.equity {
                rows.push(vec![XlsxCell::Text("Equity".into()), XlsxCell::Text(e.name.clone()), XlsxCell::InrPaise(e.amount_paise)]);
            }
            rows.push(vec![XlsxCell::Text("Profit".into()), XlsxCell::Text("Current Period Net Profit".into()), XlsxCell::InrPaise(bs.current_net_profit_paise)]);
            render_xlsx_report(
                format!("aquasync_balance_sheet_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Balance Sheet".into(),
                    title: format!("{} — Balance Sheet", biz.name),
                    subtitle: format!(
                        "As of: {} | Balanced: {} (Assets={}, Liab+Eq+Profit={})",
                        bs.as_of_date,
                        bs.is_balanced,
                        format_inr_plain(bs.total_assets_paise),
                        format_inr_plain(bs.total_liabilities_paise + bs.total_equity_and_profit_paise)
                    ),
                    widths: vec![16.0, 38.0, 18.0],
                    headers: vec!["Section", "Account", "Balance (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("ASSETS TOTAL".into()),
                        XlsxCell::Text(format!(
                            "Liab+Eq+Profit: {}",
                            format_inr_plain(bs.total_liabilities_paise + bs.total_equity_and_profit_paise)
                        )),
                        XlsxCell::InrPaise(bs.total_assets_paise),
                    ]),
                    empty_note: "No balance sheet data.",
                }],
            )
        }
        "cashflow" => {
            let cf = accounting::get_cash_flow_statement(conn, sd, ed)?;
            let mut rows: Vec<Vec<XlsxCell>> = vec![
                vec![XlsxCell::Text("Summary".into()), XlsxCell::Text("Total Cash Inflows".into()), XlsxCell::InrPaise(cf.cash_inflows_paise)],
                vec![XlsxCell::Text("Summary".into()), XlsxCell::Text("Total Cash Outflows".into()), XlsxCell::InrPaise(cf.cash_outflows_paise)],
                vec![XlsxCell::Text("Closing".into()), XlsxCell::Text("Cash in Hand".into()), XlsxCell::InrPaise(cf.cash_in_hand_paise)],
                vec![XlsxCell::Text("Closing".into()), XlsxCell::Text("Bank & UPI".into()), XlsxCell::InrPaise(cf.bank_and_upi_paise)],
                vec![XlsxCell::Text("Closing".into()), XlsxCell::Text("Total Cash & Bank".into()), XlsxCell::InrPaise(cf.total_cash_and_bank_paise)],
            ];
            for b in &cf.breakdown {
                rows.push(vec![
                    XlsxCell::Text("Breakdown".into()),
                    XlsxCell::Text(b.name.clone()),
                    XlsxCell::InrPaise(b.amount_paise),
                ]);
            }
            render_xlsx_report(
                format!("aquasync_cash_flow_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Cash Flow".into(),
                    title: format!("{} — Cash Flow Statement", biz.name),
                    subtitle: format!("Period: {} to {} | Generated: {}", cf.start_date, cf.end_date, gen),
                    widths: vec![16.0, 38.0, 18.0],
                    headers: vec!["Category", "Source / Balance", "Amount (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("NET CASH FLOW".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::InrPaise(cf.net_cash_flow_paise),
                    ]),
                    empty_note: "No cashflow data.",
                }],
            )
        }
        "daybook" => {
            let entries = fetch_all_daybook(conn, input)?;
            let mut rows = Vec::new();
            let mut tot_dr = 0i64;
            let mut tot_cr = 0i64;
            for je in &entries {
                for l in &je.lines {
                    if !je.is_reversed {
                        tot_dr += l.debit_paise;
                        tot_cr += l.credit_paise;
                    }
                    rows.push(vec![
                        XlsxCell::Date(je.entry_date.clone()),
                        XlsxCell::Int(je.entry_no),
                        XlsxCell::Text(je.source_type.clone()),
                        XlsxCell::Text(if je.is_reversed { "REVERSED".into() } else { "POSTED".into() }),
                        XlsxCell::Text(l.account_name.clone()),
                        XlsxCell::Text(l.party_name.clone().unwrap_or_default()),
                        XlsxCell::Text(je.narration.clone()),
                        XlsxCell::InrPaise(l.debit_paise),
                        XlsxCell::InrPaise(l.credit_paise),
                    ]);
                }
            }
            render_xlsx_report(
                format!("aquasync_day_book_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Day Book".into(),
                    title: format!("{} — General Day Book", biz.name),
                    subtitle: format!("Period: {} | Generated: {}", format_period_label(sd, ed), gen),
                    widths: vec![13.0, 10.0, 16.0, 10.0, 26.0, 22.0, 38.0, 15.0, 15.0],
                    headers: vec!["Date", "Voucher #", "Source", "Status", "Account", "Party", "Narration", "Debit (INR)", "Credit (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("TOTAL".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::InrPaise(tot_dr),
                        XlsxCell::InrPaise(tot_cr),
                    ]),
                    empty_note: "No daybook vouchers.",
                }],
            )
        }
        "gl" => {
            let acc_id = input
                .account_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("Account ID is required".into()))?;
            let gl = accounting::get_general_ledger(conn, acc_id, sd, ed)?;
            let mut rows = vec![vec![
                XlsxCell::Text("OPENING".into()),
                XlsxCell::Text("-".into()),
                XlsxCell::Text("OPENING B/F".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("Opening Balance".into()),
                XlsxCell::InrPaise(0),
                XlsxCell::InrPaise(0),
                XlsxCell::InrPaise(gl.opening_balance_paise),
            ]];
            let mut tot_dr = 0i64;
            let mut tot_cr = 0i64;
            for l in &gl.lines {
                tot_dr += l.debit_paise;
                tot_cr += l.credit_paise;
                rows.push(vec![
                    XlsxCell::Date(l.entry_date.clone()),
                    XlsxCell::Int(l.entry_no),
                    XlsxCell::Text(l.source_type.clone()),
                    XlsxCell::Text(l.party_name.clone().unwrap_or_default()),
                    XlsxCell::Text(l.narration.clone()),
                    XlsxCell::InrPaise(l.debit_paise),
                    XlsxCell::InrPaise(l.credit_paise),
                    XlsxCell::InrPaise(l.running_balance_paise),
                ]);
            }
            let slug = sanitize_slug(&gl.account.name);
            render_xlsx_report(
                format!("aquasync_account_ledger_{}_{}.xlsx", slug, Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Account Ledger".into(),
                    title: format!("{} — {} ({})", biz.name, gl.account.name, gl.account.code),
                    subtitle: format!("Period: {} | Type: {} | Generated: {}", format_period_label(sd, ed), gl.account.account_type, gen),
                    widths: vec![13.0, 10.0, 16.0, 22.0, 38.0, 15.0, 15.0, 16.0],
                    headers: vec!["Date", "Voucher #", "Source", "Party", "Narration", "Debit (INR)", "Credit (INR)", "Running Balance (INR)"],
                    rows,
                    totals: Some(vec![
                        XlsxCell::Text("CLOSING".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("".into()),
                        XlsxCell::Text("Closing Balance".into()),
                        XlsxCell::InrPaise(tot_dr),
                        XlsxCell::InrPaise(tot_cr),
                        XlsxCell::InrPaise(gl.closing_balance_paise),
                    ]),
                    empty_note: "No ledger entries.",
                }],
            )
        }
        "coa" => {
            let accs = accounting::list_accounts(conn)?;
            let rows = accs
                .iter()
                .map(|a| {
                    vec![
                        XlsxCell::Text(a.code.clone()),
                        XlsxCell::Text(a.name.clone()),
                        XlsxCell::Text(a.account_type.clone()),
                        XlsxCell::Text(a.sub_type.clone()),
                        XlsxCell::Text(if a.is_system { "System".into() } else { "Custom".into() }),
                    ]
                })
                .collect();
            render_xlsx_report(
                format!("aquasync_chart_of_accounts_{}.xlsx", Utc::now().format("%Y%m%d")),
                vec![XlsxSheetSpec {
                    name: "Chart of Accounts".into(),
                    title: format!("{} — Chart of Accounts", biz.name),
                    subtitle: format!("Generated: {}", gen),
                    widths: vec![14.0, 36.0, 16.0, 20.0, 12.0],
                    headers: vec!["Code", "Account Name", "Account Type", "Sub Type", "Origin"],
                    rows,
                    totals: None,
                    empty_note: "No accounts.",
                }],
            )
        }
        _ => Err(AppError::Validation(format!(
            "Unsupported accounting reportKind '{}'",
            input.report_kind
        ))),
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 5. ORDERS REGISTER & RETURNS REGISTER
// ═══════════════════════════════════════════════════════════════════════════

fn fetch_all_orders(conn: &Connection, filter: &OrdersExportFilter) -> AppResult<Vec<OrderRecord>> {
    let mut clauses = Vec::new();
    let mut vals: Vec<SqlValue> = Vec::new();
    if let Some(st) = filter.status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        vals.push(SqlValue::Text(st.to_string()));
        clauses.push(format!("status = ?{}", vals.len()));
    }
    if let Some(cid) = filter.customer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        vals.push(SqlValue::Text(cid.to_string()));
        clauses.push(format!("customer_id = ?{}", vals.len()));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT id FROM orders {where_sql} ORDER BY order_date_epoch_ms DESC, created_at DESC, id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let ids = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_order_detail(conn, &id)?);
    }
    Ok(out)
}

pub fn export_orders_pdf(conn: &Connection, filter: &OrdersExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let orders = fetch_all_orders(conn, filter)?;
    let mut tot_val = 0i64;
    let mut tot_adv = 0i64;
    let mut tot_disp = 0i64;
    let mut tot_rem = 0i64;
    let mut pending_cnt = 0i64;
    let mut rows = Vec::with_capacity(orders.len());

    for o in &orders {
        let is_open = matches!(
            o.status.as_str(),
            "PENDING" | "CONFIRMED" | "PARTIALLY_DISPATCHED"
        );
        if is_open {
            pending_cnt += 1;
        }
        let rem_val = if o.status == "CANCELLED" {
            0
        } else {
            (o.total_amount_paise - o.dispatched_amount_paise).max(0)
        };
        if o.status != "CANCELLED" {
            tot_val += o.total_amount_paise;
            tot_adv += o.advance_paid_paise;
            tot_disp += o.dispatched_amount_paise;
            tot_rem += rem_val;
        }
        let item_summary = o
            .items
            .iter()
            .map(|it| {
                format!(
                    "{} (Ord {} / Disp {} / Rem {})",
                    it.name,
                    format_qty(it.ordered_qty_milli),
                    format_qty(it.dispatched_qty_milli),
                    format_qty(it.remaining_qty_milli)
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        rows.push(vec![
            format!("{} ({})", o.order_no, o.order_date),
            o.customer_name.clone(),
            o.status.clone(),
            item_summary,
            format_num_inr(o.total_amount_paise),
            format_num_inr(o.advance_paid_paise),
            format_num_inr(rem_val),
        ]);
    }

    let status_lbl = filter
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("All Statuses");
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_orders_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "CUSTOMER ORDERS & DISPATCH REGISTER".into(),
        period_label: format!("Filter Status: {status_lbl}"),
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Orders Listed: {} (Open/Pending: {}) | Total Value (Excl Cancelled): {} | Advances: {} | Dispatched: {} | Remaining Backlog: {}",
            orders.len(), pending_cnt,
            format_inr_plain(tot_val), format_inr_plain(tot_adv),
            format_inr_plain(tot_disp), format_inr_plain(tot_rem)
        )],
        sections: vec![PdfSection {
            heading: format!("Orders ({} records)", orders.len()),
            cols: vec![
                PdfCol { header: "Order / Date", x_mm: 12.0, max_chars: 18, bold: true },
                PdfCol { header: "Customer", x_mm: 42.0, max_chars: 16, bold: false },
                PdfCol { header: "Status", x_mm: 70.0, max_chars: 14, bold: false },
                PdfCol { header: "Items (Ordered/Disp/Rem)", x_mm: 94.0, max_chars: 28, bold: false },
                PdfCol { header: "Total", x_mm: 140.0, max_chars: 12, bold: false },
                PdfCol { header: "Advance", x_mm: 160.0, max_chars: 12, bold: false },
                PdfCol { header: "Remaining", x_mm: 180.0, max_chars: 12, bold: true },
            ],
            rows,
            totals: Some(vec![
                "TOTAL (Active)".into(),
                format!("{} open", pending_cnt),
                "".into(),
                "".into(),
                format_num_inr(tot_val),
                format_num_inr(tot_adv),
                format_num_inr(tot_rem),
            ]),
            empty_note: "No orders matched the selected filter.",
        }],
    }))
}

pub fn export_orders_xlsx(conn: &Connection, filter: &OrdersExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let orders = fetch_all_orders(conn, filter)?;
    let (mut tot_val, mut tot_adv, mut tot_disp, mut tot_rem) = (0i64, 0, 0, 0);
    let mut rows = Vec::new();
    for o in &orders {
        let rem_val = if o.status == "CANCELLED" {
            0
        } else {
            (o.total_amount_paise - o.dispatched_amount_paise).max(0)
        };
        if o.status != "CANCELLED" {
            tot_val += o.total_amount_paise;
            tot_adv += o.advance_paid_paise;
            tot_disp += o.dispatched_amount_paise;
            tot_rem += rem_val;
        }
        let ord_q: i64 = o.items.iter().map(|i| i.ordered_qty_milli).sum();
        let disp_q: i64 = o.items.iter().map(|i| i.dispatched_qty_milli).sum();
        let rem_q: i64 = o.items.iter().map(|i| i.remaining_qty_milli).sum();
        let item_summary = o
            .items
            .iter()
            .map(|it| {
                format!(
                    "{} (Ord {} / Disp {} / Rem {} @ {})",
                    it.name,
                    format_qty(it.ordered_qty_milli),
                    format_qty(it.dispatched_qty_milli),
                    format_qty(it.remaining_qty_milli),
                    format_num_inr(it.agreed_price_paise)
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        rows.push(vec![
            XlsxCell::Text(o.order_no.clone()),
            XlsxCell::Date(o.order_date.clone()),
            XlsxCell::Text(o.customer_name.clone()),
            XlsxCell::Text(o.status.clone()),
            XlsxCell::Text(o.expected_delivery_date.clone()),
            XlsxCell::Text(item_summary),
            XlsxCell::QtyMilli(ord_q),
            XlsxCell::QtyMilli(disp_q),
            XlsxCell::QtyMilli(rem_q),
            XlsxCell::InrPaise(o.total_amount_paise),
            XlsxCell::InrPaise(o.advance_paid_paise),
            XlsxCell::InrPaise(o.dispatched_amount_paise),
            XlsxCell::InrPaise(rem_val),
            XlsxCell::Int(o.dispatches.len() as i64),
            XlsxCell::Text(o.notes.clone()),
        ]);
    }
    let status_lbl = filter.status.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("All Statuses");
    render_xlsx_report(
        format!("aquasync_orders_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Orders Register".into(),
            title: format!("{} — Customer Orders & Dispatches", biz.name),
            subtitle: format!("Status Filter: {} | Generated: {} (Cancelled excluded from value totals)", status_lbl, Utc::now().format("%Y-%m-%d %H:%M UTC")),
            widths: vec![16.0, 13.0, 24.0, 18.0, 14.0, 42.0, 12.0, 12.0, 12.0, 15.0, 14.0, 15.0, 15.0, 11.0, 22.0],
            headers: vec![
                "Order No", "Order Date", "Customer", "Status", "Expected Date", "Items",
                "Ordered Qty", "Dispatched Qty", "Remaining Qty",
                "Order Total (INR)", "Advance Paid (INR)", "Dispatched (INR)", "Remaining Val (INR)",
                "Dispatches", "Notes",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("ACTIVE TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(tot_val),
                XlsxCell::InrPaise(tot_adv),
                XlsxCell::InrPaise(tot_disp),
                XlsxCell::InrPaise(tot_rem),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No orders matched.",
        }],
    )
}

struct ReturnRow {
    tx_date: String,
    category: String,
    party_name: String,
    doc_kind: String,
    linked_sale_tx_id: String,
    items_summary: String,
    amount_paise: i64,
    cost_paise: i64,
    is_reversed: bool,
    notes: String,
}

fn fetch_returns_for_export(conn: &Connection, filter: &ReturnsExportFilter) -> AppResult<Vec<ReturnRow>> {
    let (_, _, start_ms, end_ms) =
        validate_optional_date_range(filter.start_date.as_deref(), filter.end_date.as_deref())?;
    let kind = filter.return_kind.as_deref().map(str::trim).unwrap_or("ALL");
    let mut clauses = Vec::new();
    match kind {
        "SALES_RETURN" => clauses.push("t.category = 'SALES_RETURN'".to_string()),
        "PURCHASE_RETURN" => clauses.push("t.category = 'PURCHASE_RETURN'".to_string()),
        _ => clauses.push("t.category IN ('SALES_RETURN', 'PURCHASE_RETURN')".to_string()),
    }
    let mut vals: Vec<SqlValue> = Vec::new();
    if let Some(sms) = start_ms {
        vals.push(SqlValue::Integer(sms));
        clauses.push(format!("t.tx_date_epoch_ms >= ?{}", vals.len()));
    }
    if let Some(ems) = end_ms {
        vals.push(SqlValue::Integer(ems));
        clauses.push(format!("t.tx_date_epoch_ms < ?{}", vals.len()));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));
    let sql = format!(
        "SELECT t.id, t.tx_date, t.category, c.name, t.doc_kind,
                COALESCE(t.linked_sale_tx_id, ''), t.amount_paise, t.total_cogs_paise,
                t.is_reversed, t.notes
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let raw = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)? != 0,
                r.get::<_, String>(9)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(raw.len());
    for (id, tx_date, cat, party, dk, linked, amt, cost, rev, notes) in raw {
        let items_summary = load_tx_items_summary(conn, &id)?;
        out.push(ReturnRow {
            tx_date,
            category: cat,
            party_name: party,
            doc_kind: dk,
            linked_sale_tx_id: linked,
            items_summary,
            amount_paise: amt,
            cost_paise: cost,
            is_reversed: rev,
            notes,
        });
    }
    Ok(out)
}

pub fn export_returns_pdf(conn: &Connection, filter: &ReturnsExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let list = fetch_returns_for_export(conn, filter)?;
    let (mut sr_tot, mut pr_tot, mut cost_tot) = (0i64, 0i64, 0i64);
    let mut rows = Vec::with_capacity(list.len());
    for r in &list {
        if !r.is_reversed {
            if r.category == "SALES_RETURN" {
                sr_tot += r.amount_paise;
            } else {
                pr_tot += r.amount_paise;
            }
            cost_tot += r.cost_paise;
        }
        let cond = if r.is_reversed {
            "REVERSED"
        } else if r.doc_kind == "SALES_RETURN_DAMAGED" {
            "Damaged (Write-off)"
        } else if r.category == "SALES_RETURN" {
            "Usable (Restored)"
        } else {
            "Returned to Supplier"
        };
        let orig_ref = if r.linked_sale_tx_id.is_empty() {
            "-".into()
        } else {
            r.linked_sale_tx_id.chars().take(12).collect()
        };
        let kind_label = match r.category.as_str() {
            "SALES_RETURN" => "Sales Return",
            "PURCHASE_RETURN" => "Purchase Ret.",
            other => other,
        };
        rows.push(vec![
            r.tx_date.clone(),
            kind_label.into(),
            r.party_name.clone(),
            cond.into(),
            orig_ref,
            r.items_summary.clone(),
            format_num_inr(r.amount_paise),
            format_num_inr(r.cost_paise),
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_returns_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "SALES & PURCHASE RETURNS REGISTER".into(),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Returns Listed: {} | Sales Returns Credit: {} | Purchase Returns Credit: {} | Stock Cost Impact: {}",
            list.len(),
            format_inr_plain(sr_tot),
            format_inr_plain(pr_tot),
            format_inr_plain(cost_tot)
        )],
        sections: vec![PdfSection {
            heading: format!("Returns ({} entries)", list.len()),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Kind", x_mm: 29.0, max_chars: 14, bold: false },
                PdfCol { header: "Party", x_mm: 52.0, max_chars: 15, bold: true },
                PdfCol { header: "Condition", x_mm: 78.0, max_chars: 15, bold: false },
                PdfCol { header: "Orig Ref", x_mm: 103.0, max_chars: 12, bold: false },
                PdfCol { header: "Returned Items", x_mm: 123.0, max_chars: 24, bold: false },
                PdfCol { header: "Credit (Rs.)", x_mm: 162.0, max_chars: 12, bold: true },
                PdfCol { header: "Cost", x_mm: 182.0, max_chars: 10, bold: false },
            ],
            rows,
            totals: Some(vec![
                "TOTAL".into(),
                format!("SR {}", format_num_inr(sr_tot)),
                format!("PR {}", format_num_inr(pr_tot)),
                "".into(),
                "".into(),
                "".into(),
                format_num_inr(sr_tot + pr_tot),
                format_num_inr(cost_tot),
            ]),
            empty_note: "No returns matched the selected filters.",
        }],
    }))
}

pub fn export_returns_xlsx(conn: &Connection, filter: &ReturnsExportFilter) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let list = fetch_returns_for_export(conn, filter)?;
    let (mut sr_tot, mut pr_tot, mut cost_tot) = (0i64, 0i64, 0i64);
    let mut rows = Vec::with_capacity(list.len());
    for r in &list {
        if !r.is_reversed {
            if r.category == "SALES_RETURN" {
                sr_tot += r.amount_paise;
            } else {
                pr_tot += r.amount_paise;
            }
            cost_tot += r.cost_paise;
        }
        rows.push(vec![
            XlsxCell::Date(r.tx_date.clone()),
            XlsxCell::Text(r.category.clone()),
            XlsxCell::Text(r.party_name.clone()),
            XlsxCell::Text(if r.is_reversed { "REVERSED".into() } else { r.doc_kind.clone() }),
            XlsxCell::Text(r.linked_sale_tx_id.clone()),
            XlsxCell::Text(r.items_summary.clone()),
            XlsxCell::InrPaise(r.amount_paise),
            XlsxCell::InrPaise(r.cost_paise),
            XlsxCell::Text(r.notes.clone()),
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("aquasync_returns_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Returns Register".into(),
            title: format!("{} — Sales & Purchase Returns Register", biz.name),
            subtitle: format!("Period: {} | Sales Returns: {} | Purchase Returns: {}", period, format_inr_plain(sr_tot), format_inr_plain(pr_tot)),
            widths: vec![13.0, 17.0, 24.0, 22.0, 22.0, 40.0, 16.0, 15.0, 24.0],
            headers: vec![
                "Date", "Return Kind", "Party", "Condition / DocKind", "Original Tx Ref",
                "Returned Items", "Financial Adjustment (INR)", "Stock Cost Impact (INR)", "Notes",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("TOTAL".into()),
                XlsxCell::Text(format!("SR: {} | PR: {}", format_num_inr(sr_tot), format_num_inr(pr_tot))),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(sr_tot + pr_tot),
                XlsxCell::InrPaise(cost_tot),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No returns matched.",
        }],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 6. ANALYTICS KPI & PROFITABILITY REPORT
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_analytics_pdf(conn: &Connection, timeframe: &str) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let tf = if timeframe.trim().is_empty() { "30d" } else { timeframe.trim() };
    let data = analytics::get_advanced_analytics(conn, tf)?;
    let dash = analytics::get_dashboard_stats(conn)?;

    let prod_rows = data
        .product_profitability
        .iter()
        .map(|p| {
            vec![
                p.name.clone(),
                format_qty(p.sold_qty_milli),
                format_num_inr(p.revenue_paise),
                format_num_inr(p.cogs_paise),
                format_num_inr(p.gross_profit_paise),
                format!("{:.2}%", p.gross_margin_bps as f64 / 100.0),
                p.uncosted_lines.to_string(),
            ]
        })
        .collect();
    let cust_rows = data
        .top_customers
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                format_num_inr(c.total_purchase_paise),
                format_num_inr(c.current_due_paise),
            ]
        })
        .collect();
    let trend_rows = data
        .trend_data
        .iter()
        .map(|t| {
            vec![
                t.date.clone(),
                format_num_inr(t.revenue_paise),
                format_num_inr(t.expenses_paise),
                format_num_inr(t.profit_paise),
            ]
        })
        .collect();

    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("aquasync_analytics_{}_{}.pdf", sanitize_slug(tf), Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("BUSINESS ANALYTICS & PROFITABILITY REPORT ({})", tf.to_ascii_uppercase()),
        period_label: format!("Timeframe: {tf}"),
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![
            format!(
                "Sales Revenue: {} (Costed: {}, Uncosted: {}) | COGS: {} | Gross Profit: {} ({:.2}%)",
                format_inr_plain(data.total_revenue_paise),
                format_inr_plain(data.costed_revenue_paise),
                format_inr_plain(data.uncosted_revenue_paise),
                format_inr_plain(data.total_cogs_paise),
                format_inr_plain(data.gross_profit_paise),
                data.gross_margin_pct,
            ),
            format!(
                "OpEx: {} | Net Profit: {} | Receivables: {} | Supplier Payables: {} | Stock Value: {}",
                format_inr_plain(data.operating_expenses_paise),
                format_inr_plain(data.net_profit_paise),
                format_inr_plain(data.total_receivables_paise),
                format_inr_plain(data.supplier_payables_paise),
                format_inr_plain(dash.total_stock_value_paise),
            ),
            format!(
                "Cash In: {} | Cash Out: {} | Net Cash Flow: {} ({})",
                format_inr_plain(data.cash_in_paise),
                format_inr_plain(data.cash_out_paise),
                format_inr_plain(data.current_cash_flow_paise),
                data.cash_flow_status
            ),
        ],
        sections: vec![
            PdfSection {
                heading: format!("Product Profitability ({} items)", data.product_profitability.len()),
                cols: vec![
                    PdfCol { header: "Product", x_mm: 12.0, max_chars: 26, bold: true },
                    PdfCol { header: "Sold Qty", x_mm: 60.0, max_chars: 10, bold: false },
                    PdfCol { header: "Revenue", x_mm: 82.0, max_chars: 13, bold: false },
                    PdfCol { header: "COGS", x_mm: 108.0, max_chars: 13, bold: false },
                    PdfCol { header: "Gross Profit", x_mm: 134.0, max_chars: 13, bold: true },
                    PdfCol { header: "Margin", x_mm: 162.0, max_chars: 9, bold: false },
                    PdfCol { header: "Uncosted", x_mm: 180.0, max_chars: 8, bold: false },
                ],
                rows: prod_rows,
                totals: None,
                empty_note: "No product sales in selected timeframe.",
            },
            PdfSection {
                heading: format!("Top Customers ({})", data.top_customers.len()),
                cols: vec![
                    PdfCol { header: "Customer", x_mm: 12.0, max_chars: 40, bold: true },
                    PdfCol { header: "Total Purchase (Rs.)", x_mm: 120.0, max_chars: 16, bold: false },
                    PdfCol { header: "Current Due (Rs.)", x_mm: 160.0, max_chars: 16, bold: false },
                ],
                rows: cust_rows,
                totals: None,
                empty_note: "No customer analytics.",
            },
            PdfSection {
                heading: format!("Revenue & Expense Trend ({} points)", data.trend_data.len()),
                cols: vec![
                    PdfCol { header: "Date", x_mm: 12.0, max_chars: 14, bold: false },
                    PdfCol { header: "Revenue (Rs.)", x_mm: 60.0, max_chars: 16, bold: false },
                    PdfCol { header: "Expenses (Rs.)", x_mm: 110.0, max_chars: 16, bold: false },
                    PdfCol { header: "Profit (Rs.)", x_mm: 160.0, max_chars: 16, bold: true },
                ],
                rows: trend_rows,
                totals: None,
                empty_note: "No trend points.",
            },
        ],
    }))
}

pub fn export_analytics_xlsx(conn: &Connection, timeframe: &str) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let tf = if timeframe.trim().is_empty() { "30d" } else { timeframe.trim() };
    let data = analytics::get_advanced_analytics(conn, tf)?;
    let dash = analytics::get_dashboard_stats(conn)?;
    let gen = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();

    let kpi_rows = vec![
        vec![XlsxCell::Text("Sales Revenue (INR)".into()), XlsxCell::InrPaise(data.total_revenue_paise)],
        vec![XlsxCell::Text("Costed Revenue (INR)".into()), XlsxCell::InrPaise(data.costed_revenue_paise)],
        vec![XlsxCell::Text("Uncosted Revenue (INR)".into()), XlsxCell::InrPaise(data.uncosted_revenue_paise)],
        vec![XlsxCell::Text("Total COGS (INR)".into()), XlsxCell::InrPaise(data.total_cogs_paise)],
        vec![XlsxCell::Text("Gross Profit (INR)".into()), XlsxCell::InrPaise(data.gross_profit_paise)],
        vec![XlsxCell::Text("Gross Margin (%)".into()), XlsxCell::Float(data.gross_margin_pct)],
        vec![XlsxCell::Text("Operating Expenses (INR)".into()), XlsxCell::InrPaise(data.operating_expenses_paise)],
        vec![XlsxCell::Text("Net Profit (INR)".into()), XlsxCell::InrPaise(data.net_profit_paise)],
        vec![XlsxCell::Text("Total Receivables (INR)".into()), XlsxCell::InrPaise(data.total_receivables_paise)],
        vec![XlsxCell::Text("Supplier Payables (INR)".into()), XlsxCell::InrPaise(data.supplier_payables_paise)],
        vec![XlsxCell::Text("Warehouse Stock Value (INR)".into()), XlsxCell::InrPaise(dash.total_stock_value_paise)],
        vec![XlsxCell::Text("Cash In (INR)".into()), XlsxCell::InrPaise(data.cash_in_paise)],
        vec![XlsxCell::Text("Cash Out (INR)".into()), XlsxCell::InrPaise(data.cash_out_paise)],
        vec![XlsxCell::Text("Net Cash Flow (INR)".into()), XlsxCell::InrPaise(data.current_cash_flow_paise)],
    ];

    let prod_rows = data
        .product_profitability
        .iter()
        .map(|p| {
            vec![
                XlsxCell::Text(p.name.clone()),
                XlsxCell::QtyMilli(p.sold_qty_milli),
                XlsxCell::InrPaise(p.revenue_paise),
                XlsxCell::InrPaise(p.cogs_paise),
                XlsxCell::InrPaise(p.gross_profit_paise),
                XlsxCell::Float(p.gross_margin_bps as f64 / 100.0),
                XlsxCell::Int(p.uncosted_lines),
                XlsxCell::InrPaise(p.current_avg_cost_paise),
            ]
        })
        .collect();

    let trend_rows = data
        .trend_data
        .iter()
        .map(|t| {
            vec![
                XlsxCell::Date(t.date.clone()),
                XlsxCell::InrPaise(t.revenue_paise),
                XlsxCell::InrPaise(t.expenses_paise),
                XlsxCell::InrPaise(t.profit_paise),
            ]
        })
        .collect();

    let cust_rows = data
        .top_customers
        .iter()
        .map(|c| {
            vec![
                XlsxCell::Text(c.name.clone()),
                XlsxCell::InrPaise(c.total_purchase_paise),
                XlsxCell::InrPaise(c.current_due_paise),
            ]
        })
        .collect();

    render_xlsx_report(
        format!("aquasync_analytics_{}_{}.xlsx", sanitize_slug(tf), Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "KPI Summary".into(),
                title: format!("{} — Business Analytics KPI Summary ({})", biz.name, tf),
                subtitle: format!("Generated: {} | Cashflow Status: {}", gen, data.cash_flow_status),
                widths: vec![30.0, 20.0],
                headers: vec!["KPI Metric", "Value"],
                rows: kpi_rows,
                totals: None,
                empty_note: "No KPI metrics.",
            },
            XlsxSheetSpec {
                name: "Product Profitability".into(),
                title: format!("{} — Product Profitability ({})", biz.name, tf),
                subtitle: format!("Generated: {}", gen),
                widths: vec![28.0, 12.0, 16.0, 16.0, 16.0, 12.0, 12.0, 15.0],
                headers: vec!["Product", "Sold Qty", "Revenue (INR)", "COGS (INR)", "Gross Profit (INR)", "Margin %", "Uncosted Lines", "Avg Cost (INR)"],
                rows: prod_rows,
                totals: None,
                empty_note: "No product sales.",
            },
            XlsxSheetSpec {
                name: "Trends".into(),
                title: format!("{} — Revenue & Expense Trends ({})", biz.name, tf),
                subtitle: format!("Generated: {}", gen),
                widths: vec![13.0, 16.0, 16.0, 16.0],
                headers: vec!["Date", "Revenue (INR)", "Expenses (INR)", "Profit (INR)"],
                rows: trend_rows,
                totals: None,
                empty_note: "No trend points.",
            },
            XlsxSheetSpec {
                name: "Top Customers".into(),
                title: format!("{} — Top Customers ({})", biz.name, tf),
                subtitle: format!("Generated: {}", gen),
                widths: vec![28.0, 18.0, 18.0],
                headers: vec!["Customer", "Total Purchase (INR)", "Current Due (INR)"],
                rows: cust_rows,
                totals: None,
                empty_note: "No customer rows.",
            },
        ],
    )
}
