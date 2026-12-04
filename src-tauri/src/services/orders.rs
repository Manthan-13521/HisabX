// ============================================================
// src-tauri/src/services/orders.rs
// Customer Orders, Stock Reservations, Partial/Full Dispatches & Delivery (V1.3)
// ============================================================

use crate::error::{AppError, AppResult};
use crate::models::{PostSaleV2Input, SaleItemV2Input};
use crate::services::accounting::{
    cash_or_bank_account, post_journal_entry_in_tx, JournalLineInput, PostJournalInput, ACC_AR,
    ACC_ORDER_ADVANCE,
};
use crate::services::calc_line_amount_paise;
use crate::services::engine::post_sale_in_tx;
use crate::services::parse_tx_date;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItemInput {
    pub item_id: Option<String>,
    pub name: String,
    pub ordered_qty_milli: i64,
    pub agreed_price_paise: i64,
    pub hsn_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateOrderInput {
    pub customer_id: String,
    pub order_date: Option<String>,
    pub expected_delivery_date: Option<String>,
    pub reserve_stock: bool,
    pub advance_paid_paise: Option<i64>,
    pub advance_payment_method: Option<String>,
    pub items: Vec<OrderItemInput>,
    pub notes: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchOrderItemInput {
    pub order_item_id: String,
    pub dispatch_qty_milli: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchOrderInput {
    pub order_id: String,
    pub dispatch_date: Option<String>,
    pub outward_freight_paise: Option<i64>,
    pub paid_on_dispatch_paise: Option<i64>,
    pub payment_method: Option<String>,
    pub items: Vec<DispatchOrderItemInput>,
    pub notes: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderInput {
    pub order_id: String,
    pub reason: Option<String>,
    pub refund_advance_method: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItemRecord {
    pub id: String,
    pub order_id: String,
    pub item_id: Option<String>,
    pub name: String,
    pub ordered_qty_milli: i64,
    pub dispatched_qty_milli: i64,
    pub remaining_qty_milli: i64,
    pub reserved_qty_milli: i64,
    pub agreed_price_paise: i64,
    pub hsn_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDispatchRecord {
    pub id: String,
    pub order_id: String,
    pub dispatch_date: String,
    pub sale_transaction_id: Option<String>,
    pub outward_freight_paise: i64,
    pub delivery_status: String,
    pub delivered_at: Option<String>,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRecord {
    pub id: String,
    pub order_no: String,
    pub customer_id: String,
    pub customer_name: String,
    pub order_date: String,
    pub expected_delivery_date: String,
    pub status: String,
    pub reserve_stock: bool,
    pub total_amount_paise: i64,
    pub advance_paid_paise: i64,
    pub advance_payment_method: Option<String>,
    pub dispatched_amount_paise: i64,
    pub notes: String,
    pub items: Vec<OrderItemRecord>,
    pub dispatches: Vec<OrderDispatchRecord>,
    pub created_at: String,
    pub updated_at: String,
}

fn next_order_no_in_tx(tx: &Connection, order_date: &str) -> AppResult<String> {
    let seq: i64 = tx
        .query_row(
            "SELECT COALESCE(order_next_seq, 1) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    tx.execute(
        "UPDATE business_profile SET order_next_seq = COALESCE(order_next_seq, 1) + 1 WHERE id = 1",
        [],
    )?;
    let compact: String = order_date.chars().filter(|c| c.is_ascii_digit()).collect();
    Ok(format!("ORD-{}-{:04}", compact, seq))
}

pub fn create_order(conn: &mut Connection, input: CreateOrderInput) -> AppResult<OrderRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = create_order_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_order_in_tx(tx: &Connection, input: CreateOrderInput) -> AppResult<OrderRecord> {
    let idem_key = input.idempotency_key.trim().to_string();
    if idem_key.len() < 8 || idem_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) required.".into(),
        ));
    }
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM orders WHERE idempotency_key = ?1",
            params![idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return get_order_detail(tx, &existing_id);
    }

    if input.items.is_empty() || input.items.len() > 100 {
        return Err(AppError::Validation(
            "Order must contain between 1 and 100 line items.".into(),
        ));
    }

    let party_role: Option<String> = tx
        .query_row(
            "SELECT party_role FROM customers WHERE id = ?1",
            params![input.customer_id],
            |r| r.get(0),
        )
        .optional()?;
    match party_role.as_deref() {
        None => return Err(AppError::NotFound("Customer not found.".into())),
        Some("SUPPLIER") => {
            return Err(AppError::Validation(
                "Selected party is marked as Supplier only. Mark as Customer or Both to create orders.".into(),
            ));
        }
        _ => {}
    }

    let allow_neg: i64 = tx
        .query_row(
            "SELECT COALESCE(allow_negative_stock, 0) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let mut total_amount = 0i64;
    for it in &input.items {
        if it.name.trim().is_empty() {
            return Err(AppError::Validation("Order item name is required.".into()));
        }
        if it.ordered_qty_milli <= 0 || it.agreed_price_paise < 0 {
            return Err(AppError::Validation(
                "Order quantity must be positive and price non-negative.".into(),
            ));
        }
        total_amount = total_amount
            .checked_add(calc_line_amount_paise(it.ordered_qty_milli, it.agreed_price_paise)?)
            .ok_or_else(|| AppError::Validation("Order total overflow.".into()))?;
    }

    let advance_paid = input.advance_paid_paise.unwrap_or(0);
    if advance_paid < 0 || advance_paid > total_amount {
        return Err(AppError::Validation(
            "Advance paid must be between 0 and total order amount.".into(),
        ));
    }
    let adv_method: Option<String> = if advance_paid > 0 {
        let m = input
            .advance_payment_method
            .as_deref()
            .unwrap_or("cash")
            .trim()
            .to_lowercase();
        if !matches!(m.as_str(), "cash" | "upi" | "bank") {
            return Err(AppError::Validation(
                "Advance payment method must be cash, upi, or bank.".into(),
            ));
        }
        Some(m)
    } else {
        None
    };

    let (order_date, order_epoch_ms) = parse_tx_date(input.order_date.as_deref())?;
    let expected_date = input
        .expected_delivery_date
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let order_id = Uuid::new_v4().to_string();
    let order_no = next_order_no_in_tx(tx, &order_date)?;
    let now = Utc::now().to_rfc3339();
    let status = if input.reserve_stock || advance_paid > 0 {
        "CONFIRMED"
    } else {
        "PENDING"
    };

    tx.execute(
        "INSERT INTO orders (
            id, order_no, customer_id, order_date, order_date_epoch_ms,
            expected_delivery_date, status, reserve_stock, total_amount_paise,
            advance_paid_paise, advance_payment_method, dispatched_amount_paise,
            notes, idempotency_key, created_at, updated_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0,?12,?13,?14,?14)",
        params![
            order_id,
            order_no,
            input.customer_id,
            order_date,
            order_epoch_ms,
            expected_date,
            status,
            if input.reserve_stock { 1 } else { 0 },
            total_amount,
            advance_paid,
            adv_method,
            input.notes.unwrap_or_default().trim(),
            idem_key,
            now
        ],
    )?;

    for it in &input.items {
        let mut reserved_qty = 0i64;
        if input.reserve_stock {
            if let Some(ref iid) = it.item_id {
                let row: Option<(String, i64, i64)> = tx
                    .query_row(
                        "SELECT name, current_stock_milli, COALESCE(reserved_stock_milli, 0)
                         FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                        params![iid],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                let Some((iname, phy, res)) = row else {
                    return Err(AppError::NotFound("Order product not found.".into()));
                };
                let avail = phy - res;
                if allow_neg == 0 && avail < it.ordered_qty_milli {
                    return Err(AppError::InsufficientStock(format!(
                        "Cannot reserve {:.3} of '{}': only {:.3} available ({:.3} physical, {:.3} already reserved).",
                        it.ordered_qty_milli as f64 / 1000.0,
                        iname,
                        avail.max(0) as f64 / 1000.0,
                        phy as f64 / 1000.0,
                        res as f64 / 1000.0
                    )));
                }
                tx.execute(
                    "UPDATE inventory_items
                     SET reserved_stock_milli = COALESCE(reserved_stock_milli, 0) + ?1,
                         updated_at = ?2
                     WHERE id = ?3",
                    params![it.ordered_qty_milli, now, iid],
                )?;
                reserved_qty = it.ordered_qty_milli;
            }
        }
        tx.execute(
            "INSERT INTO order_items (
                id, order_id, item_id, name, ordered_qty_milli, dispatched_qty_milli,
                reserved_qty_milli, agreed_price_paise, hsn_code
             ) VALUES (?1,?2,?3,?4,?5,0,?6,?7,?8)",
            params![
                Uuid::new_v4().to_string(),
                order_id,
                it.item_id,
                it.name.trim(),
                it.ordered_qty_milli,
                reserved_qty,
                it.agreed_price_paise,
                it.hsn_code.as_deref().unwrap_or("").trim()
            ],
        )?;
    }

    if advance_paid > 0 {
        let cash_acc = cash_or_bank_account(adv_method.as_deref());
        post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: order_date,
                entry_date_epoch_ms: order_epoch_ms,
                source_type: "ORDER_ADVANCE".to_string(),
                source_id: Some(order_id.clone()),
                narration: format!("Order advance received — {}", order_no),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_ord_adv_{}", order_id)),
                lines: vec![
                    JournalLineInput::debit(cash_acc, Some(input.customer_id.clone()), advance_paid),
                    JournalLineInput::credit(
                        ACC_ORDER_ADVANCE,
                        Some(input.customer_id.clone()),
                        advance_paid,
                    ),
                ],
            },
        )?;
    }

    get_order_detail(tx, &order_id)
}

pub fn dispatch_order(
    conn: &mut Connection,
    input: DispatchOrderInput,
) -> AppResult<OrderRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = dispatch_order_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn dispatch_order_in_tx(tx: &Connection, input: DispatchOrderInput) -> AppResult<OrderRecord> {
    let idem_key = input.idempotency_key.trim().to_string();
    if idem_key.len() < 8 || idem_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) required.".into(),
        ));
    }
    if let Some(existing_order_id) = tx
        .query_row(
            "SELECT order_id FROM order_dispatches WHERE idempotency_key = ?1",
            params![idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return get_order_detail(tx, &existing_order_id);
    }

    if input.items.is_empty() {
        return Err(AppError::Validation(
            "At least one item quantity must be dispatched.".into(),
        ));
    }

    let ord_row: Option<(String, String, String, i64, i64)> = tx
        .query_row(
            "SELECT order_no, customer_id, status, advance_paid_paise, dispatched_amount_paise
             FROM orders WHERE id = ?1",
            params![input.order_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((order_no, customer_id, status, advance_paid_paise, _dispatched_amt)) = ord_row else {
        return Err(AppError::NotFound("Order not found.".into()));
    };
    if matches!(status.as_str(), "CANCELLED" | "DISPATCHED" | "DELIVERED") {
        return Err(AppError::Conflict(format!(
            "Cannot dispatch an order in '{}' status.",
            status
        )));
    }

    let (disp_date, disp_epoch_ms) = parse_tx_date(input.dispatch_date.as_deref())?;
    let now = Utc::now().to_rfc3339();
    let dispatch_id = Uuid::new_v4().to_string();
    let freight = input.outward_freight_paise.unwrap_or(0);
    let paid_now = input.paid_on_dispatch_paise.unwrap_or(0);
    if freight < 0 || paid_now < 0 {
        return Err(AppError::Validation(
            "Outward freight and paid on dispatch amounts cannot be negative.".into(),
        ));
    }

    let mut sale_items: Vec<SaleItemV2Input> = Vec::with_capacity(input.items.len());
    let mut dispatch_lines: Vec<(String, Option<String>, i64)> = Vec::new();
    let mut goods_total = 0i64;

    for req_it in &input.items {
        if req_it.dispatch_qty_milli <= 0 {
            return Err(AppError::Validation(
                "Dispatch quantity must be positive.".into(),
            ));
        }
        let oi_row: Option<(Option<String>, String, i64, i64, i64, i64, String)> = tx
            .query_row(
                "SELECT item_id, name, ordered_qty_milli, dispatched_qty_milli, reserved_qty_milli,
                        agreed_price_paise, hsn_code
                 FROM order_items WHERE id = ?1 AND order_id = ?2",
                params![req_it.order_item_id, input.order_id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((opt_iid, name, ordered, already_disp, reserved_qty, price, hsn)) = oi_row else {
            return Err(AppError::NotFound("Order item not found on this order.".into()));
        };
        let remaining = ordered - already_disp;
        if req_it.dispatch_qty_milli > remaining {
            return Err(AppError::Validation(format!(
                "Dispatch qty ({:.3}) exceeds remaining qty ({:.3}) for '{}'.",
                req_it.dispatch_qty_milli as f64 / 1000.0,
                remaining as f64 / 1000.0,
                name
            )));
        }

        // Release reserved stock on this item BEFORE calling post_sale_in_tx
        let release_res = req_it.dispatch_qty_milli.min(reserved_qty);
        if release_res > 0 {
            if let Some(ref iid) = opt_iid {
                tx.execute(
                    "UPDATE inventory_items
                     SET reserved_stock_milli = MAX(0, COALESCE(reserved_stock_milli, 0) - ?1),
                         updated_at = ?2
                     WHERE id = ?3",
                    params![release_res, now, iid],
                )?;
            }
        }
        tx.execute(
            "UPDATE order_items
             SET dispatched_qty_milli = dispatched_qty_milli + ?1,
                 reserved_qty_milli = MAX(0, reserved_qty_milli - ?2)
             WHERE id = ?3",
            params![req_it.dispatch_qty_milli, release_res, req_it.order_item_id],
        )?;

        let line = calc_line_amount_paise(req_it.dispatch_qty_milli, price)?;
        goods_total = goods_total
            .checked_add(line)
            .ok_or_else(|| AppError::Validation("Order dispatch goods total overflow".into()))?;
        dispatch_lines.push((req_it.order_item_id.clone(), opt_iid.clone(), req_it.dispatch_qty_milli));
        sale_items.push(SaleItemV2Input {
            item_id: opt_iid,
            name,
            qty_milli: req_it.dispatch_qty_milli,
            price_paise: price,
            discount_paise: 0,
            hsn_code: hsn,
        });
    }

    let bill_total = goods_total
        .checked_add(freight)
        .ok_or_else(|| AppError::Validation("Order dispatch bill total overflow".into()))?;
    if paid_now > bill_total {
        return Err(AppError::Validation(
            "Payment on dispatch cannot exceed dispatch bill total.".into(),
        ));
    }

    let sale_res = post_sale_in_tx(
        tx,
        PostSaleV2Input {
            customer_id: customer_id.clone(),
            sale_type: "sent".to_string(),
            items: sale_items,
            outward_freight_paise: freight,
            paid_amount_paise: paid_now,
            payment_method: input.payment_method,
            date: Some(disp_date.clone()),
            receipt_attachment_id: None,
            idempotency_key: format!("ord_sale_{}", idem_key),
            notes: format!(
                "Order {} Dispatch{}",
                order_no,
                input
                    .notes
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| format!(" — {}", s.trim()))
                    .unwrap_or_default()
            ),
            doc_kind: None,
        },
    )?;

    tx.execute(
        "UPDATE transactions SET source_order_id = ?1 WHERE id = ?2",
        params![input.order_id, sale_res.tx_id],
    )?;

    // Apply any unconsumed customer order advance to settle this sale's receivable cleanly
    let adv_already_applied: i64 = tx
        .query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM transactions
             WHERE source_order_id = ?1 AND category = 'PAYMENT' AND doc_kind = 'CLEARING_SETTLEMENT' AND is_reversed = 0",
            params![input.order_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let remaining_advance = (advance_paid_paise - adv_already_applied).max(0);
    let remaining_due_on_sale = (sale_res.total_paise - paid_now).max(0);
    let apply_advance = remaining_advance.min(remaining_due_on_sale);

    if apply_advance > 0 {
        let clear_tx_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO transactions (
                id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
                amount_paise, paid_amount_paise, transportation_cost_paise, payment_method,
                notes, idempotency_key, doc_kind, source_order_id, cost_status, created_at, updated_at
             ) VALUES (?1,?2,?3,?4,'PAYMENT','received',?5,0,0,'cash',?6,?7,'CLEARING_SETTLEMENT',?8,'NOT_APPLICABLE',?9,?9)",
            params![
                clear_tx_id,
                customer_id,
                disp_date,
                disp_epoch_ms,
                apply_advance,
                format!("Advance applied for order {}", order_no),
                format!("ord_adv_clr_{}", idem_key),
                input.order_id,
                now
            ],
        )?;
        tx.execute(
            "UPDATE customers
             SET total_paid_paise = total_paid_paise + ?1,
                 current_due_paise = current_due_paise - ?1,
                 updated_at = ?2
             WHERE id = ?3",
            params![apply_advance, now, customer_id],
        )?;
        post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: disp_date.clone(),
                entry_date_epoch_ms: disp_epoch_ms,
                source_type: "ORDER_ADVANCE_APPLY".to_string(),
                source_id: Some(clear_tx_id.clone()),
                narration: format!("Apply customer advance on dispatch — {}", order_no),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_ord_adv_app_{}", clear_tx_id)),
                lines: vec![
                    JournalLineInput::debit(
                        ACC_ORDER_ADVANCE,
                        Some(customer_id.clone()),
                        apply_advance,
                    ),
                    JournalLineInput::credit(ACC_AR, Some(customer_id), apply_advance),
                ],
            },
        )?;
    }

    tx.execute(
        "INSERT INTO order_dispatches (
            id, order_id, dispatch_date, dispatch_date_epoch_ms,
            sale_transaction_id, outward_freight_paise, delivery_status, notes, idempotency_key, created_at
         ) VALUES (?1,?2,?3,?4,?5,?6,'DISPATCHED',?7,?8,?9)",
        params![
            dispatch_id,
            input.order_id,
            disp_date,
            disp_epoch_ms,
            sale_res.tx_id,
            freight,
            input.notes.unwrap_or_default().trim(),
            idem_key,
            now
        ],
    )?;

    for (oi_id, opt_iid, q) in dispatch_lines {
        tx.execute(
            "INSERT INTO order_dispatch_items (id, dispatch_id, order_item_id, item_id, dispatched_qty_milli)
             VALUES (?1,?2,?3,?4,?5)",
            params![Uuid::new_v4().to_string(), dispatch_id, oi_id, opt_iid, q],
        )?;
    }

    let remaining_items: i64 = tx.query_row(
        "SELECT COALESCE(SUM(ordered_qty_milli - dispatched_qty_milli), 0) FROM order_items WHERE order_id = ?1",
        params![input.order_id],
        |r| r.get(0),
    )?;
    let new_status = if remaining_items == 0 {
        "DISPATCHED"
    } else {
        "PARTIALLY_DISPATCHED"
    };
    tx.execute(
        "UPDATE orders
         SET status = ?1, dispatched_amount_paise = dispatched_amount_paise + ?2, updated_at = ?3
         WHERE id = ?4",
        params![new_status, bill_total, now, input.order_id],
    )?;

    get_order_detail(tx, &input.order_id)
}

pub fn confirm_order_delivery(conn: &mut Connection, order_id: &str) -> AppResult<OrderRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let status: Option<String> = tx
        .query_row(
            "SELECT status FROM orders WHERE id = ?1",
            params![order_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(st) = status else {
        return Err(AppError::NotFound("Order not found.".into()));
    };
    if st == "CANCELLED" || st == "PENDING" || st == "CONFIRMED" {
        return Err(AppError::Validation(
            "Order must be dispatched before confirming delivery.".into(),
        ));
    }
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE order_dispatches
         SET delivery_status = 'DELIVERED', delivered_at = COALESCE(delivered_at, ?1)
         WHERE order_id = ?2",
        params![now, order_id],
    )?;
    if st == "DISPATCHED" {
        tx.execute(
            "UPDATE orders SET status = 'DELIVERED', updated_at = ?1 WHERE id = ?2",
            params![now, order_id],
        )?;
    }
    tx.commit()?;
    get_order_detail(conn, order_id)
}

pub fn cancel_order(conn: &mut Connection, input: CancelOrderInput) -> AppResult<OrderRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let ord: Option<(String, String, String, String, i64, i64)> = tx
        .query_row(
            "SELECT order_no, customer_id, status, order_date, order_date_epoch_ms, advance_paid_paise
             FROM orders WHERE id = ?1",
            params![input.order_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((order_no, customer_id, status, odate, oepoch, advance_paid)) = ord else {
        return Err(AppError::NotFound("Order not found.".into()));
    };
    if matches!(status.as_str(), "CANCELLED" | "DELIVERED" | "DISPATCHED") {
        return Err(AppError::Conflict(format!(
            "Orders in '{}' status cannot be cancelled.",
            status
        )));
    }

    let now = Utc::now().to_rfc3339();
    // Release any remaining reserved stock cleanly
    let mut stmt = tx.prepare(
        "SELECT id, item_id, reserved_qty_milli FROM order_items WHERE order_id = ?1 AND reserved_qty_milli > 0",
    )?;
    let reserved_lines = stmt
        .query_map(params![input.order_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (oi_id, opt_iid, res_q) in reserved_lines {
        if let Some(iid) = opt_iid {
            tx.execute(
                "UPDATE inventory_items
                 SET reserved_stock_milli = MAX(0, COALESCE(reserved_stock_milli, 0) - ?1),
                     updated_at = ?2
                 WHERE id = ?3",
                params![res_q, now, iid],
            )?;
        }
        tx.execute(
            "UPDATE order_items SET reserved_qty_milli = 0 WHERE id = ?1",
            params![oi_id],
        )?;
    }

    // Refund unapplied order advance if method specified
    let adv_applied: i64 = tx
        .query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM transactions
             WHERE source_order_id = ?1 AND category = 'PAYMENT' AND doc_kind = 'CLEARING_SETTLEMENT' AND is_reversed = 0",
            params![input.order_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let unapplied_adv = (advance_paid - adv_applied).max(0);
    if unapplied_adv > 0 {
        if let Some(ref refund_method) = input.refund_advance_method {
            let clean_method = refund_method.trim().to_lowercase();
            if !matches!(clean_method.as_str(), "cash" | "upi" | "bank") {
                return Err(AppError::Validation(format!(
                    "Invalid refund method '{}'. Expected cash, upi, or bank.",
                    refund_method
                )));
            }
            let (cancel_date, cancel_epoch_ms) = parse_tx_date(None)?;
            let cash_acc = cash_or_bank_account(Some(&clean_method));
            post_journal_entry_in_tx(
                &tx,
                PostJournalInput {
                    entry_date: cancel_date,
                    entry_date_epoch_ms: cancel_epoch_ms,
                    source_type: "ORDER_ADVANCE_REFUND".to_string(),
                    source_id: Some(input.order_id.clone()),
                    narration: format!(
                        "Refund advance for cancelled order {} ({})",
                        order_no,
                        input.reason.as_deref().unwrap_or("Cancelled").trim()
                    ),
                    is_complete_cost: true,
                    idempotency_key: Some(format!("gl_ord_ref_{}", input.order_id)),
                    lines: vec![
                        JournalLineInput::debit(
                            ACC_ORDER_ADVANCE,
                            Some(customer_id.clone()),
                            unapplied_adv,
                        ),
                        JournalLineInput::credit(cash_acc, Some(customer_id), unapplied_adv),
                    ],
                },
            )?;
        }
    }
    let _ = (&odate, oepoch);

    tx.execute(
        "UPDATE orders
         SET status = 'CANCELLED', reserve_stock = 0,
             notes = CASE WHEN ?1 != '' THEN notes || ' | Cancelled: ' || ?1 ELSE notes END,
             updated_at = ?2
         WHERE id = ?3",
        params![input.reason.unwrap_or_default().trim(), now, input.order_id],
    )?;
    tx.commit()?;
    get_order_detail(conn, &input.order_id)
}

pub fn get_order_detail(conn: &Connection, order_id: &str) -> AppResult<OrderRecord> {
    let row = conn
        .query_row(
            "SELECT o.id, o.order_no, o.customer_id, c.name, o.order_date, o.expected_delivery_date,
                    o.status, o.reserve_stock, o.total_amount_paise, o.advance_paid_paise,
                    o.advance_payment_method, o.dispatched_amount_paise, o.notes, o.created_at, o.updated_at
             FROM orders o
             JOIN customers c ON c.id = o.customer_id
             WHERE o.id = ?1",
            params![order_id],
            |r| {
                Ok(OrderRecord {
                    id: r.get(0)?,
                    order_no: r.get(1)?,
                    customer_id: r.get(2)?,
                    customer_name: r.get(3)?,
                    order_date: r.get(4)?,
                    expected_delivery_date: r.get(5)?,
                    status: r.get(6)?,
                    reserve_stock: r.get::<_, i64>(7)? != 0,
                    total_amount_paise: r.get(8)?,
                    advance_paid_paise: r.get(9)?,
                    advance_payment_method: r.get(10)?,
                    dispatched_amount_paise: r.get(11)?,
                    notes: r.get(12)?,
                    items: Vec::new(),
                    dispatches: Vec::new(),
                    created_at: r.get(13)?,
                    updated_at: r.get(14)?,
                })
            },
        )
        .optional()?;
    let Some(mut ord) = row else {
        return Err(AppError::NotFound("Order not found.".into()));
    };

    let mut item_stmt = conn.prepare(
        "SELECT id, order_id, item_id, name, ordered_qty_milli, dispatched_qty_milli,
                reserved_qty_milli, agreed_price_paise, hsn_code
         FROM order_items WHERE order_id = ?1 ORDER BY rowid ASC",
    )?;
    ord.items = item_stmt
        .query_map(params![order_id], |r| {
            let ord_q: i64 = r.get(4)?;
            let disp_q: i64 = r.get(5)?;
            Ok(OrderItemRecord {
                id: r.get(0)?,
                order_id: r.get(1)?,
                item_id: r.get(2)?,
                name: r.get(3)?,
                ordered_qty_milli: ord_q,
                dispatched_qty_milli: disp_q,
                remaining_qty_milli: (ord_q - disp_q).max(0),
                reserved_qty_milli: r.get(6)?,
                agreed_price_paise: r.get(7)?,
                hsn_code: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut disp_stmt = conn.prepare(
        "SELECT id, order_id, dispatch_date, sale_transaction_id, outward_freight_paise,
                delivery_status, delivered_at, notes, created_at
         FROM order_dispatches WHERE order_id = ?1 ORDER BY dispatch_date_epoch_ms DESC, created_at DESC",
    )?;
    ord.dispatches = disp_stmt
        .query_map(params![order_id], |r| {
            Ok(OrderDispatchRecord {
                id: r.get(0)?,
                order_id: r.get(1)?,
                dispatch_date: r.get(2)?,
                sale_transaction_id: r.get(3)?,
                outward_freight_paise: r.get(4)?,
                delivery_status: r.get(5)?,
                delivered_at: r.get(6)?,
                notes: r.get(7)?,
                created_at: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(ord)
}

pub fn list_orders(
    conn: &Connection,
    status_filter: Option<&str>,
    customer_id: Option<&str>,
    limit: Option<i64>,
) -> AppResult<Vec<OrderRecord>> {
    let lim = limit.unwrap_or(100).clamp(1, 500);
    let mut clauses = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(st) = status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        vals.push(rusqlite::types::Value::Text(st.to_string()));
        clauses.push(format!("status = ?{}", vals.len()));
    }
    if let Some(cid) = customer_id.map(str::trim).filter(|s| !s.is_empty()) {
        vals.push(rusqlite::types::Value::Text(cid.to_string()));
        clauses.push(format!("customer_id = ?{}", vals.len()));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    vals.push(rusqlite::types::Value::Integer(lim));
    let sql = format!(
        "SELECT id FROM orders {} ORDER BY order_date_epoch_ms DESC, created_at DESC LIMIT ?{}",
        where_sql,
        vals.len()
    );
    let mut stmt = conn.prepare(&sql)?;
    let ids = stmt
        .query_map(rusqlite::params_from_iter(vals.iter()), |r| {
            r.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_order_detail(conn, &id)?);
    }
    Ok(out)
}
