//! Exports & Invoices service — Streaming XLSX, PDF statements, GST/Non-GST Invoice PDF & persistence,
//! plus full Hisab JSON data snapshot export.

use crate::error::{AppError, AppResult};
use crate::models::{
    BusinessProfile, CustomerListFilter, ExportResult, GenerateInvoiceInput,
    GenerateLinkedInvoiceInput, InvoiceProductLine, InvoiceRecord, TransactionFilter,
};
use crate::services::business::get_business_profile;
use crate::services::customers::{build_customer_where_clause, create_customer_in_tx, get_customer_by_id};
use crate::services::ledger::{build_transaction_where_clause, get_transaction_by_id};
use crate::services::pdf::{PdfDoc, PdfFont, PdfLayer};
use crate::services::{
    calc_line_amount_paise, calc_tax_paise, format_indian_integer, format_inr_plain,
    number_to_words_indian, parse_tx_date,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use rust_xlsxwriter::{Format, Workbook, XlsxError};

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

fn write_text(layer: &mut PdfLayer, font: PdfFont, size: f32, x: f32, y: f32, text: &str) {
    layer.write_text(font, size, x, y, text);
}

fn draw_line(layer: &mut PdfLayer, x1: f32, y1: f32, x2: f32, y2: f32) {
    layer.draw_line(x1, y1, x2, y2);
}

pub fn friendly_tx_label(category: &str, tx_type: &str, doc_kind: &str) -> &'static str {
    match doc_kind {
        "OPENING_RECEIVABLE" | "OPENING_PAYABLE" => "Opening Balance",
        "ADJ_RECEIVABLE" | "ADJ_PAYABLE" => "Adjustment",
        "REVERSAL" => "Reversal",
        _ => match (category, tx_type) {
            ("SALE", "sent") => "Product Sent",
            ("SALE", "received") => "Product Received",
            ("PAYMENT", "received") => "Payment Received",
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => "Payment Given",
            _ => "Transaction",
        },
    }
}

pub fn export_customers_xlsx(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<ExportResult> {
    let (where_sql, bind_vals) = build_customer_where_clause(filter)?;

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Customers").map_err(xlsx_err)?;

    let bold = Format::new().set_bold();
    let money_fmt = Format::new().set_num_format("#,##0.00");
    let headers = [
        "Customer Name",
        "Phone",
        "Business Name",
        "GSTIN",
        "Address",
        "Product Sent / Billed (INR)",
        "Settled / Paid (INR)",
        "Current Balance (INR)",
        "Balance Status",
        "Created At",
    ];
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }

    let sql = format!(
        "SELECT name, phone, business_name, gst_number, address,
                total_purchase_paise, total_paid_paise, current_due_paise, created_at
         FROM customers {where_sql} ORDER BY name_lower ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut row_idx = 1u32;
    while let Some(r) = rows.next()? {
        let name: String = r.get(0)?;
        let phone: String = r.get(1)?;
        let biz: String = r.get(2)?;
        let gst: String = r.get(3)?;
        let addr: String = r.get(4)?;
        let sent: i64 = r.get(5)?;
        let paid: i64 = r.get(6)?;
        let bal: i64 = r.get(7)?;
        let created: String = r.get(8)?;

        let status = if bal > 0 {
            "Receivable"
        } else if bal < 0 {
            "Payable"
        } else {
            "Settled"
        };

        ws.write_string(row_idx, 0, &name).map_err(xlsx_err)?;
        ws.write_string(row_idx, 1, &phone).map_err(xlsx_err)?;
        ws.write_string(row_idx, 2, &biz).map_err(xlsx_err)?;
        ws.write_string(row_idx, 3, &gst).map_err(xlsx_err)?;
        ws.write_string(row_idx, 4, &addr).map_err(xlsx_err)?;
        ws.write_number_with_format(row_idx, 5, sent as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws.write_number_with_format(row_idx, 6, paid as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws.write_number_with_format(row_idx, 7, bal as f64 / 100.0, &money_fmt)
            .map_err(xlsx_err)?;
        ws.write_string(row_idx, 8, status).map_err(xlsx_err)?;
        ws.write_string(row_idx, 9, &created).map_err(xlsx_err)?;
        row_idx += 1;
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        format!("hisab_customers_{}.xlsx", Utc::now().format("%Y%m%d")),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}

pub fn export_customers_pdf(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (where_sql, bind_vals) = build_customer_where_clause(filter)?;

    let mut doc = PdfDoc::new("Hisab Customers Report");
    let mut cur_layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;
    write_text(&mut cur_layer, font_bold, 15.0, 14.0, 280.0, &biz.name);
    write_text(
        &mut cur_layer,
        font_bold,
        11.0,
        14.0,
        272.0,
        "Customers Directory & Balance Summary",
    );
    draw_line(&mut cur_layer, 12.0, 267.0, 198.0, 267.0);

    let draw_hdr = |layer: &mut PdfLayer, y: f32| {
        write_text(layer, font_bold, 8.5, 14.0, y, "Customer");
        write_text(layer, font_bold, 8.5, 68.0, y, "Phone");
        write_text(layer, font_bold, 8.5, 100.0, y, "Billed");
        write_text(layer, font_bold, 8.5, 134.0, y, "Settled");
        write_text(layer, font_bold, 8.5, 168.0, y, "Net Balance");
        draw_line(layer, 12.0, y - 2.0, 198.0, y - 2.0);
    };

    let mut y = 260.0f32;
    draw_hdr(&mut cur_layer, y);
    y -= 7.0;

    let sql = format!(
        "SELECT name, phone, total_purchase_paise, total_paid_paise, current_due_paise
         FROM customers {where_sql} ORDER BY name_lower ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut total_due_sum = 0i64;
    let mut count = 0usize;

    while let Some(r) = rows.next()? {
        if y < 24.0 {
            cur_layer = doc.finish_page_and_next(cur_layer);
            y = 280.0;
            draw_hdr(&mut cur_layer, y);
            y -= 7.0;
        }
        let name: String = r.get(0)?;
        let phone: String = r.get(1)?;
        let purch: i64 = r.get(2)?;
        let paid: i64 = r.get(3)?;
        let due: i64 = r.get(4)?;
        total_due_sum = total_due_sum
            .checked_add(due)
            .ok_or_else(|| AppError::Validation("Total due overflow".into()))?;
        count += 1;

        let short_name: String = name.chars().take(28).collect();
        let bal_tag = if due > 0 {
            format!("{} (Recv)", format_inr_plain(due))
        } else if due < 0 {
            format!("{} (Pay)", format_inr_plain(due.abs()))
        } else {
            "Settled".to_string()
        };
        write_text(&mut cur_layer, font_reg, 8.0, 14.0, y, &short_name);
        write_text(&mut cur_layer, font_reg, 8.0, 68.0, y, &phone);
        write_text(&mut cur_layer, font_reg, 8.0, 100.0, y, &format_inr_plain(purch));
        write_text(&mut cur_layer, font_reg, 8.0, 134.0, y, &format_inr_plain(paid));
        write_text(&mut cur_layer, font_bold, 8.0, 168.0, y, &bal_tag);
        y -= 5.5;
    }

    if y < 24.0 {
        cur_layer = doc.finish_page_and_next(cur_layer);
        y = 275.0;
    }
    draw_line(&mut cur_layer, 12.0, y, 198.0, y);
    y -= 6.0;
    write_text(
        &mut cur_layer,
        font_bold,
        9.0,
        14.0,
        y,
        &format!(
            "Total Customers: {}  |  Net Balance: {}",
            count,
            format_inr_plain(total_due_sum)
        ),
    );

    let bytes = doc.finish(cur_layer);
    Ok(to_export_result(
        format!("hisab_customers_{}.pdf", Utc::now().format("%Y%m%d")),
        "application/pdf",
        bytes,
    ))
}

pub fn export_transactions_xlsx(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let (where_sql, bind_vals) = build_transaction_where_clause(filter)?;

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Transactions").map_err(xlsx_err)?;

    let bold = Format::new().set_bold();
    let money_fmt = Format::new().set_num_format("#,##0.00");
    let headers = [
        "Date",
        "Customer",
        "Transaction Type",
        "Particulars / Product",
        "Qty",
        "Unit Price (INR)",
        "Total (INR)",
        "Payment Method",
        "Notes",
    ];
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }

    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.outward_freight_paise, t.discount_paise,
                t.payment_method, t.notes
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let mut item_stmt = conn.prepare(
        "SELECT name, qty_milli, unit, price_paise, discount_paise
         FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC, id ASC",
    )?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut row_idx = 1u32;

    while let Some(r) = rows.next()? {
        let tx_id: String = r.get(0)?;
        let tx_date: String = r.get(1)?;
        let cust_name: String = r.get(2)?;
        let cat: String = r.get(3)?;
        let tx_type: String = r.get(4)?;
        let doc_kind: String = r.get(5)?;
        let amt: i64 = r.get(6)?;
        let transport: i64 = r.get(7)?;
        let _discount: i64 = r.get(8)?;
        let method: Option<String> = r.get(9)?;
        let notes: String = r.get(10)?;

        let label = friendly_tx_label(&cat, &tx_type, &doc_kind);
        let items: Vec<(String, i64, String, i64, i64)> = item_stmt
            .query_map([&tx_id], |ir| {
                Ok((ir.get(0)?, ir.get(1)?, ir.get(2)?, ir.get(3)?, ir.get(4)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        if items.is_empty() {
            let particulars = if !notes.trim().is_empty() {
                notes.clone()
            } else {
                method
                    .as_deref()
                    .map(|m| m.to_ascii_uppercase())
                    .unwrap_or_else(|| label.to_string())
            };
            ws.write_string(row_idx, 0, &tx_date).map_err(xlsx_err)?;
            ws.write_string(row_idx, 1, &cust_name).map_err(xlsx_err)?;
            ws.write_string(row_idx, 2, label).map_err(xlsx_err)?;
            ws.write_string(row_idx, 3, &particulars).map_err(xlsx_err)?;
            ws.write_string(row_idx, 4, "-").map_err(xlsx_err)?;
            ws.write_string(row_idx, 5, "-").map_err(xlsx_err)?;
            ws.write_number_with_format(row_idx, 6, amt as f64 / 100.0, &money_fmt)
                .map_err(xlsx_err)?;
            ws.write_string(row_idx, 7, method.as_deref().unwrap_or(""))
                .map_err(xlsx_err)?;
            ws.write_string(row_idx, 8, &notes).map_err(xlsx_err)?;
            row_idx += 1;
        } else {
            for (idx, (name, qty_milli, unit, price_paise, line_disc)) in items.iter().enumerate() {
                let qty_f = *qty_milli as f64 / 1000.0;
                let line_gross = ((*qty_milli as i128 * *price_paise as i128) + 500) / 1000;
                let line_net = (line_gross as i64 - *line_disc).max(0);
                let row_total = if items.len() == 1 {
                    amt
                } else {
                    line_net
                };
                let part = if idx == 0 && transport > 0 && items.len() == 1 {
                    format!("{} (incl. {} transport)", name, format_inr_plain(transport))
                } else {
                    name.clone()
                };
                ws.write_string(row_idx, 0, &tx_date).map_err(xlsx_err)?;
                ws.write_string(row_idx, 1, &cust_name).map_err(xlsx_err)?;
                ws.write_string(row_idx, 2, label).map_err(xlsx_err)?;
                ws.write_string(row_idx, 3, &part).map_err(xlsx_err)?;
                ws.write_string(row_idx, 4, &format!("{qty_f:.2} {unit}"))
                    .map_err(xlsx_err)?;
                ws.write_number_with_format(row_idx, 5, *price_paise as f64 / 100.0, &money_fmt)
                    .map_err(xlsx_err)?;
                ws.write_number_with_format(row_idx, 6, row_total as f64 / 100.0, &money_fmt)
                    .map_err(xlsx_err)?;
                ws.write_string(row_idx, 7, method.as_deref().unwrap_or(""))
                    .map_err(xlsx_err)?;
                ws.write_string(row_idx, 8, &notes).map_err(xlsx_err)?;
                row_idx += 1;
            }
        }
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        format!("hisab_statement_{}.xlsx", Utc::now().format("%Y%m%d")),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}

pub fn export_transactions_pdf(
    conn: &Connection,
    filter: &TransactionFilter,
) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;
    let (where_sql, bind_vals) = build_transaction_where_clause(filter)?;
    let cust_title: Option<String> = match filter.customer_id.as_deref() {
        Some(cid) if !cid.trim().is_empty() => conn
            .query_row("SELECT name FROM customers WHERE id = ?1", [cid], |r| r.get(0))
            .optional()?,
        _ => None,
    };

    let mut doc = PdfDoc::new("Hisab Account Statement");
    let mut cur_layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;
    write_text(&mut cur_layer, font_bold, 15.0, 14.0, 280.0, &biz.name);
    write_text(
        &mut cur_layer,
        font_bold,
        11.0,
        14.0,
        272.0,
        &format!(
            "Account Ledger Statement{}",
            cust_title
                .as_ref()
                .map(|c| format!(" - {}", c))
                .unwrap_or_default()
        ),
    );
    draw_line(&mut cur_layer, 12.0, 267.0, 198.0, 267.0);

    let draw_table_header = |layer: &mut PdfLayer, y: f32| {
        write_text(layer, font_bold, 8.5, 14.0, y, "Date");
        write_text(layer, font_bold, 8.5, 36.0, y, "Customer");
        write_text(layer, font_bold, 8.5, 76.0, y, "Type");
        write_text(layer, font_bold, 8.5, 108.0, y, "Particulars");
        write_text(layer, font_bold, 8.5, 168.0, y, "Total (Rs.)");
        draw_line(layer, 12.0, y - 2.0, 198.0, y - 2.0);
    };

    let mut y = 260.0f32;
    draw_table_header(&mut cur_layer, y);
    y -= 7.0;

    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.payment_method, t.notes
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut item_stmt = conn.prepare(
        "SELECT name, qty_milli, unit, price_paise FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC",
    )?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    while let Some(r) = rows.next()? {
        if y < 22.0 {
            cur_layer = doc.finish_page_and_next(cur_layer);
            y = 280.0;
            draw_table_header(&mut cur_layer, y);
            y -= 7.0;
        }
        let tx_id: String = r.get(0)?;
        let date: String = r.get(1)?;
        let cname: String = r.get(2)?;
        let cat: String = r.get(3)?;
        let ttype: String = r.get(4)?;
        let dk: String = r.get(5)?;
        let amt: i64 = r.get(6)?;
        let method: Option<String> = r.get(7)?;
        let notes: String = r.get(8)?;

        let label = friendly_tx_label(&cat, &ttype, &dk);
        let item_names: Vec<String> = item_stmt
            .query_map([&tx_id], |ir| {
                let n: String = ir.get(0)?;
                Ok(n)
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let part = if !item_names.is_empty() {
            item_names.join(", ")
        } else if !notes.trim().is_empty() {
            notes
        } else {
            method.unwrap_or_else(|| "-".into()).to_ascii_uppercase()
        };

        write_text(&mut cur_layer, font_reg, 8.0, 14.0, y, &date);
        write_text(
            &mut cur_layer,
            font_reg,
            8.0,
            36.0,
            y,
            &cname.chars().take(20).collect::<String>(),
        );
        write_text(&mut cur_layer, font_reg, 8.0, 76.0, y, label);
        write_text(
            &mut cur_layer,
            font_reg,
            8.0,
            108.0,
            y,
            &part.chars().take(32).collect::<String>(),
        );
        write_text(&mut cur_layer, font_reg, 8.0, 168.0, y, &format_inr_plain(amt));
        y -= 5.5;
    }

    let bytes = doc.finish(cur_layer);
    Ok(to_export_result(
        format!("hisab_statement_{}.pdf", Utc::now().format("%Y%m%d")),
        "application/pdf",
        bytes,
    ))
}

fn available_invoice_number(
    conn: &Connection,
    prefix: &str,
    mut seq: i64,
) -> AppResult<(String, i64)> {
    let mut occupied =
        conn.prepare_cached("SELECT EXISTS(SELECT 1 FROM invoices WHERE invoice_number = ?1)")?;
    loop {
        let number = format!("{prefix}{seq:04}");
        if !occupied.query_row([&number], |row| row.get::<_, bool>(0))? {
            return Ok((number, seq));
        }
        seq = seq
            .checked_add(1)
            .ok_or_else(|| AppError::Conflict("Invoice sequence exhausted".into()))?;
    }
}

pub fn get_next_invoice_number(conn: &Connection) -> AppResult<String> {
    let biz = get_business_profile(conn)?;
    let (number, _) = available_invoice_number(conn, &biz.invoice_prefix, biz.invoice_next_seq)?;
    Ok(number)
}

pub fn generate_invoice_pdf(
    conn: &mut Connection,
    input: GenerateInvoiceInput,
) -> AppResult<(ExportResult, InvoiceRecord)> {
    let biz = get_business_profile(conn)?;
    let (expected_auto, seq) =
        available_invoice_number(conn, &biz.invoice_prefix, biz.invoice_next_seq)?;
    let auto_seq = (input.invoice_number.trim() == expected_auto).then_some(seq);
    generate_invoice_pdf_internal(conn, input, None, auto_seq)
}

pub fn generate_linked_invoice_pdf(
    conn: &mut Connection,
    input: GenerateLinkedInvoiceInput,
) -> AppResult<(ExportResult, InvoiceRecord)> {
    let existing_inv: Option<String> = conn
        .query_row(
            "SELECT invoice_number FROM invoices WHERE linked_sale_tx_id = ?1",
            params![input.sale_transaction_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(inv_no) = existing_inv {
        return Err(AppError::Conflict(format!(
            "An invoice ({}) is already linked to this sale transaction.",
            inv_no
        )));
    }

    let sale = get_transaction_by_id(conn, &input.sale_transaction_id)?;
    if sale.category != "SALE" || sale.transaction_type != "sent" {
        return Err(AppError::Validation(
            "Only Product Sent sales can be linked to an invoice.".into(),
        ));
    }
    if sale.is_reversed {
        return Err(AppError::Conflict(
            "Cannot generate an invoice for a reversed sale.".into(),
        ));
    }

    let biz = get_business_profile(conn)?;
    let cust = get_customer_by_id(conn, &sale.customer_id)?;

    let (expected_auto, seq) =
        available_invoice_number(conn, &biz.invoice_prefix, biz.invoice_next_seq)?;
    let inv_num = input
        .invoice_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&expected_auto)
        .to_owned();
    let auto_seq = (inv_num == expected_auto).then_some(seq);

    let mut products: Vec<InvoiceProductLine> = Vec::with_capacity(sale.items.len());
    let mut line_discount_sum = 0i64;
    for it in &sale.items {
        let gross = calc_line_amount_paise(it.qty_milli, it.price_paise)?;
        let net_line = gross
            .checked_sub(it.discount_paise)
            .ok_or_else(|| AppError::Validation("Invoice line discount exceeds gross amount".into()))?;
        line_discount_sum = line_discount_sum
            .checked_add(it.discount_paise)
            .ok_or_else(|| AppError::Validation("Line discount overflow".into()))?;
        products.push(InvoiceProductLine {
            product_id: it.product_id.clone(),
            desc: it.name.clone(),
            unit: it.unit.clone(),
            hsn: it.hsn_code.clone(),
            qty_milli: it.qty_milli,
            rate_paise: it.price_paise,
            discount_paise: it.discount_paise,
            line_net_paise: Some(net_line),
        });
    }
    // `sale.discount_paise` stores (line discounts + bill discount). Since each product line's
    // `line_net_paise` already reflects `it.discount_paise`, pass only the bill-level portion here.
    let bill_discount_paise = (sale.discount_paise - line_discount_sum).max(0);

    let gen_input = GenerateInvoiceInput {
        invoice_number: inv_num,
        invoice_date: sale.tx_date,
        is_gst_invoice: input.is_gst_invoice,
        customer_id: Some(cust.id),
        customer_name: cust.name,
        customer_business_name: cust.business_name,
        customer_addr1: cust.address,
        customer_addr2: cust.phone,
        customer_gst: cust.gst_number,
        bdesc: biz.invoice_description.clone(),
        cgst_bps: if input.is_gst_invoice { input.cgst_bps } else { 0 },
        sgst_bps: if input.is_gst_invoice { input.sgst_bps } else { 0 },
        igst_bps: if input.is_gst_invoice { input.igst_bps } else { 0 },
        discount_paise: bill_discount_paise,
        transportation_cost_paise: sale.transportation_cost_paise,
        paid_amount_paise: sale.paid_amount_paise,
        payment_method: sale.payment_method,
        notes: input.notes.or_else(|| (!sale.notes.is_empty()).then_some(sale.notes)),
        terms: input.terms.or_else(|| (!biz.invoice_terms.is_empty()).then_some(biz.invoice_terms)),
        bank_name: biz.bank_name.clone(),
        bank_branch: biz.bank_branch.clone(),
        bank_account: biz.bank_account.clone(),
        bank_ifsc: biz.bank_ifsc.clone(),
        products,
    };

    generate_invoice_pdf_internal(conn, gen_input, Some(sale.id), auto_seq)
}

fn resolve_invoice_customer_id(
    conn: &Connection,
    input: &GenerateInvoiceInput,
) -> AppResult<String> {
    if let Some(cid) = input.customer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM customers WHERE id = ?1)",
            [cid],
            |r| r.get(0),
        )?;
        if exists {
            return Ok(cid.to_string());
        }
        return Err(AppError::NotFound(format!("Customer '{cid}' not found")));
    }

    let name_trimmed = input.customer_name.trim();
    if let Some(existing) = conn
        .query_row(
            "SELECT id FROM customers WHERE name_lower = ?1 LIMIT 1",
            [name_trimmed.to_lowercase()],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(existing);
    }

    let created = create_customer_in_tx(
        conn,
        crate::models::CreateCustomerInput {
            name: name_trimmed.to_string(),
            phone: (!input.customer_addr2.trim().is_empty()).then(|| input.customer_addr2.clone()),
            business_name: (!input.customer_business_name.trim().is_empty())
                .then(|| input.customer_business_name.clone()),
            gst_number: (!input.customer_gst.trim().is_empty()).then(|| input.customer_gst.clone()),
            address: (!input.customer_addr1.trim().is_empty()).then(|| input.customer_addr1.clone()),
            notes: Some("Created from invoice".into()),
            opening_balance_paise: None,
            opening_date: None,
        },
    )?;
    Ok(created.id)
}

fn generate_invoice_pdf_internal(
    conn: &mut Connection,
    input: GenerateInvoiceInput,
    linked_sale_tx_id: Option<String>,
    auto_seq: Option<i64>,
) -> AppResult<(ExportResult, InvoiceRecord)> {
    if input.invoice_number.trim().is_empty() {
        return Err(AppError::Validation("Invoice number is required".into()));
    }
    if input.customer_name.trim().is_empty() {
        return Err(AppError::Validation("Customer name is required".into()));
    }
    if input.products.is_empty() || input.products.len() > 500 {
        return Err(AppError::Validation(
            "Invoice must contain between 1 and 500 product lines".into(),
        ));
    }
    let cgst_bps = if input.is_gst_invoice { input.cgst_bps } else { 0 };
    let sgst_bps = if input.is_gst_invoice { input.sgst_bps } else { 0 };
    let igst_bps = if input.is_gst_invoice { input.igst_bps } else { 0 };

    if cgst_bps < 0
        || sgst_bps < 0
        || igst_bps < 0
        || cgst_bps > 10_000
        || sgst_bps > 10_000
        || igst_bps > 10_000
        || (cgst_bps + sgst_bps + igst_bps) > 10_000
    {
        return Err(AppError::Validation(
            "GST basis points must be between 0 and 10000 (100%)".into(),
        ));
    }
    if (cgst_bps > 0 || sgst_bps > 0) && igst_bps > 0 {
        return Err(AppError::Validation(
            "CGST/SGST (intra-state) and IGST (inter-state) are mutually exclusive on the same invoice.".into(),
        ));
    }
    if input.discount_paise < 0 || input.transportation_cost_paise < 0 || input.paid_amount_paise < 0 {
        return Err(AppError::Validation(
            "Discount, transport, and paid amounts cannot be negative".into(),
        ));
    }

    let biz = get_business_profile(conn)?;
    if input.is_gst_invoice
        && matches!(
            biz.gst_registration_type.as_str(),
            "UNREGISTERED" | "COMPOSITION"
        )
        && (cgst_bps > 0 || sgst_bps > 0 || igst_bps > 0)
    {
        return Err(AppError::Validation(format!(
            "GST registration type '{}' cannot charge CGST/SGST/IGST on invoices.",
            biz.gst_registration_type
        )));
    }

    let (inv_date_str, inv_date_epoch_ms) = parse_tx_date(Some(&input.invoice_date))?;

    let mut subtotal_paise = 0i64;
    let mut line_subtotals = Vec::with_capacity(input.products.len());
    for line in &input.products {
        if line.qty_milli <= 0 {
            return Err(AppError::Validation("Invoice quantity must be positive".into()));
        }
        if line.rate_paise < 0 || line.discount_paise < 0 {
            return Err(AppError::Validation("Rate and discount cannot be negative".into()));
        }
        let amt = match line.line_net_paise {
            Some(net) if net >= 0 => net,
            Some(_) => return Err(AppError::Validation("Line net amount cannot be negative".into())),
            None => calc_line_amount_paise(line.qty_milli, line.rate_paise)?
                .checked_sub(line.discount_paise)
                .ok_or_else(|| AppError::Validation("Line discount exceeds gross amount".into()))?,
        };
        subtotal_paise = subtotal_paise
            .checked_add(amt)
            .ok_or_else(|| AppError::Validation("Invoice subtotal overflow".into()))?;
        line_subtotals.push(amt);
    }

    let taxable_base = subtotal_paise
        .checked_sub(input.discount_paise)
        .ok_or_else(|| AppError::Validation("Invoice discount exceeds subtotal".into()))?
        .checked_add(input.transportation_cost_paise)
        .ok_or_else(|| AppError::Validation("Invoice taxable base overflow".into()))?;

    let cgst_paise = calc_tax_paise(taxable_base, cgst_bps)?;
    let sgst_paise = calc_tax_paise(taxable_base, sgst_bps)?;
    let igst_paise = calc_tax_paise(taxable_base, igst_bps)?;
    let grand_total_paise = taxable_base
        .checked_add(cgst_paise)
        .and_then(|v| v.checked_add(sgst_paise))
        .and_then(|v| v.checked_add(igst_paise))
        .ok_or_else(|| AppError::Validation("Invoice grand total overflow".into()))?;

    let resolved_cid = resolve_invoice_customer_id(conn, &input)?;
    let pdf_bytes = render_invoice_pdf_bytes(
        &biz,
        &input,
        &inv_date_str,
        &line_subtotals,
        subtotal_paise,
        cgst_bps,
        sgst_bps,
        igst_bps,
        cgst_paise,
        sgst_paise,
        igst_paise,
        grand_total_paise,
    );

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    let notes_str = input.notes.clone().unwrap_or_default();
    let terms_str = input
        .terms
        .clone()
        .unwrap_or_else(|| biz.invoice_terms.clone());

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if let Some(ref stx) = linked_sale_tx_id {
        if let Some(existing_inv) = tx
            .query_row(
                "SELECT invoice_number FROM invoices WHERE linked_sale_tx_id = ?1",
                params![stx],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            return Err(AppError::Conflict(format!(
                "An invoice ({}) is already linked to this sale transaction.",
                existing_inv
            )));
        }
    }
    let inv_dup: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM invoices WHERE invoice_number = ?1)",
        params![input.invoice_number.trim()],
        |r| r.get(0),
    )?;
    if inv_dup {
        return Err(AppError::Conflict(format!(
            "Invoice number '{}' already exists.",
            input.invoice_number
        )));
    }

    tx.execute(
        "INSERT INTO invoices (
            id, invoice_number, customer_id, linked_sale_tx_id, invoice_date, invoice_date_epoch_ms,
            is_gst_invoice, subtotal_paise, discount_paise, cgst_bps, sgst_bps, igst_bps,
            cgst_paise, sgst_paise, igst_paise, transportation_cost_paise, total_amount_paise,
            paid_amount_paise, payment_method, notes, terms, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
        params![
            id,
            input.invoice_number.trim(),
            resolved_cid,
            linked_sale_tx_id,
            inv_date_str,
            inv_date_epoch_ms,
            if input.is_gst_invoice { 1 } else { 0 },
            subtotal_paise,
            input.discount_paise,
            cgst_bps,
            sgst_bps,
            igst_bps,
            cgst_paise,
            sgst_paise,
            igst_paise,
            input.transportation_cost_paise,
            grand_total_paise,
            input.paid_amount_paise,
            input.payment_method,
            notes_str,
            terms_str,
            now_str
        ],
    )?;

    for (idx, (line, line_amt)) in input.products.iter().zip(line_subtotals.iter()).enumerate() {
        tx.execute(
            "INSERT INTO invoice_items (
                invoice_id, line_order, product_id, name, unit, hsn_code,
                qty_milli, price_paise, discount_paise, tax_bps, amount_paise
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
            params![
                id,
                idx as i64,
                line.product_id,
                line.desc.trim(),
                if line.unit.trim().is_empty() { "Pcs" } else { line.unit.trim() },
                line.hsn.trim(),
                line.qty_milli,
                line.rate_paise,
                line.discount_paise,
                *line_amt,
            ],
        )?;
    }

    if let Some(seq) = auto_seq {
        let prefix: String = tx.query_row(
            "SELECT invoice_prefix FROM business_profile WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        if format!("{prefix}{seq:04}") != input.invoice_number.trim() {
            return Err(AppError::Conflict(
                "Invoice prefix changed. Refresh the invoice number and retry.".into(),
            ));
        }
        let next = seq
            .checked_add(1)
            .ok_or_else(|| AppError::Conflict("Invoice sequence exhausted".into()))?;
        tx.execute(
            "UPDATE business_profile SET invoice_next_seq = MAX(invoice_next_seq, ?1) WHERE id = 1",
            [next],
        )?;
    }
    tx.commit()?;

    let safe_num: String = input
        .invoice_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();

    let record = InvoiceRecord {
        id,
        invoice_number: input.invoice_number,
        invoice_date: inv_date_str,
        is_gst_invoice: input.is_gst_invoice,
        customer_id: Some(resolved_cid),
        customer_name: input.customer_name,
        linked_sale_tx_id,
        subtotal_paise,
        discount_paise: input.discount_paise,
        transportation_cost_paise: input.transportation_cost_paise,
        cgst_paise,
        sgst_paise,
        igst_paise,
        grand_total_paise,
        paid_amount_paise: input.paid_amount_paise,
        payment_method: input.payment_method,
        created_at: now_str,
    };

    Ok((
        to_export_result(
            format!("hisab_invoice_{}.pdf", safe_num),
            "application/pdf",
            pdf_bytes,
        ),
        record,
    ))
}

#[allow(clippy::too_many_arguments)]
fn render_invoice_pdf_bytes(
    biz: &BusinessProfile,
    input: &GenerateInvoiceInput,
    inv_date: &str,
    line_subtotals: &[i64],
    subtotal_paise: i64,
    cgst_bps: i64,
    sgst_bps: i64,
    igst_bps: i64,
    cgst_paise: i64,
    sgst_paise: i64,
    igst_paise: i64,
    grand_total_paise: i64,
) -> Vec<u8> {
    let title_label = if input.is_gst_invoice {
        "TAX INVOICE"
    } else {
        "BILL OF SUPPLY / INVOICE"
    };
    let mut doc = PdfDoc::new(format!("{} {}", title_label, input.invoice_number));
    let mut layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;

    // Header
    write_text(&mut layer, font_bold, 16.0, 14.0, 280.0, &biz.name);
    if !input.bdesc.trim().is_empty() {
        write_text(&mut layer, font_reg, 9.0, 14.0, 274.0, &input.bdesc);
    } else if !biz.invoice_description.is_empty() {
        write_text(
            &mut layer,
            font_reg,
            9.0,
            14.0,
            274.0,
            &biz.invoice_description,
        );
    }
    write_text(&mut layer, font_reg, 8.5, 14.0, 269.0, &biz.address);
    let mut meta_parts = Vec::new();
    if !biz.phone.trim().is_empty() {
        meta_parts.push(format!("Ph: {}", biz.phone));
    }
    if input.is_gst_invoice && !biz.gst_number.trim().is_empty() {
        meta_parts.push(format!("GSTIN: {}", biz.gst_number));
    }
    if !meta_parts.is_empty() {
        write_text(&mut layer, font_reg, 8.5, 14.0, 264.0, &meta_parts.join("  |  "));
    }

    write_text(&mut layer, font_bold, 13.0, 136.0, 280.0, title_label);
    write_text(
        &mut layer,
        font_reg,
        9.0,
        136.0,
        273.0,
        &format!("Invoice No: {}", input.invoice_number),
    );
    write_text(
        &mut layer,
        font_reg,
        9.0,
        136.0,
        268.0,
        &format!("Date: {}", inv_date),
    );
    write_text(
        &mut layer,
        font_reg,
        8.0,
        136.0,
        263.0,
        if input.is_gst_invoice { "Type: GST Invoice" } else { "Type: Non-GST Invoice" },
    );

    draw_line(&mut layer, 12.0, 255.0, 198.0, 255.0);

    // Bill To
    write_text(&mut layer, font_bold, 9.5, 14.0, 249.0, "Bill To:");
    let bill_title = if input.customer_business_name.trim().is_empty() {
        input.customer_name.clone()
    } else {
        format!("{} ({})", input.customer_business_name, input.customer_name)
    };
    write_text(&mut layer, font_bold, 9.5, 14.0, 244.0, &bill_title);
    write_text(&mut layer, font_reg, 8.5, 14.0, 239.0, &input.customer_addr1);
    write_text(&mut layer, font_reg, 8.5, 14.0, 234.0, &input.customer_addr2);
    if !input.customer_gst.trim().is_empty() {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            14.0,
            229.0,
            &format!("Customer GSTIN: {}", input.customer_gst),
        );
    }

    let is_gst = input.is_gst_invoice;
    let draw_table_hdr = |l: &mut PdfLayer, hdr_top: f32| {
        draw_line(l, 12.0, hdr_top, 198.0, hdr_top);
        write_text(l, font_bold, 8.5, 14.0, hdr_top - 5.0, "#");
        write_text(l, font_bold, 8.5, 22.0, hdr_top - 5.0, "Product / Description");
        if is_gst {
            write_text(l, font_bold, 8.5, 98.0, hdr_top - 5.0, "HSN");
        }
        write_text(l, font_bold, 8.5, 118.0, hdr_top - 5.0, "Qty");
        write_text(l, font_bold, 8.5, 142.0, hdr_top - 5.0, "Unit Price");
        write_text(l, font_bold, 8.5, 170.0, hdr_top - 5.0, "Amount");
        draw_line(l, 12.0, hdr_top - 7.5, 198.0, hdr_top - 7.5);
    };

    let top = 221.0f32;
    draw_table_hdr(&mut layer, top);

    let mut y = top - 13.0;
    for (idx, (line, amt)) in input.products.iter().zip(line_subtotals.iter()).enumerate() {
        if y < 56.0 {
            layer = doc.finish_page_and_next(layer);
            draw_table_hdr(&mut layer, 280.0);
            y = 267.0;
        }
        write_text(&mut layer, font_reg, 8.5, 14.0, y, &format!("{}", idx + 1));
        write_text(
            &mut layer,
            font_reg,
            8.5,
            22.0,
            y,
            &line.desc.chars().take(40).collect::<String>(),
        );
        if is_gst {
            write_text(&mut layer, font_reg, 8.5, 98.0, y, &line.hsn);
        }
        let qty_label = if line.unit.trim().is_empty() {
            format!("{:.2}", line.qty_milli as f64 / 1000.0)
        } else {
            format!("{:.2} {}", line.qty_milli as f64 / 1000.0, line.unit.trim())
        };
        write_text(&mut layer, font_reg, 8.5, 118.0, y, &qty_label);
        write_text(
            &mut layer,
            font_reg,
            8.5,
            142.0,
            y,
            &format!("{:.2}", line.rate_paise as f64 / 100.0),
        );
        write_text(
            &mut layer,
            font_reg,
            8.5,
            170.0,
            y,
            &format!(
                "{}.{:02}",
                format_indian_integer((*amt / 100) as u64),
                *amt % 100
            ),
        );
        y -= 6.0;
    }

    if y < 84.0 {
        layer = doc.finish_page_and_next(layer);
        y = 270.0;
    }

    draw_line(&mut layer, 12.0, y, 198.0, y);
    y -= 7.0;

    write_text(&mut layer, font_bold, 9.0, 130.0, y, "Subtotal:");
    write_text(&mut layer, font_reg, 9.0, 165.0, y, &format_inr_plain(subtotal_paise));
    y -= 5.2;

    if input.discount_paise > 0 {
        write_text(&mut layer, font_reg, 8.5, 130.0, y, "Discount:");
        write_text(
            &mut layer,
            font_reg,
            8.5,
            165.0,
            y,
            &format!("-{}", format_inr_plain(input.discount_paise)),
        );
        y -= 5.0;
    }
    if input.transportation_cost_paise > 0 {
        write_text(&mut layer, font_reg, 8.5, 130.0, y, "Transport:");
        write_text(
            &mut layer,
            font_reg,
            8.5,
            165.0,
            y,
            &format_inr_plain(input.transportation_cost_paise),
        );
        y -= 5.0;
    }
    if cgst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            130.0,
            y,
            &format!("CGST ({:.2}%):", cgst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(cgst_paise));
        y -= 5.0;
    }
    if sgst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            130.0,
            y,
            &format!("SGST ({:.2}%):", sgst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(sgst_paise));
        y -= 5.0;
    }
    if igst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            130.0,
            y,
            &format!("IGST ({:.2}%):", igst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(igst_paise));
        y -= 5.0;
    }

    draw_line(&mut layer, 128.0, y + 1.0, 198.0, y + 1.0);
    y -= 4.5;
    write_text(&mut layer, font_bold, 10.5, 130.0, y, "Grand Total:");
    write_text(
        &mut layer,
        font_bold,
        10.5,
        165.0,
        y,
        &format_inr_plain(grand_total_paise),
    );
    y -= 7.0;

    if input.paid_amount_paise > 0 {
        write_text(&mut layer, font_reg, 8.5, 130.0, y, "Paid:");
        write_text(
            &mut layer,
            font_reg,
            8.5,
            165.0,
            y,
            &format_inr_plain(input.paid_amount_paise),
        );
        y -= 6.0;
    }

    let words = number_to_words_indian(grand_total_paise);
    write_text(
        &mut layer,
        font_bold,
        8.5,
        14.0,
        y,
        &format!("Amount in Words: {}", words),
    );

    if let Some(ref terms) = input.terms {
        if !terms.trim().is_empty() {
            write_text(&mut layer, font_bold, 8.0, 14.0, 50.0, "Terms:");
            write_text(
                &mut layer,
                font_reg,
                7.8,
                26.0,
                50.0,
                &terms.chars().take(90).collect::<String>(),
            );
        }
    }

    // Bank & Signatory footer
    write_text(&mut layer, font_bold, 8.5, 14.0, 38.0, "Bank Details:");
    write_text(
        &mut layer,
        font_reg,
        8.0,
        14.0,
        33.0,
        &format!("Bank: {} ({})", input.bank_name, input.bank_branch),
    );
    write_text(
        &mut layer,
        font_reg,
        8.0,
        14.0,
        28.0,
        &format!("A/C: {}  |  IFSC: {}", input.bank_account, input.bank_ifsc),
    );
    write_text(
        &mut layer,
        font_bold,
        9.0,
        142.0,
        33.0,
        &format!("For {}", biz.name),
    );
    write_text(&mut layer, font_reg, 8.5, 142.0, 22.0, "Authorised Signatory");

    doc.finish(layer)
}

pub fn list_invoices(conn: &Connection, limit: i64) -> AppResult<Vec<InvoiceRecord>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.invoice_number, i.invoice_date, i.is_gst_invoice,
                i.customer_id, c.name, i.linked_sale_tx_id,
                i.subtotal_paise, i.discount_paise, i.transportation_cost_paise,
                i.cgst_paise, i.sgst_paise, i.igst_paise, i.total_amount_paise,
                i.paid_amount_paise, i.payment_method, i.created_at
         FROM invoices i
         JOIN customers c ON c.id = i.customer_id
         ORDER BY i.invoice_date_epoch_ms DESC, i.created_at DESC
         LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([limit.clamp(1, 200)], |r| {
            Ok(InvoiceRecord {
                id: r.get(0)?,
                invoice_number: r.get(1)?,
                invoice_date: r.get(2)?,
                is_gst_invoice: r.get::<_, i64>(3)? != 0,
                customer_id: r.get(4)?,
                customer_name: r.get(5)?,
                linked_sale_tx_id: r.get(6)?,
                subtotal_paise: r.get(7)?,
                discount_paise: r.get(8)?,
                transportation_cost_paise: r.get(9)?,
                cgst_paise: r.get(10)?,
                sgst_paise: r.get(11)?,
                igst_paise: r.get(12)?,
                grand_total_paise: r.get(13)?,
                paid_amount_paise: r.get(14)?,
                payment_method: r.get(15)?,
                created_at: r.get(16)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_invoice_pdf(conn: &Connection, invoice_id: &str) -> AppResult<ExportResult> {
    let row = conn
        .query_row(
            "SELECT i.invoice_number, i.invoice_date, i.is_gst_invoice,
                    i.customer_id, c.name, c.business_name, c.address, c.phone, c.gst_number,
                    i.subtotal_paise, i.discount_paise, i.cgst_bps, i.sgst_bps, i.igst_bps,
                    i.cgst_paise, i.sgst_paise, i.igst_paise, i.transportation_cost_paise,
                    i.total_amount_paise, i.paid_amount_paise, i.payment_method, i.notes, i.terms
             FROM invoices i
             JOIN customers c ON c.id = i.customer_id
             WHERE i.id = ?1",
            [invoice_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, i64>(9)?,
                    r.get::<_, i64>(10)?,
                    r.get::<_, i64>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, i64>(13)?,
                    r.get::<_, i64>(14)?,
                    r.get::<_, i64>(15)?,
                    r.get::<_, i64>(16)?,
                    r.get::<_, i64>(17)?,
                    r.get::<_, i64>(18)?,
                    r.get::<_, i64>(19)?,
                    r.get::<_, Option<String>>(20)?,
                    r.get::<_, String>(21)?,
                    r.get::<_, String>(22)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Invoice not found".into()))?;

    let biz = get_business_profile(conn)?;
    let mut item_stmt = conn.prepare(
        "SELECT product_id, name, unit, hsn_code, qty_milli, price_paise, discount_paise, amount_paise
         FROM invoice_items WHERE invoice_id = ?1 ORDER BY line_order ASC",
    )?;
    let items: Vec<(InvoiceProductLine, i64)> = item_stmt
        .query_map([invoice_id], |r| {
            let amt: i64 = r.get(7)?;
            Ok((
                InvoiceProductLine {
                    product_id: r.get(0)?,
                    desc: r.get(1)?,
                    unit: r.get(2)?,
                    hsn: r.get(3)?,
                    qty_milli: r.get(4)?,
                    rate_paise: r.get(5)?,
                    discount_paise: r.get(6)?,
                    line_net_paise: Some(amt),
                },
                amt,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let line_subtotals: Vec<i64> = items.iter().map(|(_, a)| *a).collect();
    let products: Vec<InvoiceProductLine> = items.into_iter().map(|(l, _)| l).collect();

    let gen_input = GenerateInvoiceInput {
        invoice_number: row.0.clone(),
        invoice_date: row.1.clone(),
        is_gst_invoice: row.2,
        customer_id: Some(row.3),
        customer_name: row.4,
        customer_business_name: row.5,
        customer_addr1: row.6,
        customer_addr2: row.7,
        customer_gst: row.8,
        bdesc: biz.invoice_description.clone(),
        cgst_bps: row.11,
        sgst_bps: row.12,
        igst_bps: row.13,
        discount_paise: row.10,
        transportation_cost_paise: row.17,
        paid_amount_paise: row.19,
        payment_method: row.20,
        notes: Some(row.21),
        terms: Some(row.22),
        bank_name: biz.bank_name.clone(),
        bank_branch: biz.bank_branch.clone(),
        bank_account: biz.bank_account.clone(),
        bank_ifsc: biz.bank_ifsc.clone(),
        products,
    };

    let pdf_bytes = render_invoice_pdf_bytes(
        &biz,
        &gen_input,
        &row.1,
        &line_subtotals,
        row.9,
        row.11,
        row.12,
        row.13,
        row.14,
        row.15,
        row.16,
        row.18,
    );

    let safe_num: String = row
        .0
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();

    Ok(to_export_result(
        format!("hisab_invoice_{}.pdf", safe_num),
        "application/pdf",
        pdf_bytes,
    ))
}

pub fn export_full_json(conn: &Connection) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;

    let mut cust_stmt = conn.prepare(
        "SELECT id, name, phone, business_name, gst_number, address, notes,
                opening_balance_paise, total_purchase_paise, total_paid_paise, current_due_paise, created_at
         FROM customers ORDER BY name_lower ASC",
    )?;
    let customers = cust_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "phone": r.get::<_, String>(2)?,
                "businessName": r.get::<_, String>(3)?,
                "gstNumber": r.get::<_, String>(4)?,
                "address": r.get::<_, String>(5)?,
                "notes": r.get::<_, String>(6)?,
                "openingBalancePaise": r.get::<_, i64>(7)?,
                "totalPurchasePaise": r.get::<_, i64>(8)?,
                "totalPaidPaise": r.get::<_, i64>(9)?,
                "currentDuePaise": r.get::<_, i64>(10)?,
                "createdAt": r.get::<_, String>(11)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut prod_stmt = conn.prepare(
        "SELECT id, name, unit, default_sell_price_paise, default_direct_cost_paise, hsn_code, default_gst_bps, is_active, created_at
         FROM product_catalog ORDER BY name_lower ASC",
    )?;
    let product_catalog = prod_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "unit": r.get::<_, String>(2)?,
                "defaultSellPricePaise": r.get::<_, i64>(3)?,
                "defaultDirectCostPaise": r.get::<_, Option<i64>>(4)?,
                "hsnCode": r.get::<_, String>(5)?,
                "defaultGstBps": r.get::<_, i64>(6)?,
                "isActive": r.get::<_, i64>(7)? != 0,
                "createdAt": r.get::<_, String>(8)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut lab_stmt = conn.prepare(
        "SELECT id, name, role, wage_type, salary_paise, phone, is_active, created_at FROM labour_staff",
    )?;
    let payroll_staff = lab_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "role": r.get::<_, String>(2)?,
                "wageType": r.get::<_, String>(3)?,
                "salaryPaise": r.get::<_, i64>(4)?,
                "phone": r.get::<_, String>(5)?,
                "isActive": r.get::<_, i64>(6)? != 0,
                "createdAt": r.get::<_, String>(7)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let tx_count: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
    let inv_count: i64 = conn.query_row("SELECT COUNT(*) FROM invoices", [], |r| r.get(0))?;
    let exp_count: i64 = conn.query_row("SELECT COUNT(*) FROM expenses", [], |r| r.get(0))?;

    let snapshot = serde_json::json!({
        "app": "Hisab",
        "version": "1.0.0",
        "exportedAt": Utc::now().to_rfc3339(),
        "businessProfile": biz,
        "customersCount": customers.len(),
        "customers": customers,
        "productCatalog": product_catalog,
        "payrollStaff": payroll_staff,
        "transactionsCount": tx_count,
        "invoicesCount": inv_count,
        "expensesCount": exp_count,
    });
    let bytes = serde_json::to_vec_pretty(&snapshot)
        .map_err(|e| AppError::Internal(format!("JSON export failed: {e}")))?;

    Ok(to_export_result(
        format!(
            "hisab_export_{}.json",
            Utc::now().format("%Y%m%d_%H%M%S")
        ),
        "application/json",
        bytes,
    ))
}
