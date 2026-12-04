// ============================================================
// src-tauri/src/services/costing.rs
// Moving Weighted Average (MWA) & FIFO inventory costing engine
// All arithmetic is in integer paise (1 INR = 100 paise) and
// milli-units (1000 milli = 1 unit). Half-up rounding throughout.
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::{calc_line_amount_paise, calc_line_amount_paise_safe};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ── Types ────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostingResult {
    pub cogs_paise: i64,
    pub avg_cost_paise: i64,
    pub stock_value_after_paise: i64,
    pub lot_allocations_json: String,
    #[serde(default)]
    pub deficit_settled_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockMovementInput {
    pub item_id: String,
    pub qty_milli_delta: i64,     // positive = in, negative = out
    pub unit_cost_paise: i64,     // per unit (1000 milli); ignored for outgoing MWA/FIFO
    pub exact_value_paise: Option<i64>, // override total incoming lot value (e.g. exact landed cost incl freight)
    pub linked_tx_id: Option<String>,
    pub reason: String,           // PURCHASE | SALE | OPENING_STOCK | PRODUCTION | ADJUSTMENT | SALES_RETURN | PURCHASE_RETURN | REVERSAL
    pub movement_date: String,    // YYYY-MM-DD
    pub movement_date_epoch_ms: i64,
    pub notes: String,
}

// ── Paise arithmetic helpers ─────────────────────────────────

/// Floor division — rounds toward negative infinity.
#[inline]
fn floor_div(num: i128, den: i128) -> i64 {
    if den == 0 {
        return 0;
    }
    let d = num / den;
    let r = num % den;
    let res = if r != 0 && (r < 0) != (den < 0) { d - 1 } else { d };
    i64::try_from(res).unwrap_or(0)
}

/// Half-up rounding integer division using i128 to prevent overflow.
#[inline]
pub fn half_up_div(num: i128, den: i128) -> i64 {
    if den <= 0 {
        return 0;
    }
    let res = (num + den / 2) / den;
    i64::try_from(res).unwrap_or(0)
}

/// Proportional allocation helper: (total_to_allocate * part / whole), half-up.
pub fn allocate_proportional_paise(total_to_allocate: i64, part: i64, whole: i64) -> i64 {
    if total_to_allocate == 0 || part <= 0 || whole <= 0 {
        return 0;
    }
    if part >= whole {
        return total_to_allocate;
    }
    half_up_div(
        (total_to_allocate as i128) * (part as i128),
        whole as i128,
    )
}

/// Recompute MWA avg cost (paise per unit = 1000 milli) after adding stock.
/// Returns floor(new_total_value_paise * 1000 / new_total_qty_milli).
pub fn compute_mwa_avg_cost(
    old_total_value_paise: i64,
    old_qty_milli: i64,
    added_value_paise: i64,
    added_qty_milli: i64,
) -> i64 {
    let Some(new_total_qty) = old_qty_milli.checked_add(added_qty_milli) else {
        return 0;
    };
    if new_total_qty <= 0 {
        return 0;
    }
    let (_, _, rem_val, _) = compute_incoming_deficit_split(old_qty_milli, added_qty_milli, added_value_paise);
    let new_total_value = (old_total_value_paise.max(0) as i128) + (rem_val as i128);
    floor_div(new_total_value * 1000, new_total_qty as i128).max(0)
}

/// Split an incoming stock quantity/value when recovering from a pre-existing negative stock deficit.
/// Returns `(deficit_milli, remaining_qty_milli, remaining_value_paise, deficit_settled_paise)`.
fn compute_incoming_deficit_split(
    old_qty_milli: i64,
    added_qty_milli: i64,
    added_value_paise: i64,
) -> (i64, i64, i64, i64) {
    if old_qty_milli >= 0 || added_qty_milli <= 0 {
        return (0, added_qty_milli.max(0), added_value_paise.max(0), 0);
    }
    let deficit_milli = old_qty_milli.saturating_neg().min(added_qty_milli);
    let remaining_qty_milli = (added_qty_milli - deficit_milli).max(0);
    let remaining_value_paise = if remaining_qty_milli == 0 || added_value_paise <= 0 {
        0
    } else if remaining_qty_milli >= added_qty_milli {
        added_value_paise
    } else {
        half_up_div(
            (added_value_paise as i128) * (remaining_qty_milli as i128),
            added_qty_milli as i128,
        )
        .clamp(0, added_value_paise)
    };
    let deficit_settled_paise = (added_value_paise.max(0) - remaining_value_paise).max(0);
    (
        deficit_milli,
        remaining_qty_milli,
        remaining_value_paise,
        deficit_settled_paise,
    )
}

/// Compute COGS for a given qty_milli at current MWA state.
/// If selling the ENTIRE remaining stock, returns total_stock_value_paise exactly
/// (zero residual drift). Otherwise half-up rounds.
pub fn compute_cogs_mwa(
    total_stock_value_paise: i64,
    total_qty_milli: i64,
    selling_qty_milli: i64,
) -> i64 {
    if selling_qty_milli <= 0 || total_qty_milli <= 0 {
        return 0;
    }
    if selling_qty_milli >= total_qty_milli {
        return total_stock_value_paise;
    }
    half_up_div(
        (total_stock_value_paise as i128) * (selling_qty_milli as i128),
        total_qty_milli as i128,
    )
}

// ── Core stock movement (called inside an existing BEGIN IMMEDIATE tx) ──

/// Apply a single stock movement (in or out) inside an existing DB transaction.
/// Updates `inventory_items` (`current_stock_milli`, `avg_cost_paise`, `total_stock_value_paise`, `version`),
/// updates/creates `inventory_lots`, and writes an `inventory_transactions` row.
pub fn apply_stock_movement_in_tx(
    tx: &Connection,
    input: StockMovementInput,
) -> AppResult<CostingResult> {
    if input.qty_milli_delta == 0 {
        return Err(AppError::Validation(
            "Movement quantity delta cannot be zero".into(),
        ));
    }

    let row: Option<(i64, i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT current_stock_milli, COALESCE(reserved_stock_milli, 0), avg_cost_paise, total_stock_value_paise, version
             FROM inventory_items WHERE id = ?1 AND is_archived = 0",
            params![input.item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let Some((current_stock_milli, reserved_stock_milli, _avg_cost_paise, total_stock_value_paise, cur_version)) = row
    else {
        return Err(AppError::NotFound(
            "Inventory item not found or is archived".into(),
        ));
    };

    let valuation_method: String = tx
        .query_row(
            "SELECT inventory_valuation_method FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "WEIGHTED_AVG".to_string());

    let allow_negative_stock: i64 = tx
        .query_row(
            "SELECT COALESCE(allow_negative_stock, 0) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let is_incoming = input.qty_milli_delta > 0;
    let abs_qty = input
        .qty_milli_delta
        .checked_abs()
        .ok_or_else(|| AppError::Validation("Quantity delta out of range".into()))?;

    if !is_incoming && allow_negative_stock == 0 {
        if current_stock_milli < abs_qty {
            return Err(AppError::InsufficientStock(format!(
                "Insufficient stock for item. Physical: {:.3}, Requested: {:.3}",
                current_stock_milli as f64 / 1000.0,
                abs_qty as f64 / 1000.0
            )));
        }
        let is_physical_verify_count = input.notes.starts_with("Physical stock count ");
        let available = current_stock_milli - reserved_stock_milli;
        if !is_physical_verify_count && reserved_stock_milli > 0 && available < abs_qty {
            return Err(AppError::InsufficientStock(format!(
                "Insufficient unreserved stock for item. Available: {:.3} (Physical: {:.3}, Reserved: {:.3}), Requested: {:.3}",
                available.max(0) as f64 / 1000.0,
                current_stock_milli as f64 / 1000.0,
                reserved_stock_milli as f64 / 1000.0,
                abs_qty as f64 / 1000.0
            )));
        }
    }

    let now_dt = chrono::Utc::now();
    let now = now_dt.to_rfc3339();
    let now_ms = now_dt.timestamp_millis();

    let (new_avg_cost, new_stock_value, cogs, effective_unit_cost, lot_allocations_json, deficit_settled) =
        if is_incoming {
            let added_value = match input.exact_value_paise {
                Some(v) if v >= 0 => v,
                _ => calc_line_amount_paise(abs_qty, input.unit_cost_paise.max(0))?,
            };
            let (_def_milli, lot_rem_qty, lot_rem_val, def_settled) =
                compute_incoming_deficit_split(current_stock_milli, abs_qty, added_value);
            let new_avg = compute_mwa_avg_cost(
                total_stock_value_paise,
                current_stock_milli,
                added_value,
                abs_qty,
            );
            let new_value = total_stock_value_paise
                .checked_add(lot_rem_val)
                .ok_or_else(|| AppError::Validation("Inventory stock value overflow".into()))?;

            let source_type = match input.reason.as_str() {
                "OPENING_STOCK" => "OPENING_STOCK",
                "SALES_RETURN" => "SALES_RETURN",
                "PRODUCTION" => "PRODUCTION",
                "ADJUSTMENT" | "REVERSAL" | "RETURN" => "ADJUSTMENT",
                _ => "PURCHASE",
            };

            let lot_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO inventory_lots (
                    id, item_id, lot_date, lot_date_epoch_ms, source_tx_id, source_type,
                    initial_qty_milli, remaining_qty_milli,
                    unit_cost_paise, total_lot_value_paise, remaining_value_paise,
                    reason, created_at, updated_at
                ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
                params![
                    lot_id,
                    input.item_id,
                    input.movement_date,
                    input.movement_date_epoch_ms,
                    input.linked_tx_id,
                    source_type,
                    abs_qty,
                    lot_rem_qty,
                    input.unit_cost_paise.max(0),
                    added_value,
                    lot_rem_val,
                    input.reason,
                    now,
                ],
            )?;

            let alloc = serde_json::json!([{
                "lotId": lot_id,
                "qtyMilli": abs_qty,
                "unitCostPaise": input.unit_cost_paise.max(0),
                "valuePaise": added_value,
                "deficitSettledPaise": def_settled
            }]);
            (
                new_avg,
                new_value,
                0i64,
                input.unit_cost_paise.max(0),
                alloc.to_string(),
                def_settled,
            )
        } else if valuation_method == "FIFO" {
            // ── Outgoing FIFO lot consumption ────────────────
            let mut stmt = tx.prepare(
                "SELECT id, remaining_qty_milli, unit_cost_paise, remaining_value_paise
                 FROM inventory_lots
                 WHERE item_id = ?1 AND remaining_qty_milli > 0
                 ORDER BY lot_date_epoch_ms ASC, created_at ASC, id ASC",
            )?;
            let lots = stmt
                .query_map(params![input.item_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let mut remaining_needed = abs_qty;
            let mut cogs_acc = 0i64;
            let mut allocs = Vec::new();

            for (lot_id, lot_rem_qty, lot_unit_cost, lot_rem_val) in lots {
                if remaining_needed <= 0 {
                    break;
                }
                let take_qty = remaining_needed.min(lot_rem_qty);
                let take_val = if take_qty >= lot_rem_qty {
                    lot_rem_val
                } else {
                    half_up_div((lot_rem_val as i128) * (take_qty as i128), lot_rem_qty as i128)
                };

                tx.execute(
                    "UPDATE inventory_lots
                     SET remaining_qty_milli = remaining_qty_milli - ?1,
                         remaining_value_paise = remaining_value_paise - ?2,
                         updated_at = ?3
                     WHERE id = ?4",
                    params![take_qty, take_val, now, lot_id],
                )?;

                cogs_acc += take_val;
                remaining_needed -= take_qty;
                allocs.push(serde_json::json!({
                    "lotId": lot_id,
                    "qtyMilli": take_qty,
                    "unitCostPaise": lot_unit_cost,
                    "valuePaise": take_val
                }));
            }

            // Legacy/un-lotted stock fallback if physical stock existed without lots (cost 0)
            let new_stock_qty = current_stock_milli - abs_qty;
            let new_value = (total_stock_value_paise - cogs_acc).max(0);
            let new_avg = if new_stock_qty > 0 {
                floor_div((new_value as i128) * 1000, new_stock_qty as i128)
            } else {
                0
            };
            let eff_unit = if abs_qty > 0 {
                half_up_div((cogs_acc as i128) * 1000, abs_qty as i128)
            } else {
                0
            };
            (
                new_avg,
                new_value,
                cogs_acc,
                eff_unit,
                serde_json::Value::Array(allocs).to_string(),
                0i64,
            )
        } else {
            // ── Outgoing MWA (Default) ────────────────────────
            let eff_qty = if current_stock_milli > 0 {
                abs_qty.min(current_stock_milli)
            } else {
                0
            };
            let cogs = if eff_qty > 0 {
                compute_cogs_mwa(total_stock_value_paise, current_stock_milli, eff_qty)
            } else {
                0
            };
            let new_value = (total_stock_value_paise - cogs).max(0);
            let new_stock_qty = current_stock_milli - abs_qty;
            let new_avg = if new_stock_qty > 0 {
                floor_div((new_value as i128) * 1000, new_stock_qty as i128)
            } else {
                0
            };
            let eff_unit = if abs_qty > 0 {
                half_up_div((cogs as i128) * 1000, abs_qty as i128)
            } else {
                0
            };
            let alloc = serde_json::json!([{
                "lotId": "MWA",
                "qtyMilli": abs_qty,
                "unitCostPaise": eff_unit,
                "valuePaise": cogs
            }]);
            (new_avg, new_value, cogs, eff_unit, alloc.to_string(), 0i64)
        };

    let new_stock_milli = current_stock_milli
        .checked_add(input.qty_milli_delta)
        .ok_or_else(|| AppError::Validation("Inventory quantity overflow".into()))?;

    let updated = tx.execute(
        "UPDATE inventory_items
         SET current_stock_milli     = ?1,
             avg_cost_paise          = ?2,
             total_stock_value_paise = ?3,
             version                 = version + 1,
             updated_at              = ?4
         WHERE id = ?5 AND version = ?6 AND is_archived = 0",
        params![
            new_stock_milli,
            new_avg_cost,
            new_stock_value,
            now,
            input.item_id,
            cur_version,
        ],
    )?;
    if updated == 0 {
        return Err(AppError::Conflict(
            "Concurrent stock modification detected; please retry.".into(),
        ));
    }

    let inv_tx_id = Uuid::new_v4().to_string();
    let short_hex: String = inv_tx_id.chars().filter(|c| *c != '-').collect::<String>().to_uppercase();
    let txn_code = format!(
        "{}-{}",
        if is_incoming { "IN" } else { "OUT" },
        short_hex
    );
    let action = if is_incoming { "STOCK_IN" } else { "STOCK_OUT" };
    let value_delta = if is_incoming {
        new_stock_value - total_stock_value_paise
    } else {
        -cogs
    };

    tx.execute(
        "INSERT INTO inventory_transactions (
            id, txn_code, item_id, action, reason, quantity_milli,
            previous_stock_milli, new_stock_milli, notes,
            created_at, created_at_epoch_ms,
            tx_date, tx_date_epoch_ms,
            unit_cost_paise, value_delta_paise, stock_value_after_paise,
            linked_transaction_id, lot_allocations_json
        ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
        params![
            inv_tx_id,
            txn_code,
            input.item_id,
            action,
            input.reason,
            abs_qty,
            current_stock_milli,
            new_stock_milli,
            input.notes,
            now,
            now_ms,
            input.movement_date,
            input.movement_date_epoch_ms,
            effective_unit_cost,
            value_delta,
            new_stock_value,
            input.linked_tx_id,
            lot_allocations_json,
        ],
    )?;

    Ok(CostingResult {
        cogs_paise: cogs,
        avg_cost_paise: new_avg_cost,
        stock_value_after_paise: new_stock_value,
        lot_allocations_json,
        deficit_settled_paise: deficit_settled,
    })
}

/// Set opening stock (or assign cost basis for existing V1.1 uncosted stock when opening_cost > 0).
pub fn record_opening_stock_in_tx(
    tx: &Connection,
    item_id: &str,
    qty_milli: i64,
    unit_cost_paise: i64,
    movement_date: &str,
    movement_date_epoch_ms: i64,
) -> AppResult<CostingResult> {
    if qty_milli <= 0 || unit_cost_paise < 0 {
        return Err(AppError::Validation(
            "Opening stock quantity must be positive and cost non-negative.".into(),
        ));
    }
    let (current_stock_milli, current_val): (i64, i64) = tx.query_row(
        "SELECT current_stock_milli, total_stock_value_paise FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    if current_stock_milli != 0 || current_val != 0 {
        return Err(AppError::Validation(
            "Opening stock can only be set when current stock is zero. \
             Use stock adjustment or confirm opening cost for legacy stock instead.".into(),
        ));
    }

    let res = apply_stock_movement_in_tx(
        tx,
        StockMovementInput {
            item_id: item_id.to_string(),
            qty_milli_delta: qty_milli,
            unit_cost_paise,
            exact_value_paise: None,
            linked_tx_id: None,
            reason: "OPENING_STOCK".to_string(),
            movement_date: movement_date.to_string(),
            movement_date_epoch_ms,
            notes: "Opening Stock".to_string(),
        },
    )?;

    if res.stock_value_after_paise > 0 {
        let item_name: String = tx
            .query_row("SELECT name FROM inventory_items WHERE id = ?1", params![item_id], |r| r.get(0))
            .unwrap_or_else(|_| item_id.to_string());
        let je_uid = Uuid::new_v4().to_string();
        let _ = crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: movement_date.to_string(),
                entry_date_epoch_ms: movement_date_epoch_ms,
                source_type: "OPENING_STOCK".into(),
                source_id: Some(item_id.to_string()),
                narration: format!("Opening stock — {}", item_name),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_open_stk_{}_{}", item_id, je_uid)),
                lines: vec![
                    crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_INVENTORY, None, res.stock_value_after_paise),
                    crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_OPENING_EQUITY, None, res.stock_value_after_paise),
                ],
            },
        )?;
    }

    Ok(res)
}

/// Explicitly confirms opening unit cost for legacy V1/V1.1 items that already had
/// physical stock (`current_stock_milli > 0` and `total_stock_value_paise == 0`).
pub fn assign_legacy_opening_cost_in_tx(
    tx: &Connection,
    item_id: &str,
    unit_cost_paise: i64,
    as_of_date: &str,
    as_of_epoch_ms: i64,
) -> AppResult<i64> {
    if unit_cost_paise < 0 {
        return Err(AppError::Validation("Unit cost cannot be negative".into()));
    }
    let (stock_milli, existing_val): (i64, i64) = tx.query_row(
        "SELECT current_stock_milli, total_stock_value_paise FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        params![item_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if stock_milli <= 0 {
        return Err(AppError::Validation(
            "Item has no existing positive stock to value.".into(),
        ));
    }
    if existing_val > 0 {
        return Err(AppError::Validation(
            "Item already has stock valuation assigned.".into(),
        ));
    }

    let total_val = calc_line_amount_paise(stock_milli, unit_cost_paise)?;
    let now = chrono::Utc::now().to_rfc3339();

    tx.execute(
        "UPDATE inventory_items
         SET avg_cost_paise = ?1, total_stock_value_paise = ?2, version = version + 1, updated_at = ?3
         WHERE id = ?4",
        params![unit_cost_paise, total_val, now, item_id],
    )?;

    let lot_id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO inventory_lots (
            id, item_id, lot_date, lot_date_epoch_ms, source_tx_id, source_type,
            initial_qty_milli, remaining_qty_milli, unit_cost_paise,
            total_lot_value_paise, remaining_value_paise, reason, created_at, updated_at
        ) VALUES (?1,?2,?3,?4,NULL,'OPENING_STOCK',?5,?5,?6,?7,?7,'OPENING_STOCK',?8,?8)",
        params![lot_id, item_id, as_of_date, as_of_epoch_ms, stock_milli, unit_cost_paise, total_val, now],
    )?;

    if total_val > 0 {
        let item_name: String = tx
            .query_row("SELECT name FROM inventory_items WHERE id = ?1", params![item_id], |r| r.get(0))
            .unwrap_or_else(|_| item_id.to_string());
        let je_uid = Uuid::new_v4().to_string();
        let _ = crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: as_of_date.to_string(),
                entry_date_epoch_ms: as_of_epoch_ms,
                source_type: "LEGACY_OPENING_COST".into(),
                source_id: Some(item_id.to_string()),
                narration: format!("Legacy opening cost assigned — {}", item_name),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_legacy_open_{}_{}", item_id, je_uid)),
                lines: vec![
                    crate::services::accounting::JournalLineInput::debit(crate::services::accounting::ACC_INVENTORY, None, total_val),
                    crate::services::accounting::JournalLineInput::credit(crate::services::accounting::ACC_OPENING_EQUITY, None, total_val),
                ],
            },
        )?;
    }

    Ok(total_val)
}

/// Chronological per-SKU replay when a backdated movement is inserted or edited.
/// Replays all movements for `item_id` sorted by `(tx_date_epoch_ms ASC, created_at ASC, id ASC)`,
/// failing cleanly if any historical point dips below zero physical stock.
pub fn replay_item_chronology_in_tx(tx: &Connection, item_id: &str) -> AppResult<()> {
    let (valuation_method, allow_negative_stock): (String, i64) = tx
        .query_row(
            "SELECT inventory_valuation_method, COALESCE(allow_negative_stock, 0) FROM business_profile WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| ("WEIGHTED_AVG".to_string(), 0));

    // Preserve manual legacy opening lot (which has no inventory_transactions row) across rebuilds
    let legacy_opening_lot: Option<(String, i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT lot_date, lot_date_epoch_ms, initial_qty_milli, unit_cost_paise, total_lot_value_paise
             FROM inventory_lots
             WHERE item_id = ?1 AND source_type = 'OPENING_STOCK' AND source_tx_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM inventory_transactions it WHERE it.item_id = ?1 AND it.reason = 'OPENING_STOCK')
             ORDER BY created_at ASC LIMIT 1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    // Fetch all movements chronologically (OPENING_STOCK precedes same-day issues)
    let mut stmt = tx.prepare(
        "SELECT id, action, reason, quantity_milli, unit_cost_paise, tx_date, tx_date_epoch_ms, linked_transaction_id, value_delta_paise
         FROM inventory_transactions
         WHERE item_id = ?1
         ORDER BY tx_date ASC, CASE WHEN reason = 'OPENING_STOCK' THEN 0 ELSE 1 END ASC, tx_date_epoch_ms ASC, created_at ASC, id ASC",
    )?;
    let movements = stmt
        .query_map(params![item_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, i64>(8)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    // Clear existing lots for this SKU and rebuild cleanly
    tx.execute("DELETE FROM inventory_lots WHERE item_id = ?1", params![item_id])?;

    let mut running_qty = 0i64;
    let mut running_val = 0i64;
    let mut running_avg = 0i64;
    let mut fifo_lots: Vec<(String, i64, i64, i64)> = Vec::new(); // (id, rem_qty, unit_cost, rem_val)
    let now = chrono::Utc::now().to_rfc3339();

    if let Some((lot_date, lot_epoch, qty, ucost, lot_val)) = legacy_opening_lot {
        let lot_id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO inventory_lots (
                id, item_id, lot_date, lot_date_epoch_ms, source_tx_id, source_type,
                initial_qty_milli, remaining_qty_milli, unit_cost_paise,
                total_lot_value_paise, remaining_value_paise, reason, created_at, updated_at
            ) VALUES (?1,?2,?3,?4,NULL,'OPENING_STOCK',?5,?5,?6,?7,?7,'OPENING_STOCK',?8,?8)",
            params![lot_id, item_id, lot_date, lot_epoch, qty, ucost, lot_val, now],
        )?;
        running_qty = qty;
        running_val = lot_val;
        running_avg = ucost;
        fifo_lots.push((lot_id, qty, ucost, lot_val));
    }

    let mut sale_line_counters: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (mv_id, action, reason, qty, unit_cost, mv_date, mv_epoch, linked_tx, orig_value_delta) in movements {
        let prev_qty = running_qty;
        if action == "STOCK_IN" {
            let mut added_val = if orig_value_delta > 0 {
                orig_value_delta
            } else {
                calc_line_amount_paise_safe(qty, unit_cost.max(0))
            };
            if reason == "REVERSAL" {
                if let Some(ref rev_tx_id) = linked_tx {
                    let updated_orig_cogs: Option<i64> = tx
                        .query_row(
                            "SELECT ti.cogs_paise
                             FROM transactions rev_t
                             JOIN transaction_items ti ON ti.transaction_id = rev_t.reversal_of_tx_id AND ti.item_id = ?2
                             WHERE rev_t.id = ?1
                             LIMIT 1",
                            params![rev_tx_id, item_id],
                            |r| r.get(0),
                        )
                        .optional()
                        .unwrap_or(None);
                    if let Some(c) = updated_orig_cogs {
                        if c >= 0 {
                            added_val = c;
                        }
                    }
                }
            }
            let eff_in_unit = if qty > 0 && added_val > 0 {
                half_up_div((added_val as i128) * 1000, qty as i128)
            } else {
                unit_cost.max(0)
            };
            let (_def_milli, lot_rem_qty, lot_rem_val, _) =
                compute_incoming_deficit_split(prev_qty, qty, added_val);
            running_avg = compute_mwa_avg_cost(running_val, running_qty, added_val, qty);
            running_qty = running_qty
                .checked_add(qty)
                .ok_or_else(|| AppError::Validation("Replay inventory quantity overflow".into()))?;
            running_val = running_val
                .checked_add(lot_rem_val)
                .ok_or_else(|| AppError::Validation("Replay inventory value overflow".into()))?;

            let lot_id = Uuid::new_v4().to_string();
            let source_type = match reason.as_str() {
                "OPENING_STOCK" => "OPENING_STOCK",
                "SALES_RETURN" => "SALES_RETURN",
                "PRODUCTION" => "PRODUCTION",
                "ADJUSTMENT" | "REVERSAL" | "RETURN" => "ADJUSTMENT",
                _ => "PURCHASE",
            };
            tx.execute(
                "INSERT INTO inventory_lots (
                    id, item_id, lot_date, lot_date_epoch_ms, source_tx_id, source_type,
                    initial_qty_milli, remaining_qty_milli, unit_cost_paise,
                    total_lot_value_paise, remaining_value_paise, reason, created_at, updated_at
                ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
                params![lot_id, item_id, mv_date, mv_epoch, linked_tx, source_type, qty, lot_rem_qty, eff_in_unit, added_val, lot_rem_val, reason, now],
            )?;
            fifo_lots.push((lot_id.clone(), lot_rem_qty, eff_in_unit, lot_rem_val));

            tx.execute(
                "UPDATE inventory_transactions
                 SET previous_stock_milli = ?1, new_stock_milli = ?2,
                     unit_cost_paise = ?3, value_delta_paise = ?4, stock_value_after_paise = ?5
                 WHERE id = ?6",
                params![prev_qty, running_qty, eff_in_unit, added_val, running_val, mv_id],
            )?;
        } else {
            // STOCK_OUT
            if allow_negative_stock == 0 && running_qty < qty {
                return Err(AppError::InsufficientStock(format!(
                    "Historical stock on {} cannot go negative during chronological replay (available {:.3}, needed {:.3})",
                    mv_date,
                    running_qty as f64 / 1000.0,
                    qty as f64 / 1000.0
                )));
            }

            let cogs = if valuation_method == "FIFO" {
                let mut need = qty;
                let mut acc = 0i64;
                for lot in &mut fifo_lots {
                    if need <= 0 {
                        break;
                    }
                    if lot.1 <= 0 {
                        continue;
                    }
                    let take = need.min(lot.1);
                    let take_val = if take >= lot.1 {
                        lot.3
                    } else {
                        half_up_div((lot.3 as i128) * (take as i128), lot.1 as i128)
                    };
                    lot.1 -= take;
                    lot.3 -= take_val;
                    acc += take_val;
                    need -= take;
                    tx.execute(
                        "UPDATE inventory_lots SET remaining_qty_milli = ?1, remaining_value_paise = ?2 WHERE id = ?3",
                        params![lot.1, lot.3, lot.0],
                    )?;
                }
                acc
            } else {
                let eff_qty = if running_qty > 0 { qty.min(running_qty) } else { 0 };
                if eff_qty > 0 {
                    compute_cogs_mwa(running_val, running_qty, eff_qty)
                } else {
                    0
                }
            };

            running_qty -= qty;
            running_val = (running_val - cogs).max(0);
            running_avg = if running_qty > 0 {
                floor_div((running_val as i128) * 1000, running_qty as i128)
            } else {
                0
            };
            let eff_unit = if qty > 0 {
                half_up_div((cogs as i128) * 1000, qty as i128)
            } else {
                0
            };

            tx.execute(
                "UPDATE inventory_transactions
                 SET previous_stock_milli = ?1, new_stock_milli = ?2,
                     unit_cost_paise = ?3, value_delta_paise = ?4, stock_value_after_paise = ?5
                 WHERE id = ?6",
                params![prev_qty, running_qty, eff_unit, -cogs, running_val, mv_id],
            )?;

            // Update linked SALE transaction COGS + GP + GL entry when movement came from a SALE
            if reason == "SALE" {
                if let Some(ref tx_id) = linked_tx {
                    let line_idx = sale_line_counters.entry(tx_id.clone()).or_insert(0);
                    let target_rowid: Option<i64> = tx
                        .query_row(
                            "SELECT rowid FROM transaction_items
                             WHERE transaction_id = ?1 AND item_id = ?2
                             ORDER BY line_order ASC, rowid ASC
                             LIMIT 1 OFFSET ?3",
                            params![tx_id, item_id, *line_idx as i64],
                            |r| r.get(0),
                        )
                        .optional()?;
                    *line_idx += 1;

                    if let Some(rid) = target_rowid {
                        tx.execute(
                            "UPDATE transaction_items SET cogs_paise = ?1, unit_cost_paise = ?2 WHERE rowid = ?3",
                            params![cogs, eff_unit, rid],
                        )?;
                    }

                    let (sum_cogs, is_non_billable): (i64, bool) = tx.query_row(
                        "SELECT COALESCE((SELECT SUM(COALESCE(cogs_paise,0)) FROM transaction_items WHERE transaction_id = ?1), 0),
                                doc_kind IN ('FREE_SAMPLE', 'REPAIR_OUT', 'WARRANTY_SWAP')
                         FROM transactions WHERE id = ?1",
                        params![tx_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    let uncosted_rem: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM transaction_items WHERE transaction_id = ?1 AND item_id IS NOT NULL AND cogs_paise IS NULL",
                            params![tx_id],
                            |r| r.get(0),
                        )
                        .unwrap_or(0);
                    let new_cost_status = if uncosted_rem == 0 { "COSTED" } else { "PARTIAL_COST" };
                    tx.execute(
                        "UPDATE transactions
                         SET total_cogs_paise = ?1,
                             gross_profit_paise = CASE WHEN ?2 THEN 0 ELSE subtotal_paise - ?1 END,
                             cost_status = ?3,
                             updated_at = ?4
                         WHERE id = ?5",
                        params![sum_cogs, is_non_billable, new_cost_status, now, tx_id],
                    )?;

                    // Keep active double-entry GL COGS & Inventory lines aligned with replayed COGS
                    let active_je: Option<(String, String)> = tx
                        .query_row(
                            "SELECT id, source_type FROM journal_entries
                             WHERE source_id = ?1 AND source_type IN ('SALE', 'FREE_SAMPLE', 'REPAIR_OUT', 'WARRANTY_SWAP')
                               AND is_reversed = 0
                             LIMIT 1",
                            params![tx_id],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    if let Some((je_id, src_type)) = active_je {
                        let cost_dr_acc = match src_type.as_str() {
                            "FREE_SAMPLE" => crate::services::accounting::ACC_OPEX_MARKETING,
                            "REPAIR_OUT" | "WARRANTY_SWAP" => crate::services::accounting::ACC_DAMAGED_LOSS,
                            _ => crate::services::accounting::ACC_COGS,
                        };
                        tx.execute(
                            "DELETE FROM journal_lines
                             WHERE entry_id = ?1 AND account_id IN (?2, ?3)",
                            params![je_id, cost_dr_acc, crate::services::accounting::ACC_INVENTORY],
                        )?;
                        if sum_cogs > 0 {
                            tx.execute(
                                "INSERT INTO journal_lines (id, entry_id, account_id, debit_paise, credit_paise)
                                 VALUES (?1, ?2, ?3, ?4, 0)",
                                params![Uuid::new_v4().to_string(), je_id, cost_dr_acc, sum_cogs],
                            )?;
                            tx.execute(
                                "INSERT INTO journal_lines (id, entry_id, account_id, debit_paise, credit_paise)
                                 VALUES (?1, ?2, ?3, 0, ?4)",
                                params![Uuid::new_v4().to_string(), je_id, crate::services::accounting::ACC_INVENTORY, sum_cogs],
                            )?;
                        }
                        if uncosted_rem == 0 {
                            tx.execute(
                                "UPDATE journal_entries SET is_complete_cost = 1 WHERE id = ?1",
                                params![je_id],
                            )?;
                        }
                    }
                }
            }
        }
    }

    // Update SKU master state
    tx.execute(
        "UPDATE inventory_items
         SET current_stock_milli = ?1, avg_cost_paise = ?2, total_stock_value_paise = ?3,
             version = version + 1, updated_at = ?4
         WHERE id = ?5",
        params![running_qty, running_avg, running_val, now, item_id],
    )?;

    Ok(())
}

// ── Unit tests ───────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mwa_basic() {
        // 100 fans @ ₹700 (70,000 paise) -> asset ₹70,000 (7,000,000 paise)
        // Purchase 50 fans @ ₹800 (80,000 paise) -> added ₹40,000 (4,000,000 paise)
        // New total = ₹110,000 for 150 fans -> ₹733.33 / fan (73,333 paise)
        let new_avg = compute_mwa_avg_cost(7_000_000, 100_000, 4_000_000, 50_000);
        assert_eq!(new_avg, 73_333);
    }

    #[test]
    fn test_cogs_full_sellout_zero_drift() {
        let cogs = compute_cogs_mwa(7_000_000, 100_000, 100_000);
        assert_eq!(cogs, 7_000_000);
    }

    #[test]
    fn test_cogs_partial() {
        let cogs = compute_cogs_mwa(7_000_000, 100_000, 60_000);
        assert_eq!(cogs, 4_200_000);
    }

    #[test]
    fn test_cogs_odd_paise_half_up() {
        let cogs = compute_cogs_mwa(100, 3_000, 2_000);
        assert_eq!(cogs, 67);
    }

    #[test]
    fn test_cogs_zero_stock() {
        assert_eq!(compute_cogs_mwa(0, 0, 1_000), 0);
    }
}
