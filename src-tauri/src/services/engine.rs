// ============================================================
// src-tauri/src/services/engine.rs
// Unified Business Transaction Engine — AquaSync V1.2
//
// All `*_in_tx` functions execute INSIDE an active `BEGIN IMMEDIATE`
// rusqlite::Transaction, guaranteeing atomic multi-table updates:
//   • Sales: validates customer + stock -> deducts stock -> stores COGS/GP -> updates AR -> records payment method
//   • Purchases: validates supplier -> allocates inward freight into landed cost -> adds stock -> updates Supplier AP
//   • Sales Returns: validates against original sale qty -> restores usable stock at original cost (or records damaged write-off) -> credits AR
//   • Purchase Returns: validates available stock -> deducts stock -> reduces Supplier AP -> zero trading profit
//   • Supplier Payments: records PAYMENT_MADE under PURCHASE/purchase_out -> reduces Supplier AP without touching Customer AR
//   • Reversals: prevents double reversals (`is_reversed = 1`), mirrors entry, restores stock & exact AR/AP
// ============================================================

use crate::error::{AppError, AppResult};
use crate::models::{
    CreatePurchaseInput, CreatePurchaseReturnInput, CreateSalesReturnInput, PaySupplierInput,
    PostSaleV2Input,
};
use crate::services::costing::{
    allocate_proportional_paise, apply_stock_movement_in_tx, replay_item_chronology_in_tx,
    StockMovementInput,
};
use crate::services::{calc_line_amount_paise, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineResult {
    pub tx_id: String,
    pub is_new: bool,
    pub total_paise: i64,
    pub total_cogs_paise: i64,
    pub gross_profit_paise: i64,
}

fn normalize_payment_method(paid: i64, method: &Option<String>) -> AppResult<Option<String>> {
    if paid <= 0 {
        return Ok(None);
    }
    let raw = method.as_deref().unwrap_or("").trim().to_lowercase();
    match raw.as_str() {
        "cash" | "upi" | "bank" => Ok(Some(raw)),
        "" => Err(AppError::Validation(
            "Payment method ('cash', 'upi', or 'bank') is required when paid amount > 0.".into(),
        )),
        other => Err(AppError::Validation(format!(
            "Invalid payment method '{}'. Expected 'cash', 'upi', or 'bank'.",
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
        "SELECT id, amount_paise, total_cogs_paise, gross_profit_paise
         FROM transactions WHERE idempotency_key = ?1",
        params![idem_key],
        |r| {
            Ok(EngineResult {
                tx_id: r.get(0)?,
                is_new: false,
                total_paise: r.get(1)?,
                total_cogs_paise: r.get(2)?,
                gross_profit_paise: r.get(3)?,
            })
        },
    )
    .optional()
    .map_err(AppError::from)
}

fn validate_attachment_if_present(tx: &Connection, att_id: &Option<String>) -> AppResult<()> {
    if let Some(ref id) = att_id {
        let exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM attachments WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(AppError::NotFound("Receipt attachment not found".into()));
        }
    }
    Ok(())
}

fn maybe_replay_backdated(
    tx: &Connection,
    item_id: &str,
    prior_max_epoch_ms: i64,
    tx_epoch_ms: i64,
) -> AppResult<()> {
    if prior_max_epoch_ms > tx_epoch_ms {
        replay_item_chronology_in_tx(tx, item_id)?;
    }
    Ok(())
}

fn prior_max_item_epoch(tx: &Connection, item_id: &str) -> i64 {
    tx.query_row(
        "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
        params![item_id],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. POST SALE
// ═══════════════════════════════════════════════════════════════════════════

pub fn post_sale_in_tx(tx: &Connection, input: PostSaleV2Input) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }

    if !matches!(input.sale_type.as_str(), "sent" | "received") {
        return Err(AppError::Validation(
            "saleType must be 'sent' or 'received'".into(),
        ));
    }
    if input.items.is_empty() || input.items.len() > 100 {
        return Err(AppError::Validation(
            "Between 1 and 100 line items are required".into(),
        ));
    }
    if input.outward_freight_paise < 0 || input.paid_amount_paise < 0 {
        return Err(AppError::Validation(
            "Freight and paid amount cannot be negative".into(),
        ));
    }

    let payment_method = normalize_payment_method(input.paid_amount_paise, &input.payment_method)?;

    // Check customer exists and is not supplier-only
    let party_role: Option<String> = tx
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            params![input.customer_id],
            |r| r.get(0),
        )
        .optional()?;
    match party_role.as_deref() {
        None => return Err(AppError::NotFound("Customer not found".into())),
        Some("SUPPLIER") => {
            return Err(AppError::Validation(
                "Selected party is marked as Supplier only. Mark as Customer or Both to record sales.".into(),
            ));
        }
        _ => {}
    }
    validate_attachment_if_present(tx, &input.receipt_attachment_id)?;

    let doc_kind = match input.doc_kind.as_deref() {
        Some("FREE_SAMPLE") => "FREE_SAMPLE",
        Some("REPAIR_OUT") => "REPAIR_OUT",
        Some("WARRANTY_SWAP") => "WARRANTY_SWAP",
        _ => "SALE",
    };
    let is_non_billable_dispatch =
        matches!(doc_kind, "FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP");
    if is_non_billable_dispatch && input.sale_type != "sent" {
        return Err(AppError::Validation(format!(
            "{} must use saleType 'sent'",
            doc_kind
        )));
    }

    let mut total_discount = 0i64;
    let mut subtotal_after_discount = 0i64;
    let mut cleaned = Vec::with_capacity(input.items.len());

    for it in &input.items {
        let name = it.name.trim().to_string();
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
        let gross_line = calc_line_amount_paise(it.qty_milli, it.price_paise)?;
        if it.discount_paise > gross_line {
            return Err(AppError::Validation(format!(
                "Discount cannot exceed line amount for '{}'",
                name
            )));
        }
        total_discount = total_discount.checked_add(it.discount_paise).ok_or_else(|| AppError::Validation("Discount total overflow".into()))?;
        subtotal_after_discount = subtotal_after_discount
            .checked_add(gross_line - it.discount_paise)
            .ok_or_else(|| AppError::Validation("Sale total overflow".into()))?;
        cleaned.push((it.clone(), name));
    }

    let grand_total = if is_non_billable_dispatch {
        0
    } else {
        subtotal_after_discount
            .checked_add(input.outward_freight_paise)
            .ok_or_else(|| AppError::Validation("Sale grand total overflow".into()))?
    };
    let effective_paid = if is_non_billable_dispatch {
        0
    } else {
        input.paid_amount_paise
    };
    let effective_freight = if is_non_billable_dispatch {
        0
    } else {
        input.outward_freight_paise
    };
    let effective_subtotal = if is_non_billable_dispatch {
        0
    } else {
        subtotal_after_discount
    };
    let effective_discount = if is_non_billable_dispatch {
        0
    } else {
        total_discount
    };
    let payment_method = if is_non_billable_dispatch {
        None
    } else {
        payment_method
    };

    if effective_paid > grand_total {
        return Err(AppError::Validation(format!(
            "Paid amount (₹{:.2}) cannot exceed sale total (₹{:.2}). Record extra advance via Payments.",
            effective_paid as f64 / 100.0,
            grand_total as f64 / 100.0
        )));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise,
            payment_method, notes,
            receipt_attachment_id, idempotency_key,
            doc_kind, cost_status,
            subtotal_paise, discount_paise, total_cogs_paise, gross_profit_paise,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            'SALE',?5,
            ?6,?7,
            ?8,?8,
            ?9,?10,
            ?11,?12,
            ?13,'MISSING_COST',
            ?14,?15,0,0,
            ?16,?16
        )",
        params![
            tx_id,
            input.customer_id,
            tx_date,
            tx_date_epoch_ms,
            input.sale_type,
            grand_total,
            effective_paid,
            effective_freight,
            payment_method,
            input.notes.trim(),
            input.receipt_attachment_id,
            idem_key,
            doc_kind,
            effective_subtotal,
            effective_discount,
            now,
        ],
    )?;

    let mut total_cogs = 0i64;
    let mut linked_lines = 0usize;
    let mut costed_lines = 0usize;
    let mut touched_items: HashSet<(String, i64)> = HashSet::new();

    for (idx, (item, clean_name)) in cleaned.into_iter().enumerate() {
        let mut line_cogs: Option<i64> = None;
        let mut line_unit_cost: Option<i64> = None;

        if let Some(ref iid) = item.item_id {
            linked_lines += 1;
            let prior_max = prior_max_item_epoch(tx, iid);
            let (has_cost_basis, cur_phy, cur_res, allow_neg): (bool, i64, i64, i64) = tx
                .query_row(
                    "SELECT (ii.total_stock_value_paise > 0 OR ii.avg_cost_paise > 0),
                            ii.current_stock_milli,
                            COALESCE(ii.reserved_stock_milli, 0),
                            COALESCE((SELECT allow_negative_stock FROM business_profile WHERE id = 1), 0)
                     FROM inventory_items ii WHERE ii.id = ?1",
                    params![iid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .unwrap_or((false, 0, 0, 0));

            if input.sale_type == "sent" {
                let available = cur_phy - cur_res;
                if allow_neg == 0 && cur_res > 0 && available < item.qty_milli {
                    return Err(AppError::InsufficientStock(format!(
                        "Cannot sell {:.3} of '{}': only {:.3} available ({:.3} reserved for open orders).",
                        item.qty_milli as f64 / 1000.0,
                        clean_name,
                        available.max(0) as f64 / 1000.0,
                        cur_res as f64 / 1000.0
                    )));
                }
                let res = apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: -item.qty_milli,
                        unit_cost_paise: 0,
                        exact_value_paise: None,
                        linked_tx_id: Some(tx_id.clone()),
                        reason: "SALE".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Sale {}", tx_id),
                    },
                )?;
                if has_cost_basis || res.cogs_paise > 0 {
                    costed_lines += 1;
                    line_cogs = Some(res.cogs_paise);
                    let denom = item.qty_milli.max(1);
                    let u_cost = crate::services::i128_to_unit_cost_paise(res.cogs_paise, denom)?;
                    line_unit_cost = Some(u_cost);
                    total_cogs = total_cogs
                        .checked_add(res.cogs_paise)
                        .ok_or_else(|| AppError::Validation("Total COGS overflow".into()))?;
                }
                touched_items.insert((iid.clone(), prior_max));
            } else if input.sale_type == "received" {
                let gross_line = calc_line_amount_paise(item.qty_milli, item.price_paise)?;
                let net_line_cost = (gross_line - item.discount_paise).max(0);
                let denom = item.qty_milli.max(1);
                let u_cost = crate::services::i128_to_unit_cost_paise(net_line_cost, denom)?;
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: item.qty_milli,
                        unit_cost_paise: u_cost,
                        exact_value_paise: Some(net_line_cost),
                        linked_tx_id: Some(tx_id.clone()),
                        reason: "PURCHASE".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Received sale-ledger purchase {}", tx_id),
                    },
                )?;
                line_unit_cost = Some(u_cost);
                touched_items.insert((iid.clone(), prior_max));
            }
        }

        tx.execute(
            "INSERT INTO transaction_items (
                transaction_id, line_order, name, qty_milli, price_paise,
                item_id, hsn_code, discount_paise, unit_cost_paise, cogs_paise
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                tx_id,
                idx as i64,
                clean_name,
                item.qty_milli,
                item.price_paise,
                item.item_id,
                item.hsn_code.trim(),
                item.discount_paise,
                line_unit_cost,
                line_cogs,
            ],
        )?;
    }

    // Trigger chronological replay for any backdated SKU
    for (iid, prior_max) in touched_items {
        maybe_replay_backdated(tx, &iid, prior_max, tx_date_epoch_ms)?;
    }

    // Re-read computed total_cogs after any backdated replay
    let final_cogs: i64 = tx
        .query_row(
            "SELECT COALESCE(SUM(COALESCE(cogs_paise, 0)), 0) FROM transaction_items WHERE transaction_id = ?1",
            params![tx_id],
            |r| r.get(0),
        )
        .unwrap_or(total_cogs);

    let cost_status = if input.sale_type != "sent" {
        "NOT_APPLICABLE"
    } else if costed_lines == cleaned_count_hack(input.items.len()) && linked_lines > 0 {
        "COSTED"
    } else if costed_lines > 0 {
        "PARTIAL_COST"
    } else {
        "MISSING_COST"
    };

    let gross_profit = if !is_non_billable_dispatch && (cost_status == "COSTED" || cost_status == "PARTIAL_COST") {
        effective_subtotal - final_cogs
    } else {
        0
    };

    tx.execute(
        "UPDATE transactions
         SET total_cogs_paise = ?1, gross_profit_paise = ?2, cost_status = ?3, updated_at = ?4
         WHERE id = ?5",
        params![final_cogs, gross_profit, cost_status, Utc::now().to_rfc3339(), tx_id],
    )?;

    // Update customer AR consistently with count_balance_mismatches() (only for billable sales)
    if !is_non_billable_dispatch {
        let delta = grand_total - effective_paid;
        let (inc_purchase, inc_paid, inc_due) = if input.sale_type == "received" {
            (0i64, 0i64, -delta)
        } else {
            (grand_total, effective_paid, delta)
        };
        tx.execute(
            "UPDATE customers
             SET total_purchase_paise = total_purchase_paise + ?1,
                 total_paid_paise     = total_paid_paise + ?2,
                 current_due_paise    = current_due_paise + ?3,
                 updated_at           = ?4
             WHERE id = ?5",
            params![inc_purchase, inc_paid, inc_due, Utc::now().to_rfc3339(), input.customer_id],
        )?;
    }

    // Post balanced Double-Entry GL journal entry
    let cash_acc = crate::services::accounting::cash_or_bank_account(payment_method.as_deref());
    let mut gl_lines = Vec::new();
    let gl_source_type = if is_non_billable_dispatch {
        doc_kind.to_string()
    } else if input.sale_type == "sent" {
        "SALE".to_string()
    } else {
        "PURCHASE".to_string()
    };

    if is_non_billable_dispatch {
        if final_cogs > 0 {
            let dr_acc = if doc_kind == "FREE_SAMPLE" {
                crate::services::accounting::ACC_OPEX_MARKETING
            } else {
                crate::services::accounting::ACC_DAMAGED_LOSS
            };
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(dr_acc, Some(input.customer_id.clone()), final_cogs));
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_INVENTORY, None, final_cogs));
        }
    } else if input.sale_type == "sent" {
        let ar_delta = (grand_total - effective_paid).max(0);
        if effective_paid > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(cash_acc, Some(input.customer_id.clone()), effective_paid));
        }
        if ar_delta > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_AR, Some(input.customer_id.clone()), ar_delta));
        }
        if effective_subtotal > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_SALES, None, effective_subtotal));
        }
        if effective_freight > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_FREIGHT_RECOVERED, None, effective_freight));
        }
        if final_cogs > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_COGS, None, final_cogs));
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_INVENTORY, None, final_cogs));
        }
    } else {
        let ar_delta = (grand_total - effective_paid).max(0);
        if grand_total > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_INVENTORY, None, grand_total));
        }
        if effective_paid > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(cash_acc, Some(input.customer_id.clone()), effective_paid));
        }
        if ar_delta > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_AR, Some(input.customer_id.clone()), ar_delta));
        }
    }
    if gl_lines.len() >= 2 {
        crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: tx_date,
                entry_date_epoch_ms: tx_date_epoch_ms,
                source_type: gl_source_type,
                source_id: Some(tx_id.clone()),
                narration: format!("{} ({})", doc_kind, input.sale_type),
                is_complete_cost: cost_status == "COSTED" || cost_status == "NOT_APPLICABLE",
                idempotency_key: Some(format!("gl_sale_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('SALE_POSTED_V2', 'transactions', ?1, ?2, ?3)",
        params![
            tx_id,
            serde_json::json!({
                "customerId": input.customer_id,
                "grandTotalPaise": grand_total,
                "cogsPaise": final_cogs,
                "grossProfitPaise": gross_profit,
                "costStatus": cost_status,
            }).to_string(),
            Utc::now().to_rfc3339(),
        ],
    )?;

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: grand_total,
        total_cogs_paise: final_cogs,
        gross_profit_paise: gross_profit,
    })
}

#[inline]
fn cleaned_count_hack(n: usize) -> usize {
    n
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. POST PURCHASE (SUPPLIER)
// ═══════════════════════════════════════════════════════════════════════════

pub fn post_purchase_in_tx(
    tx: &Connection,
    input: CreatePurchaseInput,
) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }

    if input.items.is_empty() || input.items.len() > 100 {
        return Err(AppError::Validation(
            "Between 1 and 100 purchase items are required".into(),
        ));
    }
    if input.inward_freight_paise < 0 || input.paid_amount_paise < 0 {
        return Err(AppError::Validation(
            "Freight and paid amount cannot be negative".into(),
        ));
    }
    let payment_method = normalize_payment_method(input.paid_amount_paise, &input.payment_method)?;

    let role: Option<String> = tx
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            params![input.supplier_id],
            |r| r.get(0),
        )
        .optional()?;
    match role.as_deref() {
        None => return Err(AppError::NotFound("Supplier not found".into())),
        Some("CUSTOMER") => {
            return Err(AppError::Validation(
                "Selected party is marked as CUSTOMER only. Change party role to SUPPLIER or BOTH first.".into(),
            ));
        }
        _ => {}
    }
    validate_attachment_if_present(tx, &input.receipt_attachment_id)?;

    let mut line_values = Vec::with_capacity(input.items.len());
    let mut subtotal_paise = 0i64;
    let mut total_discount = 0i64;

    for it in &input.items {
        if it.qty_milli <= 0 || it.unit_cost_paise < 0 || it.discount_paise < 0 {
            return Err(AppError::Validation(
                "Purchase quantity must be positive and unit cost/discount non-negative".into(),
            ));
        }
        let gross = calc_line_amount_paise(it.qty_milli, it.unit_cost_paise)?;
        if it.discount_paise > gross {
            return Err(AppError::Validation(format!(
                "Discount cannot exceed item cost for '{}'",
                it.name
            )));
        }
        let net = gross - it.discount_paise;
        total_discount = total_discount.checked_add(it.discount_paise).ok_or_else(|| AppError::Validation("Discount total overflow".into()))?;
        subtotal_paise = subtotal_paise
            .checked_add(net)
            .ok_or_else(|| AppError::Validation("Purchase total overflow".into()))?;
        line_values.push(net);
    }

    let grand_total = subtotal_paise
        .checked_add(input.inward_freight_paise)
        .ok_or_else(|| AppError::Validation("Purchase grand total overflow".into()))?;

    if input.paid_amount_paise > grand_total {
        return Err(AppError::Validation(format!(
            "Paid amount (₹{:.2}) cannot exceed purchase total (₹{:.2}).",
            input.paid_amount_paise as f64 / 100.0,
            grand_total as f64 / 100.0
        )));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise,
            transportation_cost_paise, inward_freight_paise,
            payment_method, notes,
            receipt_attachment_id, idempotency_key,
            doc_kind, cost_status,
            subtotal_paise, discount_paise, total_cogs_paise, gross_profit_paise,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            'PURCHASE','purchase_in',
            ?5,?6,
            ?7,?7,
            ?8,?9,
            ?10,?11,
            'PURCHASE','COSTED',
            ?12,?13,0,0,
            ?14,?14
        )",
        params![
            tx_id,
            input.supplier_id,
            tx_date,
            tx_date_epoch_ms,
            grand_total,
            input.paid_amount_paise,
            input.inward_freight_paise,
            payment_method,
            input.notes.trim(),
            input.receipt_attachment_id,
            idem_key,
            subtotal_paise,
            total_discount,
            now,
        ],
    )?;

    // Allocate inward freight proportionally (last line takes remainder so total matches exactly)
    let mut remaining_freight = input.inward_freight_paise;
    let last_idx = input.items.len() - 1;
    let mut touched_items: HashSet<(String, i64)> = HashSet::new();
    let mut total_deficit_cogs: i64 = 0;

    for (idx, (item, line_net)) in input.items.iter().zip(line_values.iter()).enumerate() {
        let alloc_freight = if idx == last_idx {
            remaining_freight
        } else {
            let f = allocate_proportional_paise(input.inward_freight_paise, *line_net, subtotal_paise)
                .min(remaining_freight);
            remaining_freight -= f;
            f
        };
        let landed_total = line_net
            .checked_add(alloc_freight)
            .ok_or_else(|| AppError::Validation("Landed purchase line total overflow".into()))?;
        let landed_unit_cost = crate::services::i128_to_unit_cost_paise(landed_total, item.qty_milli)?;

        let prior_max = prior_max_item_epoch(tx, &item.item_id);
        let mv_res = apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: item.item_id.clone(),
                qty_milli_delta: item.qty_milli,
                unit_cost_paise: landed_unit_cost,
                exact_value_paise: Some(landed_total),
                linked_tx_id: Some(tx_id.clone()),
                reason: "PURCHASE".to_string(),
                movement_date: tx_date.clone(),
                movement_date_epoch_ms: tx_date_epoch_ms,
                notes: format!("Purchase {}", tx_id),
            },
        )?;
        total_deficit_cogs = total_deficit_cogs
            .checked_add(mv_res.deficit_settled_paise)
            .ok_or_else(|| AppError::Validation("Deficit COGS total overflow".into()))?;
        touched_items.insert((item.item_id.clone(), prior_max));

        tx.execute(
            "INSERT INTO transaction_items (
                transaction_id, line_order, name, qty_milli, price_paise,
                item_id, hsn_code, discount_paise, unit_cost_paise
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                tx_id,
                idx as i64,
                item.name.trim(),
                item.qty_milli,
                item.unit_cost_paise,
                item.item_id,
                item.hsn_code.trim(),
                item.discount_paise,
                landed_unit_cost,
            ],
        )?;
    }

    for (iid, prior_max) in touched_items {
        maybe_replay_backdated(tx, &iid, prior_max, tx_date_epoch_ms)?;
    }

    let ap_delta = grand_total - input.paid_amount_paise;
    tx.execute(
        "UPDATE customers
         SET supplier_total_purchase_paise = supplier_total_purchase_paise + ?1,
             supplier_total_paid_paise     = supplier_total_paid_paise + ?2,
             supplier_payable_paise        = supplier_payable_paise + ?3,
             updated_at                    = ?4
         WHERE id = ?5",
        params![
            grand_total,
            input.paid_amount_paise,
            ap_delta,
            Utc::now().to_rfc3339(),
            input.supplier_id
        ],
    )?;

    // Post balanced Double-Entry GL journal entry
    let cash_acc = crate::services::accounting::cash_or_bank_account(payment_method.as_deref());
    let net_inv_debit = grand_total
        .checked_sub(total_deficit_cogs)
        .ok_or_else(|| AppError::Validation("Inventory debit underflow on deficit settlement".into()))?;
    let mut gl_lines = Vec::new();
    if net_inv_debit > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_INVENTORY,
            None,
            net_inv_debit,
        ));
    }
    if total_deficit_cogs > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_COGS,
            None,
            total_deficit_cogs,
        ));
    }
    if input.paid_amount_paise > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::credit(
            cash_acc,
            Some(input.supplier_id.clone()),
            input.paid_amount_paise,
        ));
    }
    if ap_delta > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::credit(
            crate::services::accounting::ACC_AP,
            Some(input.supplier_id.clone()),
            ap_delta,
        ));
    }
    if grand_total > 0 && gl_lines.len() >= 2 {
        crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: tx_date,
                entry_date_epoch_ms: tx_date_epoch_ms,
                source_type: "PURCHASE".into(),
                source_id: Some(tx_id.clone()),
                narration: format!("Supplier purchase ({})", tx_id),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_pur_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('PURCHASE_POSTED', 'transactions', ?1, ?2, ?3)",
        params![
            tx_id,
            serde_json::json!({
                "supplierId": input.supplier_id,
                "grandTotalPaise": grand_total,
                "inwardFreightPaise": input.inward_freight_paise,
            }).to_string(),
            Utc::now().to_rfc3339(),
        ],
    )?;

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: grand_total,
        total_cogs_paise: 0,
        gross_profit_paise: 0,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. POST SUPPLIER PAYMENT (REDUCES SUPPLIER AP WITHOUT TOUCHING CUSTOMER AR)
// ═══════════════════════════════════════════════════════════════════════════

pub fn post_supplier_payment_in_tx(
    tx: &Connection,
    input: PaySupplierInput,
) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }
    if input.amount_paise <= 0 {
        return Err(AppError::Validation(
            "Supplier payment amount must be positive".into(),
        ));
    }
    let method = normalize_payment_method(input.amount_paise, &Some(input.payment_method.clone()))?;

    let role: Option<String> = tx
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            params![input.supplier_id],
            |r| r.get(0),
        )
        .optional()?;
    match role.as_deref() {
        None => return Err(AppError::NotFound("Supplier not found".into())),
        Some("CUSTOMER") => {
            return Err(AppError::Validation(
                "Selected party is not marked as a Supplier".into(),
            ));
        }
        _ => {}
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    // Recorded under category='PURCHASE', transaction_type='purchase_out', doc_kind='PAYMENT_MADE'
    // so customer AR queries (SALE/PAYMENT) never collide with Supplier AP!
    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise,
            payment_method, notes, receipt_attachment_id, idempotency_key,
            doc_kind, cost_status, created_at, updated_at
        ) VALUES (?1,?2,?3,?4,'PURCHASE','purchase_out',?5,?5,?6,?7,?8,?9,'PAYMENT_MADE','NOT_APPLICABLE',?10,?10)",
        params![
            tx_id,
            input.supplier_id,
            tx_date,
            tx_date_epoch_ms,
            input.amount_paise,
            method,
            input.notes.as_deref().unwrap_or("").trim(),
            input.receipt_attachment_id,
            idem_key,
            now,
        ],
    )?;

    tx.execute(
        "UPDATE customers
         SET supplier_total_paid_paise = supplier_total_paid_paise + ?1,
             supplier_payable_paise    = supplier_payable_paise - ?1,
             updated_at                = ?2
         WHERE id = ?3",
        params![input.amount_paise, now, input.supplier_id],
    )?;

    let cash_acc = crate::services::accounting::cash_or_bank_account(method.as_deref());
    crate::services::accounting::post_journal_entry_in_tx(
        tx,
        crate::services::accounting::PostJournalInput {
            entry_date: tx_date,
            entry_date_epoch_ms: tx_date_epoch_ms,
            source_type: "PURCHASE".into(),
            source_id: Some(tx_id.clone()),
            narration: "Supplier payment".into(),
            is_complete_cost: true,
            idempotency_key: Some(format!("gl_sup_pay_{}", tx_id)),
            lines: vec![
                crate::services::accounting::JournalLineInput::debit(
                    crate::services::accounting::ACC_AP,
                    Some(input.supplier_id.clone()),
                    input.amount_paise,
                ),
                crate::services::accounting::JournalLineInput::credit(
                    cash_acc,
                    Some(input.supplier_id.clone()),
                    input.amount_paise,
                ),
            ],
        },
    )?;

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: input.amount_paise,
        total_cogs_paise: 0,
        gross_profit_paise: 0,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. POST SALES RETURN (USABLE OR DAMAGED)
// ═══════════════════════════════════════════════════════════════════════════

pub fn post_sales_return_in_tx(
    tx: &Connection,
    input: CreateSalesReturnInput,
) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }
    if input.return_items.is_empty() {
        return Err(AppError::Validation(
            "At least one return item is required".into(),
        ));
    }

    let orig_row: Option<(String, String, String, i64, String)> = tx
        .query_row(
            "SELECT customer_id, category, transaction_type, is_reversed, doc_kind FROM transactions WHERE id = ?1",
            params![input.original_tx_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((orig_customer_id, orig_cat, orig_tx_type, orig_is_reversed, orig_doc_kind)) = orig_row else {
        return Err(AppError::NotFound("Original sale transaction not found".into()));
    };
    if orig_cat != "SALE" || orig_tx_type != "sent" {
        return Err(AppError::Validation(
            "Sales returns can only reference an outgoing SALE transaction".into(),
        ));
    }
    if matches!(orig_doc_kind.as_str(), "FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP") {
        return Err(AppError::Validation(
            "Non-billable dispatches cannot be returned with credit value.".into(),
        ));
    }
    if orig_is_reversed == 1 {
        return Err(AppError::Conflict(
            "Cannot return items against an already reversed sale".into(),
        ));
    }

    let mut source_ids = HashSet::new();
    let mut source_lines = Vec::with_capacity(input.return_items.len());
    let mut return_total = 0i64;
    for line in &input.return_items {
        let ret_item = &line.item;
        if ret_item.qty_milli <= 0 || ret_item.price_paise < 0 || ret_item.discount_paise < 0 {
            return Err(AppError::Validation(
                "Return quantity must be positive and price/discount non-negative".into(),
            ));
        }
        // Look up matched original line (including item_id when client omitted item_id)
        let orig_item_row: Option<(i64, i64, i64, i64, i64, Option<String>, i64)> = if let Some(source_id) = line.source_line_id {
            tx.query_row(
                "SELECT id, qty_milli, returned_qty_milli, price_paise, discount_paise, item_id,
                        COALESCE(cogs_paise, 0) FROM transaction_items
                 WHERE transaction_id = ?1 AND id = ?2 AND returned_qty_milli < qty_milli
                   AND (?3 IS NULL OR item_id = ?3)",
                params![input.original_tx_id, source_id, ret_item.item_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?
        } else if let Some(ref iid) = ret_item.item_id {
            tx.query_row(
                "SELECT id, qty_milli, returned_qty_milli, price_paise, discount_paise, item_id,
                        COALESCE(cogs_paise, 0) FROM transaction_items
                 WHERE transaction_id = ?1 AND item_id = ?2 AND returned_qty_milli < qty_milli
                 ORDER BY line_order ASC, rowid ASC LIMIT 1",
                params![input.original_tx_id, iid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?
        } else {
            tx.query_row(
                "SELECT id, qty_milli, returned_qty_milli, price_paise, discount_paise, item_id,
                        COALESCE(cogs_paise, 0) FROM transaction_items
                 WHERE transaction_id = ?1 AND LOWER(name) = LOWER(?2) AND returned_qty_milli < qty_milli
                 ORDER BY line_order ASC, rowid ASC LIMIT 1",
                params![input.original_tx_id, ret_item.name.trim()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?
        };

        let Some((source_id, orig_qty, already_returned, orig_price, orig_discount, item_id, orig_cogs)) = orig_item_row else {
            return Err(AppError::Validation(format!(
                "Item '{}' was not found or has no returnable quantity left on original sale {}",
                ret_item.name, input.original_tx_id
            )));
        };
        if !source_ids.insert(source_id) {
            return Err(AppError::Validation(format!(
                "Duplicate return line for '{}'. Combine quantities onto one line.",
                ret_item.name
            )));
        }
        let returnable = orig_qty - already_returned;
        if ret_item.qty_milli > returnable {
            return Err(AppError::Validation(format!(
                "Return qty ({:.3}) exceeds remaining returnable qty ({:.3}) for '{}'",
                ret_item.qty_milli as f64 / 1000.0,
                returnable as f64 / 1000.0,
                ret_item.name
            )));
        }

        let gross_ret = calc_line_amount_paise(ret_item.qty_milli, ret_item.price_paise)?;
        if ret_item.discount_paise > gross_ret {
            return Err(AppError::Validation(format!(
                "Return discount cannot exceed line amount for '{}'",
                ret_item.name
            )));
        }
        let line = gross_ret - ret_item.discount_paise;
        let orig_gross = calc_line_amount_paise(orig_qty, orig_price).unwrap_or(i64::MAX);
        let orig_net = (orig_gross - orig_discount).max(0);
        let max_allowed_line = allocate_proportional_paise(orig_net, ret_item.qty_milli, orig_qty.max(1));
        if line > max_allowed_line.checked_add(1).ok_or_else(|| AppError::Validation("Max return amount overflow".into()))? {
            return Err(AppError::Validation(format!(
                "Return value for '{}' exceeds original net billed price.",
                ret_item.name
            )));
        }
        return_total = return_total
            .checked_add(line)
            .ok_or_else(|| AppError::Validation("Sales return total overflow".into()))?;
        source_lines.push((source_id, item_id, orig_cogs, orig_qty));
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let doc_kind = if input.is_damaged {
        "SALES_RETURN_DAMAGED"
    } else {
        "SALES_RETURN"
    };

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise,
            idempotency_key, notes,
            doc_kind, linked_sale_tx_id, cost_status, subtotal_paise,
            created_at, updated_at
        ) VALUES (?1,?2,?3,?4,'SALES_RETURN','return_in',?5,0,?6,?7,?8,?9,'COSTED',?5,?10,?10)",
        params![
            tx_id,
            orig_customer_id,
            tx_date,
            tx_date_epoch_ms,
            return_total,
            idem_key,
            input.notes.trim(),
            doc_kind,
            input.original_tx_id,
            now,
        ],
    )?;

    let mut total_cogs_restored = 0i64;
    let mut total_damaged_cost = 0i64;
    let mut touched_items: HashSet<(String, i64)> = HashSet::new();

    for (idx, (line, (source_id, resolved_iid, orig_cogs, orig_qty))) in
        input.return_items.iter().zip(source_lines).enumerate()
    {
        let item = &line.item;
        let mut item_cogs = 0i64;
        let mut orig_unit_cost = 0i64;

        if let Some(ref iid) = resolved_iid {
            orig_unit_cost = crate::services::i128_to_unit_cost_paise(orig_cogs, orig_qty)?;
            item_cogs = if orig_qty > 0 {
                allocate_proportional_paise(orig_cogs, item.qty_milli, orig_qty)
            } else {
                0
            };

            if !input.is_damaged {
                let prior_max = prior_max_item_epoch(tx, iid);
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: item.qty_milli,
                        unit_cost_paise: orig_unit_cost,
                        exact_value_paise: Some(item_cogs),
                        linked_tx_id: Some(tx_id.clone()),
                        reason: "SALES_RETURN".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Sales Return from {}", input.original_tx_id),
                    },
                )?;
                touched_items.insert((iid.clone(), prior_max));
                total_cogs_restored = total_cogs_restored
                .checked_add(item_cogs)
                .ok_or_else(|| AppError::Validation("Total COGS restored overflow".into()))?;
            } else {
                total_damaged_cost = total_damaged_cost
                    .checked_add(item_cogs)
                    .ok_or_else(|| AppError::Validation("Total damaged return cost overflow".into()))?;
            }
        }
        tx.execute(
            "UPDATE transaction_items SET returned_qty_milli = returned_qty_milli + ?1 WHERE id = ?2",
            params![item.qty_milli, source_id],
        )?;

        tx.execute(
            "INSERT INTO transaction_items (
                transaction_id, line_order, name, qty_milli, price_paise,
                item_id, hsn_code, discount_paise, unit_cost_paise, cogs_paise, return_source_item_id
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                tx_id,
                idx as i64,
                item.name.trim(),
                item.qty_milli,
                item.price_paise,
                resolved_iid,
                item.hsn_code.trim(),
                item.discount_paise,
                orig_unit_cost,
                if input.is_damaged { 0 } else { item_cogs },
                source_id,
            ],
        )?;
    }

    for (iid, prior_max) in touched_items {
        maybe_replay_backdated(tx, &iid, prior_max, tx_date_epoch_ms)?;
    }

    // Net GP impact: negative GP when usable stock restored (return_total - restored_cogs);
    // for damaged return, stock is NOT restored so total_cogs_paise = 0 (Analytics won't subtract it).
    let gp_delta = if input.is_damaged {
        -return_total
    } else {
        -(return_total - total_cogs_restored)
    };

    tx.execute(
        "UPDATE transactions
         SET total_cogs_paise = ?1, gross_profit_paise = ?2, updated_at = ?3
         WHERE id = ?4",
        params![total_cogs_restored, gp_delta, Utc::now().to_rfc3339(), tx_id],
    )?;

    // Reduce customer AR
    tx.execute(
        "UPDATE customers
         SET current_due_paise = current_due_paise - ?1, updated_at = ?2
         WHERE id = ?3",
        params![return_total, Utc::now().to_rfc3339(), orig_customer_id],
    )?;

    // Post balanced Double-Entry GL journal entry (even when return_total == 0 if inventory/damaged loss changed)
    let mut gl_lines = Vec::new();
    if return_total > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_SALES_RETURNS,
            None,
            return_total,
        ));
        gl_lines.push(crate::services::accounting::JournalLineInput::credit(
            crate::services::accounting::ACC_AR,
            Some(orig_customer_id),
            return_total,
        ));
    }
    if !input.is_damaged && total_cogs_restored > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_INVENTORY,
            None,
            total_cogs_restored,
        ));
        gl_lines.push(crate::services::accounting::JournalLineInput::credit(
            crate::services::accounting::ACC_COGS,
            None,
            total_cogs_restored,
        ));
    } else if input.is_damaged && total_damaged_cost > 0 {
        gl_lines.push(crate::services::accounting::JournalLineInput::debit(
            crate::services::accounting::ACC_DAMAGED_LOSS,
            None,
            total_damaged_cost,
        ));
        gl_lines.push(crate::services::accounting::JournalLineInput::credit(
            crate::services::accounting::ACC_COGS,
            None,
            total_damaged_cost,
        ));
    }
    if !gl_lines.is_empty() {
        crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: tx_date,
                entry_date_epoch_ms: tx_date_epoch_ms,
                source_type: "SALES_RETURN".into(),
                source_id: Some(tx_id.clone()),
                narration: format!("Sales Return ({})", doc_kind),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_sret_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: return_total,
        total_cogs_paise: total_cogs_restored,
        gross_profit_paise: gp_delta,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// 5. POST PURCHASE RETURN (TO SUPPLIER)
// ═══════════════════════════════════════════════════════════════════════════

pub fn post_purchase_return_in_tx(
    tx: &Connection,
    input: CreatePurchaseReturnInput,
) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(&input.idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }
    if input.items.is_empty() {
        return Err(AppError::Validation(
            "At least one return item is required".into(),
        ));
    }

    let role: Option<String> = tx
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            params![input.supplier_id],
            |r| r.get(0),
        )
        .optional()?;
    match role.as_deref() {
        None => return Err(AppError::NotFound("Supplier not found".into())),
        Some("CUSTOMER") => {
            return Err(AppError::Validation("Selected party is not a Supplier".into()));
        }
        _ => {}
    }

    let mut return_total = 0i64;
    for it in &input.items {
        if it.qty_milli <= 0 || it.unit_cost_paise < 0 || it.discount_paise < 0 {
            return Err(AppError::Validation(
                "Positive qty and non-negative unit cost/discount required".into(),
            ));
        }
        let gross = calc_line_amount_paise(it.qty_milli, it.unit_cost_paise)?;
        if it.discount_paise > gross {
            return Err(AppError::Validation(format!(
                "Discount cannot exceed return amount for '{}'",
                it.name
            )));
        }
        return_total = return_total
            .checked_add(
                gross
                    .checked_sub(it.discount_paise)
                    .ok_or_else(|| AppError::Validation("Return line net overflow".into()))?,
            )
            .ok_or_else(|| AppError::Validation("Purchase return total overflow".into()))?;
    }

    let (tx_date, tx_date_epoch_ms) = parse_tx_date(input.date.as_deref())?;
    let tx_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise,
            idempotency_key, notes,
            doc_kind, linked_sale_tx_id, cost_status,
            subtotal_paise, total_cogs_paise, gross_profit_paise,
            created_at, updated_at
        ) VALUES (?1,?2,?3,?4,'PURCHASE_RETURN','return_out',?5,0,?6,?7,'PURCHASE_RETURN',?8,'COSTED',?5,0,0,?9,?9)",
        params![
            tx_id,
            input.supplier_id,
            tx_date,
            tx_date_epoch_ms,
            return_total,
            idem_key,
            input.notes.trim(),
            input.original_purchase_tx_id,
            now,
        ],
    )?;

    let mut inv_val_removed = 0i64;
    let mut touched_items: HashSet<(String, i64)> = HashSet::new();
    for (idx, it) in input.items.iter().enumerate() {
        let prior_max = prior_max_item_epoch(tx, &it.item_id);
        let res = apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: it.item_id.clone(),
                qty_milli_delta: -it.qty_milli,
                unit_cost_paise: 0,
                exact_value_paise: None,
                linked_tx_id: Some(tx_id.clone()),
                reason: "PURCHASE_RETURN".to_string(),
                movement_date: tx_date.clone(),
                movement_date_epoch_ms: tx_date_epoch_ms,
                notes: format!("Purchase Return {}", tx_id),
            },
        )?;
        inv_val_removed = inv_val_removed
            .checked_add(res.cogs_paise)
            .ok_or_else(|| AppError::Validation("Inventory value removed overflow".into()))?;
        touched_items.insert((it.item_id.clone(), prior_max));

        tx.execute(
            "INSERT INTO transaction_items (
                transaction_id, line_order, name, qty_milli, price_paise,
                item_id, hsn_code, discount_paise, unit_cost_paise, cogs_paise
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                tx_id,
                idx as i64,
                it.name.trim(),
                it.qty_milli,
                it.unit_cost_paise,
                it.item_id,
                it.hsn_code.trim(),
                it.discount_paise,
                it.unit_cost_paise,
                res.cogs_paise,
            ],
        )?;
    }

    for (iid, prior_max) in touched_items {
        maybe_replay_backdated(tx, &iid, prior_max, tx_date_epoch_ms)?;
    }

    let final_inv_val: i64 = tx
        .query_row(
            "SELECT COALESCE(SUM(COALESCE(cogs_paise, 0)), 0) FROM transaction_items WHERE transaction_id = ?1",
            params![tx_id],
            |r| r.get(0),
        )
        .unwrap_or(inv_val_removed);

    tx.execute(
        "UPDATE transactions SET total_cogs_paise = ?1, updated_at = ?2 WHERE id = ?3",
        params![final_inv_val, Utc::now().to_rfc3339(), tx_id],
    )?;

    tx.execute(
        "UPDATE customers
         SET supplier_payable_paise = supplier_payable_paise - ?1, updated_at = ?2
         WHERE id = ?3",
        params![return_total, Utc::now().to_rfc3339(), input.supplier_id],
    )?;

    // Post balanced Double-Entry GL journal entry with any MWA/return variance booked to INV_ADJ
    if return_total > 0 || final_inv_val > 0 {
        let inv_credit = final_inv_val.max(0);
        let mut gl_lines = Vec::new();
        if return_total > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(
                crate::services::accounting::ACC_AP,
                Some(input.supplier_id.clone()),
                return_total,
            ));
        }
        if inv_credit > 0 {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                crate::services::accounting::ACC_INVENTORY,
                None,
                inv_credit,
            ));
        }
        if return_total > inv_credit {
            gl_lines.push(crate::services::accounting::JournalLineInput::credit(
                crate::services::accounting::ACC_INV_ADJ,
                None,
                return_total - inv_credit,
            ));
        } else if inv_credit > return_total {
            gl_lines.push(crate::services::accounting::JournalLineInput::debit(
                crate::services::accounting::ACC_INV_ADJ,
                None,
                inv_credit - return_total,
            ));
        }
        crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: tx_date,
                entry_date_epoch_ms: tx_date_epoch_ms,
                source_type: "PURCHASE_RETURN".into(),
                source_id: Some(tx_id.clone()),
                narration: format!("Purchase Return ({})", tx_id),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_pret_{}", tx_id)),
                lines: gl_lines,
            },
        )?;
    }

    Ok(EngineResult {
        tx_id,
        is_new: true,
        total_paise: return_total,
        total_cogs_paise: final_inv_val,
        gross_profit_paise: 0,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// 6. REVERSE TRANSACTION (REPLACES COMPENSATING REVERSAL BUGS)
// ═══════════════════════════════════════════════════════════════════════════

pub fn reverse_transaction_in_tx(
    tx: &Connection,
    original_tx_id: &str,
    reason: &str,
    date: Option<String>,
    idempotency_key: &str,
) -> AppResult<EngineResult> {
    let idem_key = validate_idempotency(idempotency_key)?;
    if let Some(existing) = check_existing_idempotency(tx, &idem_key)? {
        return Ok(existing);
    }

    let row: Option<(String, String, String, i64, i64, i64, i64, String, String, Option<String>, Option<String>, Option<String>)> = tx
        .query_row(
            "SELECT customer_id, category, transaction_type, amount_paise,
                    paid_amount_paise, transportation_cost_paise, is_reversed, tx_date, doc_kind,
                    payment_method, linked_sale_tx_id, source_order_id
             FROM transactions WHERE id = ?1",
            params![original_tx_id],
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
                    r.get(11)?,
                ))
            },
        )
        .optional()?;

    let Some((
        customer_id,
        category,
        tx_type,
        amount,
        paid,
        transport,
        is_reversed,
        orig_date,
        orig_doc_kind,
        orig_payment_method,
        orig_linked_sale_tx_id,
        orig_source_order_id,
    )) = row
    else {
        return Err(AppError::NotFound("Original transaction not found".into()));
    };

    if category == "SALE" && orig_source_order_id.is_some() {
        return Err(AppError::Conflict(
            "Sales created by an Order dispatch cannot be reversed directly to prevent order state corruption; cancel or settle the Order instead.".into(),
        ));
    }

    if is_reversed == 1 || orig_doc_kind == "REVERSAL" {
        return Err(AppError::Conflict(
            "This transaction has already been reversed (duplicate reversal blocked).".into(),
        ));
    }
    let existing_rev: i64 = tx.query_row(
        "SELECT COUNT(*) FROM transactions WHERE reversal_of_tx_id = ?1",
        params![original_tx_id],
        |r| r.get(0),
    )?;
    if existing_rev > 0 {
        return Err(AppError::Conflict(
            "A reversal for this transaction already exists.".into(),
        ));
    }

    if category == "SALE" {
        let active_returns: i64 = tx.query_row(
            "SELECT COUNT(*) FROM transactions WHERE linked_sale_tx_id = ?1 AND is_reversed = 0",
            params![original_tx_id],
            |r| r.get(0),
        )?;
        if active_returns > 0 {
            return Err(AppError::Conflict(
                "Reverse the linked Sales Return(s) before reversing this Sale.".into(),
            ));
        }
        let linked_inv: Option<String> = tx
            .query_row(
                "SELECT invoice_number FROM invoices WHERE sale_transaction_id = ?1 LIMIT 1",
                params![original_tx_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(inv_no) = linked_inv {
            return Err(AppError::Conflict(format!(
                "Sale is linked to GST Invoice {} — create a Sales Return instead of reversing directly.",
                inv_no
            )));
        }
    }

    let effective_date = date.unwrap_or(orig_date);
    let (tx_date, tx_date_epoch_ms) = parse_tx_date(Some(&effective_date))?;
    let rev_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    let (rev_category, rev_type) = match (category.as_str(), tx_type.as_str()) {
        ("SALE", "sent") => ("SALE", "received"),
        ("SALE", "received") => ("SALE", "sent"),
        ("PAYMENT", "received") => ("PAYMENT", "paid"),
        ("PAYMENT", "paid") | ("PAYMENT", "sent") => ("PAYMENT", "received"),
        ("PURCHASE", "purchase_in") => ("PURCHASE", "purchase_out"),
        ("PURCHASE", "purchase_out") => ("PURCHASE", "purchase_in"),
        ("SALES_RETURN", "return_in") => ("SALES_RETURN", "return_out"),
        ("PURCHASE_RETURN", "return_out") => ("PURCHASE_RETURN", "return_in"),
        _ => ("SALE", "received"),
    };

    tx.execute(
        "INSERT INTO transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type,
            amount_paise, paid_amount_paise, transportation_cost_paise,
            payment_method, notes, idempotency_key,
            doc_kind, reversal_of_tx_id, is_reversed, cost_status,
            subtotal_paise, total_cogs_paise, gross_profit_paise,
            created_at, updated_at
        ) VALUES (
            ?1,?2,?3,?4,
            ?5,?6,
            ?7,?8,?9,
            ?10,?11,?12,
            'REVERSAL',?13,1,'NOT_APPLICABLE',
            ?7,0,0,
            ?14,?14
        )",
        params![
            rev_id,
            customer_id,
            tx_date,
            tx_date_epoch_ms,
            rev_category,
            rev_type,
            amount,
            paid,
            transport,
            orig_payment_method,
            format!("Reversal of {}: {}", original_tx_id, reason.trim()),
            idem_key,
            original_tx_id,
            now,
        ],
    )?;

    // Mark original transaction reversed so analytics excludes both rows
    tx.execute(
        "UPDATE transactions SET is_reversed = 1, updated_at = ?1 WHERE id = ?2",
        params![now, original_tx_id],
    )?;

    // Restore or deduct linked inventory items if original moved stock
    let mut item_stmt = tx.prepare(
        "SELECT name, qty_milli, price_paise, item_id, unit_cost_paise, cogs_paise, return_source_item_id
         FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC",
    )?;
    let orig_items = item_stmt
        .query_map(params![original_tx_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(item_stmt);

    let mut touched_items: HashSet<(String, i64)> = HashSet::new();
    for (idx, (name, qty, price, opt_iid, opt_ucost, opt_cogs, return_source_id)) in
        orig_items.into_iter().enumerate()
    {
        if let Some(source_id) = return_source_id {
            let affected = tx.execute(
                "UPDATE transaction_items SET returned_qty_milli = returned_qty_milli - ?1
                 WHERE id = ?2 AND transaction_id = ?3 AND returned_qty_milli >= ?1",
                params![qty, source_id, orig_linked_sale_tx_id],
            )?;
            if affected != 1 {
                return Err(AppError::Conflict(
                    "Original sale line could not be reconciled with this return".into(),
                ));
            }
        }
        if let Some(ref iid) = opt_iid {
            let prior_max = prior_max_item_epoch(tx, iid);
            if category == "SALE" && tx_type == "sent" && !matches!(orig_doc_kind.as_str(), "LEGACY") {
                let cogs_val = opt_cogs.unwrap_or(0);
                let unit_cost = opt_ucost.unwrap_or_else(|| {
                    if qty > 0 { ((cogs_val as i128 * 1000 + (qty as i128 / 2)) / qty as i128) as i64 } else { 0 }
                });
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: qty,
                        unit_cost_paise: unit_cost,
                        exact_value_paise: Some(cogs_val),
                        linked_tx_id: Some(rev_id.clone()),
                        reason: "REVERSAL".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Reversal of sale {}", original_tx_id),
                    },
                )?;
                touched_items.insert((iid.clone(), prior_max));
            } else if (category == "PURCHASE" && tx_type == "purchase_in") || (category == "SALE" && tx_type == "received") {
                let exact_orig_val: i64 = tx
                    .query_row(
                        "SELECT COALESCE(ABS(SUM(value_delta_paise)), 0)
                         FROM inventory_transactions
                         WHERE linked_transaction_id = ?1 AND item_id = ?2 AND action = 'STOCK_IN'",
                        params![original_tx_id, iid],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let orig_uc = if qty > 0 && exact_orig_val > 0 {
                    crate::services::i128_to_unit_cost_paise(exact_orig_val, qty)?
                } else {
                    opt_ucost.unwrap_or(0)
                };
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: -qty,
                        unit_cost_paise: orig_uc,
                        exact_value_paise: if exact_orig_val > 0 { Some(exact_orig_val) } else { None },
                        linked_tx_id: Some(rev_id.clone()),
                        reason: "REVERSAL".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Reversal of purchase {}", original_tx_id),
                    },
                )?;
                touched_items.insert((iid.clone(), prior_max));
            } else if category == "SALES_RETURN" && tx_type == "return_in" {
                if orig_doc_kind != "SALES_RETURN_DAMAGED" {
                    let exact_orig_val = if return_source_id.is_some() {
                        opt_cogs.unwrap_or(0)
                    } else {
                        tx.query_row(
                            "SELECT COALESCE(ABS(SUM(value_delta_paise)), 0)
                             FROM inventory_transactions
                             WHERE linked_transaction_id = ?1 AND item_id = ?2 AND action = 'STOCK_IN'",
                            params![original_tx_id, iid],
                            |r| r.get(0),
                        )?
                    };
                    let ret_uc = if qty > 0 && exact_orig_val > 0 {
                        crate::services::i128_to_unit_cost_paise(exact_orig_val, qty)?
                    } else {
                        opt_ucost.unwrap_or(0)
                    };
                    apply_stock_movement_in_tx(
                        tx,
                        StockMovementInput {
                            item_id: iid.clone(),
                            qty_milli_delta: -qty,
                            unit_cost_paise: ret_uc,
                            exact_value_paise: if exact_orig_val > 0 { Some(exact_orig_val) } else { None },
                            linked_tx_id: Some(rev_id.clone()),
                            reason: "REVERSAL".to_string(),
                            movement_date: tx_date.clone(),
                            movement_date_epoch_ms: tx_date_epoch_ms,
                            notes: format!("Reversal of sales return {}", original_tx_id),
                        },
                    )?;
                    touched_items.insert((iid.clone(), prior_max));
                }
                if let Some(orig_sale) = orig_linked_sale_tx_id.as_ref().filter(|_| return_source_id.is_none()) {
                    let mut rem_restore = qty;
                    let mut ti_stmt = tx.prepare(
                        "SELECT rowid, returned_qty_milli FROM transaction_items
                         WHERE transaction_id = ?1 AND item_id = ?2 AND returned_qty_milli > 0
                         ORDER BY returned_qty_milli DESC, rowid ASC",
                    )?;
                    let matches = ti_stmt
                        .query_map(params![orig_sale, iid], |r| {
                            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    drop(ti_stmt);
                    for (rid, row_ret) in matches {
                        if rem_restore <= 0 {
                            break;
                        }
                        let dec = rem_restore.min(row_ret);
                        tx.execute(
                            "UPDATE transaction_items SET returned_qty_milli = returned_qty_milli - ?1 WHERE rowid = ?2",
                            params![dec, rid],
                        )?;
                        rem_restore -= dec;
                    }
                }
            } else if category == "PURCHASE_RETURN" && tx_type == "return_out" {
                let cogs_val = opt_cogs.unwrap_or(0);
                let unit_cost = match opt_ucost {
                    Some(u) => u,
                    None if qty > 0 => crate::services::i128_to_unit_cost_paise(cogs_val, qty)?,
                    None => 0,
                };
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: iid.clone(),
                        qty_milli_delta: qty,
                        unit_cost_paise: unit_cost,
                        exact_value_paise: if cogs_val > 0 { Some(cogs_val) } else { None },
                        linked_tx_id: Some(rev_id.clone()),
                        reason: "REVERSAL".to_string(),
                        movement_date: tx_date.clone(),
                        movement_date_epoch_ms: tx_date_epoch_ms,
                        notes: format!("Reversal of purchase return {}", original_tx_id),
                    },
                )?;
                touched_items.insert((iid.clone(), prior_max));
            }
        } else if category == "SALES_RETURN" && tx_type == "return_in" && return_source_id.is_none() {
            if let Some(ref orig_sale) = orig_linked_sale_tx_id {
                tx.execute(
                    "UPDATE transaction_items
                     SET returned_qty_milli = MAX(0, returned_qty_milli - ?1)
                     WHERE rowid = (
                         SELECT rowid FROM transaction_items
                         WHERE transaction_id = ?2 AND LOWER(name) = LOWER(?3) LIMIT 1
                     )",
                    params![qty, orig_sale, name],
                )?;
            }
        }

        tx.execute(
            "INSERT INTO transaction_items (transaction_id, line_order, name, qty_milli, price_paise, item_id)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![rev_id, idx as i64, name, qty, price, opt_iid],
        )?;
    }

    for (iid, prior_max) in touched_items {
        maybe_replay_backdated(tx, &iid, prior_max, tx_date_epoch_ms)?;
    }

    // Update customer AR / cached totals or supplier AP accurately!
    match (category.as_str(), tx_type.as_str()) {
        ("SALE", "sent") => {
            if !matches!(orig_doc_kind.as_str(), "FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP") {
                let delta = amount - paid;
                tx.execute(
                    "UPDATE customers
                     SET total_purchase_paise = total_purchase_paise - ?1,
                         total_paid_paise     = total_paid_paise - ?2,
                         current_due_paise    = current_due_paise - ?3,
                         updated_at           = ?4
                     WHERE id = ?5",
                    params![amount, paid, delta, now, customer_id],
                )?;
            }
        }
        ("SALE", "received") => {
            let delta = amount - paid;
            tx.execute(
                "UPDATE customers
                 SET current_due_paise = current_due_paise + ?1,
                     updated_at        = ?2
                 WHERE id = ?3",
                params![delta, now, customer_id],
            )?;
        }
        ("PAYMENT", "received") => {
            tx.execute(
                "UPDATE customers
                 SET total_paid_paise  = total_paid_paise - ?1,
                     current_due_paise = current_due_paise + ?1,
                     updated_at        = ?2
                 WHERE id = ?3",
                params![amount, now, customer_id],
            )?;
        }
        ("PAYMENT", "paid") | ("PAYMENT", "sent") => {
            tx.execute(
                "UPDATE customers
                 SET total_paid_paise  = total_paid_paise + ?1,
                     current_due_paise = current_due_paise - ?1,
                     updated_at        = ?2
                 WHERE id = ?3",
                params![amount, now, customer_id],
            )?;
        }
        ("PURCHASE", "purchase_in") => {
            let delta = amount - paid;
            tx.execute(
                "UPDATE customers
                 SET supplier_total_purchase_paise = supplier_total_purchase_paise - ?1,
                     supplier_total_paid_paise     = supplier_total_paid_paise - ?2,
                     supplier_payable_paise        = supplier_payable_paise - ?3,
                     updated_at                    = ?4
                 WHERE id = ?5",
                params![amount, paid, delta, now, customer_id],
            )?;
        }
        ("PURCHASE", "purchase_out") => {
            tx.execute(
                "UPDATE customers
                 SET supplier_total_paid_paise = supplier_total_paid_paise - ?1,
                     supplier_payable_paise    = supplier_payable_paise + ?1,
                     updated_at                = ?2
                 WHERE id = ?3",
                params![amount, now, customer_id],
            )?;
        }
        ("SALES_RETURN", "return_in") => {
            tx.execute(
                "UPDATE customers
                 SET current_due_paise = current_due_paise + ?1,
                     updated_at        = ?2
                 WHERE id = ?3",
                params![amount, now, customer_id],
            )?;
        }
        ("PURCHASE_RETURN", "return_out") => {
            tx.execute(
                "UPDATE customers
                 SET supplier_payable_paise = supplier_payable_paise + ?1,
                     updated_at             = ?2
                 WHERE id = ?3",
                params![amount, now, customer_id],
            )?;
        }
        _ => {}
    }

    // Reverse linked Double-Entry GL journal entry atomically
    let gl_src_type = match (category.as_str(), tx_type.as_str(), orig_doc_kind.as_str()) {
        ("SALE", "sent", dk @ ("FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP")) => dk,
        ("SALE", "sent", _) => "SALE",
        ("SALE", "received", _) => "PURCHASE",
        ("PAYMENT", _, "CLEARING_SETTLEMENT") => "ORDER_ADVANCE_APPLY",
        ("PAYMENT", _, _) => "PAYMENT",
        ("PURCHASE", _, _) => "PURCHASE",
        ("SALES_RETURN", _, _) => "SALES_RETURN",
        ("PURCHASE_RETURN", _, _) => "PURCHASE_RETURN",
        _ => category.as_str(),
    };
    let _ = crate::services::accounting::reverse_journal_by_source_in_tx(
        tx,
        gl_src_type,
        original_tx_id,
        &tx_date,
        tx_date_epoch_ms,
        reason,
        &idem_key,
    )?;

    Ok(EngineResult {
        tx_id: rev_id,
        is_new: true,
        total_paise: amount,
        total_cogs_paise: 0,
        gross_profit_paise: 0,
    })
}

// ── Standalone Mutating Wrappers (using BEGIN IMMEDIATE) ───────

pub fn post_sale_v2(conn: &mut Connection, input: PostSaleV2Input) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = post_sale_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn post_purchase(conn: &mut Connection, input: CreatePurchaseInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = post_purchase_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn post_sales_return(
    conn: &mut Connection,
    input: CreateSalesReturnInput,
) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = post_sales_return_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn post_purchase_return(
    conn: &mut Connection,
    input: CreatePurchaseReturnInput,
) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = post_purchase_return_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn pay_supplier(conn: &mut Connection, input: PaySupplierInput) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = post_supplier_payment_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(res)
}

pub fn reverse_transaction(
    conn: &mut Connection,
    original_tx_id: &str,
    reason: &str,
    date: Option<String>,
    idempotency_key: &str,
) -> AppResult<EngineResult> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let res = reverse_transaction_in_tx(&tx, original_tx_id, reason, date, idempotency_key)?;
    tx.commit()?;
    Ok(res)
}
