//! Hisab Unified Transaction Engine.
//!
//! Atomic `BEGIN IMMEDIATE` updates across `transactions`, `transaction_items`,
//! `product_catalog`, `customers`, and internal `journal_entries`.
//! Zero inventory/stock/manufacturing dependencies.

use crate::error::{AppError, AppResult};
use crate::models::{
    CreateAdjustmentInput, PostSaleInput, ReverseTransactionInput, SaleItemInput, UpdateSaleInput,
};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, reverse_journal_by_source_in_tx,
    supersede_and_post_journal_for_edit_in_tx, JournalLineInput, PostJournalInput, ACC_ADJ_INCOME,
    ACC_AR, ACC_DIRECT_COST, ACC_FREIGHT_RECOVERED, ACC_OUTPUT_CGST, ACC_OUTPUT_IGST,
    ACC_OUTPUT_SGST, ACC_PRODUCTS_RECEIVED, ACC_SALES,
};
use crate::services::product_catalog::touch_product_usage_in_tx;
use crate::services::{calc_line_amount_paise, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineResult {
    pub tx_id: String,
    pub is_new: bool,
    pub total_paise: i64,
    pub total_direct_cost_paise: i64,
    pub gross_profit_paise: i64,
}

pub fn normalize_payment_method(paid: i64, method: Option<&str>) -> AppResult<Option<String>> {
    if paid <= 0 {
        return Ok(None);
    }
    let raw = method.unwrap_or("cash").trim().to_lowercase();
    match raw.as_str() {
        "cash" | "upi" | "bank" | "cheque" | "other" => Ok(Some(raw)),
        "" => Ok(Some("cash".to_string())),
        other => Err(AppError::Validation(format!(
            "Invalid payment method '{}'. Expected cash, bank, upi, cheque, or other.",
            other
        ))),
    }
}

fn validate_idempotency(key: &str) -> AppResult<String> {
    let k = key.trim().to_string();
    if k.len() < 8 || k.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) is required for financial writes.".into(),
        ));
    }
    Ok(k)
}

fn check_existing_idempotency(tx: &Connection, idem_key: &str) -> AppResult<Option<EngineResult>> {
    tx.query_row(
        "SELECT id, amount_paise, total_direct_cost_paise, gross_profit_paise
         FROM transactions WHERE idempotency_key = ?1",
        params![idem_key],
        |r| {
            Ok(EngineResult {
                tx_id: r.get(0)?,
                is_new: false,
                total_paise: r.get(1)?,
                total_direct_cost_paise: r.get(2)?,
                gross_profit_paise: r.get(3)?,
            })
        },
    )
    .optional()
    .map_err(AppError::from)
}

pub(crate) fn validate_attachment_if_present(tx: &Connection, att_id: &Option<String>) -> AppResult<()> {
    if let Some(ref id) = att_id {
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
        tx.execute(
            "UPDATE attachments SET status = 'COMMITTED' WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
}

pub(crate) fn ensure_customer_unlocked_in_tx(tx: &Connection, customer_id: &str) -> AppResult<String> {
    let row: Option<(String, i64)> = tx
        .query_row(
            "SELECT name, legal_hold FROM customers WHERE id = ?1",
            params![customer_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((name, hold)) = row else {
        return Err(AppError::NotFound("Customer not found".into()));
    };
    if hold != 0 {
        return Err(AppError::Conflict(format!(
            "Customer '{}' is under Legal Hold; existing transactions cannot be modified directly.",
            name
        )));
    }
    Ok(name)
}

pub(crate) fn ensure_no_linked_invoice_in_tx(tx: &Connection, tx_id: &str) -> AppResult<()> {
    let linked_inv: Option<String> = tx
        .query_row(
            "SELECT invoice_number FROM invoices WHERE linked_sale_tx_id = ?1 ORDER BY created_at DESC LIMIT 1",
            params![tx_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(inv_no) = linked_inv {
        return Err(AppError::Conflict(format!(
            "Transaction is linked to statutory invoice '{}' and cannot be edited directly. Record an adjustment or cancel the invoice workflow instead.",
            inv_no
        )));
    }
    Ok(())
}

struct PreparedSaleWrite {
    tx_type: &'static str,
    received_kind: Option<&'static str>,
    is_sales_return: bool,
    doc_kind: &'static str,
    tx_date: String,
    tx_date_epoch_ms: i64,
    cust_name: String,
    payment_method: Option<String>,
    cleaned: Vec<(SaleItemInput, String)>,
    net_subtotal: i64,
    total_discount: i64,
    grand_total: i64,
    paid_amount_paise: i64,
    transportation_cost_paise: i64,
    cgst_paise: i64,
    sgst_paise: i64,
    igst_paise: i64,
}

#[allow(clippy::too_many_arguments)]
fn prepare_sale_write_in_tx(
    tx: &Connection,
    customer_id: &str,
    sale_type: &str,
    items: &[SaleItemInput],
    transportation_cost_paise: i64,
    bill_discount_paise: i64,
    cgst_paise: i64,
    sgst_paise: i64,
    igst_paise: i64,
    paid_amount_paise: i64,
    payment_method_in: Option<&str>,
    date: Option<&str>,
    receipt_attachment_id: &Option<String>,
    require_unlocked_customer: bool,
) -> AppResult<PreparedSaleWrite> {
    let (tx_type, received_kind): (&'static str, Option<&'static str>) =
        match sale_type.trim().to_ascii_lowercase().as_str() {
            "sent" => ("sent", None),
            "received" | "purchase" | "received_purchase" => ("received", Some("PURCHASE")),
            "sales_return" | "received_return" => ("received", Some("SALES_RETURN")),
            "received_other" | "other_receipt" => ("received", Some("OTHER")),
            _ => {
                return Err(AppError::Validation(
                    "saleType must be 'sent', 'received' ('purchase'), 'sales_return', or 'received_other'".into(),
                ));
            }
        };
    let is_sales_return = received_kind == Some("SALES_RETURN");
    if items.is_empty() || items.len() > 100 {
        return Err(AppError::Validation(
            "Between 1 and 100 line items are required".into(),
        ));
    }
    if transportation_cost_paise < 0
        || bill_discount_paise < 0
        || cgst_paise < 0
        || sgst_paise < 0
        || igst_paise < 0
        || paid_amount_paise < 0
    {
        return Err(AppError::Validation(
            "Amounts, freight, discount, and tax cannot be negative".into(),
        ));
    }
    if (cgst_paise > 0 || sgst_paise > 0) && igst_paise > 0 {
        return Err(AppError::Validation(
            "CGST/SGST and IGST cannot both be non-zero".into(),
        ));
    }

    let payment_method = normalize_payment_method(paid_amount_paise, payment_method_in)?;
    let cust_name = if require_unlocked_customer {
        ensure_customer_unlocked_in_tx(tx, customer_id)?
    } else {
        tx.query_row("SELECT name FROM customers WHERE id = ?1", params![customer_id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| AppError::NotFound("Customer not found".into()))?
    };
    validate_attachment_if_present(tx, receipt_attachment_id)?;

    let mut line_discount_sum = 0i64;
    let mut lines_net_sum = 0i64;
    let mut cleaned = Vec::with_capacity(items.len());
    for it in items {
        let name = it.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.len() > 200 {
            return Err(AppError::Validation(
                "Each item must have a valid name (1-200 chars)".into(),
            ));
        }
        if it.qty_milli <= 0 || it.price_paise < 0 || it.discount_paise < 0 {
            return Err(AppError::Validation(
                "Item quantity must be positive and price/discount non-negative".into(),
            ));
        }
        if let Some(dc) = it.direct_cost_paise {
            if dc < 0 {
                return Err(AppError::Validation("Direct cost cannot be negative".into()));
            }
        }
        let gross_line = calc_line_amount_paise(it.qty_milli, it.price_paise)?;
        if it.discount_paise > gross_line {
            return Err(AppError::Validation(format!(
                "Discount cannot exceed line amount for '{}'",
                name
            )));
        }
        line_discount_sum = line_discount_sum
            .checked_add(it.discount_paise)
            .ok_or_else(|| AppError::Validation("Discount overflow".into()))?;
        lines_net_sum = lines_net_sum
            .checked_add(gross_line - it.discount_paise)
            .ok_or_else(|| AppError::Validation("Subtotal overflow".into()))?;
        cleaned.push((it.clone(), name));
    }

    if bill_discount_paise > lines_net_sum {
        return Err(AppError::Validation(
            "Bill discount cannot exceed item subtotal".into(),
        ));
    }

    let net_subtotal = lines_net_sum - bill_discount_paise;
    let total_discount = line_discount_sum
        .checked_add(bill_discount_paise)
        .ok_or_else(|| AppError::Validation("Discount overflow".into()))?;
    let total_tax = cgst_paise
        .checked_add(sgst_paise)
        .and_then(|combined| combined.checked_add(igst_paise))
        .ok_or_else(|| AppError::Validation("Tax total overflow".into()))?;
    let grand_total = net_subtotal
        .checked_add(transportation_cost_paise)
        .and_then(|v| v.checked_add(total_tax))
        .ok_or_else(|| AppError::Validation("Grand total overflow".into()))?;

    if paid_amount_paise > grand_total {
        return Err(AppError::Validation(format!(
            "Paid amount (Rs. {:.2}) cannot exceed transaction total (Rs. {:.2}).",
            paid_amount_paise as f64 / 100.0,
            grand_total as f64 / 100.0
        )));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(date)?;
    crate::services::ensure_date_not_in_closed_period(tx, &tx_date)?;
    let doc_kind = if tx_type == "sent" { "SALE" } else { "PRODUCT_RECEIVED" };

    Ok(PreparedSaleWrite {
        tx_type,
        received_kind,
        is_sales_return,
        doc_kind,
        tx_date,
        tx_date_epoch_ms,
        cust_name,
        payment_method,
        cleaned,
        net_subtotal,
        total_discount,
        grand_total,
        paid_amount_paise,
        transportation_cost_paise,
        cgst_paise,
        sgst_paise,
        igst_paise,
    })
}

fn insert_sale_items_and_compute_cost_in_tx(
    tx: &Connection,
    tx_id: &str,
    prep: &PreparedSaleWrite,
) -> AppResult<(i64, i64, &'static str)> {
    let mut total_direct_cost = 0i64;
    let mut costed_lines = 0usize;
    let total_lines = prep.cleaned.len();

    for (idx, (item, clean_name)) in prep.cleaned.iter().enumerate() {
        let unit = if item.unit.trim().is_empty() {
            "Pcs".to_string()
        } else {
            item.unit.trim().chars().take(24).collect()
        };
        let pid = touch_product_usage_in_tx(
            tx,
            clean_name,
            &unit,
            item.price_paise,
            item.direct_cost_paise,
            &item.hsn_code,
            item.product_id.as_deref(),
        )?;

        if prep.tx_type == "sent" || prep.is_sales_return {
            if let Some(unit_dc) = item.direct_cost_paise {
                costed_lines += 1;
                let line_dc = calc_line_amount_paise(item.qty_milli, unit_dc)?;
                total_direct_cost = total_direct_cost
                    .checked_add(line_dc)
                    .ok_or_else(|| AppError::Validation("Direct cost overflow".into()))?;
            }
        }

        tx.execute(
            "INSERT INTO transaction_items (
                transaction_id, line_order, product_id, name, unit,
                qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                tx_id,
                idx as i64,
                pid,
                clean_name,
                unit,
                item.qty_milli,
                item.price_paise,
                item.discount_paise,
                item.tax_bps.clamp(0, 10_000),
                item.hsn_code.trim(),
                item.direct_cost_paise
            ],
        )?;
    }

    let tracks_cogs = prep.tx_type == "sent" || prep.is_sales_return;
    let cost_status = if !tracks_cogs {
        "NOT_APPLICABLE"
    } else if costed_lines == total_lines {
        "COSTED"
    } else if costed_lines > 0 {
        "PARTIAL_COST"
    } else {
        "MISSING_COST"
    };
    let gross_profit = if !tracks_cogs || costed_lines != total_lines {
        0
    } else if prep.is_sales_return {
        -(prep.net_subtotal - total_direct_cost)
    } else {
        prep.net_subtotal - total_direct_cost
    };
    Ok((total_direct_cost, gross_profit, cost_status))
}

fn build_sale_gl_lines(customer_id: &str, prep: &PreparedSaleWrite) -> Vec<JournalLineInput> {
    let mut gl_lines = Vec::new();
    let delta = prep.grand_total - prep.paid_amount_paise;
    let cash_acc = cash_or_bank_account(prep.payment_method.as_deref());
    if prep.tx_type == "sent" {
        if prep.paid_amount_paise > 0 {
            gl_lines.push(JournalLineInput::debit(
                cash_acc,
                Some(customer_id.to_string()),
                prep.paid_amount_paise,
            ));
        }
        if delta > 0 {
            gl_lines.push(JournalLineInput::debit(
                ACC_AR,
                Some(customer_id.to_string()),
                delta,
            ));
        }
        if prep.net_subtotal > 0 {
            gl_lines.push(JournalLineInput::credit(ACC_SALES, None, prep.net_subtotal));
        }
        if prep.transportation_cost_paise > 0 {
            gl_lines.push(JournalLineInput::credit(
                ACC_FREIGHT_RECOVERED,
                None,
                prep.transportation_cost_paise,
            ));
        }
        if prep.cgst_paise > 0 {
            gl_lines.push(JournalLineInput::credit(ACC_OUTPUT_CGST, None, prep.cgst_paise));
        }
        if prep.sgst_paise > 0 {
            gl_lines.push(JournalLineInput::credit(ACC_OUTPUT_SGST, None, prep.sgst_paise));
        }
        if prep.igst_paise > 0 {
            gl_lines.push(JournalLineInput::credit(ACC_OUTPUT_IGST, None, prep.igst_paise));
        }
        let _ = ACC_DIRECT_COST;
    } else if prep.is_sales_return {
        if prep.net_subtotal > 0 {
            gl_lines.push(JournalLineInput::debit(ACC_SALES, None, prep.net_subtotal));
        }
        if prep.transportation_cost_paise > 0 {
            gl_lines.push(JournalLineInput::debit(
                ACC_FREIGHT_RECOVERED,
                None,
                prep.transportation_cost_paise,
            ));
        }
        if prep.cgst_paise > 0 {
            gl_lines.push(JournalLineInput::debit(ACC_OUTPUT_CGST, None, prep.cgst_paise));
        }
        if prep.sgst_paise > 0 {
            gl_lines.push(JournalLineInput::debit(ACC_OUTPUT_SGST, None, prep.sgst_paise));
        }
        if prep.igst_paise > 0 {
            gl_lines.push(JournalLineInput::debit(ACC_OUTPUT_IGST, None, prep.igst_paise));
        }
        if prep.paid_amount_paise > 0 {
            gl_lines.push(JournalLineInput::credit(
                cash_acc,
                Some(customer_id.to_string()),
                prep.paid_amount_paise,
            ));
        }
        if delta > 0 {
            gl_lines.push(JournalLineInput::credit(
                ACC_AR,
                Some(customer_id.to_string()),
                delta,
            ));
        }
    } else {
        gl_lines.push(JournalLineInput::debit(ACC_PRODUCTS_RECEIVED, None, prep.grand_total));
        if prep.paid_amount_paise > 0 {
            gl_lines.push(JournalLineInput::credit(
                cash_acc,
                Some(customer_id.to_string()),
                prep.paid_amount_paise,
            ));
        }
        if delta > 0 {
            gl_lines.push(JournalLineInput::credit(
                ACC_AR,
                Some(customer_id.to_string()),
                delta,
            ));
        }
    }
    gl_lines
}

fn sale_customer_deltas(tx_type: &str, grand_total: i64, paid_amount_paise: i64) -> (i64, i64, i64) {
    let delta = grand_total - paid_amount_paise;
    if tx_type == "sent" {
        (grand_total, paid_amount_paise, delta)
    } else {
        (0, 0, -delta)
    }
}

pub(crate) fn apply_sales_daily_delta_in_tx(
    tx: &Connection,
    tx_date: &str,
    gross_delta: i64,
    returns_delta: i64,
    sales_count_delta: i64,
    returns_count_delta: i64,
    now: &str,
) -> AppResult<()> {
    if gross_delta == 0 && returns_delta == 0 && sales_count_delta == 0 && returns_count_delta == 0 {
        return Ok(());
    }
    let net_delta = gross_delta - returns_delta;
    tx.execute(
        "INSERT INTO sales_daily_summaries (
            summary_date, gross_sales_paise, sales_returns_paise,
            net_sales_paise, sales_count, returns_count, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        ON CONFLICT(summary_date) DO UPDATE SET
            gross_sales_paise = gross_sales_paise + excluded.gross_sales_paise,
            sales_returns_paise = sales_returns_paise + excluded.sales_returns_paise,
            net_sales_paise = net_sales_paise + excluded.net_sales_paise,
            sales_count = MAX(sales_count + excluded.sales_count, 0),
            returns_count = MAX(returns_count + excluded.returns_count, 0),
            updated_at = excluded.updated_at",
        params![
            tx_date,
            gross_delta,
            returns_delta,
            net_delta,
            sales_count_delta,
            returns_count_delta,
            now
        ],
    )?;
    tx.execute(
        "DELETE FROM sales_daily_summaries
         WHERE summary_date = ?1
           AND gross_sales_paise = 0
           AND sales_returns_paise = 0
           AND net_sales_paise = 0
           AND sales_count = 0
           AND returns_count = 0",
        [tx_date],
    )?;
    Ok(())
}

pub fn post_sale(conn: &mut Connection, input: PostSaleInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let res = post_sale_in_tx(&tx, input)?;
    #[cfg(test)]
    crate::crash_recovery_tests::before_commit("sale-before-commit", &tx)?;
    tx.commit()?;
    Ok(res)
}

pub fn post_sale_in_tx(tx: &Connection, input: PostSaleInput) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }

    let prep = prepare_sale_write_in_tx(
        tx,
        &input.customer_id,
        &input.sale_type,
        &input.items,
        input.transportation_cost_paise,
        input.bill_discount_paise,
        input.cgst_paise,
        input.sgst_paise,
        input.igst_paise,
        input.paid_amount_paise,
        input.payment_method.as_deref(),
        input.date.as_deref(),
        &input.receipt_attachment_id,
        false,
    )?;

    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type, amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise, discount_paise,
            cgst_paise, sgst_paise, igst_paise, subtotal_paise,
            payment_method, reference_no, notes, receipt_attachment_id,
            idempotency_key, doc_kind, received_kind, is_reversed, reversal_of_tx_id,
            total_direct_cost_paise, gross_profit_paise, cost_status,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            'SALE',?5,?6,?7,
            ?8,?8,?9,
            ?10,?11,?12,?13,
            ?14,?15,?16,?17,
            ?18,?19,?20,0,NULL,
            0,0,'NOT_APPLICABLE',
            ?21,?21
        )",
        params![
            tx_id,
            input.customer_id,
            prep.tx_date,
            prep.tx_date_epoch_ms,
            prep.tx_type,
            prep.grand_total,
            prep.paid_amount_paise,
            prep.transportation_cost_paise,
            prep.total_discount,
            prep.cgst_paise,
            prep.sgst_paise,
            prep.igst_paise,
            prep.net_subtotal,
            prep.payment_method,
            input.reference_no.trim(),
            input.notes.trim(),
            input.receipt_attachment_id,
            idem_key,
            prep.doc_kind,
            prep.received_kind,
            now
        ],
    )?;

    let (total_direct_cost, gross_profit, cost_status) =
        insert_sale_items_and_compute_cost_in_tx(tx, &tx_id, &prep)?;

    tx.execute(
        "UPDATE transactions
         SET total_direct_cost_paise = ?1, gross_profit_paise = ?2, cost_status = ?3, updated_at = ?4
         WHERE id = ?5",
        params![total_direct_cost, gross_profit, cost_status, now, tx_id],
    )?;

    let (inc_purchase, inc_paid, inc_due) =
        sale_customer_deltas(prep.tx_type, prep.grand_total, prep.paid_amount_paise);
    tx.execute(
        "UPDATE customers
         SET total_purchase_paise = total_purchase_paise + ?1,
             total_paid_paise = total_paid_paise + ?2,
             current_due_paise = current_due_paise + ?3,
             updated_at = ?4
         WHERE id = ?5",
        params![inc_purchase, inc_paid, inc_due, now, input.customer_id],
    )?;

    if prep.tx_type == "sent" {
        apply_sales_daily_delta_in_tx(tx, &prep.tx_date, prep.net_subtotal, 0, 1, 0, &now)?;
    } else if prep.is_sales_return {
        apply_sales_daily_delta_in_tx(tx, &prep.tx_date, 0, prep.net_subtotal, 0, 1, &now)?;
    }

    let gl_lines = build_sale_gl_lines(&input.customer_id, &prep);
    if gl_lines.len() >= 2 {
        post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: prep.tx_date,
                entry_date_epoch_ms: prep.tx_date_epoch_ms,
                source_type: prep.doc_kind.to_string(),
                source_id: Some(tx_id.clone()),
                narration: format!("{} — {}", prep.doc_kind, prep.cust_name),
                is_complete_cost: cost_status == "COSTED" || cost_status == "NOT_APPLICABLE",
                idempotency_key: Some(format!("gl_tx_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    crate::services::ledger::record_entry_activity_in_tx(tx, &tx_id)?;

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: prep.grand_total,
        total_direct_cost_paise: total_direct_cost,
        gross_profit_paise: gross_profit,
    })
}

pub fn update_sale(conn: &mut Connection, input: UpdateSaleInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let res = update_sale_in_tx(&tx, input)?;
    #[cfg(test)]
    crate::crash_recovery_tests::before_commit("edit-before-commit", &tx)?;
    tx.commit()?;
    Ok(res)
}

pub fn update_sale_in_tx(tx: &Connection, input: UpdateSaleInput) -> AppResult<EngineResult> {
    let tx_id = input.tx_id.trim().to_string();
    if tx_id.is_empty() {
        return Err(AppError::Validation("Transaction ID is required".into()));
    }
    if input.expected_revision < 1 {
        return Err(AppError::Validation("Valid transaction revision token is required".into()));
    }

    let old_opt: Option<(
        String, String, i64, String, String, String, Option<String>,
        i64, i64, i64, i64, i64, i64, i64, i64,
        Option<String>, String, String, Option<String>, i64, i64, i64, String, i64,
    )> = tx
        .query_row(
            "SELECT customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
                    doc_kind, received_kind, amount_paise, paid_amount_paise,
                    transportation_cost_paise, discount_paise, cgst_paise, sgst_paise, igst_paise,
                    subtotal_paise, payment_method, reference_no, notes, receipt_attachment_id,
                    is_reversed, total_direct_cost_paise, gross_profit_paise, cost_status, revision
             FROM transactions WHERE id = ?1",
            [&tx_id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                    r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?,
                    r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?,
                    r.get(14)?, r.get(15)?, r.get(16)?, r.get(17)?, r.get(18)?,
                    r.get(19)?, r.get(20)?, r.get(21)?, r.get(22)?, r.get(23)?,
                ))
            },
        )
        .optional()?;

    let Some((
        old_cust_id, old_tx_date, old_tx_epoch_ms, old_cat, old_ttype,
        old_doc_kind, old_received_kind, old_amount, old_paid,
        old_transport, old_discount, old_cgst, old_sgst, old_igst,
        old_subtotal, old_pm, old_ref, old_notes, old_att_id,
        old_is_rev, old_direct_cost, old_gross_profit, old_cost_status, old_revision,
    )) = old_opt else {
        return Err(AppError::NotFound("Transaction not found".into()));
    };

    if old_is_rev != 0 || old_doc_kind == "REVERSAL" {
        return Err(AppError::Conflict("Reversed transactions cannot be edited.".into()));
    }
    if old_cat != "SALE" {
        return Err(AppError::Validation(
            "Only Product Sent / Product Received / Sales Return transactions can be edited here.".into(),
        ));
    }
    if old_revision != input.expected_revision {
        return Err(AppError::Conflict(
            "This transaction was modified since you opened it. Please refresh and try again.".into(),
        ));
    }

    ensure_no_linked_invoice_in_tx(tx, &tx_id)?;
    crate::services::ensure_date_not_in_closed_period(tx, &old_tx_date)?;
    let _ = ensure_customer_unlocked_in_tx(tx, &old_cust_id)?;

    let prep = prepare_sale_write_in_tx(
        tx,
        &input.customer_id,
        &input.sale_type,
        &input.items,
        input.transportation_cost_paise,
        input.bill_discount_paise,
        input.cgst_paise,
        input.sgst_paise,
        input.igst_paise,
        old_paid, // Preserve any legacy inline paid amount safely
        old_pm.as_deref(),
        input.date.as_deref(),
        &input.receipt_attachment_id,
        true,
    )?;

    let now = Utc::now().to_rfc3339();
    let old_items_snapshot = crate::services::ledger::load_transaction_items(tx, &tx_id)?;

    // Reverse old customer summary impact, then apply new customer summary impact
    let (old_pur, old_pd, old_due) = sale_customer_deltas(&old_ttype, old_amount, old_paid);
    let (new_pur, new_pd, new_due) = sale_customer_deltas(prep.tx_type, prep.grand_total, prep.paid_amount_paise);
    if old_cust_id == input.customer_id {
        tx.execute(
            "UPDATE customers
             SET total_purchase_paise = total_purchase_paise + ?1,
                 total_paid_paise = total_paid_paise + ?2,
                 current_due_paise = current_due_paise + ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![new_pur - old_pur, new_pd - old_pd, new_due - old_due, now, input.customer_id],
        )?;
    } else {
        tx.execute(
            "UPDATE customers
             SET total_purchase_paise = total_purchase_paise - ?1,
                 total_paid_paise = total_paid_paise - ?2,
                 current_due_paise = current_due_paise - ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![old_pur, old_pd, old_due, now, old_cust_id],
        )?;
        tx.execute(
            "UPDATE customers
             SET total_purchase_paise = total_purchase_paise + ?1,
                 total_paid_paise = total_paid_paise + ?2,
                 current_due_paise = current_due_paise + ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![new_pur, new_pd, new_due, now, input.customer_id],
        )?;
    }

    // Update Sales Trends summary atomically (-old + new)
    if old_ttype == "sent" {
        apply_sales_daily_delta_in_tx(tx, &old_tx_date, -old_subtotal, 0, -1, 0, &now)?;
    } else if old_ttype == "received" && old_received_kind.as_deref() == Some("SALES_RETURN") {
        apply_sales_daily_delta_in_tx(tx, &old_tx_date, 0, -old_subtotal, 0, -1, &now)?;
    }
    if prep.tx_type == "sent" {
        apply_sales_daily_delta_in_tx(tx, &prep.tx_date, prep.net_subtotal, 0, 1, 0, &now)?;
    } else if prep.is_sales_return {
        apply_sales_daily_delta_in_tx(tx, &prep.tx_date, 0, prep.net_subtotal, 0, 1, &now)?;
    }

    // Replace transaction_items in-place (preserving transaction id and entry_activity_log slot)
    tx.execute("DELETE FROM transaction_items WHERE transaction_id = ?1", [&tx_id])?;
    let (total_direct_cost, gross_profit, cost_status) =
        insert_sale_items_and_compute_cost_in_tx(tx, &tx_id, &prep)?;

    let updated = tx.execute(
        "UPDATE transactions
         SET customer_id = ?1, tx_date = ?2, tx_date_epoch_ms = ?3,
             transaction_type = ?4, amount_paise = ?5, paid_amount_paise = ?6,
             transportation_cost_paise = ?7, outward_freight_paise = ?7, discount_paise = ?8,
             cgst_paise = ?9, sgst_paise = ?10, igst_paise = ?11, subtotal_paise = ?12,
             payment_method = ?13, reference_no = ?14, notes = ?15, receipt_attachment_id = ?16,
             doc_kind = ?17, received_kind = ?18,
             total_direct_cost_paise = ?19, gross_profit_paise = ?20, cost_status = ?21,
             updated_at = ?22, revision = revision + 1
         WHERE id = ?23 AND revision = ?24",
        params![
            input.customer_id,
            prep.tx_date,
            prep.tx_date_epoch_ms,
            prep.tx_type,
            prep.grand_total,
            prep.paid_amount_paise,
            prep.transportation_cost_paise,
            prep.total_discount,
            prep.cgst_paise,
            prep.sgst_paise,
            prep.igst_paise,
            prep.net_subtotal,
            prep.payment_method,
            input.reference_no.trim(),
            input.notes.trim(),
            input.receipt_attachment_id,
            prep.doc_kind,
            prep.received_kind,
            total_direct_cost,
            gross_profit,
            cost_status,
            now,
            tx_id,
            input.expected_revision
        ],
    )?;
    if updated == 0 {
        return Err(AppError::Conflict(
            "This transaction was modified concurrently. Please refresh and try again.".into(),
        ));
    }

    let gl_lines = build_sale_gl_lines(&input.customer_id, &prep);
    let new_gl_input = (gl_lines.len() >= 2).then(|| PostJournalInput {
        entry_date: prep.tx_date.clone(),
        entry_date_epoch_ms: prep.tx_date_epoch_ms,
        source_type: prep.doc_kind.to_string(),
        source_id: Some(tx_id.clone()),
        narration: format!("{} (Edited) — {}", prep.doc_kind, prep.cust_name),
        is_complete_cost: cost_status == "COSTED" || cost_status == "NOT_APPLICABLE",
        idempotency_key: None,
        lines: gl_lines,
    });
    supersede_and_post_journal_for_edit_in_tx(
        tx,
        &old_doc_kind,
        &tx_id,
        &old_tx_date,
        old_tx_epoch_ms,
        new_gl_input,
    )?;

    let audit_details = json!({
        "before": {
            "customerId": old_cust_id,
            "txDate": old_tx_date,
            "docKind": old_doc_kind,
            "receivedKind": old_received_kind,
            "amountPaise": old_amount,
            "paidAmountPaise": old_paid,
            "subtotalPaise": old_subtotal,
            "transportationCostPaise": old_transport,
            "discountPaise": old_discount,
            "cgstPaise": old_cgst,
            "sgstPaise": old_sgst,
            "igstPaise": old_igst,
            "directCostPaise": old_direct_cost,
            "grossProfitPaise": old_gross_profit,
            "costStatus": old_cost_status,
            "referenceNo": old_ref,
            "notes": old_notes,
            "receiptAttachmentId": old_att_id,
            "itemCount": old_items_snapshot.len(),
        },
        "after": {
            "customerId": input.customer_id,
            "txDate": prep.tx_date,
            "docKind": prep.doc_kind,
            "receivedKind": prep.received_kind,
            "amountPaise": prep.grand_total,
            "paidAmountPaise": prep.paid_amount_paise,
            "subtotalPaise": prep.net_subtotal,
            "transportationCostPaise": prep.transportation_cost_paise,
            "discountPaise": prep.total_discount,
            "cgstPaise": prep.cgst_paise,
            "sgstPaise": prep.sgst_paise,
            "igstPaise": prep.igst_paise,
            "directCostPaise": total_direct_cost,
            "grossProfitPaise": gross_profit,
            "costStatus": cost_status,
            "referenceNo": input.reference_no.trim(),
            "notes": input.notes.trim(),
            "receiptAttachmentId": input.receipt_attachment_id,
            "itemCount": prep.cleaned.len(),
        }
    });
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('TX_EDITED', 'transaction', ?1, ?2, ?3)",
        params![tx_id, audit_details.to_string(), now],
    )?;

    Ok(EngineResult {
        tx_id,
        is_new: false,
        total_paise: prep.grand_total,
        total_direct_cost_paise: total_direct_cost,
        gross_profit_paise: gross_profit,
    })
}

pub fn create_adjustment(conn: &mut Connection, input: CreateAdjustmentInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let res = create_adjustment_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn create_adjustment_in_tx(tx: &Connection, input: CreateAdjustmentInput) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }
    if !matches!(input.direction.as_str(), "receivable" | "payable") {
        return Err(AppError::Validation(
            "Adjustment direction must be 'receivable' or 'payable'".into(),
        ));
    }
    if input.amount_paise <= 0 {
        return Err(AppError::Validation("Adjustment amount must be positive".into()));
    }
    let cust_name: Option<String> = tx
        .query_row("SELECT name FROM customers WHERE id = ?1", [&input.customer_id], |r| r.get(0))
        .optional()?;
    let Some(cust_name) = cust_name else {
        return Err(AppError::NotFound("Customer not found".into()));
    };
    validate_attachment_if_present(tx, &input.receipt_attachment_id)?;

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    crate::services::ensure_date_not_in_closed_period(tx, &tx_date)?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let doc_kind = if input.direction == "receivable" {
        "ADJ_RECEIVABLE"
    } else {
        "ADJ_PAYABLE"
    };
    let due_delta = if input.direction == "receivable" {
        input.amount_paise
    } else {
        -input.amount_paise
    };

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type, amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise, discount_paise,
            cgst_paise, sgst_paise, igst_paise, subtotal_paise,
            payment_method, reference_no, notes, receipt_attachment_id,
            idempotency_key, doc_kind, is_reversed, reversal_of_tx_id,
            total_direct_cost_paise, gross_profit_paise, cost_status,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            'ADJUSTMENT','adjustment',?5,0,
            0,0,0,
            0,0,0,0,
            NULL,'',?6,?7,
            ?8,?9,0,NULL,
            0,0,'NOT_APPLICABLE',
            ?10,?10
        )",
        params![
            tx_id,
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.amount_paise,
            input.notes.trim(),
            input.receipt_attachment_id,
            idem_key,
            doc_kind,
            now
        ],
    )?;

    tx.execute(
        "UPDATE customers SET current_due_paise = current_due_paise + ?1, updated_at = ?2 WHERE id = ?3",
        params![due_delta, now, input.customer_id],
    )?;

    let gl_lines = if input.direction == "receivable" {
        vec![
            JournalLineInput::debit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
            JournalLineInput::credit(ACC_ADJ_INCOME, None, input.amount_paise),
        ]
    } else {
        vec![
            JournalLineInput::debit(ACC_ADJ_INCOME, None, input.amount_paise),
            JournalLineInput::credit(ACC_AR, Some(input.customer_id.clone()), input.amount_paise),
        ]
    };
    post_journal_entry_in_tx(
        tx,
        PostJournalInput {
            entry_date: tx_date,
            entry_date_epoch_ms: tx_date_epoch_ms,
            source_type: doc_kind.to_string(),
            source_id: Some(tx_id.clone()),
            narration: format!("Adjustment — {}", cust_name),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_adj_{}", tx_id)),
            lines: gl_lines,
        },
    )?;

    crate::services::ledger::record_entry_activity_in_tx(tx, &tx_id)?;

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: input.amount_paise,
        total_direct_cost_paise: 0,
        gross_profit_paise: 0,
    })
}

pub fn reverse_transaction(conn: &mut Connection, input: ReverseTransactionInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let res = reverse_transaction_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn reverse_transaction_in_tx(tx: &Connection, input: ReverseTransactionInput) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }
    let reason = input.reason.trim();
    if reason.is_empty() {
        return Err(AppError::Validation("Reversal reason is required".into()));
    }

    let orig: Option<(String, String, String, String, String, i64, i64, i64, Option<String>, i64, Option<String>)> = tx
        .query_row(
            "SELECT customer_id, tx_date, category, transaction_type, doc_kind,
                    amount_paise, paid_amount_paise, is_reversed, payment_method,
                    subtotal_paise, received_kind
             FROM transactions WHERE id = ?1",
            [&input.original_tx_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;

    let Some((cust_id, orig_date, cat, ttype, doc_kind, amt, paid, is_rev, pm, orig_subtotal, orig_received_kind)) = orig else {
        return Err(AppError::NotFound("Original transaction not found".into()));
    };
    if is_rev != 0 || doc_kind == "REVERSAL" {
        return Err(AppError::Conflict(
            "Transaction has already been reversed".into(),
        ));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref().or(Some(&orig_date)))?;
    crate::services::ensure_date_not_in_closed_period(tx, &tx_date)?;
    crate::services::ensure_date_not_in_closed_period(tx, &orig_date)?;
    let rev_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    let (rev_cat, rev_type) = match (cat.as_str(), ttype.as_str()) {
        ("SALE", "sent") => ("SALE", "received"),
        ("SALE", "received") => ("SALE", "sent"),
        ("PAYMENT", "received") => ("PAYMENT", "paid"),
        ("PAYMENT", "paid") | ("PAYMENT", "sent") => ("PAYMENT", "received"),
        ("OPENING", _) => ("OPENING", "opening"),
        _ => ("ADJUSTMENT", "adjustment"),
    };

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type, amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise, discount_paise,
            cgst_paise, sgst_paise, igst_paise, subtotal_paise,
            payment_method, reference_no, notes, receipt_attachment_id,
            idempotency_key, doc_kind, is_reversed, reversal_of_tx_id,
            total_direct_cost_paise, gross_profit_paise, cost_status,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            ?5,?6,?7,?8,
            0,0,0,
            0,0,0,0,
            ?9,'',?10,NULL,
            ?11,'REVERSAL',1,?12,
            0,0,'NOT_APPLICABLE',
            ?13,?13
        )",
        params![
            rev_id,
            cust_id,
            tx_date,
            tx_date_epoch_ms,
            rev_cat,
            rev_type,
            amt,
            paid,
            pm,
            format!("Reversal of {}: {}", input.original_tx_id, reason),
            idem_key,
            input.original_tx_id,
            now
        ],
    )?;

    tx.execute(
        "UPDATE transactions SET is_reversed = 1, updated_at = ?1, revision = revision + 1 WHERE id = ?2",
        params![now, input.original_tx_id],
    )?;

    // Undo customer summary deltas
    let delta = amt - paid;
    let (dec_purchase, dec_paid, due_delta) = match (cat.as_str(), ttype.as_str(), doc_kind.as_str()) {
        ("SALE", "sent", _) => (-amt, -paid, -delta),
        ("SALE", "received", _) => (0, 0, delta),
        ("PAYMENT", "received", _) => (0, -amt, amt),
        ("PAYMENT", "paid" | "sent", _) => (0, 0, -amt),
        (_, _, "OPENING_RECEIVABLE") | (_, _, "ADJ_RECEIVABLE") => (0, 0, -amt),
        (_, _, "OPENING_PAYABLE") | (_, _, "ADJ_PAYABLE") => (0, 0, amt),
        _ => (0, 0, 0),
    };
    tx.execute(
        "UPDATE customers
         SET total_purchase_paise = total_purchase_paise + ?1,
             total_paid_paise = total_paid_paise + ?2,
             current_due_paise = current_due_paise + ?3,
             updated_at = ?4
         WHERE id = ?5",
        params![dec_purchase, dec_paid, due_delta, now, cust_id],
    )?;

    if cat == "SALE" && ttype == "sent" {
        apply_sales_daily_delta_in_tx(tx, &orig_date, -orig_subtotal, 0, -1, 0, &now)?;
    } else if cat == "SALE"
        && ttype == "received"
        && orig_received_kind.as_deref() == Some("SALES_RETURN")
    {
        apply_sales_daily_delta_in_tx(tx, &orig_date, 0, -orig_subtotal, 0, -1, &now)?;
    }

    // Reverse linked GL entry
    let source_type = match (cat.as_str(), ttype.as_str(), doc_kind.as_str()) {
        ("SALE", "sent", _) => "SALE",
        ("SALE", "received", _) => "PRODUCT_RECEIVED",
        ("PAYMENT", _, _) => "PAYMENT",
        _ => doc_kind.as_str(),
    };
    reverse_journal_by_source_in_tx(
        tx,
        source_type,
        &input.original_tx_id,
        &tx_date,
        tx_date_epoch_ms,
        reason,
    )?;

    Ok(EngineResult {
        tx_id: rev_id,
        is_new: true,
        total_paise: amt,
        total_direct_cost_paise: 0,
        gross_profit_paise: 0,
    })
}
