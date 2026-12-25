//! Standardized read-only PDF (`pdf-writer`) and Excel (`rust_xlsxwriter`) report exporters
//! across all Hisab Desktop modules: Sales, Payments, Expenses, Payroll, Worker Statements, and Analysis.
//!
//! Uses AquaSync's verified A4 `pdf-writer` millimeter geometry and `rust_xlsxwriter` formatting.

use crate::error::{AppError, AppResult};
use crate::models::{
    AnalysisExportInput, DateRangeFilter, ExpenseFilter, ExportResult, TransactionFilter,
};
use crate::services::analytics::get_analysis;
use crate::services::business::get_business_profile;
use crate::services::expenses::expenses_for_export;
use crate::services::labour::{
    get_payroll_register, get_worker_payroll_detail, labour_for_export, list_labour_payments,
};
use crate::services::ledger::{payments_register_for_export, sales_register_for_export};
use crate::services::pdf::{text_width, PdfFont};
use crate::services::report_layout::{display_date, Column, ReportPdf, ReportTable, LEFT};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use base64::Engine as _;
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet, XlsxError};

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
        (None, None) => "All Time".to_string(),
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

#[derive(Clone)]
#[allow(dead_code)]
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
    let landscape = spec.sections.iter().any(|section| section.cols.len() >= 6);
    let mut report = ReportPdf::new(&spec.biz_name, &spec.title, &spec.period_label, landscape);
    report.heading();
    if !spec.biz_gst.trim().is_empty() {
        report.paragraph(PdfFont::Regular, 10.0, &format!("GSTIN: {}", spec.biz_gst));
    }
    report.paragraph(PdfFont::Regular, 10.0, &format!("Generated {}", spec.generated_at));
    let fields: Vec<_> = spec.summary_lines.iter().flat_map(|line| line.split(" | ")).collect();
    let summary_font = |text: &str| {
        if text.starts_with("Closing") || text.starts_with("Net ") || text.starts_with("Balanced") {
            PdfFont::Bold
        } else {
            PdfFont::Regular
        }
    };
    let width = (report.right - LEFT) / 2.0;
    let mut fields = fields.into_iter().peekable();
    while let Some(field) = fields.next() {
        let font = summary_font(field);
        if let Some(next) = fields.peek() {
            let next_font = summary_font(next);
            if text_width(font, 11.0, field) <= width - 5.0
                && text_width(next_font, 11.0, next) <= width
            {
                report.reserve(7.0);
                report.layer.write_text(font, 11.0, LEFT, report.y, field);
                report.layer.write_text(next_font, 11.0, LEFT + width, report.y, next);
                report.y -= 5.5;
                fields.next();
                continue;
            }
        }
        report.paragraph(font, 11.0, field);
    }
    report.y -= 4.0;

    for section in &spec.sections {
        if section.rows.is_empty() {
            report.reserve(17.0);
            report.paragraph(PdfFont::Bold, 13.0, &section.heading);
            report.paragraph(PdfFont::Regular, 11.0, section.empty_note);
        } else {
            let columns: Vec<_> = section
                .cols
                .iter()
                .enumerate()
                .map(|(index, col)| {
                    let end = section.cols.get(index + 1).map_or(198.0, |next| next.x_mm);
                    let right = col.header.ends_with("(Rs.)")
                        || matches!(
                            col.header,
                            "Qty"
                                | "Total Qty"
                                | "Unit Price"
                                | "Total"
                                | "Earned"
                                | "Earned Base"
                                | "Paid (All)"
                                | "Advance"
                                | "OT + Bonus"
                                | "Ded + Adv"
                                | "Sent"
                                | "Recv"
                                | "Pay In"
                                | "Balance"
                        );
                    Column {
                        label: col.header,
                        weight: (end - col.x_mm).max(8.0),
                        right,
                        bold: col.bold,
                    }
                })
                .collect();
            let mut table = ReportTable::new(&section.heading, &columns);
            for (index, row) in section.rows.iter().enumerate() {
                let display: Vec<_> = row
                    .iter()
                    .zip(&columns)
                    .map(|(cell, column)| {
                        if column.label == "Date" {
                            display_date(cell)
                        } else {
                            cell.clone()
                        }
                    })
                    .collect();
                if index + 1 == section.rows.len() {
                    if let Some(totals) = &section.totals {
                        table.keep_with_total(&mut report, &display, totals);
                    }
                }
                table.row(&mut report, &display, false);
            }
            if let Some(totals) = &section.totals {
                table.row(&mut report, totals, true);
            }
        }
        report.y -= 6.0;
    }

    to_export_result(spec.filename, "application/pdf", report.finish())
}

#[derive(Clone)]
#[allow(dead_code)]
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
    let hdr_fmt = Format::new()
        .set_bold()
        .set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    let bold_fmt = Format::new().set_bold();
    let inr_fmt = Format::new().set_num_format("#,##0.00");
    let inr_bold = Format::new().set_bold().set_num_format("#,##0.00");
    let qty_fmt = Format::new().set_num_format("0.###");
    let qty_bold = Format::new().set_bold().set_num_format("0.###");
    let int_fmt = Format::new().set_num_format("#,##0");
    let int_bold = Format::new().set_bold().set_num_format("#,##0");
    let date_fmt = Format::new().set_num_format("yyyy-mm-dd");

    for sheet in sheets {
        let used_rows = 4 + sheet.rows.len().max(1) + usize::from(sheet.totals.is_some() && !sheet.rows.is_empty());
        if used_rows > 1_048_576 {
            return Err(AppError::Validation(format!(
                "Excel sheet '{}' exceeds 1,048,576 rows. Select a shorter date range and export again.",
                sheet.name
            )));
        }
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

fn customer_label_opt(conn: &Connection, customer_id: Option<&str>) -> AppResult<String> {
    if let Some(cid) = customer_id.map(str::trim).filter(|s| !s.is_empty()) {
        let n: Option<String> = conn
            .query_row("SELECT name FROM customers WHERE id = ?1", [cid], |r| r.get(0))
            .optional()?;
        Ok(n.unwrap_or_else(|| cid.to_string()))
    } else {
        Ok("All Customers".to_string())
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. SALES REGISTER (PRODUCT SENT & PRODUCT RECEIVED)
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_sales_register_pdf(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let reg = sales_register_for_export(conn, filter)?;
    let cust_lbl = customer_label_opt(conn, filter.customer_id.as_deref())?;
    let total_sent_all = reg.sent_total_paise + reg.historical_sent_total_paise;
    let total_recv_all = reg.received_total_paise + reg.historical_received_total_paise;
    let reg_total = reg.total;
    let reg_sent_count = reg.sent_count;
    let reg_received_count = reg.received_count;
    let hist_sent_count = reg.historical_sent_count;
    let hist_received_count = reg.historical_received_count;
    let active_tx_count = reg.data.len();

    let received_only = filter.transaction_type.as_deref() == Some("received");
    let returns_only = received_only && hist_received_count == 0 && !reg.data.is_empty()
        && reg.data.iter().all(|tx| tx.received_kind.as_deref() == Some("SALES_RETURN"));
    let mut pdf_rows = Vec::with_capacity(active_tx_count);
    for tx in reg.data {
        let type_lbl = if tx.transaction_type == "received" {
            match tx.received_kind.as_deref() {
                Some("SALES_RETURN") => "Sales Return",
                Some("OTHER") => "Product Received (Other)",
                Some("PURCHASE") => "Product Received (Purchase)",
                _ => "Product Received",
            }
        } else {
            "Product Sent"
        };
        if tx.items.is_empty() {
            pdf_rows.push(vec![
                tx.tx_date.clone(),
                tx.customer_name.clone(),
                type_lbl.to_string(),
                tx.notes.clone(),
                "-".to_string(),
                "-".to_string(),
                format_num_inr(tx.amount_paise),
            ]);
        } else {
            let is_single = tx.items.len() == 1;
            for (idx, it) in tx.items.iter().enumerate() {
                let line_gross = ((it.qty_milli as i128 * it.price_paise as i128) + 500) / 1000;
                let line_net = (line_gross as i64 - it.discount_paise).max(0);
                let total_cell = if is_single { tx.amount_paise } else { line_net };
                let mut prod_label = it.name.clone();
                if idx == 0 && is_single && tx.transportation_cost_paise > 0 {
                    prod_label.push_str(&format!(
                        " (Transport {})",
                        format_num_inr(tx.transportation_cost_paise)
                    ));
                }
                pdf_rows.push(vec![
                    if idx == 0 { tx.tx_date.clone() } else { "".into() },
                    if idx == 0 { tx.customer_name.clone() } else { "".into() },
                    if idx == 0 { type_lbl.to_string() } else { "".into() },
                    prod_label,
                    format!("{} {}", format_qty(it.qty_milli), it.unit),
                    format_num_inr(it.price_paise),
                    format_num_inr(total_cell),
                ]);
            }
        }
    }

    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_sales_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("SALES REGISTER — {}", cust_lbl),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Transactions: {} | Product Sent ({} entries): {} | Product Received ({} entries): {}",
            reg_total + hist_sent_count + hist_received_count,
            reg_sent_count + hist_sent_count,
            format_inr_plain(total_sent_all),
            reg_received_count + hist_received_count,
            format_inr_plain(total_recv_all),
        )],
        sections: vec![PdfSection {
            heading: format!("Sales & Product Entries ({} active transactions)", active_tx_count),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Customer", x_mm: 30.0, max_chars: 16, bold: true },
                PdfCol { header: "Transaction Type", x_mm: 60.0, max_chars: 16, bold: false },
                PdfCol { header: "Product", x_mm: 90.0, max_chars: 26, bold: false },
                PdfCol { header: "Qty", x_mm: 132.0, max_chars: 10, bold: false },
                PdfCol { header: "Unit Price", x_mm: 152.0, max_chars: 12, bold: false },
                PdfCol { header: "Total (Rs.)", x_mm: 175.0, max_chars: 13, bold: true },
            ],
            rows: pdf_rows,
            totals: Some(vec![
                "TOTALS".into(),
                format!("Sent: {}", format_num_inr(total_sent_all)),
                format!("Recv: {}", format_num_inr(total_recv_all)),
                "".into(),
                "".into(),
                if returns_only { "Returns" } else if received_only { "Received" } else { "Billed" }.into(),
                format_num_inr(if filter.transaction_type.as_deref() == Some("received") { total_recv_all } else { total_sent_all }),
            ]),
            empty_note: "No sales transactions matched the selected filters.",
        }],
    }))
}

pub fn export_sales_register_xlsx(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let reg = sales_register_for_export(conn, filter)?;
    let cust_lbl = customer_label_opt(conn, filter.customer_id.as_deref())?;
    let total_sent_all = reg.sent_total_paise + reg.historical_sent_total_paise;
    let total_recv_all = reg.received_total_paise + reg.historical_received_total_paise;

    let mut x_rows = Vec::with_capacity(reg.data.len());
    for tx in reg.data {
        let type_lbl = if tx.transaction_type == "received" {
            match tx.received_kind.as_deref() {
                Some("SALES_RETURN") => "Sales Return",
                Some("OTHER") => "Product Received (Other)",
                Some("PURCHASE") => "Product Received (Purchase)",
                _ => "Product Received",
            }
        } else {
            "Product Sent"
        };
        if tx.items.is_empty() {
            x_rows.push(vec![
                XlsxCell::Date(tx.tx_date.clone()),
                XlsxCell::Text(tx.customer_name.clone()),
                XlsxCell::Text(type_lbl.to_string()),
                XlsxCell::Text(tx.notes.clone()),
                XlsxCell::Text("-".into()),
                XlsxCell::Text("-".into()),
                XlsxCell::InrPaise(tx.amount_paise),
            ]);
        } else {
            let is_single = tx.items.len() == 1;
            for (idx, it) in tx.items.iter().enumerate() {
                let line_gross = ((it.qty_milli as i128 * it.price_paise as i128) + 500) / 1000;
                let line_net = (line_gross as i64 - it.discount_paise).max(0);
                let total_paise = if is_single { tx.amount_paise } else { line_net };
                x_rows.push(vec![
                    XlsxCell::Date(tx.tx_date.clone()),
                    XlsxCell::Text(tx.customer_name.clone()),
                    XlsxCell::Text(type_lbl.to_string()),
                    XlsxCell::Text(if idx == 0 && is_single && tx.transportation_cost_paise > 0 {
                        format!("{} (+{} transport)", it.name, format_inr_plain(tx.transportation_cost_paise))
                    } else {
                        it.name.clone()
                    }),
                    XlsxCell::Text(format!("{} {}", format_qty(it.qty_milli), it.unit)),
                    XlsxCell::InrPaise(it.price_paise),
                    XlsxCell::InrPaise(total_paise),
                ]);
            }
        }
    }

    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("hisab_sales_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Sales Register".into(),
            title: format!("{} — Sales Register ({})", biz.name, cust_lbl),
            subtitle: format!(
                "Period: {} | Product Sent: {} | Product Received: {}",
                period,
                format_inr_plain(total_sent_all),
                format_inr_plain(total_recv_all)
            ),
            widths: vec![13.0, 24.0, 18.0, 34.0, 14.0, 15.0, 16.0],
            headers: vec![
                "Date",
                "Customer",
                "Transaction Type",
                "Product",
                "Qty",
                "Unit Price (INR)",
                "Total (INR)",
            ],
            rows: x_rows,
            totals: Some(vec![
                XlsxCell::Text("TOTALS".into()),
                XlsxCell::Text(format!("Sent: {}", format_inr_plain(total_sent_all))),
                XlsxCell::Text(format!("Recv: {}", format_inr_plain(total_recv_all))),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text("Total Billed Sent".into()),
                XlsxCell::InrPaise(total_sent_all),
            ]),
            empty_note: "No sales transactions matched.",
        }],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. PAYMENTS REGISTER
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_payments_register_pdf(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let resp = payments_register_for_export(conn, filter)?;
    let cust_lbl = customer_label_opt(conn, filter.customer_id.as_deref())?;
    let total_rx_all = resp.summary.total_receipts_paise + resp.summary.historical_receipts_paise;
    let total_tx_all = resp.summary.total_disbursements_paise + resp.summary.historical_disbursements_paise;
    let net_cashflow = resp.summary.net_cashflow_paise;
    let active_entries = resp.data.len();

    let mut rows = Vec::with_capacity(active_entries);
    for tx in resp.data {
        let (ptype, amt) = match (tx.category.as_str(), tx.transaction_type.as_str()) {
            ("PAYMENT", "received") => ("Payment Received", tx.amount_paise),
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => ("Payment Given", tx.amount_paise),
            ("SALE", "sent") => ("Sale Inline Payment", tx.paid_amount_paise),
            ("SALE", "received") => ("Received Inline Paid", tx.paid_amount_paise),
            _ => ("Payment", tx.amount_paise),
        };
        let method = tx
            .payment_method
            .as_deref()
            .unwrap_or("-")
            .to_ascii_uppercase();
        let ref_txt = if !tx.reference_no.trim().is_empty() {
            tx.reference_no.clone()
        } else if !tx.notes.trim().is_empty() {
            tx.notes.clone()
        } else {
            "-".to_string()
        };
        rows.push(vec![
            tx.tx_date.clone(),
            tx.customer_name.clone(),
            ptype.to_string(),
            method,
            ref_txt,
            format_num_inr(amt),
        ]);
    }

    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_payments_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("PAYMENTS REGISTER — {}", cust_lbl),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Entries: {} | Payments Received: {} | Payments Given: {} | Net Cashflow: {}",
            active_entries,
            format_inr_plain(total_rx_all),
            format_inr_plain(total_tx_all),
            format_inr_plain(net_cashflow),
        )],
        sections: vec![PdfSection {
            heading: format!("Payments & Linked Receipts ({} active entries)", active_entries),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Customer", x_mm: 30.0, max_chars: 20, bold: true },
                PdfCol { header: "Payment Type", x_mm: 68.0, max_chars: 20, bold: false },
                PdfCol { header: "Method", x_mm: 106.0, max_chars: 10, bold: false },
                PdfCol { header: "Reference / Notes", x_mm: 126.0, max_chars: 26, bold: false },
                PdfCol { header: "Amount (Rs.)", x_mm: 174.0, max_chars: 14, bold: true },
            ],
            rows,
            totals: Some(vec![
                "NET".into(),
                format!("{} entries", active_entries),
                format!("In: {}", format_num_inr(total_rx_all)),
                "".into(),
                format!("Out: {}", format_num_inr(total_tx_all)),
                format_num_inr(net_cashflow),
            ]),
            empty_note: "No payment entries matched the selected filters.",
        }],
    }))
}

pub fn export_payments_register_xlsx(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let resp = payments_register_for_export(conn, filter)?;
    let cust_lbl = customer_label_opt(conn, filter.customer_id.as_deref())?;
    let total_rx_all = resp.summary.total_receipts_paise + resp.summary.historical_receipts_paise;
    let total_tx_all = resp.summary.total_disbursements_paise + resp.summary.historical_disbursements_paise;
    let net_cashflow = resp.summary.net_cashflow_paise;

    let mut rows = Vec::with_capacity(resp.data.len());
    for tx in resp.data {
        let (ptype, amt) = match (tx.category.as_str(), tx.transaction_type.as_str()) {
            ("PAYMENT", "received") => ("Payment Received", tx.amount_paise),
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => ("Payment Given", tx.amount_paise),
            ("SALE", "sent") => ("Sale Inline Payment", tx.paid_amount_paise),
            ("SALE", "received") => ("Received Inline Paid", tx.paid_amount_paise),
            _ => ("Payment", tx.amount_paise),
        };
        rows.push(vec![
            XlsxCell::Date(tx.tx_date.clone()),
            XlsxCell::Text(tx.customer_name.clone()),
            XlsxCell::Text(ptype.to_string()),
            XlsxCell::Text(
                tx.payment_method
                    .as_deref()
                    .unwrap_or("-")
                    .to_ascii_uppercase(),
            ),
            XlsxCell::Text(if tx.reference_no.is_empty() {
                tx.notes.clone()
            } else {
                tx.reference_no.clone()
            }),
            XlsxCell::InrPaise(amt),
        ]);
    }
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("hisab_payments_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Payments Register".into(),
            title: format!("{} — Payments Register ({})", biz.name, cust_lbl),
            subtitle: format!(
                "Period: {} | Received: {} | Given: {} | Net: {}",
                period,
                format_inr_plain(total_rx_all),
                format_inr_plain(total_tx_all),
                format_inr_plain(net_cashflow)
            ),
            widths: vec![13.0, 26.0, 22.0, 12.0, 32.0, 16.0],
            headers: vec![
                "Date",
                "Customer",
                "Payment Type",
                "Payment Method",
                "Reference",
                "Amount (INR)",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("NET".into()),
                XlsxCell::Text(format!(
                    "In: {}",
                    format_inr_plain(total_rx_all)
                )),
                XlsxCell::Text(format!(
                    "Out: {}",
                    format_inr_plain(total_tx_all)
                )),
                XlsxCell::Text("".into()),
                XlsxCell::Text("Net Cash Movement".into()),
                XlsxCell::InrPaise(net_cashflow),
            ]),
            empty_note: "No payment entries matched.",
        }],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. EXPENSES REGISTER
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_expenses_register_pdf(
    conn: &Connection,
    filter: &ExpenseFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let resp = expenses_for_export(conn, filter)?;

    let mut rows = Vec::with_capacity(resp.expenses.len());
    for e in &resp.expenses {
        rows.push(vec![
            e.expense_date.clone(),
            e.category.clone(),
            e.description.clone(),
            if e.vendor_name.is_empty() { "-".into() } else { e.vendor_name.clone() },
            e.payment_method.to_ascii_uppercase(),
            if e.is_paid { "Paid".into() } else { "Unpaid".into() },
            format_num_inr(e.amount_paise),
        ]);
    }

    let total_all_paise = resp.total_amount_paise + resp.historical_total_amount_paise;
    let total_paid_paise = resp.paid_amount_paise + resp.historical_paid_amount_paise;
    let total_entries = resp.total_count + resp.historical_count;
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_expenses_register_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "BUSINESS EXPENSES REGISTER".into(),
        period_label: period,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Entries: {} | Total Expenses: {} | Paid: {} | Unpaid: {}",
            total_entries,
            format_inr_plain(total_all_paise),
            format_inr_plain(total_paid_paise),
            format_inr_plain(resp.unpaid_amount_paise),
        )],
        sections: vec![PdfSection {
            heading: format!("Expenses ({} active, {} total)", resp.expenses.len(), total_entries),
            cols: vec![
                PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                PdfCol { header: "Category", x_mm: 30.0, max_chars: 16, bold: true },
                PdfCol { header: "Description", x_mm: 60.0, max_chars: 28, bold: false },
                PdfCol { header: "Vendor", x_mm: 112.0, max_chars: 16, bold: false },
                PdfCol { header: "Method", x_mm: 142.0, max_chars: 8, bold: false },
                PdfCol { header: "Status", x_mm: 158.0, max_chars: 8, bold: false },
                PdfCol { header: "Amount (Rs.)", x_mm: 174.0, max_chars: 14, bold: true },
            ],
            rows,
            totals: Some(vec![
                "TOTAL".into(),
                format!("{} items", total_entries),
                format!("Paid: {}", format_num_inr(total_paid_paise)),
                format!("Unpaid: {}", format_num_inr(resp.unpaid_amount_paise)),
                "".into(),
                "".into(),
                format_num_inr(total_all_paise),
            ]),
            empty_note: "No business expenses matched the selected filters.",
        }],
    }))
}

pub fn export_expenses_register_xlsx(
    conn: &Connection,
    filter: &ExpenseFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let resp = expenses_for_export(conn, filter)?;

    let mut rows = Vec::with_capacity(resp.expenses.len());
    for e in &resp.expenses {
        rows.push(vec![
            XlsxCell::Date(e.expense_date.clone()),
            XlsxCell::Text(e.category.clone()),
            XlsxCell::Text(e.description.clone()),
            XlsxCell::Text(e.vendor_name.clone()),
            XlsxCell::Text(e.payment_method.to_ascii_uppercase()),
            XlsxCell::Text(if e.is_paid { "Paid".into() } else { "Unpaid".into() }),
            XlsxCell::InrPaise(e.amount_paise),
            XlsxCell::Text(e.notes.clone()),
        ]);
    }
    let total_all_paise = resp.total_amount_paise + resp.historical_total_amount_paise;
    let total_paid_paise = resp.paid_amount_paise + resp.historical_paid_amount_paise;
    let period = format_period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    render_xlsx_report(
        format!("hisab_expenses_register_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![XlsxSheetSpec {
            name: "Expenses".into(),
            title: format!("{} — Business Expenses Register", biz.name),
            subtitle: format!(
                "Period: {} | Total: {} | Paid: {} | Unpaid: {}",
                period,
                format_inr_plain(total_all_paise),
                format_inr_plain(total_paid_paise),
                format_inr_plain(resp.unpaid_amount_paise)
            ),
            widths: vec![13.0, 20.0, 34.0, 20.0, 12.0, 10.0, 16.0, 26.0],
            headers: vec![
                "Date",
                "Category",
                "Description",
                "Vendor",
                "Method",
                "Status",
                "Amount (INR)",
                "Notes",
            ],
            rows,
            totals: Some(vec![
                XlsxCell::Text("TOTAL".into()),
                XlsxCell::Text("".into()),
                XlsxCell::Text(format!("Paid: {}", format_inr_plain(total_paid_paise))),
                XlsxCell::Text(format!(
                    "Unpaid: {}",
                    format_inr_plain(resp.unpaid_amount_paise)
                )),
                XlsxCell::Text("".into()),
                XlsxCell::Text("".into()),
                XlsxCell::InrPaise(total_all_paise),
                XlsxCell::Text("".into()),
            ]),
            empty_note: "No business expenses matched.",
        }],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. PAYROLL REGISTER & WORKER STATEMENT
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_payroll_register_pdf(
    conn: &Connection,
    month: Option<&str>,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let reg = get_payroll_register(conn, month, None)?;
    let list = labour_for_export(conn, Some(&reg.selected_month), None)?;
    let payments = list_labour_payments(conn, None, Some(&reg.selected_month))?;

    let mut reg_map = std::collections::HashMap::new();
    for w in &reg.workers {
        reg_map.insert(w.id.clone(), w);
    }

    let mut staff_rows = Vec::with_capacity(list.staff.len());
    for s in &list.staff {
        let absent_d = reg_map.get(&s.id).map(|w| w.absent_days).unwrap_or(0);
        let rate_paise = reg_map
            .get(&s.id)
            .map(|w| w.current_daily_rate_paise)
            .unwrap_or(s.salary_paise);
        staff_rows.push(vec![
            s.name.clone(),
            format_num_inr(rate_paise),
            format!("{}/{}H/{}A", s.month_present_days, s.month_half_days, absent_d),
            format_num_inr(s.month_earned_paise),
            format_num_inr(s.total_paid_paise),
            format_num_inr(s.advance_paise),
            format_num_inr(s.due_paise),
        ]);
    }

    let mut pay_rows = Vec::with_capacity(payments.len());
    for p in &payments {
        pay_rows.push(vec![
            p.payment_date.clone(),
            p.staff_name.clone(),
            p.month.clone(),
            p.payment_method.to_ascii_uppercase(),
            format_num_inr(p.settled_wages_paise),
            format_num_inr(p.excess_to_advance_paise),
            format_num_inr(p.net_paid_paise),
        ]);
    }

    let period_lbl = reg.selected_month.clone();

    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_payroll_report_{}.pdf", Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: "PAYROLL & ATTENDANCE REGISTER REPORT".into(),
        period_label: period_lbl,
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![format!(
            "Active Workers: {} | Present Today: {} | Selected Month Earned: {} | Cash Paid (All): {} | Outstanding Due: {} | Advances: {}",
            reg.summary.total_active_workers,
            reg.summary.present_today + reg.summary.half_day_today,
            format_inr_plain(reg.summary.selected_month_earned_paise),
            format_inr_plain(reg.summary.total_lifetime_paid_paise),
            format_inr_plain(reg.summary.total_outstanding_wages_paise),
            format_inr_plain(reg.summary.total_worker_advances_paise),
        )],
        sections: vec![
            PdfSection {
                heading: format!("Worker Attendance & Wage Summary ({} workers)", list.staff.len()),
                cols: vec![
                    PdfCol { header: "Worker", x_mm: 12.0, max_chars: 22, bold: true },
                    PdfCol { header: "Daily Rate", x_mm: 52.0, max_chars: 12, bold: false },
                    PdfCol { header: "P / HD / A", x_mm: 74.0, max_chars: 13, bold: false },
                    PdfCol { header: "Month Earned", x_mm: 100.0, max_chars: 14, bold: false },
                    PdfCol { header: "Paid (All)", x_mm: 126.0, max_chars: 13, bold: false },
                    PdfCol { header: "Advance", x_mm: 150.0, max_chars: 13, bold: false },
                    PdfCol { header: "Due (Rs.)", x_mm: 174.0, max_chars: 13, bold: true },
                ],
                rows: staff_rows,
                totals: Some(vec![
                    "TOTAL".into(),
                    "".into(),
                    "".into(),
                    format_num_inr(reg.summary.selected_month_earned_paise),
                    format_num_inr(reg.summary.total_lifetime_paid_paise),
                    format_num_inr(reg.summary.total_worker_advances_paise),
                    format_num_inr(reg.summary.total_outstanding_wages_paise),
                ]),
                empty_note: "No active workers found.",
            },
            PdfSection {
                heading: format!("Wage Payment Entries ({} payouts)", payments.len()),
                cols: vec![
                    PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                    PdfCol { header: "Worker", x_mm: 32.0, max_chars: 22, bold: true },
                    PdfCol { header: "Month", x_mm: 76.0, max_chars: 9, bold: false },
                    PdfCol { header: "Method", x_mm: 96.0, max_chars: 9, bold: false },
                    PdfCol { header: "Settled Due", x_mm: 116.0, max_chars: 14, bold: false },
                    PdfCol { header: "To Advance", x_mm: 146.0, max_chars: 13, bold: false },
                    PdfCol { header: "Net Paid (Rs.)", x_mm: 174.0, max_chars: 14, bold: true },
                ],
                rows: pay_rows,
                totals: None,
                empty_note: "No salary payouts recorded for this filter.",
            },
        ],
    }))
}

pub fn export_payroll_register_xlsx(
    conn: &Connection,
    month: Option<&str>,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let reg = get_payroll_register(conn, month, None)?;
    let payments = list_labour_payments(conn, None, Some(&reg.selected_month))?;
    let period_lbl = reg.selected_month.clone();

    let staff_rows: Vec<Vec<XlsxCell>> = reg
        .workers
        .iter()
        .map(|w| {
            vec![
                XlsxCell::Text(w.name.clone()),
                XlsxCell::Text(w.role.clone()),
                XlsxCell::Text(w.wage_type.clone()),
                XlsxCell::InrPaise(w.current_daily_rate_paise),
                XlsxCell::Int(w.present_days),
                XlsxCell::Int(w.half_days),
                XlsxCell::Int(w.absent_days),
                XlsxCell::InrPaise(w.month_earned_paise),
                XlsxCell::InrPaise(w.lifetime_earned_paise),
                XlsxCell::InrPaise(w.lifetime_paid_paise),
                XlsxCell::InrPaise(w.available_advance_paise),
                XlsxCell::InrPaise(w.outstanding_wages_paise),
            ]
        })
        .collect();

    let pay_rows: Vec<Vec<XlsxCell>> = payments
        .iter()
        .map(|p| {
            vec![
                XlsxCell::Date(p.payment_date.clone()),
                XlsxCell::Text(p.staff_name.clone()),
                XlsxCell::Text(p.month.clone()),
                XlsxCell::Text(p.payment_method.to_ascii_uppercase()),
                XlsxCell::InrPaise(p.settled_wages_paise),
                XlsxCell::InrPaise(p.excess_to_advance_paise),
                XlsxCell::InrPaise(p.overtime_paise + p.bonus_paise),
                XlsxCell::InrPaise(p.deduction_paise),
                XlsxCell::InrPaise(p.net_paid_paise),
                XlsxCell::Text(p.notes.clone()),
            ]
        })
        .collect();

    render_xlsx_report(
        format!("hisab_payroll_report_{}.xlsx", Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "Payroll Summary".into(),
                title: format!("{} — Payroll & Attendance Summary ({})", biz.name, period_lbl),
                subtitle: format!(
                    "Month Earned: {} | Lifetime Paid: {} | Advances: {} | Outstanding Due: {}",
                    format_inr_plain(reg.summary.selected_month_earned_paise),
                    format_inr_plain(reg.summary.total_lifetime_paid_paise),
                    format_inr_plain(reg.summary.total_worker_advances_paise),
                    format_inr_plain(reg.summary.total_outstanding_wages_paise),
                ),
                widths: vec![24.0, 15.0, 10.0, 14.0, 9.0, 9.0, 9.0, 16.0, 16.0, 15.0, 15.0, 15.0],
                headers: vec![
                    "Worker Name",
                    "Role",
                    "Wage Type",
                    "Daily Rate (INR)",
                    "Present",
                    "Half Days",
                    "Absent",
                    "Month Earned (INR)",
                    "Lifetime Earned (INR)",
                    "Total Paid (INR)",
                    "Open Advance (INR)",
                    "Balance Due (INR)",
                ],
                rows: staff_rows,
                totals: Some(vec![
                    XlsxCell::Text("TOTAL".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::Text("".into()),
                    XlsxCell::InrPaise(reg.summary.selected_month_earned_paise),
                    XlsxCell::Text("".into()),
                    XlsxCell::InrPaise(reg.summary.total_lifetime_paid_paise),
                    XlsxCell::InrPaise(reg.summary.total_worker_advances_paise),
                    XlsxCell::InrPaise(reg.summary.total_outstanding_wages_paise),
                ]),
                empty_note: "No active workers.",
            },
            XlsxSheetSpec {
                name: "Wage Payouts".into(),
                title: format!("{} — Wage Payment Register", biz.name),
                subtitle: format!("Filter Month: {}", period_lbl),
                widths: vec![13.0, 22.0, 10.0, 11.0, 14.0, 14.0, 12.0, 12.0, 15.0, 24.0],
                headers: vec![
                    "Payment Date",
                    "Worker",
                    "Month",
                    "Method",
                    "Settled Due",
                    "To Advance",
                    "OT + Bonus",
                    "Deduction",
                    "Net Paid (INR)",
                    "Notes",
                ],
                rows: pay_rows,
                totals: None,
                empty_note: "No salary payments recorded.",
            },
        ],
    )
}

pub fn export_worker_statement_pdf(
    conn: &Connection,
    labour_id: &str,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let detail = get_worker_payroll_detail(conn, labour_id)?;

    let pay_rows: Vec<Vec<String>> = detail
        .payments
        .iter()
        .filter(|p| !p.is_reversed)
        .map(|p| {
            vec![
                p.payment_date.clone(),
                p.month.clone(),
                p.payment_method.to_ascii_uppercase(),
                format_num_inr(p.settled_wages_paise),
                format_num_inr(p.excess_to_advance_paise),
                format_num_inr(p.net_paid_paise),
                p.notes.clone(),
            ]
        })
        .collect();

    let adv_rows: Vec<Vec<String>> = detail
        .advances
        .iter()
        .filter(|a| !a.is_reversed)
        .map(|a| {
            vec![
                a.entry_date.clone(),
                a.payment_method.to_ascii_uppercase(),
                format_num_inr(a.amount_paise),
                a.notes.clone(),
            ]
        })
        .collect();

    let att_rows: Vec<Vec<String>> = detail
        .recent_attendance_months
        .iter()
        .map(|m| {
            vec![
                m.month.clone(),
                format!("{}", m.present_days),
                format!("{}", m.half_days),
                format!("{}", m.absent_days),
                format!("{}", m.unmarked_days),
                format_num_inr(m.earned_paise),
            ]
        })
        .collect();

    let slug = sanitize_slug(&detail.name);
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_worker_statement_{}_{}.pdf", slug, Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("WORKER STATEMENT — {}", detail.name),
        period_label: format!("Role: {} | Wage Type: {}", detail.role, detail.wage_type),
        generated_at: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        summary_lines: vec![
            format!(
                "Current Daily Rate: {} ({}) | Lifetime Earned: {} | Advance Applied: {}",
                format_inr_plain(detail.current_daily_rate_paise),
                detail.wage_type,
                format_inr_plain(detail.lifetime_earned_paise),
                format_inr_plain(detail.total_advance_applied_paise),
            ),
            format!(
                "Total Cash Paid: {} | Advances Given: {} | Available Advance: {} | Balance Due: {} ({})",
                format_inr_plain(detail.total_cash_paid_paise),
                format_inr_plain(detail.total_advances_given_paise),
                format_inr_plain(detail.available_advance_paise),
                format_inr_plain(detail.outstanding_wages_paise),
                detail.status_label,
            ),
        ],
        sections: vec![
            PdfSection {
                heading: "3-Month Attendance Summary".into(),
                cols: vec![
                    PdfCol { header: "Month", x_mm: 12.0, max_chars: 12, bold: true },
                    PdfCol { header: "Present", x_mm: 48.0, max_chars: 10, bold: false },
                    PdfCol { header: "Half Day", x_mm: 76.0, max_chars: 10, bold: false },
                    PdfCol { header: "Absent", x_mm: 104.0, max_chars: 10, bold: false },
                    PdfCol { header: "Unmarked", x_mm: 132.0, max_chars: 10, bold: false },
                    PdfCol { header: "Earned (Rs.)", x_mm: 168.0, max_chars: 14, bold: true },
                ],
                rows: att_rows,
                totals: None,
                empty_note: "No attendance recorded.",
            },
            PdfSection {
                heading: format!("Wage Payouts ({})", pay_rows.len()),
                cols: vec![
                    PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                    PdfCol { header: "Month", x_mm: 34.0, max_chars: 9, bold: false },
                    PdfCol { header: "Method", x_mm: 54.0, max_chars: 10, bold: false },
                    PdfCol { header: "Settled Due", x_mm: 76.0, max_chars: 14, bold: false },
                    PdfCol { header: "To Advance", x_mm: 106.0, max_chars: 13, bold: false },
                    PdfCol { header: "Net Paid (Rs.)", x_mm: 136.0, max_chars: 14, bold: true },
                    PdfCol { header: "Notes", x_mm: 168.0, max_chars: 20, bold: false },
                ],
                rows: pay_rows,
                totals: None,
                empty_note: "No wage payments recorded.",
            },
            PdfSection {
                heading: format!("Advances Given ({})", adv_rows.len()),
                cols: vec![
                    PdfCol { header: "Date", x_mm: 12.0, max_chars: 11, bold: false },
                    PdfCol { header: "Method", x_mm: 36.0, max_chars: 10, bold: false },
                    PdfCol { header: "Amount (Rs.)", x_mm: 64.0, max_chars: 14, bold: true },
                    PdfCol { header: "Notes", x_mm: 100.0, max_chars: 52, bold: false },
                ],
                rows: adv_rows,
                totals: None,
                empty_note: "No advance entries recorded.",
            },
        ],
    }))
}

pub fn export_worker_statement_xlsx(
    conn: &Connection,
    labour_id: &str,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let detail = get_worker_payroll_detail(conn, labour_id)?;

    let pay_rows: Vec<Vec<XlsxCell>> = detail
        .payments
        .iter()
        .filter(|p| !p.is_reversed)
        .map(|p| {
            vec![
                XlsxCell::Date(p.payment_date.clone()),
                XlsxCell::Text(p.month.clone()),
                XlsxCell::Text(p.payment_method.to_ascii_uppercase()),
                XlsxCell::InrPaise(p.settled_wages_paise),
                XlsxCell::InrPaise(p.excess_to_advance_paise),
                XlsxCell::InrPaise(p.overtime_paise + p.bonus_paise),
                XlsxCell::InrPaise(p.deduction_paise),
                XlsxCell::InrPaise(p.net_paid_paise),
                XlsxCell::Text(p.notes.clone()),
            ]
        })
        .collect();

    let adv_rows: Vec<Vec<XlsxCell>> = detail
        .advances
        .iter()
        .filter(|a| !a.is_reversed)
        .map(|a| {
            vec![
                XlsxCell::Date(a.entry_date.clone()),
                XlsxCell::Text(a.payment_method.to_ascii_uppercase()),
                XlsxCell::InrPaise(a.amount_paise),
                XlsxCell::Text(a.notes.clone()),
            ]
        })
        .collect();

    let att_rows: Vec<Vec<XlsxCell>> = detail
        .recent_attendance_months
        .iter()
        .map(|m| {
            vec![
                XlsxCell::Text(m.month.clone()),
                XlsxCell::Int(m.present_days),
                XlsxCell::Int(m.half_days),
                XlsxCell::Int(m.absent_days),
                XlsxCell::Int(m.unmarked_days),
                XlsxCell::InrPaise(m.earned_paise),
            ]
        })
        .collect();

    let slug = sanitize_slug(&detail.name);
    render_xlsx_report(
        format!("hisab_worker_statement_{}_{}.xlsx", slug, Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "Summary & Payouts".into(),
                title: format!("{} — Worker Statement ({})", biz.name, detail.name),
                subtitle: format!(
                    "Role: {} | Daily Rate: {} ({}) | Due: {} | Available Advance: {}",
                    detail.role,
                    format_inr_plain(detail.current_daily_rate_paise),
                    detail.wage_type,
                    format_inr_plain(detail.outstanding_wages_paise),
                    format_inr_plain(detail.available_advance_paise)
                ),
                widths: vec![13.0, 10.0, 10.0, 15.0, 14.0, 12.0, 12.0, 15.0, 24.0],
                headers: vec![
                    "Date",
                    "Month",
                    "Method",
                    "Settled Due",
                    "To Advance",
                    "OT + Bonus",
                    "Deduction",
                    "Net Paid (INR)",
                    "Notes",
                ],
                rows: pay_rows,
                totals: None,
                empty_note: "No wage payments.",
            },
            XlsxSheetSpec {
                name: "3-Month Attendance".into(),
                title: format!("{} — {} 3-Month Attendance", biz.name, detail.name),
                subtitle: format!(
                    "Lifetime Earned: {} | Advance Applied: {}",
                    format_inr_plain(detail.lifetime_earned_paise),
                    format_inr_plain(detail.total_advance_applied_paise)
                ),
                widths: vec![14.0, 10.0, 10.0, 10.0, 10.0, 16.0],
                headers: vec!["Month", "Present", "Half Days", "Absent", "Unmarked", "Earned (INR)"],
                rows: att_rows,
                totals: None,
                empty_note: "No attendance recorded.",
            },
            XlsxSheetSpec {
                name: "Advances".into(),
                title: format!("{} — {} Advances", biz.name, detail.name),
                subtitle: format!(
                    "Available Advance Balance: {}",
                    format_inr_plain(detail.available_advance_paise)
                ),
                widths: vec![13.0, 12.0, 16.0, 36.0],
                headers: vec!["Date", "Method", "Amount (INR)", "Notes"],
                rows: adv_rows,
                totals: None,
                empty_note: "No advance entries.",
            },
        ],
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// 5. UNIFIED BUSINESS ANALYSIS EXPORTS (ALL 7 SECTIONS)
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_analysis_pdf(
    conn: &Connection,
    input: &AnalysisExportInput,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (_, _, _, _) =
        validate_optional_date_range(input.start_date.as_deref(), input.end_date.as_deref())?;
    let data = get_analysis(
        conn,
        &DateRangeFilter {
            start_date: input.start_date.clone(),
            end_date: input.end_date.clone(),
        },
    )?;

    let period = format_period_label(input.start_date.as_deref(), input.end_date.as_deref());
    let section = input.section.trim().to_ascii_lowercase();
    let gen = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();

    let pnl = &data.profit_and_loss;
    let cf = &data.cash_flow;

    let mut summary_lines = vec![
        format!(
            "Net Sales (Excl. GST): {} | Net Revenue: {} | Operating Exp: {} | Payroll Exp: {} | {}: {}",
            format_inr_plain(pnl.sales_revenue_paise),
            format_inr_plain(pnl.net_revenue_paise),
            format_inr_plain(pnl.operating_expenses_paise),
            format_inr_plain(pnl.payroll_expenses_paise),
            if pnl.has_complete_cost_data { "Net Profit" } else { "Net Profit (Incomplete Cost)" },
            format_inr_plain(pnl.net_profit_paise),
        ),
        format!(
            "Cash In: {} | Cash Out: {} | Net Cash Flow: {} | Receivables: {} | Payables: {}",
            format_inr_plain(cf.total_cash_in_paise),
            format_inr_plain(cf.total_cash_out_paise),
            format_inr_plain(cf.net_cash_flow_paise),
            format_inr_plain(data.total_receivables_paise),
            format_inr_plain(data.total_payables_paise),
        ),
    ];
    if !pnl.has_complete_cost_data {
        summary_lines.push(format!(
            "Cost Disclosure: {} costed sale line(s), {} uncosted sale line(s). Uncosted items are not fabricated as COGS; Product Received is excluded from P&L COGS.",
            pnl.costed_lines_count, pnl.uncosted_lines_count
        ));
    }

    let mut sections = Vec::new();
    let include_all = section.is_empty() || section == "overview";

    if include_all || section == "pnl" {
        let gross_label = if pnl.has_complete_cost_data {
            format!("Gross Profit ({:.2}%)", pnl.gross_margin_pct)
        } else {
            "Gross Profit (Incomplete - Missing Unit Cost)".to_string()
        };
        let net_label = if pnl.has_complete_cost_data {
            format!("NET PROFIT ({:.2}%)", pnl.profit_margin_pct)
        } else {
            "NET PROFIT (Incomplete - Missing Unit Cost)".to_string()
        };
        let mut pnl_rows = vec![
            vec!["Gross Sales (After Discounts, Excl. GST)".into(), format_num_inr(pnl.gross_sales_paise)],
            vec!["Less: Sales Returns (Excl. GST)".into(), format_num_inr(-pnl.sales_returns_paise)],
            vec!["Net Sales Revenue".into(), format_num_inr(pnl.sales_revenue_paise)],
            vec!["Transport / Freight Recovered".into(), format_num_inr(pnl.freight_recovered_paise)],
            vec!["Net Operating Revenue".into(), format_num_inr(pnl.net_revenue_paise)],
            vec!["Recorded Direct Product Cost (COGS)".into(), format_num_inr(-pnl.recorded_direct_cost_paise)],
            vec![gross_label, format_num_inr(pnl.gross_profit_paise)],
            vec!["Other Income / Adjustments Net".into(), format_num_inr(pnl.adjustments_income_paise)],
            vec!["Operating Expenses (Accrual)".into(), format_num_inr(-pnl.operating_expenses_paise)],
            vec!["Payroll Expenses (Accrual Earned)".into(), format_num_inr(-pnl.payroll_expenses_paise)],
            vec![net_label, format_num_inr(pnl.net_profit_paise)],
        ];
        for (cat, amt) in &pnl.expense_breakdown {
            pnl_rows.push(vec![format!("  Exp Breakdown: {cat}"), format_num_inr(*amt)]);
        }
        sections.push(PdfSection {
            heading: "Profit & Loss Statement (Accrual)".into(),
            cols: vec![
                PdfCol { header: "Line Item", x_mm: 12.0, max_chars: 72, bold: true },
                PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
            ],
            rows: pnl_rows,
            totals: None,
            empty_note: "No P&L entries in period.",
        });
    }

    if include_all || section == "cashflow" {
        let mut cf_rows = vec![
            vec!["Customer Payments Received".into(), format_num_inr(cf.customer_payments_received_paise)],
            vec!["Sale Inline Payments Received".into(), format_num_inr(cf.sale_inline_payments_received_paise)],
            vec!["TOTAL CASH IN".into(), format_num_inr(cf.total_cash_in_paise)],
            vec!["Customer Payments Given".into(), format_num_inr(-cf.customer_payments_given_paise)],
            vec!["Product Received Inline Paid".into(), format_num_inr(-cf.received_goods_inline_paid_paise)],
            vec!["Paid Business Expenses".into(), format_num_inr(-cf.expense_payments_paise)],
            vec!["Payroll Cash Paid".into(), format_num_inr(-cf.payroll_payments_paise)],
            vec!["Payroll Advances Paid".into(), format_num_inr(-cf.payroll_advances_paise)],
            vec!["TOTAL CASH OUT".into(), format_num_inr(-cf.total_cash_out_paise)],
            vec!["NET CASH FLOW".into(), format_num_inr(cf.net_cash_flow_paise)],
        ];
        for m in &cf.methods_breakdown {
            cf_rows.push(vec![
                format!("  Method Net: {}", m.method.to_ascii_uppercase()),
                format_num_inr(m.total_paise),
            ]);
        }
        sections.push(PdfSection {
            heading: "Cash Flow Summary (Actual Cash & Bank Movement)".into(),
            cols: vec![
                PdfCol { header: "Cash Flow Line", x_mm: 12.0, max_chars: 72, bold: true },
                PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
            ],
            rows: cf_rows,
            totals: None,
            empty_note: "No cash movements in period.",
        });
    }

    if include_all || section == "balances" {
        let b_rows: Vec<Vec<String>> = data
            .customer_balances
            .iter()
            .map(|c| {
                vec![
                    c.name.clone(),
                    format_num_inr(c.product_sent_paise),
                    format_num_inr(c.product_received_paise),
                    format_num_inr(c.payment_received_paise),
                    format_num_inr(c.current_balance_paise),
                    if c.current_balance_paise > 0 {
                        "Receivable".into()
                    } else if c.current_balance_paise < 0 {
                        "Payable".into()
                    } else {
                        "Settled".into()
                    },
                ]
            })
            .collect();
        sections.push(PdfSection {
            heading: format!("Customer Balances ({} active)", data.customer_balances.len()),
            cols: vec![
                PdfCol { header: "Customer", x_mm: 12.0, max_chars: 24, bold: true },
                PdfCol { header: "Sent", x_mm: 62.0, max_chars: 13, bold: false },
                PdfCol { header: "Recv", x_mm: 88.0, max_chars: 13, bold: false },
                PdfCol { header: "Pay In", x_mm: 114.0, max_chars: 13, bold: false },
                PdfCol { header: "Balance", x_mm: 142.0, max_chars: 14, bold: true },
                PdfCol { header: "Status", x_mm: 174.0, max_chars: 12, bold: false },
            ],
            rows: b_rows,
            totals: Some(vec![
                "NET".into(),
                "".into(),
                "".into(),
                "".into(),
                format_num_inr(data.net_outstanding_paise),
                "".into(),
            ]),
            empty_note: "No customer balances.",
        });
    }

    if include_all || section == "expenses" {
        let expense = &data.expense_summary;
        let mut rows = vec![
            vec!["Total Expenses".into(), format_num_inr(expense.total_amount_paise + expense.historical_total_amount_paise)],
            vec!["Paid Expenses".into(), format_num_inr(expense.paid_amount_paise + expense.historical_paid_amount_paise)],
            vec!["Unpaid Expenses".into(), format_num_inr(expense.unpaid_amount_paise)],
        ];
        for (category, amount) in &pnl.expense_breakdown {
            rows.push(vec![format!("Category: {category}"), format_num_inr(*amount)]);
        }
        sections.push(PdfSection {
            heading: "Expense Analysis".into(),
            cols: vec![
                PdfCol { header: "Expense Line", x_mm: 12.0, max_chars: 72, bold: true },
                PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
            ],
            rows, totals: None, empty_note: "No expenses in period.",
        });
    }

    if include_all || section == "payroll" {
        sections.push(PdfSection {
            heading: "Payroll Analysis".into(),
            cols: vec![
                PdfCol { header: "Payroll Line", x_mm: 12.0, max_chars: 72, bold: true },
                PdfCol { header: "Amount (Rs.)", x_mm: 162.0, max_chars: 18, bold: true },
            ],
            rows: vec![
                vec!["Payroll Expense (Period)".into(), format_num_inr(pnl.payroll_expenses_paise)],
                vec!["Salary Paid (Period)".into(), format_num_inr(cf.payroll_payments_paise)],
                vec!["Advances Paid (Period)".into(), format_num_inr(cf.payroll_advances_paise)],
                vec!["Staff Outstanding Due".into(), format_num_inr(data.payroll_summary.total_due_paise)],
            ],
            totals: None, empty_note: "No payroll activity in period.",
        });
    }

    if include_all || section == "sales" {
        let p_rows: Vec<Vec<String>> = data
            .top_products
            .iter()
            .map(|p| {
                vec![
                    p.name.clone(),
                    format_qty(p.total_sold_milli),
                    format_num_inr(p.total_revenue_paise),
                ]
            })
            .collect();
        sections.push(PdfSection {
            heading: format!("Top Products Sold ({})", data.top_products.len()),
            cols: vec![
                PdfCol { header: "Product", x_mm: 12.0, max_chars: 52, bold: true },
                PdfCol { header: "Total Qty", x_mm: 120.0, max_chars: 14, bold: false },
                PdfCol { header: "Revenue (Rs.)", x_mm: 158.0, max_chars: 16, bold: true },
            ],
            rows: p_rows,
            totals: None,
            empty_note: "No product sales in period.",
        });
    }

    let slug = sanitize_slug(if section.is_empty() { "overview" } else { &section });
    Ok(render_pdf_report(PdfReportSpec {
        filename: format!("hisab_analysis_{}_{}.pdf", slug, Utc::now().format("%Y%m%d")),
        biz_name: biz.name,
        biz_gst: biz.gst_number,
        title: format!("BUSINESS ANALYSIS — {}", slug.to_ascii_uppercase()),
        period_label: period,
        generated_at: gen,
        summary_lines,
        sections,
    }))
}

pub fn export_analysis_xlsx(
    conn: &Connection,
    input: &AnalysisExportInput,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (_, _, _, _) =
        validate_optional_date_range(input.start_date.as_deref(), input.end_date.as_deref())?;
    let data = get_analysis(
        conn,
        &DateRangeFilter {
            start_date: input.start_date.clone(),
            end_date: input.end_date.clone(),
        },
    )?;

    let period = format_period_label(input.start_date.as_deref(), input.end_date.as_deref());
    let slug = sanitize_slug(if input.section.trim().is_empty() {
        "overview"
    } else {
        input.section.trim()
    });
    let pnl = &data.profit_and_loss;
    let cf = &data.cash_flow;

    let mut pnl_rows = vec![
        vec![XlsxCell::Text("Gross Sales (After Discounts, Excl. GST)".into()), XlsxCell::InrPaise(pnl.gross_sales_paise)],
        vec![XlsxCell::Text("Less: Sales Returns (Excl. GST)".into()), XlsxCell::InrPaise(-pnl.sales_returns_paise)],
        vec![XlsxCell::Text("Net Sales Revenue".into()), XlsxCell::InrPaise(pnl.sales_revenue_paise)],
        vec![XlsxCell::Text("Transport Recovered".into()), XlsxCell::InrPaise(pnl.freight_recovered_paise)],
        vec![XlsxCell::Text("Net Operating Revenue".into()), XlsxCell::InrPaise(pnl.net_revenue_paise)],
        vec![XlsxCell::Text("Recorded Direct Product Cost (COGS)".into()), XlsxCell::InrPaise(-pnl.recorded_direct_cost_paise)],
        vec![
            XlsxCell::Text(if pnl.has_complete_cost_data { "Gross Profit" } else { "Gross Profit (Incomplete - Missing Unit Cost)" }.into()),
            XlsxCell::InrPaise(pnl.gross_profit_paise),
        ],
        vec![XlsxCell::Text("Other Income / Adjustments Net".into()), XlsxCell::InrPaise(pnl.adjustments_income_paise)],
        vec![XlsxCell::Text("Operating Expenses".into()), XlsxCell::InrPaise(-pnl.operating_expenses_paise)],
        vec![XlsxCell::Text("Payroll Expenses".into()), XlsxCell::InrPaise(-pnl.payroll_expenses_paise)],
        vec![
            XlsxCell::Text(if pnl.has_complete_cost_data { "Net Profit" } else { "Net Profit (Incomplete - Missing Unit Cost)" }.into()),
            XlsxCell::InrPaise(pnl.net_profit_paise),
        ],
    ];
    for (cat, amt) in &pnl.expense_breakdown {
        pnl_rows.push(vec![
            XlsxCell::Text(format!("Expense Category: {cat}")),
            XlsxCell::InrPaise(*amt),
        ]);
    }

    let cf_rows = vec![
        vec![XlsxCell::Text("Customer Payments Received".into()), XlsxCell::InrPaise(cf.customer_payments_received_paise)],
        vec![XlsxCell::Text("Sale Inline Payments Received".into()), XlsxCell::InrPaise(cf.sale_inline_payments_received_paise)],
        vec![XlsxCell::Text("Total Cash In".into()), XlsxCell::InrPaise(cf.total_cash_in_paise)],
        vec![XlsxCell::Text("Customer Payments Given".into()), XlsxCell::InrPaise(-cf.customer_payments_given_paise)],
        vec![XlsxCell::Text("Product Received Inline Paid".into()), XlsxCell::InrPaise(-cf.received_goods_inline_paid_paise)],
        vec![XlsxCell::Text("Business Expense Payments".into()), XlsxCell::InrPaise(-cf.expense_payments_paise)],
        vec![XlsxCell::Text("Payroll Cash Paid".into()), XlsxCell::InrPaise(-cf.payroll_payments_paise)],
        vec![XlsxCell::Text("Payroll Advances Paid".into()), XlsxCell::InrPaise(-cf.payroll_advances_paise)],
        vec![XlsxCell::Text("Total Cash Out".into()), XlsxCell::InrPaise(-cf.total_cash_out_paise)],
        vec![XlsxCell::Text("Net Cash Flow".into()), XlsxCell::InrPaise(cf.net_cash_flow_paise)],
    ];

    let bal_rows: Vec<Vec<XlsxCell>> = data
        .customer_balances
        .iter()
        .map(|c| {
            vec![
                XlsxCell::Text(c.name.clone()),
                XlsxCell::Text(c.business_name.clone()),
                XlsxCell::Text(c.phone.clone()),
                XlsxCell::InrPaise(c.product_sent_paise),
                XlsxCell::InrPaise(c.product_received_paise),
                XlsxCell::InrPaise(c.payment_received_paise),
                XlsxCell::InrPaise(c.payment_given_paise),
                XlsxCell::InrPaise(c.current_balance_paise),
                XlsxCell::Text(if c.current_balance_paise > 0 {
                    "Receivable".into()
                } else if c.current_balance_paise < 0 {
                    "Payable".into()
                } else {
                    "Settled".into()
                }),
            ]
        })
        .collect();

    let prod_rows: Vec<Vec<XlsxCell>> = data
        .top_products
        .iter()
        .map(|p| {
            vec![
                XlsxCell::Text(p.name.clone()),
                XlsxCell::QtyMilli(p.total_sold_milli),
                XlsxCell::InrPaise(p.total_revenue_paise),
            ]
        })
        .collect();

    render_xlsx_report(
        format!("hisab_analysis_{}_{}.xlsx", slug, Utc::now().format("%Y%m%d")),
        vec![
            XlsxSheetSpec {
                name: "Profit & Loss".into(),
                title: format!("{} — Profit & Loss (Accrual)", biz.name),
                subtitle: format!(
                    "Period: {} | Costed lines: {}, Uncosted lines: {}",
                    period, pnl.costed_lines_count, pnl.uncosted_lines_count
                ),
                widths: vec![38.0, 18.0],
                headers: vec!["Line Item", "Amount (INR)"],
                rows: pnl_rows,
                totals: None,
                empty_note: "No P&L data.",
            },
            XlsxSheetSpec {
                name: "Cash Flow".into(),
                title: format!("{} — Cash Flow Statement", biz.name),
                subtitle: format!("Period: {}", period),
                widths: vec![38.0, 18.0],
                headers: vec!["Cash Movement Line", "Amount (INR)"],
                rows: cf_rows,
                totals: None,
                empty_note: "No cashflow data.",
            },
            XlsxSheetSpec {
                name: "Customer Balances".into(),
                title: format!("{} — Customer Receivables & Payables", biz.name),
                subtitle: format!(
                    "Receivables: {} | Payables: {} | Net: {}",
                    format_inr_plain(data.total_receivables_paise),
                    format_inr_plain(data.total_payables_paise),
                    format_inr_plain(data.net_outstanding_paise)
                ),
                widths: vec![24.0, 22.0, 14.0, 15.0, 15.0, 15.0, 15.0, 16.0, 12.0],
                headers: vec![
                    "Customer",
                    "Business Name",
                    "Phone",
                    "Product Sent",
                    "Product Received",
                    "Payment Received",
                    "Payment Given",
                    "Current Balance",
                    "Status",
                ],
                rows: bal_rows,
                totals: None,
                empty_note: "No customer balances.",
            },
            XlsxSheetSpec {
                name: "Top Products".into(),
                title: format!("{} — Product Sales Summary", biz.name),
                subtitle: format!("Period: {}", period),
                widths: vec![34.0, 14.0, 18.0],
                headers: vec!["Product Name", "Total Qty", "Total Revenue (INR)"],
                rows: prod_rows,
                totals: None,
                empty_note: "No product sales.",
            },
            XlsxSheetSpec {
                name: "Expense Analysis".into(),
                title: format!("{} — Expense Analysis", biz.name),
                subtitle: format!("Period: {}", period),
                widths: vec![38.0, 18.0],
                headers: vec!["Expense Line", "Amount (INR)"],
                rows: vec![
                    vec![XlsxCell::Text("Total Expenses".into()), XlsxCell::InrPaise(data.expense_summary.total_amount_paise + data.expense_summary.historical_total_amount_paise)],
                    vec![XlsxCell::Text("Paid Expenses".into()), XlsxCell::InrPaise(data.expense_summary.paid_amount_paise + data.expense_summary.historical_paid_amount_paise)],
                    vec![XlsxCell::Text("Unpaid Expenses".into()), XlsxCell::InrPaise(data.expense_summary.unpaid_amount_paise)],
                ],
                totals: None, empty_note: "No expenses in period.",
            },
            XlsxSheetSpec {
                name: "Payroll Analysis".into(),
                title: format!("{} — Payroll Analysis", biz.name),
                subtitle: format!("Period: {}", period),
                widths: vec![38.0, 18.0],
                headers: vec!["Payroll Line", "Amount (INR)"],
                rows: vec![
                    vec![XlsxCell::Text("Payroll Expense (Period)".into()), XlsxCell::InrPaise(pnl.payroll_expenses_paise)],
                    vec![XlsxCell::Text("Salary Paid (Period)".into()), XlsxCell::InrPaise(cf.payroll_payments_paise)],
                    vec![XlsxCell::Text("Advances Paid (Period)".into()), XlsxCell::InrPaise(cf.payroll_advances_paise)],
                    vec![XlsxCell::Text("Staff Outstanding Due".into()), XlsxCell::InrPaise(data.payroll_summary.total_due_paise)],
                ],
                totals: None, empty_note: "No payroll activity in period.",
            },
        ],
    )
}
