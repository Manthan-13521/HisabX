//! Exports & Invoices service — Streaming XLSX, PDF statements, GST/Non-GST Invoice PDF & persistence,
//! plus full Hisab JSON data snapshot export.

use crate::error::{AppError, AppResult};
use crate::models::{
    BusinessProfile, CustomerListFilter, ExportResult, GenerateInvoiceInput,
    GenerateLinkedInvoiceInput, InvoiceProductLine, InvoiceRecord, PaginatedResponse,
    TransactionFilter,
};
use crate::services::business::get_business_profile;
use crate::services::customers::{build_customer_where_clause, create_customer_in_tx, get_customer_by_id};
use crate::services::ledger::{
    build_transaction_where_clause, get_transaction_by_id, load_transaction_items_batch,
};
use crate::services::pdf::{text_width, wrap_text, PdfDoc, PdfFont, PdfLayer};
use crate::services::report_layout::{display_date, period_label, Column, ReportPdf, ReportTable, LEFT};
use crate::services::{
    calc_line_amount_paise, calc_tax_paise, format_inr_plain,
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

pub fn friendly_tx_label_ext(
    category: &str,
    tx_type: &str,
    doc_kind: &str,
    received_kind: Option<&str>,
) -> &'static str {
    match doc_kind {
        "OPENING_RECEIVABLE" | "OPENING_PAYABLE" => "Opening Balance",
        "ADJ_RECEIVABLE" | "ADJ_PAYABLE" => "Adjustment",
        "REVERSAL" => "Reversal",
        _ => match (category, tx_type) {
            ("SALE", "sent") => "Product Sent",
            ("SALE", "received") => match received_kind.map(str::trim) {
                Some("SALES_RETURN") => "Sales Return",
                Some("OTHER") => "Product Received (Other)",
                Some("PURCHASE") => "Product Received (Purchase)",
                _ => "Product Received",
            },
            ("PAYMENT", "received") => "Payment Received",
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => "Payment Given",
            _ => "Transaction",
        },
    }
}

pub fn friendly_tx_label(category: &str, tx_type: &str, doc_kind: &str) -> &'static str {
    friendly_tx_label_ext(category, tx_type, doc_kind, None)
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

    let period = period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    let mut report = ReportPdf::new(&biz.name, "Customers Directory & Balance Summary", &period, false);
    report.heading();
    let columns = [
        Column::text("Customer", 58.0).emphasized(),
        Column::text("Phone", 30.0),
        Column::number("Billed (Rs.)", 30.0),
        Column::number("Settled (Rs.)", 30.0),
        Column::number("Net Balance (Rs.)", 34.0).emphasized(),
    ];
    let mut table = ReportTable::new("", &columns);

    let sql = format!(
        "SELECT name, phone, total_purchase_paise, total_paid_paise, current_due_paise
         FROM customers {where_sql} ORDER BY name_lower ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut total_due_sum = 0i64;
    let mut count = 0usize;

    while let Some(r) = rows.next()? {
        let name: String = r.get(0)?;
        let phone: String = r.get(1)?;
        let purch: i64 = r.get(2)?;
        let paid: i64 = r.get(3)?;
        let due: i64 = r.get(4)?;
        total_due_sum = total_due_sum
            .checked_add(due)
            .ok_or_else(|| AppError::Validation("Total due overflow".into()))?;
        count += 1;

        let bal_tag = if due > 0 {
            format!("{} (Recv)", format_inr_plain(due))
        } else if due < 0 {
            format!("{} (Pay)", format_inr_plain(due.abs()))
        } else {
            "Settled".to_string()
        };
        table.row(
            &mut report,
            &[name, phone, format_inr_plain(purch), format_inr_plain(paid), bal_tag],
            false,
        );
    }
    if count == 0 {
        report.paragraph(PdfFont::Regular, 11.0, "No customers match the selected filters.");
    }
    report.y -= 7.0;
    report.paragraph(
        PdfFont::Bold,
        12.0,
        &format!(
            "Total Customers: {}  |  Net Balance: {}",
            count,
            format_inr_plain(total_due_sum)
        ),
    );

    let bytes = report.finish();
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
                t.payment_method, t.notes, t.received_kind
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC"
    );

    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut row_idx = 1u32;

    struct RawExportTxRow {
        tx_id: String,
        tx_date: String,
        cust_name: String,
        cat: String,
        tx_type: String,
        doc_kind: String,
        amt: i64,
        transport: i64,
        method: Option<String>,
        notes: String,
        received_kind: Option<String>,
    }

    let mut chunk: Vec<RawExportTxRow> = Vec::with_capacity(400);
    let mut write_chunk = |batch: &mut Vec<RawExportTxRow>| -> AppResult<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let sale_ids: Vec<String> = batch
            .iter()
            .filter(|r| r.cat == "SALE")
            .map(|r| r.tx_id.clone())
            .collect();
        let mut items_map = load_transaction_items_batch(conn, &sale_ids)?;
        for row in batch.drain(..) {
            let label = friendly_tx_label_ext(
                &row.cat,
                &row.tx_type,
                &row.doc_kind,
                row.received_kind.as_deref(),
            );
            let items = if row.cat == "SALE" {
                items_map.remove(&row.tx_id).unwrap_or_default()
            } else {
                Vec::new()
            };

            if items.is_empty() {
                let particulars = if !row.notes.trim().is_empty() {
                    row.notes.clone()
                } else {
                    row.method
                        .as_deref()
                        .map(|m| m.to_ascii_uppercase())
                        .unwrap_or_else(|| label.to_string())
                };
                ws.write_string(row_idx, 0, &row.tx_date).map_err(xlsx_err)?;
                ws.write_string(row_idx, 1, &row.cust_name).map_err(xlsx_err)?;
                ws.write_string(row_idx, 2, label).map_err(xlsx_err)?;
                ws.write_string(row_idx, 3, &particulars).map_err(xlsx_err)?;
                ws.write_string(row_idx, 4, "-").map_err(xlsx_err)?;
                ws.write_string(row_idx, 5, "-").map_err(xlsx_err)?;
                ws.write_number_with_format(row_idx, 6, row.amt as f64 / 100.0, &money_fmt)
                    .map_err(xlsx_err)?;
                ws.write_string(row_idx, 7, row.method.as_deref().unwrap_or(""))
                    .map_err(xlsx_err)?;
                ws.write_string(row_idx, 8, &row.notes).map_err(xlsx_err)?;
                row_idx += 1;
            } else {
                for (idx, item) in items.iter().enumerate() {
                    let qty_f = item.qty_milli as f64 / 1000.0;
                    let line_gross = ((item.qty_milli as i128 * item.price_paise as i128) + 500) / 1000;
                    let line_net = (line_gross as i64 - item.discount_paise).max(0);
                    let row_total = if items.len() == 1 { row.amt } else { line_net };
                    let part = if idx == 0 && row.transport > 0 && items.len() == 1 {
                        format!("{} (incl. {} transport)", item.name, format_inr_plain(row.transport))
                    } else {
                        item.name.clone()
                    };
                    ws.write_string(row_idx, 0, &row.tx_date).map_err(xlsx_err)?;
                    ws.write_string(row_idx, 1, &row.cust_name).map_err(xlsx_err)?;
                    ws.write_string(row_idx, 2, label).map_err(xlsx_err)?;
                    ws.write_string(row_idx, 3, &part).map_err(xlsx_err)?;
                    ws.write_string(row_idx, 4, &format!("{qty_f:.2} {}", item.unit))
                        .map_err(xlsx_err)?;
                    ws.write_number_with_format(row_idx, 5, item.price_paise as f64 / 100.0, &money_fmt)
                        .map_err(xlsx_err)?;
                    ws.write_number_with_format(row_idx, 6, row_total as f64 / 100.0, &money_fmt)
                        .map_err(xlsx_err)?;
                    ws.write_string(row_idx, 7, row.method.as_deref().unwrap_or(""))
                        .map_err(xlsx_err)?;
                    ws.write_string(row_idx, 8, &row.notes).map_err(xlsx_err)?;
                    row_idx += 1;
                }
            }
        }
        Ok(())
    };

    while let Some(r) = rows.next()? {
        chunk.push(RawExportTxRow {
            tx_id: r.get(0)?,
            tx_date: r.get(1)?,
            cust_name: r.get(2)?,
            cat: r.get(3)?,
            tx_type: r.get(4)?,
            doc_kind: r.get(5)?,
            amt: r.get(6)?,
            transport: r.get(7)?,
            method: r.get(9)?,
            notes: r.get(10)?,
            received_kind: r.get(11)?,
        });
        if chunk.len() >= 400 {
            write_chunk(&mut chunk)?;
        }
    }
    write_chunk(&mut chunk)?;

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

    let period = period_label(filter.start_date.as_deref(), filter.end_date.as_deref());
    let mut report = ReportPdf::new(&biz.name, "Account Ledger Statement", &period, false);
    report.heading();
    if let Some(customer) = &cust_title {
        report.paragraph(PdfFont::Bold, 14.0, customer);
        report.y -= 4.0;
    }
    let columns = [
        Column::text("Date", 24.0),
        Column::text("Customer", 42.0).emphasized(),
        Column::text("Type", 32.0),
        Column::text("Particulars", 54.0),
        Column::number("Total (Rs.)", 30.0).emphasized(),
    ];
    let mut table = ReportTable::new("", &columns);

    let sql = format!(
        "SELECT t.id, t.tx_date, c.name, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.payment_method, t.notes, t.received_kind
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         {where_sql}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(bind_vals.iter()))?;
    let mut has_rows = false;

    struct RawPdfTxRow {
        tx_id: String,
        date: String,
        cname: String,
        cat: String,
        ttype: String,
        dk: String,
        amt: i64,
        method: Option<String>,
        notes: String,
        received_kind: Option<String>,
    }

    let mut chunk: Vec<RawPdfTxRow> = Vec::with_capacity(400);
    let mut write_pdf_chunk = |batch: &mut Vec<RawPdfTxRow>| -> AppResult<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let sale_ids: Vec<String> = batch
            .iter()
            .filter(|r| r.cat == "SALE")
            .map(|r| r.tx_id.clone())
            .collect();
        let mut items_map = load_transaction_items_batch(conn, &sale_ids)?;
        for row in batch.drain(..) {
            has_rows = true;
            let label = friendly_tx_label_ext(
                &row.cat,
                &row.ttype,
                &row.dk,
                row.received_kind.as_deref(),
            );
            let item_names: Vec<String> = if row.cat == "SALE" {
                items_map
                    .remove(&row.tx_id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|it| it.name)
                    .collect()
            } else {
                Vec::new()
            };
            let part = if !item_names.is_empty() {
                item_names.join(", ")
            } else if !row.notes.trim().is_empty() {
                row.notes
            } else {
                row.method.unwrap_or_else(|| "-".into()).to_ascii_uppercase()
            };
            table.row(
                &mut report,
                &[
                    display_date(&row.date),
                    row.cname,
                    label.to_string(),
                    part,
                    format_inr_plain(row.amt),
                ],
                false,
            );
        }
        Ok(())
    };

    while let Some(r) = rows.next()? {
        chunk.push(RawPdfTxRow {
            tx_id: r.get(0)?,
            date: r.get(1)?,
            cname: r.get(2)?,
            cat: r.get(3)?,
            ttype: r.get(4)?,
            dk: r.get(5)?,
            amt: r.get(6)?,
            method: r.get(7)?,
            notes: r.get(8)?,
            received_kind: r.get(9)?,
        });
        if chunk.len() >= 400 {
            write_pdf_chunk(&mut chunk)?;
        }
    }
    write_pdf_chunk(&mut chunk)?;
    if !has_rows {
        report.paragraph(PdfFont::Regular, 11.0, "No transactions match the selected filters.");
    }

    let bytes = report.finish();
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
    generate_invoice_pdf_internal(conn, input, None, auto_seq, None, None)
}

pub fn generate_linked_invoice_pdf(
    conn: &mut Connection,
    input: GenerateLinkedInvoiceInput,
) -> AppResult<(ExportResult, InvoiceRecord)> {
    generate_linked_invoice_checked(conn, input, None, None)
}

pub fn generate_linked_invoice_checked(
    conn: &mut Connection,
    input: GenerateLinkedInvoiceInput,
    expected_total: Option<i64>,
    expected_revision: Option<i64>,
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
    if expected_revision.is_some_and(|r| r != sale.revision) {
        return Err(AppError::Conflict("Sale changed. Reload before issuing.".into()));
    }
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
        if it.discount_paise > gross {
            return Err(AppError::Validation("Invoice line discount exceeds gross amount".into()));
        }
        let net_line = gross - it.discount_paise;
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

    generate_invoice_pdf_internal(conn, gen_input, Some(sale.id), auto_seq, Some(sale.revision), expected_total)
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
    let mut parties = conn.prepare("SELECT id FROM customers WHERE name_lower=?1 LIMIT 2")?;
    let ids = parties.query_map([name_trimmed.to_lowercase()], |r| r.get::<_,String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    match ids.as_slice() {
        [id] => return Ok(id.clone()),
        [] => (),
        _ => return Err(AppError::Validation("Several customers share this name. Select the saved customer.".into())),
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
    linked_revision: Option<i64>,
    expected_total: Option<i64>,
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
        let gross = calc_line_amount_paise(line.qty_milli, line.rate_paise)?;
        if line.discount_paise > gross {
            return Err(AppError::Validation("Line discount exceeds gross amount".into()));
        }
        let amt = gross - line.discount_paise;
        if line.line_net_paise.is_some_and(|net| net != amt) {
            return Err(AppError::Validation("Line net amount must match quantity, rate and discount".into()));
        }
        subtotal_paise = subtotal_paise
            .checked_add(amt)
            .ok_or_else(|| AppError::Validation("Invoice subtotal overflow".into()))?;
        line_subtotals.push(amt);
    }

    if input.discount_paise > subtotal_paise {
        return Err(AppError::Validation("Invoice discount exceeds subtotal".into()));
    }
    let taxable_base = (subtotal_paise - input.discount_paise)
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

    if input.paid_amount_paise > grand_total_paise {
        return Err(AppError::Validation("Paid amount cannot exceed invoice total".into()));
    }
    if expected_total.is_some_and(|v| v != grand_total_paise) {
        return Err(AppError::Conflict("Preview differs from the sale. Refresh before issuing.".into()));
    }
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
        let unchanged: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM transactions WHERE id=?1 AND revision=?2
             AND is_reversed=0 AND doc_kind!='REVERSAL' AND category='SALE' AND transaction_type='sent')",
            params![stx, linked_revision], |row| row.get(0))?;
        if !unchanged {
            return Err(AppError::Conflict("Sale changed. Reload before issuing.".into()));
        }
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

    let resolved_cid = resolve_invoice_customer_id(&tx, &input)?;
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
    // Preserve the actual issued bytes, including terms and bank details. Use the
    // existing transactional key/value store so v22 backups remain readable.
    tx.execute("INSERT INTO app_metadata(key,value) VALUES ('issued_pdf_v1:' || ?1, ?2)",
        params![id, BASE64.encode(&pdf_bytes)])?;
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
fn extract_business_initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() >= 2 {
        let a = words[0].chars().next().unwrap_or('H').to_ascii_uppercase();
        let b = words[1].chars().next().unwrap_or('B').to_ascii_uppercase();
        format!("{a}{b}")
    } else if let Some(first) = words.first() {
        let chars: Vec<char> = first.chars().take(2).collect();
        chars.into_iter().collect::<String>().to_ascii_uppercase()
    } else {
        "HB".to_string()
    }
}

fn format_short_invoice_date(iso_date: &str) -> String {
    chrono::NaiveDate::parse_from_str(iso_date, "%Y-%m-%d")
        .map(|d| d.format("%d/%m/%y").to_string())
        .unwrap_or_else(|_| display_date(iso_date))
}

fn draw_vector_rupee(layer: &mut PdfLayer, cx: f32, cy: f32, scale: f32, rgb: [f32; 3]) {
    // Clean geometric ₹ symbol strokes in mm around (cx, cy)
    let lw = 0.75 * scale;
    let x0 = cx - 1.45 * scale;
    let x1 = cx + 1.45 * scale;
    layer.draw_line_rgb(x0, cy + 1.65 * scale, x1, cy + 1.65 * scale, lw, rgb);
    layer.draw_line_rgb(x0, cy + 0.65 * scale, x1, cy + 0.65 * scale, lw, rgb);
    layer.draw_line_rgb(cx + 0.55 * scale, cy + 1.65 * scale, cx + 0.55 * scale, cy + 0.1 * scale, lw, rgb);
    layer.draw_line_rgb(cx + 0.55 * scale, cy + 0.1 * scale, x0 + 0.15 * scale, cy - 0.35 * scale, lw, rgb);
    layer.draw_line_rgb(x0 + 0.15 * scale, cy - 0.35 * scale, cx + 1.15 * scale, cy - 1.85 * scale, lw, rgb);
}

fn draw_vector_bank_icon(layer: &mut PdfLayer, cx: f32, cy: f32, rgb: [f32; 3]) {
    // Bank building pediment + roof bar + 3 columns + double base step
    layer.fill_polygon_rgb(
        &[(cx, cy + 5.6), (cx - 6.2, cy + 2.2), (cx + 6.2, cy + 2.2)],
        rgb,
    );
    layer.fill_rect_rgb(cx - 5.6, cy + 1.1, 11.2, 0.85, rgb);
    for dx in [-4.0f32, 0.0, 4.0] {
        layer.fill_rect_rgb(cx + dx - 0.75, cy - 3.6, 1.5, 4.4, rgb);
    }
    layer.fill_rect_rgb(cx - 5.6, cy - 4.7, 11.2, 0.9, rgb);
    layer.fill_rect_rgb(cx - 6.4, cy - 5.9, 12.8, 0.95, rgb);
}

fn draw_vector_watermark_doc(layer: &mut PdfLayer, x: f32, y: f32, stroke: [f32; 3], muted: [f32; 3]) {
    layer.stroke_round_rect_rgb(x, y, 13.5, 16.5, 1.2, 0.55, stroke);
    layer.draw_line_rgb(x + 2.5, y + 12.8, x + 9.2, y + 12.8, 0.55, stroke);
    layer.draw_line_rgb(x + 2.5, y + 10.2, x + 10.5, y + 10.2, 0.55, stroke);
    layer.draw_line_rgb(x + 2.5, y + 7.6, x + 7.2, y + 7.6, 0.55, stroke);
    layer.draw_line_rgb(x + 2.5, y + 5.0, x + 6.2, y + 5.0, 0.55, stroke);
    layer.fill_circle_rgb(x + 12.0, y + 3.2, 3.6, [0.96, 0.97, 0.985]);
    layer.stroke_circle_rgb(x + 12.0, y + 3.2, 3.6, 0.55, stroke);
    draw_vector_rupee(layer, x + 12.0, y + 3.2, 0.85, muted);
}

fn draw_mini_icon(layer: &mut PdfLayer, kind: &str, cx: f32, cy: f32, rgb: [f32; 3]) {
    match kind {
        "pin" => {
            layer.stroke_circle_rgb(cx, cy + 0.45, 0.9, 0.5, rgb);
            layer.draw_line_rgb(cx - 0.65, cy - 0.2, cx, cy - 1.15, 0.5, rgb);
            layer.draw_line_rgb(cx + 0.65, cy - 0.2, cx, cy - 1.15, 0.5, rgb);
        }
        "phone" => {
            layer.stroke_round_rect_rgb(cx - 0.95, cy - 0.95, 1.9, 1.9, 0.45, 0.5, rgb);
            layer.draw_line_rgb(cx - 0.4, cy + 0.4, cx + 0.4, cy - 0.4, 0.55, rgb);
        }
        "gst" => {
            layer.stroke_round_rect_rgb(cx - 1.0, cy - 1.0, 2.0, 1.45, 0.3, 0.5, rgb);
            layer.draw_line_rgb(cx - 0.5, cy + 0.45, cx - 0.5, cy + 0.95, 0.5, rgb);
            layer.draw_line_rgb(cx + 0.5, cy + 0.45, cx + 0.5, cy + 0.95, 0.5, rgb);
            layer.draw_line_rgb(cx - 0.5, cy + 0.95, cx + 0.5, cy + 0.95, 0.5, rgb);
        }
        _ => {
            layer.stroke_round_rect_rgb(cx - 1.0, cy - 1.0, 2.0, 1.9, 0.35, 0.5, rgb);
            layer.draw_line_rgb(cx - 1.0, cy + 0.25, cx + 1.0, cy + 0.25, 0.45, rgb);
        }
    }
}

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
    const NAVY: [f32; 3] = [0.067, 0.098, 0.165]; // #11192A
    const SLATE_TEXT: [f32; 3] = [0.278, 0.333, 0.412]; // #475569
    const MUTED: [f32; 3] = [0.580, 0.639, 0.722]; // #94A3B8
    const BORDER: [f32; 3] = [0.808, 0.839, 0.882]; // #CED6E1
    const ICE_BG: [f32; 3] = [0.922, 0.941, 0.973]; // #EBF0F8
    const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

    const RIGHT: f32 = 196.0;
    const WIDTH: f32 = RIGHT - LEFT; // 182mm

    let title_label = if input.is_gst_invoice {
        "TAX INVOICE"
    } else {
        "BILL OF SUPPLY"
    };
    let mut doc = PdfDoc::a4(format!("{} {}", title_label, input.invoice_number), false);
    let mut layer = PdfLayer::new();

    // ── 1. Top Header (Hexagon Logo + Business Info + Invoice Title/Meta) ──
    let hex_cx = 23.0f32;
    let hex_cy = 272.5f32;
    let hex_pts = [
        (hex_cx, hex_cy + 10.2),
        (hex_cx + 8.8, hex_cy + 5.1),
        (hex_cx + 8.8, hex_cy - 5.1),
        (hex_cx, hex_cy - 10.2),
        (hex_cx - 8.8, hex_cy - 5.1),
        (hex_cx - 8.8, hex_cy + 5.1),
    ];
    layer.fill_polygon_rgb(&hex_pts, NAVY);
    let initials = extract_business_initials(&biz.name);
    let init_w = text_width(PdfFont::Bold, 14.5, &initials);
    layer.write_text_rgb(PdfFont::Bold, 14.5, hex_cx - init_w / 2.0, hex_cy - 1.8, WHITE, &initials);

    let bx = 37.5f32;
    let biz_title = biz.name.trim();
    let biz_title_lines = wrap_text(PdfFont::Bold, 15.0, 86.0, &biz_title.to_uppercase());
    let mut by = 277.5f32;
    for ln in &biz_title_lines {
        layer.write_text_rgb(PdfFont::Bold, 15.0, bx, by, NAVY, ln);
        by -= 5.8;
    }
    by -= 0.8;
    if !biz.address.trim().is_empty() {
        draw_mini_icon(&mut layer, "pin", bx + 1.2, by + 1.0, SLATE_TEXT);
        for ln in wrap_text(PdfFont::Regular, 8.8, 80.0, biz.address.trim()) {
            layer.write_text_rgb(PdfFont::Regular, 8.8, bx + 4.2, by, SLATE_TEXT, &ln);
            by -= 4.2;
        }
    }
    if !biz.phone.trim().is_empty() {
        draw_mini_icon(&mut layer, "phone", bx + 1.2, by + 1.0, SLATE_TEXT);
        layer.write_text_rgb(PdfFont::Regular, 8.8, bx + 4.2, by, SLATE_TEXT, biz.phone.trim());
        by -= 4.2;
    }
    if input.is_gst_invoice && !biz.gst_number.trim().is_empty() {
        draw_mini_icon(&mut layer, "gst", bx + 1.2, by + 1.0, SLATE_TEXT);
        layer.write_text_rgb(
            PdfFont::Regular,
            8.8,
            bx + 4.2,
            by,
            SLATE_TEXT,
            &format!("GST No. {}", biz.gst_number.trim()),
        );
        by -= 4.2;
    }

    // Right Title + Short Slate Accent Rule + Metadata
    let heading_size = if input.is_gst_invoice { 21.0 } else { 18.0 };
    layer.write_right_rgb(PdfFont::Bold, heading_size, RIGHT, 276.5, NAVY, title_label);
    layer.fill_rect_rgb(RIGHT - 16.0, 271.2, 16.0, 0.85, MUTED);

    let short_date = format_short_invoice_date(inv_date);
    let meta_x = 143.0f32;
    draw_mini_icon(&mut layer, "cal", meta_x + 1.2, 265.2, SLATE_TEXT);
    layer.write_text_rgb(PdfFont::Regular, 8.8, meta_x + 4.2, 264.2, SLATE_TEXT, "Invoice No.");
    layer.write_text_rgb(PdfFont::Regular, 8.8, 167.5, 264.2, SLATE_TEXT, ":");
    layer.write_text_rgb(PdfFont::Bold, 8.8, 170.5, 264.2, NAVY, &input.invoice_number);

    draw_mini_icon(&mut layer, "cal", meta_x + 1.2, 259.6, SLATE_TEXT);
    layer.write_text_rgb(PdfFont::Regular, 8.8, meta_x + 4.2, 258.6, SLATE_TEXT, "Invoice Date");
    layer.write_text_rgb(PdfFont::Regular, 8.8, 167.5, 258.6, SLATE_TEXT, ":");
    layer.write_text_rgb(PdfFont::Regular, 8.8, 170.5, 258.6, SLATE_TEXT, &short_date);

    let divider_y = by.min(252.5) - 2.0;
    layer.draw_line_rgb(LEFT, divider_y, RIGHT, divider_y, 1.15, NAVY);

    // ── 2. BILLED TO Pill + Customer Details + Document Watermark ──
    let pill_y = divider_y - 12.0;
    layer.fill_round_rect_rgb(LEFT, pill_y, 35.0, 6.8, 3.4, ICE_BG);
    layer.fill_circle_rgb(LEFT + 4.2, pill_y + 3.4, 2.2, NAVY);
    layer.fill_circle_rgb(LEFT + 4.2, pill_y + 4.0, 0.72, WHITE);
    layer.fill_round_rect_rgb(LEFT + 3.0, pill_y + 2.1, 2.4, 1.0, 0.5, WHITE);
    layer.write_text_rgb(PdfFont::Bold, 8.5, LEFT + 8.5, pill_y + 2.3, NAVY, "BILLED TO");

    draw_vector_watermark_doc(&mut layer, RIGHT - 19.0, pill_y - 12.0, BORDER, MUTED);

    let mut cy = pill_y - 6.2;
    let bill_title = if input.customer_business_name.trim().is_empty() {
        input.customer_name.clone()
    } else {
        format!("{} ({})", input.customer_business_name, input.customer_name)
    };
    for ln in wrap_text(PdfFont::Bold, 11.0, 125.0, &bill_title) {
        layer.write_text_rgb(PdfFont::Bold, 11.0, LEFT, cy, NAVY, &ln);
        cy -= 4.6;
    }
    for detail in [
        input.customer_addr1.trim().to_string(),
        input.customer_addr2.trim().to_string(),
        if input.is_gst_invoice && !input.customer_gst.trim().is_empty() {
            format!("GSTIN: {}", input.customer_gst.trim())
        } else {
            String::new()
        },
    ] {
        if !detail.is_empty() {
            for ln in wrap_text(PdfFont::Regular, 9.0, 125.0, &detail) {
                layer.write_text_rgb(PdfFont::Regular, 9.0, LEFT, cy, SLATE_TEXT, &ln);
                cy -= 4.0;
            }
        }
    }

    // ── 3. Rounded Bordered Item Grid Table (with min 7 visual rows) ──
    let is_gst = input.is_gst_invoice;
    let col_widths: Vec<f32> = if is_gst {
        vec![12.0, 72.0, 22.0, 18.0, 28.0, 30.0]
    } else {
        vec![12.0, 94.0, 18.0, 28.0, 30.0]
    };
    let col_headers: Vec<&str> = if is_gst {
        vec!["#", "DESCRIPTION OF GOODS / SERVICES", "HSN", "QTY", "UNIT RATE (Rs.)", "AMOUNT (Rs.)"]
    } else {
        vec!["#", "DESCRIPTION OF GOODS / SERVICES", "QTY", "UNIT RATE (Rs.)", "AMOUNT (Rs.)"]
    };
    let hdr_h = 8.8f32;
    let row_h = 8.2f32;

    let draw_grid_header = |l: &mut PdfLayer, top_y: f32| {
        l.fill_top_round_rect_rgb(LEFT, top_y - hdr_h, WIDTH, hdr_h, 2.0, NAVY);
        let mut cx = LEFT;
        for (idx, (&label, &w)) in col_headers.iter().zip(&col_widths).enumerate() {
            if idx == 0 {
                let tw = text_width(PdfFont::Bold, 8.0, label);
                l.write_text_rgb(PdfFont::Bold, 8.0, cx + (w - tw) / 2.0, top_y - 5.4, WHITE, label);
            } else if idx >= col_widths.len() - 2 {
                l.write_right_rgb(PdfFont::Bold, 8.0, cx + w - 3.0, top_y - 5.4, WHITE, label);
            } else if idx == 2 && is_gst {
                let tw = text_width(PdfFont::Bold, 8.0, label);
                l.write_text_rgb(PdfFont::Bold, 8.0, cx + (w - tw) / 2.0, top_y - 5.4, WHITE, label);
            } else if label == "QTY" {
                let tw = text_width(PdfFont::Bold, 8.0, label);
                l.write_text_rgb(PdfFont::Bold, 8.0, cx + (w - tw) / 2.0, top_y - 5.4, WHITE, label);
            } else {
                l.write_text_rgb(PdfFont::Bold, 8.0, cx + 3.0, top_y - 5.4, WHITE, label);
            }
            cx += w;
        }
    };

    let mut table_top = (cy - 4.0).min(pill_y - 18.0);
    draw_grid_header(&mut layer, table_top);
    let mut cur_y = table_top - hdr_h;

    let display_row_count = input.products.len().max(7);
    let mut page_table_top = table_top;
    let mut rows_drawn_on_page = 0usize;

    for row_idx in 0..display_row_count {
        let mut this_row_h = row_h;
        let desc_lines: Vec<String> = if let Some(item) = input.products.get(row_idx) {
            let lines = wrap_text(PdfFont::Regular, 9.0, col_widths[1] - 6.0, &item.desc);
            this_row_h = row_h.max(lines.len() as f32 * 4.2 + 3.6);
            lines
        } else {
            Vec::new()
        };

        // Leave generous room on the final page for totals + bank card + footer banner
        let min_y_guard = if row_idx + 1 == display_row_count { 98.0 } else { 22.0 };
        if cur_y - this_row_h < min_y_guard && rows_drawn_on_page > 0 {
            // Close rounded outer box + column verticals on current page
            let tbl_h = page_table_top - cur_y;
            let mut vx = LEFT;
            for w in &col_widths[..col_widths.len() - 1] {
                vx += w;
                layer.draw_line_rgb(vx, page_table_top - hdr_h, vx, cur_y, 0.45, BORDER);
            }
            layer.stroke_round_rect_rgb(LEFT, cur_y, WIDTH, tbl_h, 2.0, 0.6, BORDER);

            layer = doc.finish_page_and_next(layer);
            table_top = 280.0;
            page_table_top = table_top;
            draw_grid_header(&mut layer, table_top);
            cur_y = table_top - hdr_h;
            rows_drawn_on_page = 0;
        }

        if let Some((item, amt)) = input.products.get(row_idx).zip(line_subtotals.get(row_idx)) {
            let text_y = cur_y - 5.2;
            let num_s = (row_idx + 1).to_string();
            let nw = text_width(PdfFont::Regular, 9.0, &num_s);
            layer.write_text_rgb(
                PdfFont::Regular,
                9.0,
                LEFT + (col_widths[0] - nw) / 2.0,
                text_y,
                SLATE_TEXT,
                &num_s,
            );
            for (li, dln) in desc_lines.iter().enumerate() {
                layer.write_text_rgb(
                    PdfFont::Regular,
                    9.0,
                    LEFT + col_widths[0] + 3.0,
                    text_y - li as f32 * 4.2,
                    NAVY,
                    dln,
                );
            }

            let mut cx = LEFT + col_widths[0] + col_widths[1];
            if is_gst {
                let hsn_w = text_width(PdfFont::Regular, 8.8, &item.hsn);
                layer.write_text_rgb(
                    PdfFont::Regular,
                    8.8,
                    cx + (col_widths[2] - hsn_w) / 2.0,
                    text_y,
                    SLATE_TEXT,
                    &item.hsn,
                );
                cx += col_widths[2];
            }
            let qty_col_w = if is_gst { col_widths[3] } else { col_widths[2] };
            let qty_s = if item.unit.trim().is_empty() {
                format!("{:.2}", item.qty_milli as f64 / 1000.0)
            } else {
                format!("{:.2} {}", item.qty_milli as f64 / 1000.0, item.unit.trim())
            };
            let qw = text_width(PdfFont::Regular, 8.8, &qty_s);
            layer.write_text_rgb(
                PdfFont::Regular,
                8.8,
                cx + (qty_col_w - qw) / 2.0,
                text_y,
                NAVY,
                &qty_s,
            );
            cx += qty_col_w;

            let rate_col_w = col_widths[col_widths.len() - 2];
            let rate_s = format_inr_plain(item.rate_paise).replace("Rs. ", "");
            layer.write_right_rgb(PdfFont::Regular, 9.0, cx + rate_col_w - 3.0, text_y, NAVY, &rate_s);
            cx += rate_col_w;

            let amt_col_w = col_widths[col_widths.len() - 1];
            let amt_s = format_inr_plain(*amt).replace("Rs. ", "");
            layer.write_right_rgb(PdfFont::Bold, 9.0, cx + amt_col_w - 3.0, text_y, NAVY, &amt_s);
        }

        cur_y -= this_row_h;
        if row_idx + 1 < display_row_count {
            layer.draw_line_rgb(LEFT, cur_y, RIGHT, cur_y, 0.45, BORDER);
        }
        rows_drawn_on_page += 1;
    }

    // Finish outer rounded border + vertical column lines for final table segment
    let tbl_h = page_table_top - cur_y;
    let mut vx = LEFT;
    for w in &col_widths[..col_widths.len() - 1] {
        vx += w;
        layer.draw_line_rgb(vx, page_table_top - hdr_h, vx, cur_y, 0.45, BORDER);
    }
    layer.stroke_round_rect_rgb(LEFT, cur_y, WIDTH, tbl_h, 2.0, 0.6, BORDER);

    // ── 4. Amount in Words Card (Left) + Subtotal & Dark TOTAL AMOUNT Bar (Right) ──
    let block_top = cur_y - 6.0;
    let words = number_to_words_indian(grand_total_paise);
    let words_lines = wrap_text(PdfFont::Regular, 8.5, 68.0, &words);
    let words_box_h = (words_lines.len() as f32 * 4.1 + 10.5).max(17.5);
    let words_box_bot = block_top - words_box_h;
    layer.stroke_round_rect_rgb(LEFT, words_box_bot, 98.0, words_box_h, 2.4, 0.6, BORDER);
    let badge_cx = LEFT + 9.2;
    let badge_cy = words_box_bot + words_box_h / 2.0;
    layer.fill_circle_rgb(badge_cx, badge_cy, 4.4, NAVY);
    draw_vector_rupee(&mut layer, badge_cx, badge_cy, 1.0, WHITE);
    layer.write_text_rgb(
        PdfFont::Bold,
        8.2,
        LEFT + 17.0,
        block_top - 6.0,
        NAVY,
        "AMOUNT IN WORDS",
    );
    for (li, wln) in words_lines.iter().enumerate() {
        layer.write_text_rgb(
            PdfFont::Regular,
            8.5,
            LEFT + 17.0,
            block_top - 11.2 - li as f32 * 4.1,
            SLATE_TEXT,
            wln,
        );
    }

    // Totals right column
    let tot_x = RIGHT - 74.0;
    let tot_w = 74.0f32;
    let mut ty = block_top - 4.0;
    let mut charge_rows: Vec<(String, String)> = vec![("Subtotal".to_owned(), format_inr_plain(subtotal_paise))];
    if input.discount_paise > 0 {
        charge_rows.push(("Discount".to_owned(), format!("-{}", format_inr_plain(input.discount_paise))));
    }
    if input.transportation_cost_paise > 0 {
        charge_rows.push(("Transport".to_owned(), format_inr_plain(input.transportation_cost_paise)));
    }
    if cgst_paise > 0 {
        charge_rows.push((format!("CGST ({:.2}%)", cgst_bps as f64 / 100.0), format_inr_plain(cgst_paise)));
    }
    if sgst_paise > 0 {
        charge_rows.push((format!("SGST ({:.2}%)", sgst_bps as f64 / 100.0), format_inr_plain(sgst_paise)));
    }
    if igst_paise > 0 {
        charge_rows.push((format!("IGST ({:.2}%)", igst_bps as f64 / 100.0), format_inr_plain(igst_paise)));
    }
    for (lbl, val) in &charge_rows {
        layer.write_text_rgb(PdfFont::Bold, 9.0, tot_x + 2.0, ty, NAVY, lbl);
        layer.write_right_rgb(PdfFont::Regular, 9.0, RIGHT - 2.0, ty, NAVY, val);
        ty -= 5.2;
    }
    let bar_h = 9.5f32;
    let bar_bot = ty - 6.5;
    layer.fill_round_rect_rgb(tot_x, bar_bot, tot_w, bar_h, 2.0, NAVY);
    layer.write_text_rgb(PdfFont::Bold, 9.5, tot_x + 3.5, bar_bot + 3.3, WHITE, "TOTAL AMOUNT");
    layer.write_right_rgb(
        PdfFont::Bold,
        10.2,
        RIGHT - 3.5,
        bar_bot + 3.2,
        WHITE,
        &format_inr_plain(grand_total_paise),
    );
    if input.paid_amount_paise > 0 {
        layer.write_text_rgb(PdfFont::Regular, 8.5, tot_x + 2.0, bar_bot - 4.8, SLATE_TEXT, "Paid");
        layer.write_right_rgb(
            PdfFont::Bold,
            8.5,
            RIGHT - 2.0,
            bar_bot - 4.8,
            NAVY,
            &format_inr_plain(input.paid_amount_paise),
        );
    }

    // ── 5. Soft Ice-Blue Bank Details Card + Dark Footer Pill ──
    let footer_y = 11.0f32;
    let footer_h = 13.5f32;
    let bank_y = footer_y + footer_h + 4.5;
    let bank_h = 26.0f32;

    layer.fill_round_rect_rgb(LEFT, bank_y, WIDTH, bank_h, 2.8, ICE_BG);
    draw_vector_bank_icon(&mut layer, LEFT + 14.5, bank_y + bank_h / 2.0, NAVY);

    let bkx = LEFT + 33.0;
    let mut bky = bank_y + bank_h - 6.2;
    layer.write_text_rgb(PdfFont::Bold, 8.5, bkx, bky, NAVY, "BANK DETAILS");
    bky -= 4.8;
    let bank_name_val = if input.bank_name.trim().is_empty() {
        "N/A".to_string()
    } else if input.bank_branch.trim().is_empty() {
        input.bank_name.trim().to_string()
    } else {
        format!("{} ({})", input.bank_name.trim(), input.bank_branch.trim())
    };
    let bank_ac_val = if input.bank_account.trim().is_empty() {
        "N/A".to_string()
    } else {
        input.bank_account.trim().to_string()
    };
    let bank_ifsc_val = if input.bank_ifsc.trim().is_empty() {
        "N/A".to_string()
    } else {
        input.bank_ifsc.trim().to_string()
    };

    for (k, v) in [
        ("Bank Name", bank_name_val.as_str()),
        ("A/C No.", bank_ac_val.as_str()),
        ("IFSC Code", bank_ifsc_val.as_str()),
        ("A/C Holder Name", biz.name.trim()),
    ] {
        layer.write_text_rgb(PdfFont::Bold, 8.0, bkx, bky, NAVY, k);
        layer.write_text_rgb(PdfFont::Regular, 8.0, bkx + 24.5, bky, SLATE_TEXT, ":");
        let truncated: String = v.chars().take(54).collect();
        layer.write_text_rgb(PdfFont::Regular, 8.0, bkx + 27.5, bky, SLATE_TEXT, &truncated);
        bky -= 4.2;
    }

    // Authorised Signatory cleanly on right side inside bank panel
    layer.write_right_rgb(
        PdfFont::Bold,
        8.5,
        RIGHT - 5.0,
        bank_y + bank_h - 6.2,
        NAVY,
        &format!("For {}", biz.name.trim()),
    );
    layer.draw_line_rgb(RIGHT - 48.0, bank_y + 7.5, RIGHT - 5.0, bank_y + 7.5, 0.45, BORDER);
    layer.write_right_rgb(PdfFont::Regular, 7.8, RIGHT - 5.0, bank_y + 3.8, SLATE_TEXT, "Authorised Signatory");

    // Dark Footer Banner
    layer.fill_round_rect_rgb(LEFT, footer_y, WIDTH, footer_h, 2.8, NAVY);
    layer.fill_circle_rgb(LEFT + 10.0, footer_y + footer_h / 2.0, 4.2, WHITE);
    layer.stroke_round_rect_rgb(LEFT + 8.0, footer_y + footer_h / 2.0 - 1.3, 4.0, 2.6, 0.4, 0.65, NAVY);
    layer.write_text_rgb(
        PdfFont::Regular,
        8.8,
        LEFT + 18.0,
        footer_y + 7.8,
        WHITE,
        "Generated with Hisab Desktop",
    );
    layer.write_text_rgb(
        PdfFont::Regular,
        8.5,
        LEFT + 18.0,
        footer_y + 3.4,
        MUTED,
        "Business Accounting & Billing Software",
    );
    layer.draw_line_rgb(RIGHT - 58.0, footer_y + 3.0, RIGHT - 58.0, footer_y + footer_h - 3.0, 0.45, SLATE_TEXT);
    layer.fill_circle_rgb(RIGHT - 48.5, footer_y + footer_h / 2.0, 3.8, WHITE);
    draw_mini_icon(&mut layer, "phone", RIGHT - 48.5, footer_y + footer_h / 2.0, NAVY);
    let phone_right = if biz.phone.trim().is_empty() {
        "Hisab Offline"
    } else {
        biz.phone.trim()
    };
    layer.write_right_rgb(PdfFont::Bold, 11.0, RIGHT - 6.0, footer_y + 5.2, WHITE, phone_right);

    doc.finish(layer)
}

pub fn list_invoices_paginated(
    conn: &Connection,
    page: i64,
    limit: i64,
) -> AppResult<PaginatedResponse<InvoiceRecord>> {
    let page = page.max(1);
    let limit = limit.clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM invoices", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT i.id, i.invoice_number, i.invoice_date, i.is_gst_invoice,
                i.customer_id, c.name, i.linked_sale_tx_id,
                i.subtotal_paise, i.discount_paise, i.transportation_cost_paise,
                i.cgst_paise, i.sgst_paise, i.igst_paise, i.total_amount_paise,
                i.paid_amount_paise, i.payment_method, i.created_at
         FROM invoices i
         JOIN customers c ON c.id = i.customer_id
         ORDER BY i.invoice_date_epoch_ms DESC, i.created_at DESC, i.id DESC
         LIMIT ?1 OFFSET ?2",
    )?;
    let rows = stmt
        .query_map([limit, offset], |r| {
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
    let total_pages = if total == 0 { 1 } else { (total + limit - 1) / limit };
    Ok(PaginatedResponse {
        data: rows,
        total,
        page,
        limit,
        total_pages,
        next_cursor: None,
        prev_cursor: None,
    })
}

pub fn list_invoices(conn: &Connection, limit: i64) -> AppResult<Vec<InvoiceRecord>> {
    Ok(list_invoices_paginated(conn, 1, limit)?.data)
}

pub fn get_invoice_pdf(conn: &Connection, invoice_id: &str) -> AppResult<ExportResult> {
    let snapshot: Option<(String,String)> = conn.query_row(
        "SELECT i.invoice_number, m.value FROM invoices i JOIN app_metadata m
         ON m.key='issued_pdf_v1:' || i.id WHERE i.id=?1", [invoice_id],
        |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
    if let Some((number, encoded)) = snapshot {
        let bytes = BASE64.decode(&encoded)
            .map_err(|_| AppError::Validation("Unreadable issued PDF".into()))?;
        let safe: String = number.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' {c} else {'_'}).collect();
        return Ok(to_export_result(format!("hisab_invoice_{safe}.pdf"), "application/pdf", bytes));
    }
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
        format!("hisab_legacy_reconstruction_current_profile_{}.pdf", safe_num),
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

    let mut wh_stmt = conn.prepare(
        "SELECT labour_id, effective_from, wage_type, daily_rate_paise, notes, created_at FROM labour_wage_history",
    )?;
    let payroll_wage_history = wh_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "labourId": r.get::<_, String>(0)?,
                "effectiveFrom": r.get::<_, String>(1)?,
                "wageType": r.get::<_, String>(2)?,
                "dailyRatePaise": r.get::<_, i64>(3)?,
                "notes": r.get::<_, String>(4)?,
                "createdAt": r.get::<_, String>(5)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut ms_stmt = conn.prepare(
        "SELECT labour_id, year_month, present_days, half_days, absent_days, unmarked_days, earned_wages_paise, overtime_paise, is_finalized, finalized_at, retention_purged_at FROM labour_monthly_summaries",
    )?;
    let payroll_monthly_summaries = ms_stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "labourId": r.get::<_, String>(0)?,
                "yearMonth": r.get::<_, String>(1)?,
                "presentDays": r.get::<_, i64>(2)?,
                "halfDays": r.get::<_, i64>(3)?,
                "absentDays": r.get::<_, i64>(4)?,
                "unmarkedDays": r.get::<_, i64>(5)?,
                "earnedWagesPaise": r.get::<_, i64>(6)?,
                "overtimePaise": r.get::<_, i64>(7)?,
                "isFinalized": r.get::<_, i64>(8)? != 0,
                "finalizedAt": r.get::<_, Option<String>>(9)?,
                "retentionPurgedAt": r.get::<_, Option<String>>(10)?,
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
        "payrollWageHistory": payroll_wage_history,
        "payrollMonthlySummaries": payroll_monthly_summaries,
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
