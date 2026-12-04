//! Exports & Invoices service — Streaming XLSX, PDF statements, GST Tax Invoice PDF & persistence.
//!
//! Avoids loading arbitrary 10k-row tables via intermediate structs where streaming applies,
//! uses pure write-only `pdf-writer` with `Mm(f32)` coordinates and plain ASCII INR formatting (`Rs. `), and `rust_xlsxwriter`.

use crate::error::{AppError, AppResult};
use crate::models::{
    CustomerListFilter, ExportResult, GenerateInvoiceInput, GenerateLinkedInvoiceInput,
    InvoiceProductLine, InvoiceRecord, TransactionFilter,
};
use crate::services::business::get_business_profile;
use crate::services::customers::build_customer_where_clause;
use crate::services::ledger::{build_transaction_where_clause, get_transaction_by_id};
use crate::services::{
    calc_line_amount_paise, calc_tax_paise, format_indian_integer, format_inr_plain,
    number_to_words_indian,
};
use crate::services::pdf::{PdfDoc, PdfFont, PdfLayer};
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

pub fn export_customers_xlsx(
    conn: &Connection,
    filter: &CustomerListFilter,
) -> AppResult<ExportResult> {
    let (where_sql, bind_vals) = build_customer_where_clause(filter)?;

    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Customers").map_err(xlsx_err)?;

    let bold = Format::new().set_bold();
    let headers = [
        "Customer Name",
        "Phone",
        "Business Name",
        "GST Number",
        "Address",
        "Total Purchase (INR)",
        "Total Paid (INR)",
        "Current Due (INR)",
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
        let purch: i64 = r.get(5)?;
        let paid: i64 = r.get(6)?;
        let due: i64 = r.get(7)?;
        let created: String = r.get(8)?;

        ws.write_string(row_idx, 0, &name).map_err(xlsx_err)?;
        ws.write_string(row_idx, 1, &phone).map_err(xlsx_err)?;
        ws.write_string(row_idx, 2, &biz).map_err(xlsx_err)?;
        ws.write_string(row_idx, 3, &gst).map_err(xlsx_err)?;
        ws.write_string(row_idx, 4, &addr).map_err(xlsx_err)?;
        ws.write_number(row_idx, 5, purch as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_number(row_idx, 6, paid as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_number(row_idx, 7, due as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_string(row_idx, 8, &created).map_err(xlsx_err)?;
        row_idx += 1;
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        "aquasync_customers.xlsx".into(),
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

    let mut doc = PdfDoc::new("Customers Report");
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
        write_text(layer, font_bold, 8.5, 100.0, y, "Purchase");
        write_text(layer, font_bold, 8.5, 134.0, y, "Paid");
        write_text(layer, font_bold, 8.5, 168.0, y, "Due Balance");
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
        write_text(&mut cur_layer, font_reg, 8.0, 14.0, y, &short_name);
        write_text(&mut cur_layer, font_reg, 8.0, 68.0, y, &phone);
        write_text(&mut cur_layer, font_reg, 8.0, 100.0, y, &format_inr_plain(purch));
        write_text(&mut cur_layer, font_reg, 8.0, 134.0, y, &format_inr_plain(paid));
        write_text(&mut cur_layer, font_bold, 8.0, 168.0, y, &format_inr_plain(due));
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
        &format!("Total Profiles: {}  |  Net Due: {}", count, format_inr_plain(total_due_sum)),
    );

    let bytes = doc.finish(cur_layer);
    Ok(to_export_result(
        "aquasync_customers.pdf".into(),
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
    ws.set_name("Ledger Statement").map_err(xlsx_err)?;

    let bold = Format::new().set_bold();
    let headers = [
        "Date",
        "Customer",
        "Category",
        "Type",
        "Total Amount (INR)",
        "Paid Amount (INR)",
        "Transport Cost (INR)",
        "Payment Method",
        "Items Summary",
        "Notes",
    ];
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, &bold)
            .map_err(xlsx_err)?;
    }

    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.category, t.transaction_type,
                t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                t.payment_method, t.notes
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let mut item_stmt = conn.prepare(
        "SELECT name, qty_milli, price_paise FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC",
    )?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut row_idx = 1u32;

    while let Some(r) = rows.next()? {
        let tx_id: String = r.get(0)?;
        let tx_date: String = r.get(1)?;
        let cust_name: String = r.get(2)?;
        let cat: String = r.get(3)?;
        let tx_type: String = r.get(4)?;
        let amt: i64 = r.get(5)?;
        let paid: i64 = r.get(6)?;
        let transport: i64 = r.get(7)?;
        let method: Option<String> = r.get(8)?;
        let notes: String = r.get(9)?;

        let items_summary = if cat == "SALE" {
            let parts = item_stmt
                .query_map([&tx_id], |ir| {
                    let n: String = ir.get(0)?;
                    let q: i64 = ir.get(1)?;
                    let p: i64 = ir.get(2)?;
                    Ok(format!(
                        "{} ({:.2} x {:.2})",
                        n,
                        q as f64 / 1000.0,
                        p as f64 / 100.0
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            parts.join("; ")
        } else {
            String::new()
        };

        ws.write_string(row_idx, 0, &tx_date).map_err(xlsx_err)?;
        ws.write_string(row_idx, 1, &cust_name).map_err(xlsx_err)?;
        ws.write_string(row_idx, 2, &cat).map_err(xlsx_err)?;
        ws.write_string(row_idx, 3, &tx_type).map_err(xlsx_err)?;
        ws.write_number(row_idx, 4, amt as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_number(row_idx, 5, paid as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_number(row_idx, 6, transport as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_string(row_idx, 7, method.as_deref().unwrap_or("")).map_err(xlsx_err)?;
        ws.write_string(row_idx, 8, &items_summary).map_err(xlsx_err)?;
        ws.write_string(row_idx, 9, &notes).map_err(xlsx_err)?;
        row_idx += 1;
    }

    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        "aquasync_statement.xlsx".into(),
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

    let mut doc = PdfDoc::new("Account Statement");
    let mut cur_layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;
    write_text(&mut cur_layer, font_bold, 15.0, 15.0, 280.0, &biz.name);
    write_text(
        &mut cur_layer,
        font_bold,
        11.0,
        15.0,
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
        write_text(layer, font_bold, 8.5, 36.0, y, "Customer / Particulars");
        write_text(layer, font_bold, 8.5, 112.0, y, "Category");
        write_text(layer, font_bold, 8.5, 140.0, y, "Amount");
        write_text(layer, font_bold, 8.5, 172.0, y, "Paid");
        draw_line(layer, 12.0, y - 2.0, 198.0, y - 2.0);
    };

    let mut y = 260.0f32;
    draw_table_header(&mut cur_layer, y);
    y -= 7.0;

    let sql = format!(
        "SELECT t.tx_date, c.name, t.category, t.transaction_type, t.amount_paise, t.paid_amount_paise
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    while let Some(r) = rows.next()? {
        if y < 22.0 {
            cur_layer = doc.finish_page_and_next(cur_layer);
            y = 280.0;
            draw_table_header(&mut cur_layer, y);
            y -= 7.0;
        }
        let date: String = r.get(0)?;
        let cname: String = r.get(1)?;
        let cat: String = r.get(2)?;
        let ttype: String = r.get(3)?;
        let amt: i64 = r.get(4)?;
        let paid: i64 = r.get(5)?;

        let label: String = cname.chars().take(34).collect();
        write_text(&mut cur_layer, font_reg, 8.0, 14.0, y, &date);
        write_text(&mut cur_layer, font_reg, 8.0, 36.0, y, &label);
        write_text(
            &mut cur_layer,
            font_reg,
            8.0,
            112.0,
            y,
            &format!("{} ({})", cat, ttype),
        );
        write_text(&mut cur_layer, font_reg, 8.0, 140.0, y, &format_inr_plain(amt));
        write_text(&mut cur_layer, font_reg, 8.0, 172.0, y, &format_inr_plain(paid));
        y -= 5.5;
    }

    let bytes = doc.finish(cur_layer);
    Ok(to_export_result(
        "aquasync_statement.pdf".into(),
        "application/pdf",
        bytes,
    ))
}

fn available_invoice_number(conn: &Connection, prefix: &str, mut seq: i64) -> AppResult<(String, i64)> {
    let mut occupied = conn.prepare_cached("SELECT EXISTS(SELECT 1 FROM invoices WHERE invoice_number = ?1)")?;
    loop {
        let number = format!("{prefix}{seq:04}");
        if !occupied.query_row([&number], |row| row.get::<_, bool>(0))? {
            return Ok((number, seq));
        }
        seq = seq.checked_add(1)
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
    let (expected_auto, seq) = available_invoice_number(conn, &biz.invoice_prefix, biz.invoice_next_seq)?;
    let auto_seq = (input.invoice_number.trim() == expected_auto).then_some(seq);
    generate_invoice_pdf_internal(conn, input, None, false, auto_seq)
}

pub fn generate_linked_invoice_pdf(
    conn: &mut Connection,
    input: GenerateLinkedInvoiceInput,
) -> AppResult<(ExportResult, InvoiceRecord)> {
    // Check if an invoice is already linked 1:1 to this sale
    let existing_inv: Option<String> = conn
        .query_row(
            "SELECT invoice_number FROM invoices WHERE sale_transaction_id = ?1",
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
            "Only outgoing SALE transactions can be linked to a Tax Invoice.".into(),
        ));
    }
    if sale.is_reversed {
        return Err(AppError::Conflict(
            "Cannot generate an invoice for a reversed sale.".into(),
        ));
    }

    let biz = get_business_profile(conn)?;
    let cust = crate::services::customers::get_customer_detail(conn, &sale.customer_id)?.customer;

    let (expected_auto, seq) = available_invoice_number(conn, &biz.invoice_prefix, biz.invoice_next_seq)?;
    let inv_num = input
        .invoice_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&expected_auto)
        .to_owned();
    let auto_seq = (inv_num == expected_auto).then_some(seq);

    let mut products: Vec<InvoiceProductLine> = Vec::with_capacity(sale.item_links.len() + 1);
    for it in &sale.item_links {
        let gross = calc_line_amount_paise(it.qty_milli, it.price_paise)?;
        let net_line = gross
            .checked_sub(it.discount_paise)
            .ok_or_else(|| AppError::Validation("Invoice line discount exceeds gross amount".into()))?;
        let eff_rate = if it.qty_milli > 0 && it.discount_paise > 0 {
            crate::services::i128_to_unit_cost_paise(net_line, it.qty_milli)?
        } else {
            it.price_paise
        };
        products.push(InvoiceProductLine {
            desc: it.name.clone(),
            hsn: it.hsn_code.clone(),
            qty_milli: it.qty_milli,
            rate_paise: eff_rate,
            line_net_paise: if it.discount_paise > 0 { Some(net_line) } else { None },
        });
    }

    if sale.outward_freight_paise > 0 {
        products.push(InvoiceProductLine {
            desc: "Freight / Transportation Charges".to_string(),
            hsn: "9965".to_string(),
            qty_milli: 1000,
            rate_paise: sale.outward_freight_paise,
            line_net_paise: None,
        });
    }

    let gen_input = GenerateInvoiceInput {
        invoice_number: inv_num,
        invoice_date: sale.tx_date,
        dc_number: input.dc_number,
        order_number: input.order_number,
        vehicle_number: input.vehicle_number,
        waybill_number: input.waybill_number,
        customer_id: Some(cust.id),
        customer_name: cust.name,
        customer_business_name: cust.business_name,
        customer_addr1: cust.address,
        customer_addr2: cust.phone,
        customer_gst: cust.gst_number,
        bdesc: biz.invoice_description.clone(),
        cgst_bps: input.cgst_bps,
        sgst_bps: input.sgst_bps,
        igst_bps: input.igst_bps,
        bank_name: biz.bank_name.clone(),
        bank_branch: biz.bank_branch.clone(),
        bank_account: biz.bank_account.clone(),
        bank_ifsc: biz.bank_ifsc.clone(),
        products,
    };

    generate_invoice_pdf_internal(conn, gen_input, Some(sale.id), true, auto_seq)
}

fn generate_invoice_pdf_internal(
    conn: &mut Connection,
    input: GenerateInvoiceInput,
    sale_transaction_id: Option<String>,
    stock_handled_by_sale: bool,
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
    if input.cgst_bps < 0
        || input.sgst_bps < 0
        || input.igst_bps < 0
        || input.cgst_bps > 10_000
        || input.sgst_bps > 10_000
        || input.igst_bps > 10_000
        || (input.cgst_bps + input.sgst_bps + input.igst_bps) > 10_000
    {
        return Err(AppError::Validation(
            "GST basis points must be between 0 and 10000 (100%)".into(),
        ));
    }
    // Mutual exclusion: intra-state (CGST+SGST) OR inter-state (IGST), never both!
    if (input.cgst_bps > 0 || input.sgst_bps > 0) && input.igst_bps > 0 {
        return Err(AppError::Validation(
            "CGST/SGST (intra-state) and IGST (inter-state) are mutually exclusive on the same invoice.".into(),
        ));
    }

    let biz = get_business_profile(conn)?;
    if matches!(
        biz.gst_registration_type.as_str(),
        "UNREGISTERED" | "COMPOSITION"
    ) && (input.cgst_bps > 0 || input.sgst_bps > 0 || input.igst_bps > 0)
    {
        return Err(AppError::Validation(format!(
            "GST registration type '{}' cannot charge CGST/SGST/IGST on invoices.",
            biz.gst_registration_type
        )));
    }

    let mut subtotal_paise = 0i64;
    let mut line_subtotals = Vec::with_capacity(input.products.len());
    for line in &input.products {
        let amt = match line.line_net_paise {
            Some(net) if net >= 0 => net,
            Some(_) => return Err(AppError::Validation("Line net amount cannot be negative".into())),
            None => calc_line_amount_paise(line.qty_milli, line.rate_paise)?,
        };
        subtotal_paise = subtotal_paise
            .checked_add(amt)
            .ok_or_else(|| AppError::Validation("Invoice subtotal overflow".into()))?;
        line_subtotals.push(amt);
    }

    let cgst_paise = calc_tax_paise(subtotal_paise, input.cgst_bps)?;
    let sgst_paise = calc_tax_paise(subtotal_paise, input.sgst_bps)?;
    let igst_paise = calc_tax_paise(subtotal_paise, input.igst_bps)?;
    let grand_total_paise = subtotal_paise
        .checked_add(cgst_paise)
        .and_then(|v| v.checked_add(sgst_paise))
        .and_then(|v| v.checked_add(igst_paise))
        .ok_or_else(|| AppError::Validation("Invoice grand total overflow".into()))?;

    let mut doc = PdfDoc::new(format!("Tax Invoice {}", input.invoice_number));
    let mut layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;

    // Header
    write_text(&mut layer, font_bold, 16.0, 14.0, 280.0, &biz.name);
    if !input.bdesc.trim().is_empty() {
        write_text(&mut layer, font_reg, 9.0, 14.0, 274.0, &input.bdesc);
    } else if !biz.invoice_description.is_empty() {
        write_text(&mut layer, font_reg, 9.0, 14.0, 274.0, &biz.invoice_description);
    }
    write_text(&mut layer, font_reg, 8.5, 14.0, 269.0, &biz.address);
    write_text(
        &mut layer,
        font_reg,
        8.5,
        14.0,
        264.0,
        &format!("Ph: {}  |  GSTIN: {}", biz.phone, biz.gst_number),
    );

    write_text(&mut layer, font_bold, 13.0, 150.0, 280.0, "TAX INVOICE");
    write_text(
        &mut layer,
        font_reg,
        9.0,
        140.0,
        273.0,
        &format!("Invoice No: {}", input.invoice_number),
    );
    write_text(
        &mut layer,
        font_reg,
        9.0,
        140.0,
        268.0,
        &format!("Date: {}", input.invoice_date),
    );
    write_text(
        &mut layer,
        font_reg,
        8.5,
        140.0,
        263.0,
        &format!("DC: {}  |  Order: {}", input.dc_number, input.order_number),
    );
    write_text(
        &mut layer,
        font_reg,
        8.5,
        140.0,
        258.0,
        &format!(
            "Vehicle: {}  |  Waybill: {}",
            input.vehicle_number, input.waybill_number
        ),
    );

    draw_line(&mut layer, 12.0, 253.0, 198.0, 253.0);

    // Bill To
    write_text(&mut layer, font_bold, 9.5, 14.0, 247.0, "Bill To:");
    let bill_title = if input.customer_business_name.trim().is_empty() {
        input.customer_name.clone()
    } else {
        format!("{} ({})", input.customer_business_name, input.customer_name)
    };
    write_text(&mut layer, font_bold, 9.5, 14.0, 242.0, &bill_title);
    write_text(&mut layer, font_reg, 8.5, 14.0, 237.0, &input.customer_addr1);
    write_text(&mut layer, font_reg, 8.5, 14.0, 232.0, &input.customer_addr2);
    if !input.customer_gst.trim().is_empty() {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            14.0,
            227.0,
            &format!("Customer GSTIN: {}", input.customer_gst),
        );
    }

    let draw_table_hdr = |l: &mut PdfLayer, hdr_top: f32| {
        draw_line(l, 12.0, hdr_top, 198.0, hdr_top);
        write_text(l, font_bold, 8.5, 14.0, hdr_top - 5.0, "#");
        write_text(l, font_bold, 8.5, 22.0, hdr_top - 5.0, "Description");
        write_text(l, font_bold, 8.5, 98.0, hdr_top - 5.0, "HSN");
        write_text(l, font_bold, 8.5, 120.0, hdr_top - 5.0, "Qty");
        write_text(l, font_bold, 8.5, 142.0, hdr_top - 5.0, "Rate");
        write_text(l, font_bold, 8.5, 168.0, hdr_top - 5.0, "Amount");
        draw_line(l, 12.0, hdr_top - 7.5, 198.0, hdr_top - 7.5);
    };

    let top = 219.0f32;
    draw_table_hdr(&mut layer, top);

    let mut y = top - 13.0;
    for (idx, (line, amt)) in input.products.iter().zip(line_subtotals.iter()).enumerate() {
        if y < 52.0 {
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
            &line.desc.chars().take(42).collect::<String>(),
        );
        write_text(&mut layer, font_reg, 8.5, 98.0, y, &line.hsn);
        write_text(
            &mut layer,
            font_reg,
            8.5,
            120.0,
            y,
            &format!("{:.3}", line.qty_milli as f64 / 1000.0),
        );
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
            168.0,
            y,
            &format!(
                "{}.{:02}",
                format_indian_integer((*amt / 100) as u64),
                *amt % 100
            ),
        );
        y -= 6.0;
    }

    if y < 78.0 {
        layer = doc.finish_page_and_next(layer);
        y = 270.0;
    }

    draw_line(&mut layer, 12.0, y, 198.0, y);
    y -= 7.0;

    // Tax & Totals
    write_text(&mut layer, font_bold, 9.0, 132.0, y, "Subtotal:");
    write_text(&mut layer, font_reg, 9.0, 165.0, y, &format_inr_plain(subtotal_paise));
    y -= 5.5;
    if cgst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            132.0,
            y,
            &format!("CGST ({:.2}%):", input.cgst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(cgst_paise));
        y -= 5.0;
    }
    if sgst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            132.0,
            y,
            &format!("SGST ({:.2}%):", input.sgst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(sgst_paise));
        y -= 5.0;
    }
    if igst_paise > 0 {
        write_text(
            &mut layer,
            font_reg,
            8.5,
            132.0,
            y,
            &format!("IGST ({:.2}%):", input.igst_bps as f64 / 100.0),
        );
        write_text(&mut layer, font_reg, 8.5, 165.0, y, &format_inr_plain(igst_paise));
        y -= 5.0;
    }

    draw_line(&mut layer, 130.0, y + 1.0, 198.0, y + 1.0);
    y -= 4.5;
    write_text(&mut layer, font_bold, 10.5, 132.0, y, "Grand Total:");
    write_text(
        &mut layer,
        font_bold,
        10.5,
        165.0,
        y,
        &format_inr_plain(grand_total_paise),
    );
    y -= 8.0;

    let words = number_to_words_indian(grand_total_paise);
    write_text(
        &mut layer,
        font_bold,
        8.5,
        14.0,
        y,
        &format!("Amount in Words: {}", words),
    );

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
    write_text(&mut layer, font_bold, 9.0, 142.0, 33.0, &format!("For {}", biz.name));
    write_text(&mut layer, font_reg, 8.5, 142.0, 22.0, "Authorised Signatory");

    let pdf_bytes = doc.finish(layer);

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();
    let payload_json = serde_json::to_string(&input)
        .map_err(|e| AppError::Internal(format!("Invoice JSON encode error: {e}")))?;

    let cid = input
        .customer_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Persist invoice record + increment sequence atomically under BEGIN IMMEDIATE
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if let Some(ref stx) = sale_transaction_id {
        if let Some(existing_inv) = tx
            .query_row(
                "SELECT invoice_number FROM invoices WHERE sale_transaction_id = ?1",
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
        "SELECT COUNT(*) > 0 FROM invoices WHERE invoice_number = ?1",
        params![input.invoice_number],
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
            id, invoice_number, invoice_date, customer_id, customer_name, payload_json,
            subtotal_paise, cgst_paise, sgst_paise, igst_paise, grand_total_paise,
            sale_transaction_id, stock_handled_by_sale, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            input.invoice_number,
            input.invoice_date,
            cid,
            input.customer_name,
            payload_json,
            subtotal_paise,
            cgst_paise,
            sgst_paise,
            igst_paise,
            grand_total_paise,
            sale_transaction_id,
            if stock_handled_by_sale { 1 } else { 0 },
            now_str
        ],
    )?;

    if let Some(seq) = auto_seq {
        let prefix: String = tx.query_row(
            "SELECT invoice_prefix FROM business_profile WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        if format!("{prefix}{seq:04}") != input.invoice_number.trim() {
            return Err(AppError::Conflict("Invoice prefix changed. Refresh the invoice number and retry.".into()));
        }
        let next = seq.checked_add(1)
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
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();

    let record = InvoiceRecord {
        id,
        invoice_number: input.invoice_number,
        invoice_date: input.invoice_date,
        customer_id: cid,
        customer_name: input.customer_name,
        subtotal_paise,
        cgst_paise,
        sgst_paise,
        igst_paise,
        grand_total_paise,
        created_at: now_str,
        sale_transaction_id,
        stock_handled_by_sale,
    };

    Ok((
        to_export_result(
            format!("invoice_{}.pdf", safe_num),
            "application/pdf",
            pdf_bytes,
        ),
        record,
    ))
}

pub fn list_invoices(conn: &Connection, limit: i64) -> AppResult<Vec<InvoiceRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, invoice_number, invoice_date, customer_id, customer_name,
                subtotal_paise, cgst_paise, sgst_paise, igst_paise, grand_total_paise,
                created_at, sale_transaction_id, stock_handled_by_sale
         FROM invoices ORDER BY created_at DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([limit.clamp(1, 200)], |r| {
            Ok(InvoiceRecord {
                id: r.get(0)?,
                invoice_number: r.get(1)?,
                invoice_date: r.get(2)?,
                customer_id: r.get(3)?,
                customer_name: r.get(4)?,
                subtotal_paise: r.get(5)?,
                cgst_paise: r.get(6)?,
                sgst_paise: r.get(7)?,
                igst_paise: r.get(8)?,
                grand_total_paise: r.get(9)?,
                created_at: r.get(10)?,
                sale_transaction_id: r.get(11)?,
                stock_handled_by_sale: r.get::<_, i64>(12).unwrap_or(0) != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn write_text(layer: &mut PdfLayer, font: PdfFont, size: f32, x: f32, y: f32, text: &str) {
    layer.write_text(font, size, x, y, text);
}

fn draw_line(layer: &mut PdfLayer, x1: f32, y1: f32, x2: f32, y2: f32) {
    layer.draw_line(x1, y1, x2, y2);
}

pub fn export_full_json(conn: &Connection) -> AppResult<ExportResult> {
    let biz = get_business_profile(conn)?;

    let mut cust_stmt = conn.prepare(
        "SELECT id, name, phone, business_name, gst_number, address,
                total_purchase_paise, total_paid_paise, current_due_paise, created_at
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
                "totalPurchasePaise": r.get::<_, i64>(6)?,
                "totalPaidPaise": r.get::<_, i64>(7)?,
                "currentDuePaise": r.get::<_, i64>(8)?,
                "createdAt": r.get::<_, String>(9)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut inv_stmt = conn.prepare(
        "SELECT id, name, sku, category, unit, current_stock_milli, minimum_stock_milli, version, updated_at
         FROM inventory_items WHERE is_archived = 0",
    )?;
    let inventory = inv_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "sku": r.get::<_, String>(2)?,
                "category": r.get::<_, String>(3)?,
                "unit": r.get::<_, String>(4)?,
                "currentStockMilli": r.get::<_, i64>(5)?,
                "minimumStockMilli": r.get::<_, i64>(6)?,
                "version": r.get::<_, i64>(7)?,
                "updatedAt": r.get::<_, String>(8)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut lab_stmt = conn.prepare(
        "SELECT id, name, role, salary_paise, phone, is_active, created_at FROM labour_staff",
    )?;
    let labour_staff = lab_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "role": r.get::<_, String>(2)?,
                "salaryPaise": r.get::<_, i64>(3)?,
                "phone": r.get::<_, String>(4)?,
                "isActive": r.get::<_, i64>(5)? != 0,
                "createdAt": r.get::<_, String>(6)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut veh_stmt = conn.prepare(
        "SELECT id, owner_name, vehicle_number, created_at FROM vehicles",
    )?;
    let vehicles = veh_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "ownerName": r.get::<_, String>(1)?,
                "vehicleNumber": r.get::<_, String>(2)?,
                "createdAt": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let tx_count: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;

    let snapshot = serde_json::json!({
        "exportedAt": Utc::now().to_rfc3339(),
        "businessProfile": biz,
        "customersCount": customers.len(),
        "customers": customers,
        "inventory": inventory,
        "labourStaff": labour_staff,
        "vehicles": vehicles,
        "transactionsCount": tx_count,
    });
    let bytes = serde_json::to_vec_pretty(&snapshot)
        .map_err(|e| AppError::Internal(format!("JSON export failed: {e}")))?;

    Ok(to_export_result(
        format!(
            "aquasync_export_{}.json",
            Utc::now().format("%Y%m%d_%H%M%S")
        ),
        "application/json",
        bytes,
    ))
}

pub fn export_purchase_plan_xlsx(
    plan: &crate::services::planning::PlanningResult,
) -> AppResult<ExportResult> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Purchase Suggestions").map_err(xlsx_err)?;
    let hdr = Format::new().set_bold();
    let headers = [
        "Material",
        "SKU",
        "Unit",
        "Required Qty",
        "Available Qty",
        "Incoming Qty",
        "Min Stock",
        "Suggested Purchase",
        "Est. Unit Price (Rs.)",
        "Est. Total (Rs.)",
        "Urgency",
        "Required Date",
        "Reason",
    ];
    for (c, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &hdr).map_err(xlsx_err)?;
    }
    for (idx, row) in plan.purchase_suggestions.iter().filter(|r| r.suggested_purchase_qty_milli > 0 || r.shortage_qty_milli > 0).enumerate() {
        let r = (idx + 1) as u32;
        ws.write_string(r, 0, &row.item_name).map_err(xlsx_err)?;
        ws.write_string(r, 1, &row.sku).map_err(xlsx_err)?;
        ws.write_string(r, 2, &row.unit).map_err(xlsx_err)?;
        ws.write_number(r, 3, row.required_qty_milli as f64 / 1000.0).map_err(xlsx_err)?;
        ws.write_number(r, 4, row.available_stock_milli as f64 / 1000.0).map_err(xlsx_err)?;
        ws.write_number(r, 5, row.incoming_qty_milli as f64 / 1000.0).map_err(xlsx_err)?;
        ws.write_number(r, 6, row.min_stock_milli as f64 / 1000.0).map_err(xlsx_err)?;
        ws.write_number(r, 7, row.suggested_purchase_qty_milli as f64 / 1000.0).map_err(xlsx_err)?;
        ws.write_number(r, 8, row.latest_purchase_price_paise as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_number(r, 9, row.estimated_purchase_cost_paise as f64 / 100.0).map_err(xlsx_err)?;
        ws.write_string(r, 10, &row.urgency).map_err(xlsx_err)?;
        ws.write_string(r, 11, &row.required_date).map_err(xlsx_err)?;
        ws.write_string(r, 12, &row.reason).map_err(xlsx_err)?;
    }
    let bytes = wb.save_to_buffer().map_err(xlsx_err)?;
    Ok(to_export_result(
        format!("aquasync_purchase_plan_{}.xlsx", Utc::now().format("%Y%m%d_%H%M%S")),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        bytes,
    ))
}

pub fn export_purchase_plan_pdf(
    plan: &crate::services::planning::PlanningResult,
) -> AppResult<ExportResult> {
    let mut doc = PdfDoc::new("AquaSync Purchase Plan");
    let mut layer = PdfLayer::new();
    let font_reg = PdfFont::Regular;
    let font_bold = PdfFont::Bold;

    write_text(&mut layer, font_bold, 14.0, 14.0, 282.0, "AquaSync Purchase & Material Plan");
    write_text(
        &mut layer,
        font_reg,
        9.0,
        14.0,
        275.0,
        &format!(
            "Generated: {} | Est. Total Budget: {}",
            &plan.generated_at[..10.min(plan.generated_at.len())],
            format_inr_plain(plan.total_estimated_purchase_budget_paise)
        ),
    );
    let mut y = 264.0f32;
    write_text(&mut layer, font_bold, 8.5, 14.0, y, "Material");
    write_text(&mut layer, font_bold, 8.5, 75.0, y, "Req / Avail / Inc");
    write_text(&mut layer, font_bold, 8.5, 122.0, y, "Buy Qty");
    write_text(&mut layer, font_bold, 8.5, 148.0, y, "Est. Cost");
    write_text(&mut layer, font_bold, 8.5, 180.0, y, "Urgency");
    y -= 6.0;

    for row in &plan.purchase_suggestions {
        if row.suggested_purchase_qty_milli <= 0 && row.shortage_qty_milli <= 0 {
            continue;
        }
        if y < 20.0 {
            layer = doc.finish_page_and_next(layer);
            y = 280.0;
            write_text(&mut layer, font_bold, 8.5, 14.0, y, "Material");
            write_text(&mut layer, font_bold, 8.5, 75.0, y, "Req / Avail / Inc");
            write_text(&mut layer, font_bold, 8.5, 122.0, y, "Buy Qty");
            write_text(&mut layer, font_bold, 8.5, 148.0, y, "Est. Cost");
            write_text(&mut layer, font_bold, 8.5, 180.0, y, "Urgency");
            y -= 6.0;
        }
        write_text(&mut layer, font_reg, 8.0, 14.0, y, &row.item_name.chars().take(28).collect::<String>());
        write_text(
            &mut layer,
            font_reg,
            8.0,
            75.0,
            y,
            &format!(
                "{:.1} / {:.1} / {:.1}",
                row.required_qty_milli as f64 / 1000.0,
                row.available_stock_milli as f64 / 1000.0,
                row.incoming_qty_milli as f64 / 1000.0
            ),
        );
        write_text(
            &mut layer,
            font_reg,
            8.0,
            122.0,
            y,
            &format!("{:.2} {}", row.suggested_purchase_qty_milli as f64 / 1000.0, row.unit),
        );
        write_text(&mut layer, font_reg, 8.0, 148.0, y, &format_inr_plain(row.estimated_purchase_cost_paise));
        write_text(&mut layer, font_reg, 8.0, 180.0, y, &row.urgency);
        y -= 5.5;
    }

    let bytes = doc.finish(layer);
    Ok(to_export_result(
        format!("aquasync_purchase_plan_{}.pdf", Utc::now().format("%Y%m%d_%H%M%S")),
        "application/pdf",
        bytes,
    ))
}
