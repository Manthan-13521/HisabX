//! Inventory & Stock service — CRUD, IN/OUT movements, MWA/FIFO costing integration,
//! optimistic concurrency, opening cost confirmation, and audit log.
//!
//! Quantities are stored as integer `i64` milli-units (`1000` = `1.000` unit).

use crate::error::{AppError, AppResult};
use crate::models::{
    AssignLegacyCostInput, CreateStockItemInput, CreateStockItemV2Input, InventoryItemRecord,
    InventoryKpis, InventoryMovementRecord, InventoryPageResponse, PaginatedResponse,
    StockMovementInput, StockMovementV2Input, UpdateStockItemInput, UpdateStockItemV2Input,
};
use crate::services::costing::{
    apply_stock_movement_in_tx as costing_apply_in_tx, assign_legacy_opening_cost_in_tx,
    record_opening_stock_in_tx, replay_item_chronology_in_tx,
    StockMovementInput as CostingMovementInput,
};
use crate::services::{ist_today_range_ms, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension};

const VALID_REASONS: &[&str] = &[
    "OPENING_STOCK",
    "PURCHASE",
    "SALE",
    "CONSUMPTION",
    "DAMAGE",
    "WASTAGE",
    "RETURN",
    "ADJUSTMENT",
    "SALES_RETURN",
    "SALES_RETURN_DAMAGED",
    "PURCHASE_RETURN",
    "PRODUCTION",
    "REVERSAL",
];

const VALID_ITEM_TYPES: &[&str] = &[
    "FINISHED_GOOD",
    "RAW_MATERIAL",
    "COMPONENT",
    "CONSUMABLE",
    "PACKAGING",
    "TRADED_GOOD",
    "SERVICE",
    "OTHER",
];

fn validate_reason(reason: &str) -> AppResult<String> {
    let norm = reason.trim().to_uppercase();
    if VALID_REASONS.contains(&norm.as_str()) {
        Ok(norm)
    } else {
        Err(AppError::Validation(format!(
            "Invalid stock reason '{}'. Expected one of: {}",
            reason,
            VALID_REASONS.join(", ")
        )))
    }
}

fn validate_item_type(raw: &str) -> AppResult<String> {
    let norm = raw.trim().to_uppercase();
    if VALID_ITEM_TYPES.contains(&norm.as_str()) {
        Ok(norm)
    } else {
        Err(AppError::Validation(format!(
            "Invalid item type '{}'",
            raw
        )))
    }
}

pub fn get_inventory_item(conn: &Connection, id: &str) -> AppResult<InventoryItemRecord> {
    conn.query_row(
        "SELECT id, name, sku, category, unit, current_stock_milli, COALESCE(reserved_stock_milli, 0),
                minimum_stock_milli, version, updated_at,
                item_type, hsn_code, default_gst_bps, default_sell_price_paise, avg_cost_paise, total_stock_value_paise
         FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        [id],
        |r| {
            let cur: i64 = r.get(5)?;
            let res: i64 = r.get(6)?;
            Ok(InventoryItemRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                sku: r.get(2)?,
                category: r.get(3)?,
                unit: r.get(4)?,
                current_stock_milli: cur,
                reserved_stock_milli: res,
                available_stock_milli: (cur - res).max(0),
                minimum_stock_milli: r.get(7)?,
                version: r.get(8)?,
                updated_at: r.get(9)?,
                item_type: r.get(10)?,
                hsn_code: r.get(11)?,
                default_gst_bps: r.get(12)?,
                default_sell_price_paise: r.get(13)?,
                avg_cost_paise: r.get(14)?,
                total_stock_value_paise: r.get(15)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound("Inventory item not found".into()))
}

pub fn get_inventory_page(
    conn: &Connection,
    search: Option<&str>,
    page: Option<i64>,
    limit: Option<i64>,
) -> AppResult<InventoryPageResponse> {
    let page = page.unwrap_or(1).max(1);
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let mut clauses = vec!["is_archived = 0".to_string()];
    let mut bind_vals: Vec<SqlValue> = Vec::new();
    if let Some(s) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", s.to_lowercase());
        let p1 = bind_vals.len() + 1;
        let p2 = bind_vals.len() + 2;
        let p3 = bind_vals.len() + 3;
        clauses.push(format!(
            "(name_lower LIKE ?{p1} OR LOWER(sku) LIKE ?{p2} OR category_lower LIKE ?{p3})"
        ));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(pat.clone()));
        bind_vals.push(SqlValue::Text(pat));
    }

    let where_sql = format!("WHERE {}", clauses.join(" AND "));
    let count_sql = format!("SELECT COUNT(*) FROM inventory_items {where_sql}");
    let total: i64 = conn.query_row(
        &count_sql,
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let sql = format!(
        "SELECT id, name, sku, category, unit, current_stock_milli, COALESCE(reserved_stock_milli, 0),
                minimum_stock_milli, version, updated_at,
                item_type, hsn_code, default_gst_bps, default_sell_price_paise, avg_cost_paise, total_stock_value_paise
         FROM inventory_items
         {where_sql}
         ORDER BY updated_at DESC, name_lower ASC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let items = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            let cur: i64 = r.get(5)?;
            let res: i64 = r.get(6)?;
            Ok(InventoryItemRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                sku: r.get(2)?,
                category: r.get(3)?,
                unit: r.get(4)?,
                current_stock_milli: cur,
                reserved_stock_milli: res,
                available_stock_milli: (cur - res).max(0),
                minimum_stock_milli: r.get(7)?,
                version: r.get(8)?,
                updated_at: r.get(9)?,
                item_type: r.get(10)?,
                hsn_code: r.get(11)?,
                default_gst_bps: r.get(12)?,
                default_sell_price_paise: r.get(13)?,
                avg_cost_paise: r.get(14)?,
                total_stock_value_paise: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let (
        total_products,
        healthy,
        near_minimum,
        low_stock,
        out_of_stock,
        total_stock_value_paise,
        uncosted_items_count,
    ): (i64, i64, i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT
            COUNT(*),
            COALESCE(SUM(CASE WHEN current_stock_milli > 0 AND current_stock_milli >= (minimum_stock_milli * 125 / 100) THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN current_stock_milli > 0 AND current_stock_milli >= minimum_stock_milli AND current_stock_milli < (minimum_stock_milli * 125 / 100) THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN current_stock_milli > 0 AND current_stock_milli < minimum_stock_milli THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN current_stock_milli <= 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(total_stock_value_paise), 0),
            COALESCE(SUM(CASE WHEN current_stock_milli > 0 AND total_stock_value_paise = 0 THEN 1 ELSE 0 END), 0)
         FROM inventory_items WHERE is_archived = 0",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    )?;

    let (day_start, now_ms) = ist_today_range_ms(Utc::now());
    let todays_consumption_milli: i64 = conn.query_row(
        "SELECT COALESCE(SUM(quantity_milli), 0)
         FROM inventory_transactions
         WHERE action = 'STOCK_OUT' AND created_at_epoch_ms BETWEEN ?1 AND ?2",
        params![day_start, now_ms],
        |r| r.get(0),
    )?;

    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    Ok(InventoryPageResponse {
        items,
        kpis: InventoryKpis {
            total_products,
            healthy,
            near_minimum,
            low_stock,
            out_of_stock,
            todays_consumption_milli,
            total_stock_value_paise,
            uncosted_items_count,
        },
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn create_inventory_item(
    conn: &mut Connection,
    input: CreateStockItemInput,
) -> AppResult<InventoryItemRecord> {
    let tx = conn.transaction()?;
    let item = create_inventory_item_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(item)
}

pub fn create_inventory_item_in_tx(
    conn: &Connection,
    input: CreateStockItemInput,
) -> AppResult<InventoryItemRecord> {
    let name = input.name.trim().to_string();
    let sku = input.sku.trim().to_uppercase();
    let unit = input.unit.trim().to_string();
    if name.is_empty() || name.len() > 150 {
        return Err(AppError::Validation("Product name must be 1-150 chars".into()));
    }
    if sku.is_empty() || sku.len() > 60 {
        return Err(AppError::Validation("SKU must be 1-60 chars".into()));
    }
    if unit.is_empty() || unit.len() > 30 {
        return Err(AppError::Validation("Unit must be 1-30 chars".into()));
    }
    if input.minimum_stock_milli < 0 {
        return Err(AppError::Validation(
            "Minimum stock threshold cannot be negative".into(),
        ));
    }
    let category = input
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("General")
        .to_string();

    let id = uuid::Uuid::new_v4().to_string();
    let now_str = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO inventory_items (
            id, name, name_lower, sku, category, category_lower, unit,
            current_stock_milli, minimum_stock_milli, version, is_archived, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, 1, 0, ?9, ?9)",
        params![
            id,
            name,
            name.to_lowercase(),
            sku,
            category,
            category.to_lowercase(),
            unit,
            input.minimum_stock_milli,
            now_str
        ],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('STOCK_ITEM_CREATED', 'inventory_items', ?1, ?2, ?3)",
        params![
            id,
            serde_json::json!({ "name": name, "sku": sku }).to_string(),
            now_str
        ],
    )?;

    get_inventory_item(conn, &id)
}

pub fn create_inventory_item_v2(
    conn: &mut Connection,
    input: CreateStockItemV2Input,
) -> AppResult<InventoryItemRecord> {
    let item_type = match input.item_type.as_deref() {
        Some(t) if !t.trim().is_empty() => validate_item_type(t)?,
        _ => "FINISHED_GOOD".to_string(),
    };
    let hsn_code = input.hsn_code.as_deref().unwrap_or("").trim().to_string();
    let default_gst_bps = input.default_gst_bps.unwrap_or(0).clamp(0, 10_000);
    let default_sell_price_paise = input.default_sell_price_paise.unwrap_or(0).max(0);

    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let created = create_inventory_item_in_tx(
        &tx,
        CreateStockItemInput {
            name: input.name,
            sku: input.sku,
            category: input.category,
            unit: input.unit,
            minimum_stock_milli: input.minimum_stock_milli,
        },
    )?;

    tx.execute(
        "UPDATE inventory_items
         SET item_type = ?1, hsn_code = ?2, default_gst_bps = ?3, default_sell_price_paise = ?4
         WHERE id = ?5",
        params![
            item_type,
            hsn_code,
            default_gst_bps,
            default_sell_price_paise,
            created.id
        ],
    )?;

    if let Some(opening_qty) = input.opening_stock_milli {
        if opening_qty > 0 {
            let cost = input.opening_unit_cost_paise.unwrap_or(0).max(0);
            let (d_str, d_ms) = parse_tx_date(None)?;
            record_opening_stock_in_tx(&tx, &created.id, opening_qty, cost, &d_str, d_ms)?;
        }
    }

    tx.commit()?;
    get_inventory_item(conn, &created.id)
}

pub fn update_inventory_item(
    conn: &mut Connection,
    input: UpdateStockItemInput,
) -> AppResult<InventoryItemRecord> {
    update_inventory_item_v2(
        conn,
        UpdateStockItemV2Input {
            id: input.id,
            name: input.name,
            category: input.category,
            unit: input.unit,
            minimum_stock_milli: input.minimum_stock_milli,
            item_type: None,
            hsn_code: None,
            default_gst_bps: None,
            default_sell_price_paise: None,
        },
    )
}

pub fn update_inventory_item_v2(
    conn: &mut Connection,
    input: UpdateStockItemV2Input,
) -> AppResult<InventoryItemRecord> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let rec = update_inventory_item_v2_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn update_inventory_item_v2_in_tx(
    conn: &Connection,
    input: UpdateStockItemV2Input,
) -> AppResult<InventoryItemRecord> {
    let existing = get_inventory_item(conn, &input.id)?;
    let name = input
        .name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(existing.name);
    let category = input
        .category
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(existing.category);
    let unit = input
        .unit
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(existing.unit);
    let min_stock = input
        .minimum_stock_milli
        .unwrap_or(existing.minimum_stock_milli);
    if min_stock < 0 {
        return Err(AppError::Validation(
            "Minimum stock threshold cannot be negative".into(),
        ));
    }
    let item_type = match input.item_type.as_deref() {
        Some(t) if !t.trim().is_empty() => validate_item_type(t)?,
        _ => existing.item_type,
    };
    let hsn_code = input.hsn_code.unwrap_or(existing.hsn_code).trim().to_string();
    let default_gst_bps = input
        .default_gst_bps
        .unwrap_or(existing.default_gst_bps)
        .clamp(0, 10_000);
    let default_sell_price_paise = input
        .default_sell_price_paise
        .unwrap_or(existing.default_sell_price_paise)
        .max(0);

    let now_str = Utc::now().to_rfc3339();
    conn.execute(
        "UPDATE inventory_items
         SET name = ?1, name_lower = ?2, category = ?3, category_lower = ?4,
             unit = ?5, minimum_stock_milli = ?6,
             item_type = ?7, hsn_code = ?8, default_gst_bps = ?9, default_sell_price_paise = ?10,
             updated_at = ?11
         WHERE id = ?12 AND is_archived = 0",
        params![
            name,
            name.to_lowercase(),
            category,
            category.to_lowercase(),
            unit,
            min_stock,
            item_type,
            hsn_code,
            default_gst_bps,
            default_sell_price_paise,
            now_str,
            input.id
        ],
    )?;
    get_inventory_item(conn, &input.id)
}

pub fn assign_legacy_opening_cost(
    conn: &mut Connection,
    input: AssignLegacyCostInput,
) -> AppResult<InventoryItemRecord> {
    let (d_str, d_ms) = parse_tx_date(input.date.as_deref())?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    assign_legacy_opening_cost_in_tx(&tx, &input.item_id, input.unit_cost_paise, &d_str, d_ms)?;
    tx.commit()?;
    get_inventory_item(conn, &input.item_id)
}

fn apply_stock_movement_v2(
    conn: &mut Connection,
    input: StockMovementV2Input,
    is_in: bool,
) -> AppResult<InventoryItemRecord> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let item = apply_stock_movement_v2_in_tx(&tx, input, is_in)?;
    tx.commit()?;
    Ok(item)
}

pub fn apply_stock_movement_v2_in_tx(
    tx: &Connection,
    input: StockMovementV2Input,
    is_in: bool,
) -> AppResult<InventoryItemRecord> {
    if input.quantity_milli <= 0 {
        return Err(AppError::Validation(
            "Movement quantity must be greater than 0".into(),
        ));
    }
    let reason = validate_reason(&input.reason)?;
    let notes = input
        .notes
        .unwrap_or_default()
        .trim()
        .chars()
        .take(500)
        .collect::<String>();

    let row: Option<(String, i64, i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT name, current_stock_milli, COALESCE(reserved_stock_milli, 0), version, avg_cost_paise, total_stock_value_paise
             FROM inventory_items WHERE id = ?1 AND is_archived = 0",
            [&input.item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((item_name, cur_phy, cur_res, cur_version, cur_avg_cost, prior_val)) = row else {
        return Err(AppError::NotFound("Inventory item not found".into()));
    };

    if let Some(expected) = input.expected_version {
        if expected != cur_version {
            return Err(AppError::Conflict(format!(
                "Stock version mismatch (expected {}, current {}). Please refresh and retry.",
                expected, cur_version
            )));
        }
    }

    if !is_in {
        let allow_neg: i64 = tx
            .query_row(
                "SELECT COALESCE(allow_negative_stock, 0) FROM business_profile WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let avail = cur_phy - cur_res;
        if allow_neg == 0 && avail < input.quantity_milli {
            return Err(AppError::InsufficientStock(format!(
                "Insufficient available stock for '{}': requested {:.3}, available {:.3} ({:.3} physical, {:.3} reserved).",
                item_name,
                input.quantity_milli as f64 / 1000.0,
                avail.max(0) as f64 / 1000.0,
                cur_phy as f64 / 1000.0,
                cur_res as f64 / 1000.0
            )));
        }
    }

    let (mv_date, mv_epoch) = parse_tx_date(input.date.as_deref())?;
    let prior_max: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
            params![input.item_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let unit_cost = if is_in {
        input.unit_cost_paise.unwrap_or(cur_avg_cost).max(0)
    } else {
        0
    };

    let cost_res = costing_apply_in_tx(
        tx,
        CostingMovementInput {
            item_id: input.item_id.clone(),
            qty_milli_delta: if is_in {
                input.quantity_milli
            } else {
                -input.quantity_milli
            },
            unit_cost_paise: unit_cost,
            exact_value_paise: None,
            linked_tx_id: None,
            reason: reason.clone(),
            movement_date: mv_date.clone(),
            movement_date_epoch_ms: mv_epoch,
            notes,
        },
    )?;

    if prior_max > mv_epoch {
        replay_item_chronology_in_tx(tx, &input.item_id)?;
    }

    // Post GL entry for standalone stock adjustments/opening/damage/wastage
    let gl_amt = if is_in {
        (cost_res.stock_value_after_paise - prior_val).max(0)
    } else {
        cost_res.cogs_paise
    };
    if gl_amt > 0 {
        let je_uid = uuid::Uuid::new_v4().to_string();
        let (dr_acc, cr_acc) = if is_in {
            let cr = if reason == "OPENING_STOCK" {
                crate::services::accounting::ACC_OPENING_EQUITY
            } else {
                crate::services::accounting::ACC_INV_ADJ
            };
            (crate::services::accounting::ACC_INVENTORY, cr)
        } else {
            let dr = match reason.as_str() {
                "DAMAGE" | "WASTAGE" => crate::services::accounting::ACC_DAMAGED_LOSS,
                "CONSUMPTION" => crate::services::accounting::ACC_WIP,
                "SALE" => crate::services::accounting::ACC_COGS,
                _ => crate::services::accounting::ACC_INV_ADJ,
            };
            (dr, crate::services::accounting::ACC_INVENTORY)
        };
        crate::services::accounting::post_journal_entry_in_tx(
            tx,
            crate::services::accounting::PostJournalInput {
                entry_date: mv_date,
                entry_date_epoch_ms: mv_epoch,
                source_type: "STOCK_MOVEMENT".into(),
                source_id: Some(input.item_id.clone()),
                narration: format!("Stock {} ({}) — {}", if is_in { "In" } else { "Out" }, reason, item_name),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_stk_{}_{}", input.item_id, je_uid)),
                lines: vec![
                    crate::services::accounting::JournalLineInput::debit(dr_acc, None, gl_amt),
                    crate::services::accounting::JournalLineInput::credit(cr_acc, None, gl_amt),
                ],
            },
        )?;
    }

    get_inventory_item(tx, &input.item_id)
}

pub fn apply_stock_movement_in_tx(
    conn: &Connection,
    input: StockMovementInput,
    is_in: bool,
) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_v2_in_tx(
        conn,
        StockMovementV2Input {
            item_id: input.item_id,
            quantity_milli: input.quantity_milli,
            unit_cost_paise: None,
            reason: input.reason,
            notes: input.notes,
            date: None,
            expected_version: input.expected_version,
        },
        is_in,
    )
}

pub fn stock_in(conn: &mut Connection, input: StockMovementInput) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_v2(
        conn,
        StockMovementV2Input {
            item_id: input.item_id,
            quantity_milli: input.quantity_milli,
            unit_cost_paise: None,
            reason: input.reason,
            notes: input.notes,
            date: None,
            expected_version: input.expected_version,
        },
        true,
    )
}

pub fn stock_out(conn: &mut Connection, input: StockMovementInput) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_v2(
        conn,
        StockMovementV2Input {
            item_id: input.item_id,
            quantity_milli: input.quantity_milli,
            unit_cost_paise: None,
            reason: input.reason,
            notes: input.notes,
            date: None,
            expected_version: input.expected_version,
        },
        false,
    )
}

pub fn stock_in_v2(
    conn: &mut Connection,
    input: StockMovementV2Input,
) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_v2(conn, input, true)
}

pub fn stock_out_v2(
    conn: &mut Connection,
    input: StockMovementV2Input,
) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_v2(conn, input, false)
}

pub fn stock_in_in_tx(
    conn: &Connection,
    input: StockMovementInput,
) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_in_tx(conn, input, true)
}

pub fn stock_out_in_tx(
    conn: &Connection,
    input: StockMovementInput,
) -> AppResult<InventoryItemRecord> {
    apply_stock_movement_in_tx(conn, input, false)
}

pub fn get_movement_history(
    conn: &Connection,
    item_id: Option<&str>,
    page: Option<i64>,
    limit: Option<i64>,
) -> AppResult<PaginatedResponse<InventoryMovementRecord>> {
    let page = page.unwrap_or(1).max(1);
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let (where_sql, bind_vals): (String, Vec<SqlValue>) =
        if let Some(id) = item_id.map(str::trim).filter(|s| !s.is_empty()) {
            (
                "WHERE it.item_id = ?1".to_string(),
                vec![SqlValue::Text(id.to_string())],
            )
        } else {
            (String::new(), Vec::new())
        };

    let count_sql = format!("SELECT COUNT(*) FROM inventory_transactions it {where_sql}");
    let total: i64 = conn.query_row(
        &count_sql,
        rusqlite::params_from_iter(bind_vals.iter()),
        |r| r.get(0),
    )?;

    let mut page_params = bind_vals;
    let lim_idx = page_params.len() + 1;
    let off_idx = page_params.len() + 2;
    page_params.push(SqlValue::Integer(limit));
    page_params.push(SqlValue::Integer(offset));

    let sql = format!(
        "SELECT it.id, it.txn_code, it.item_id, ii.name, it.action, it.reason,
                it.quantity_milli, it.previous_stock_milli, it.new_stock_milli,
                it.notes, it.created_at, it.tx_date, it.unit_cost_paise,
                it.value_delta_paise, it.stock_value_after_paise, it.linked_transaction_id
         FROM inventory_transactions it
         JOIN inventory_items ii ON ii.id = it.item_id
         {where_sql}
         ORDER BY it.created_at_epoch_ms DESC, it.id DESC
         LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );

    let mut stmt = conn.prepare(&sql)?;
    let data = stmt
        .query_map(rusqlite::params_from_iter(page_params.iter()), |r| {
            Ok(InventoryMovementRecord {
                id: r.get(0)?,
                txn_code: r.get(1)?,
                item_id: r.get(2)?,
                item_name: r.get(3)?,
                action: r.get(4)?,
                reason: r.get(5)?,
                quantity_milli: r.get(6)?,
                previous_stock_milli: r.get(7)?,
                new_stock_milli: r.get(8)?,
                notes: r.get(9)?,
                created_at: r.get(10)?,
                tx_date: r.get(11)?,
                unit_cost_paise: r.get(12)?,
                value_delta_paise: r.get(13)?,
                stock_value_after_paise: r.get(14)?,
                linked_transaction_id: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let total_pages = if total == 0 {
        1
    } else {
        (total + limit - 1) / limit
    };

    Ok(PaginatedResponse {
        data,
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn archive_inventory_item(conn: &Connection, item_id: &str) -> AppResult<()> {
    let now_str = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE inventory_items SET is_archived = 1, updated_at = ?1 WHERE id = ?2 AND is_archived = 0",
        params![now_str, item_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(
            "Inventory item not found or already archived".into(),
        ));
    }
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('STOCK_ITEM_ARCHIVED', 'inventory_items', ?1, '{}', ?2)",
        params![item_id, now_str],
    )?;
    Ok(())
}
