// ============================================================
// src-tauri/src/services/manufacturing.rs
// Reusable BOMs, Production Batches, WIP & Finished Costing (V1.3)
// Zero artificial profit/revenue — strict inventory value transfer.
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::accounting::{
    post_journal_entry_in_tx, reverse_journal_by_source_in_tx, JournalLineInput, PostJournalInput,
    ACC_CASH, ACC_INVENTORY, ACC_INV_ADJ, ACC_MFG_ABSORBED, ACC_WAGES_PAYABLE, ACC_WIP,
};
use crate::services::costing::{
    apply_stock_movement_in_tx, half_up_div, replay_item_chronology_in_tx, StockMovementInput,
};
use crate::services::parse_tx_date;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomItemInput {
    pub material_item_id: String,
    pub qty_per_batch_milli: i64,
    pub default_scrap_pct_bps: Option<i64>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBomInput {
    pub finished_item_id: String,
    pub name: String,
    pub output_qty_milli: i64,
    pub standard_labour_paise: Option<i64>,
    pub standard_overhead_paise: Option<i64>,
    pub notes: Option<String>,
    pub items: Vec<BomItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBomInput {
    pub id: String,
    pub name: String,
    pub output_qty_milli: i64,
    pub standard_labour_paise: i64,
    pub standard_overhead_paise: i64,
    pub notes: Option<String>,
    pub items: Vec<BomItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomItemView {
    pub id: String,
    pub bom_id: String,
    pub material_item_id: String,
    pub material_name: String,
    pub material_sku: String,
    pub material_unit: String,
    pub qty_per_batch_milli: i64,
    pub default_scrap_pct_bps: i64,
    pub current_avg_cost_paise: i64,
    pub physical_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub available_stock_milli: i64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomRecord {
    pub id: String,
    pub finished_item_id: String,
    pub finished_item_name: String,
    pub finished_item_sku: String,
    pub finished_item_unit: String,
    pub name: String,
    pub output_qty_milli: i64,
    pub standard_labour_paise: i64,
    pub standard_overhead_paise: i64,
    pub notes: String,
    pub is_active: bool,
    pub estimated_material_cost_paise: i64,
    pub estimated_unit_cost_paise: i64,
    pub items: Vec<BomItemView>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomMaterialAvailabilityRow {
    pub material_item_id: String,
    pub material_name: String,
    pub material_sku: String,
    pub material_unit: String,
    pub required_qty_milli: i64,
    pub physical_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub available_stock_milli: i64,
    pub shortage_milli: i64,
    pub avg_cost_paise: i64,
    pub estimated_cost_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomAvailabilityCheck {
    pub bom_id: String,
    pub planned_qty_milli: i64,
    pub all_materials_available: bool,
    pub estimated_material_cost_paise: i64,
    pub estimated_labour_paise: i64,
    pub estimated_overhead_paise: i64,
    pub estimated_total_cost_paise: i64,
    pub estimated_unit_cost_paise: i64,
    pub materials: Vec<BomMaterialAvailabilityRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionConsumptionInput {
    pub material_item_id: String,
    pub planned_qty_milli: i64,
    pub actual_qty_milli: i64,
    pub wastage_qty_milli: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProductionBatchInput {
    pub bom_id: Option<String>,
    pub finished_item_id: String,
    pub batch_date: Option<String>,
    /// "DRAFT" | "START_WIP" | "PRODUCE_NOW"
    pub mode: Option<String>,
    pub planned_qty_milli: i64,
    pub good_qty_milli: Option<i64>,
    pub wastage_qty_milli: Option<i64>,
    pub damaged_qty_milli: Option<i64>,
    pub scrap_qty_milli: Option<i64>,
    pub scrap_recovery_paise: Option<i64>,
    pub labour_cost_paise: Option<i64>,
    pub overhead_cost_paise: Option<i64>,
    /// "ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR"
    pub labour_source: Option<String>,
    pub consumptions: Vec<ProductionConsumptionInput>,
    pub notes: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteProductionBatchInput {
    pub batch_id: String,
    pub good_qty_milli: i64,
    pub wastage_qty_milli: Option<i64>,
    pub damaged_qty_milli: Option<i64>,
    pub scrap_qty_milli: Option<i64>,
    pub scrap_recovery_paise: Option<i64>,
    pub labour_cost_paise: Option<i64>,
    pub overhead_cost_paise: Option<i64>,
    pub labour_source: Option<String>,
    pub completion_date: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionConsumptionRecord {
    pub id: String,
    pub batch_id: String,
    pub material_item_id: String,
    pub material_name: String,
    pub material_sku: String,
    pub material_unit: String,
    pub planned_qty_milli: i64,
    pub actual_qty_milli: i64,
    pub wastage_qty_milli: i64,
    pub unit_cost_paise: i64,
    pub total_cost_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionBatchRecord {
    pub id: String,
    pub batch_no: String,
    pub bom_id: Option<String>,
    pub finished_item_id: String,
    pub finished_item_name: String,
    pub finished_item_sku: String,
    pub finished_item_unit: String,
    pub batch_date: String,
    pub status: String,
    pub planned_qty_milli: i64,
    pub good_qty_milli: i64,
    pub wastage_qty_milli: i64,
    pub damaged_qty_milli: i64,
    pub scrap_qty_milli: i64,
    pub scrap_recovery_paise: i64,
    pub estimated_material_cost_paise: i64,
    pub actual_material_cost_paise: i64,
    pub labour_cost_paise: i64,
    pub overhead_cost_paise: i64,
    pub total_actual_cost_paise: i64,
    pub unit_finished_cost_paise: i64,
    pub labour_source: String,
    pub is_reversed: bool,
    pub notes: String,
    pub consumptions: Vec<ProductionConsumptionRecord>,
    pub created_at: String,
    pub updated_at: String,
}

fn validate_bom_lines(finished_item_id: &str, items: &[BomItemInput]) -> AppResult<()> {
    if items.is_empty() || items.len() > 100 {
        return Err(AppError::Validation(
            "BOM must have between 1 and 100 material lines.".into(),
        ));
    }
    let mut seen = HashSet::new();
    for it in items {
        if it.material_item_id == finished_item_id {
            return Err(AppError::Validation(
                "A product cannot consume itself as a raw material in its own BOM.".into(),
            ));
        }
        if !seen.insert(it.material_item_id.clone()) {
            return Err(AppError::Validation(
                "Duplicate raw material in BOM. Combine quantities onto a single line.".into(),
            ));
        }
        if it.qty_per_batch_milli <= 0 {
            return Err(AppError::Validation(
                "Material quantity per batch must be positive.".into(),
            ));
        }
        let scrap = it.default_scrap_pct_bps.unwrap_or(0);
        if !(0..=5000).contains(&scrap) {
            return Err(AppError::Validation(
                "Default scrap percentage must be between 0% and 50%.".into(),
            ));
        }
    }
    Ok(())
}

fn ensure_no_bom_cycle_in_tx(
    tx: &Connection,
    finished_item_id: &str,
    items: &[BomItemInput],
) -> AppResult<()> {
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue: Vec<String> = items.iter().map(|it| it.material_item_id.clone()).collect();
    while let Some(mat_id) = queue.pop() {
        if mat_id == finished_item_id {
            return Err(AppError::Validation(
                "Circular Bill of Materials detected: a component recipe cycles back to this finished product.".into(),
            ));
        }
        if !visited.insert(mat_id.clone()) {
            continue;
        }
        let mut stmt = tx.prepare(
            "SELECT bi.material_item_id
             FROM boms b
             JOIN bom_items bi ON bi.bom_id = b.id
             WHERE b.finished_item_id = ?1 AND b.is_active = 1",
        )?;
        let subs = stmt
            .query_map(params![mat_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for s in subs {
            queue.push(s);
        }
    }
    Ok(())
}

pub fn create_bom(conn: &mut Connection, input: CreateBomInput) -> AppResult<BomRecord> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.len() > 160 {
        return Err(AppError::Validation(
            "BOM recipe name must be 1 to 160 characters.".into(),
        ));
    }
    if input.output_qty_milli <= 0 {
        return Err(AppError::Validation(
            "BOM output quantity must be positive.".into(),
        ));
    }
    let std_labour = input.standard_labour_paise.unwrap_or(0);
    let std_overhead = input.standard_overhead_paise.unwrap_or(0);
    if std_labour < 0 || std_overhead < 0 {
        return Err(AppError::Validation(
            "Standard labour and overhead costs cannot be negative.".into(),
        ));
    }
    validate_bom_lines(&input.finished_item_id, &input.items)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let finished_exists: bool = tx.query_row(
        "SELECT COUNT(*) > 0 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        params![input.finished_item_id],
        |r| r.get(0),
    )?;
    if !finished_exists {
        return Err(AppError::NotFound("Finished product not found.".into()));
    }
    // BOM cycle integrity is enforced at BOM creation/update time.
    ensure_no_bom_cycle_in_tx(&tx, &input.finished_item_id, &input.items)?;

    let bom_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO boms (
            id, finished_item_id, name, output_qty_milli,
            standard_labour_paise, standard_overhead_paise,
            notes, is_active, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)",
        params![
            bom_id,
            input.finished_item_id,
            name,
            input.output_qty_milli,
            std_labour,
            std_overhead,
            input.notes.unwrap_or_default().trim(),
            now
        ],
    )?;

    for it in input.items {
        let mat_exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
            params![it.material_item_id],
            |r| r.get(0),
        )?;
        if !mat_exists {
            return Err(AppError::NotFound(format!(
                "Material item '{}' not found.",
                it.material_item_id
            )));
        }
        tx.execute(
            "INSERT INTO bom_items (id, bom_id, material_item_id, qty_per_batch_milli, default_scrap_pct_bps, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                bom_id,
                it.material_item_id,
                it.qty_per_batch_milli,
                it.default_scrap_pct_bps.unwrap_or(0),
                it.notes.unwrap_or_default().trim()
            ],
        )?;
    }
    record_bom_revision_in_tx(&tx, &bom_id)?;

    tx.commit()?;
    get_bom_detail(conn, &bom_id)
}

fn record_bom_revision_in_tx(tx: &Connection, bom_id: &str) -> AppResult<()> {
    let row: (String, String, i64, i64, i64, String, String) = tx.query_row(
        "SELECT finished_item_id, name, output_qty_milli, standard_labour_paise, standard_overhead_paise, notes, updated_at
         FROM boms WHERE id = ?1",
        params![bom_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    )?;
    let next_rev: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(revision_no), 0) + 1 FROM bom_revisions WHERE bom_id = ?1",
            params![bom_id],
            |r| r.get(0),
        )
        .unwrap_or(1);
    let mut stmt = tx.prepare(
        "SELECT material_item_id, qty_per_batch_milli, default_scrap_pct_bps, notes
         FROM bom_items WHERE bom_id = ?1 ORDER BY rowid ASC",
    )?;
    let items_vec: Vec<serde_json::Value> = stmt
        .query_map(params![bom_id], |r| {
            Ok(serde_json::json!({
                "materialItemId": r.get::<_, String>(0)?,
                "qtyPerBatchMilli": r.get::<_, i64>(1)?,
                "defaultScrapPctBps": r.get::<_, i64>(2)?,
                "notes": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let items_json = serde_json::to_string(&items_vec).unwrap_or_else(|_| "[]".to_string());
    tx.execute(
        "INSERT INTO bom_revisions (
            id, bom_id, revision_no, finished_item_id, name, output_qty_milli,
            standard_labour_paise, standard_overhead_paise, items_json, notes, created_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            Uuid::new_v4().to_string(),
            bom_id,
            next_rev,
            row.0,
            row.1,
            row.2,
            row.3,
            row.4,
            items_json,
            row.5,
            row.6,
        ],
    )?;
    Ok(())
}

pub fn update_bom(conn: &mut Connection, input: UpdateBomInput) -> AppResult<BomRecord> {
    let name = input.name.trim().to_string();
    if name.is_empty() || name.len() > 160 {
        return Err(AppError::Validation(
            "BOM recipe name must be 1 to 160 characters.".into(),
        ));
    }
    if input.output_qty_milli <= 0 || input.standard_labour_paise < 0 || input.standard_overhead_paise < 0 {
        return Err(AppError::Validation(
            "Output quantity must be positive and costs non-negative.".into(),
        ));
    }

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let finished_id: Option<String> = tx
        .query_row(
            "SELECT finished_item_id FROM boms WHERE id = ?1",
            params![input.id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(finished_id) = finished_id else {
        return Err(AppError::NotFound("BOM recipe not found.".into()));
    };
    validate_bom_lines(&finished_id, &input.items)?;
    ensure_no_bom_cycle_in_tx(&tx, &finished_id, &input.items)?;
    for it in &input.items {
        let mat_exists: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
            params![it.material_item_id],
            |r| r.get(0),
        )?;
        if !mat_exists {
            return Err(AppError::NotFound(format!(
                "Material item '{}' not found or archived.",
                it.material_item_id
            )));
        }
    }

    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE boms
         SET name = ?1, output_qty_milli = ?2, standard_labour_paise = ?3, standard_overhead_paise = ?4,
             notes = ?5, updated_at = ?6
         WHERE id = ?7",
        params![
            name,
            input.output_qty_milli,
            input.standard_labour_paise,
            input.standard_overhead_paise,
            input.notes.unwrap_or_default().trim(),
            now,
            input.id
        ],
    )?;
    tx.execute("DELETE FROM bom_items WHERE bom_id = ?1", params![input.id])?;

    for it in input.items {
        tx.execute(
            "INSERT INTO bom_items (id, bom_id, material_item_id, qty_per_batch_milli, default_scrap_pct_bps, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                input.id,
                it.material_item_id,
                it.qty_per_batch_milli,
                it.default_scrap_pct_bps.unwrap_or(0),
                it.notes.unwrap_or_default().trim()
            ],
        )?;
    }
    record_bom_revision_in_tx(&tx, &input.id)?;
    tx.commit()?;
    get_bom_detail(conn, &input.id)
}

pub fn archive_bom(conn: &Connection, bom_id: &str) -> AppResult<()> {
    let changed = conn.execute(
        "UPDATE boms SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![Utc::now().to_rfc3339(), bom_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("BOM not found.".into()));
    }
    Ok(())
}

pub fn get_bom_detail(conn: &Connection, bom_id: &str) -> AppResult<BomRecord> {
    let row: Option<(String, String, String, String, String, String, i64, i64, i64, String, i64, String, String)> = conn
        .query_row(
            "SELECT b.id, b.finished_item_id, ii.name, ii.sku, ii.unit,
                    b.name, b.output_qty_milli, b.standard_labour_paise, b.standard_overhead_paise,
                    b.notes, b.is_active, b.created_at, b.updated_at
             FROM boms b
             JOIN inventory_items ii ON ii.id = b.finished_item_id
             WHERE b.id = ?1",
            params![bom_id],
            |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?,
                r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?,
            )),
        )
        .optional()?;
    let Some((id, fin_id, fin_name, fin_sku, fin_unit, name, out_qty, std_lab, std_oh, notes, active, ca, ua)) = row else {
        return Err(AppError::NotFound("BOM recipe not found.".into()));
    };

    let mut stmt = conn.prepare(
        "SELECT bi.id, bi.bom_id, bi.material_item_id, m.name, m.sku, m.unit,
                bi.qty_per_batch_milli, bi.default_scrap_pct_bps, m.avg_cost_paise,
                m.current_stock_milli, COALESCE(m.reserved_stock_milli, 0), bi.notes
         FROM bom_items bi
         JOIN inventory_items m ON m.id = bi.material_item_id
         WHERE bi.bom_id = ?1
         ORDER BY m.name_lower ASC",
    )?;
    let items = stmt
        .query_map(params![bom_id], |r| {
            let phy: i64 = r.get(9)?;
            let res: i64 = r.get(10)?;
            Ok(BomItemView {
                id: r.get(0)?,
                bom_id: r.get(1)?,
                material_item_id: r.get(2)?,
                material_name: r.get(3)?,
                material_sku: r.get(4)?,
                material_unit: r.get(5)?,
                qty_per_batch_milli: r.get(6)?,
                default_scrap_pct_bps: r.get(7)?,
                current_avg_cost_paise: r.get(8)?,
                physical_stock_milli: phy,
                reserved_stock_milli: res,
                available_stock_milli: (phy - res).max(0),
                notes: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let est_mat_cost: i64 = items
        .iter()
        .map(|it| {
            let gross_qty = half_up_div(
                (it.qty_per_batch_milli as i128) * (10_000 + it.default_scrap_pct_bps.max(0) as i128),
                10_000,
            );
            half_up_div((gross_qty as i128) * (it.current_avg_cost_paise as i128), 1000)
        })
        .sum();
    let est_total = est_mat_cost + std_lab + std_oh;
    let est_unit = half_up_div((est_total as i128) * 1000, out_qty.max(1) as i128);

    Ok(BomRecord {
        id,
        finished_item_id: fin_id,
        finished_item_name: fin_name,
        finished_item_sku: fin_sku,
        finished_item_unit: fin_unit,
        name,
        output_qty_milli: out_qty,
        standard_labour_paise: std_lab,
        standard_overhead_paise: std_oh,
        notes,
        is_active: active != 0,
        estimated_material_cost_paise: est_mat_cost,
        estimated_unit_cost_paise: est_unit,
        items,
        created_at: ca,
        updated_at: ua,
    })
}

pub fn list_boms(conn: &Connection, include_inactive: bool) -> AppResult<Vec<BomRecord>> {
    let sql = if include_inactive {
        "SELECT id FROM boms ORDER BY updated_at DESC"
    } else {
        "SELECT id FROM boms WHERE is_active = 1 ORDER BY updated_at DESC"
    };
    let mut stmt = conn.prepare(sql)?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_bom_detail(conn, &id)?);
    }
    Ok(out)
}

pub fn check_bom_availability(
    conn: &Connection,
    bom_id: &str,
    planned_qty_milli: i64,
) -> AppResult<BomAvailabilityCheck> {
    if planned_qty_milli <= 0 {
        return Err(AppError::Validation("Planned quantity must be positive.".into()));
    }
    let bom = get_bom_detail(conn, bom_id)?;
    let scale_num = planned_qty_milli as i128;
    let scale_den = bom.output_qty_milli.max(1) as i128;

    let mut all_ok = true;
    let mut est_mat_cost = 0i64;
    let mut materials = Vec::with_capacity(bom.items.len());

    for it in bom.items {
        let base_qty = half_up_div((it.qty_per_batch_milli as i128) * scale_num, scale_den).max(1);
        let req_qty = half_up_div(
            (base_qty as i128) * (10_000 + it.default_scrap_pct_bps.max(0) as i128),
            10_000,
        )
        .max(1);
        let est_cost = half_up_div((req_qty as i128) * (it.current_avg_cost_paise as i128), 1000);
        let shortage = (req_qty - it.available_stock_milli).max(0);
        if shortage > 0 {
            all_ok = false;
        }
        est_mat_cost += est_cost;
        materials.push(BomMaterialAvailabilityRow {
            material_item_id: it.material_item_id,
            material_name: it.material_name,
            material_sku: it.material_sku,
            material_unit: it.material_unit,
            required_qty_milli: req_qty,
            physical_stock_milli: it.physical_stock_milli,
            reserved_stock_milli: it.reserved_stock_milli,
            available_stock_milli: it.available_stock_milli,
            shortage_milli: shortage,
            avg_cost_paise: it.current_avg_cost_paise,
            estimated_cost_paise: est_cost,
        });
    }

    let est_labour = half_up_div((bom.standard_labour_paise as i128) * scale_num, scale_den);
    let est_oh = half_up_div((bom.standard_overhead_paise as i128) * scale_num, scale_den);
    let est_total = est_mat_cost + est_labour + est_oh;
    let est_unit = half_up_div((est_total as i128) * 1000, scale_num.max(1));

    Ok(BomAvailabilityCheck {
        bom_id: bom.id,
        planned_qty_milli,
        all_materials_available: all_ok,
        estimated_material_cost_paise: est_mat_cost,
        estimated_labour_paise: est_labour,
        estimated_overhead_paise: est_oh,
        estimated_total_cost_paise: est_total,
        estimated_unit_cost_paise: est_unit,
        materials,
    })
}

fn next_batch_no_in_tx(tx: &Connection, batch_date: &str) -> AppResult<String> {
    let seq: i64 = tx
        .query_row(
            "SELECT COALESCE(prod_next_seq, 1) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    tx.execute(
        "UPDATE business_profile SET prod_next_seq = COALESCE(prod_next_seq, 1) + 1 WHERE id = 1",
        [],
    )?;
    let compact_date: String = batch_date.chars().filter(|c| c.is_ascii_digit()).collect();
    Ok(format!("PB-{}-{:04}", compact_date, seq))
}

fn consume_materials_into_wip_in_tx(
    tx: &Connection,
    batch_id: &str,
    batch_no: &str,
    batch_date: &str,
    batch_epoch_ms: i64,
) -> AppResult<i64> {
    let allow_neg: i64 = tx
        .query_row(
            "SELECT COALESCE(allow_negative_stock, 0) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let mut stmt = tx.prepare(
        "SELECT pc.id, pc.material_item_id, m.name, pc.actual_qty_milli, pc.wastage_qty_milli,
                m.current_stock_milli, COALESCE(m.reserved_stock_milli, 0)
         FROM production_consumptions pc
         JOIN inventory_items m ON m.id = pc.material_item_id
         WHERE pc.batch_id = ?1
         ORDER BY pc.rowid ASC",
    )?;
    let rows = stmt
        .query_map(params![batch_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut actual_mat_cost = 0i64;
    let mut touched = HashSet::new();

    for (cid, mat_id, mat_name, actual_qty, waste_qty, phy, res) in rows {
        let total_consume = actual_qty + waste_qty;
        if total_consume <= 0 {
            continue;
        }
        let avail = phy - res;
        if allow_neg == 0 && avail < total_consume {
            return Err(AppError::InsufficientStock(format!(
                "Insufficient available stock for material '{}' (available {:.3}, needed {:.3}).",
                mat_name,
                avail.max(0) as f64 / 1000.0,
                total_consume as f64 / 1000.0
            )));
        }

        let prior_max: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
                params![mat_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let cost_res = apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: mat_id.clone(),
                qty_milli_delta: -total_consume,
                unit_cost_paise: 0,
                exact_value_paise: None,
                linked_tx_id: Some(batch_id.to_string()),
                reason: "CONSUMPTION".to_string(),
                movement_date: batch_date.to_string(),
                movement_date_epoch_ms: batch_epoch_ms,
                notes: format!("Production batch {}", batch_no),
            },
        )?;
        let unit_cost = half_up_div((cost_res.cogs_paise as i128) * 1000, total_consume as i128);
        tx.execute(
            "UPDATE production_consumptions SET unit_cost_paise = ?1, total_cost_paise = ?2 WHERE id = ?3",
            params![unit_cost, cost_res.cogs_paise, cid],
        )?;
        actual_mat_cost += cost_res.cogs_paise;
        touched.insert((mat_id, prior_max));
    }

    for (mat_id, prior_max) in touched {
        if prior_max > batch_epoch_ms {
            replay_item_chronology_in_tx(tx, &mat_id)?;
        }
    }

    if actual_mat_cost > 0 {
        post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: batch_date.to_string(),
                entry_date_epoch_ms: batch_epoch_ms,
                source_type: "PRODUCTION_WIP".to_string(),
                source_id: Some(batch_id.to_string()),
                narration: format!("Material issued to WIP — {}", batch_no),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_prod_wip_{}", batch_id)),
                lines: vec![
                    JournalLineInput::debit(ACC_WIP, None, actual_mat_cost),
                    JournalLineInput::credit(ACC_INVENTORY, None, actual_mat_cost),
                ],
            },
        )?;
    }

    Ok(actual_mat_cost)
}

pub fn create_production_batch(
    conn: &mut Connection,
    input: CreateProductionBatchInput,
) -> AppResult<ProductionBatchRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = create_production_batch_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_production_batch_in_tx(
    tx: &Connection,
    input: CreateProductionBatchInput,
) -> AppResult<ProductionBatchRecord> {
    let idem_key = input.idempotency_key.trim().to_string();
    if idem_key.len() < 8 || idem_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) required.".into(),
        ));
    }
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM production_batches WHERE idempotency_key = ?1",
            params![idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return get_production_batch_detail(tx, &existing_id);
    }

    if input.planned_qty_milli <= 0 {
        return Err(AppError::Validation(
            "Planned production quantity must be positive.".into(),
        ));
    }
    if input.consumptions.is_empty() {
        return Err(AppError::Validation(
            "At least one raw material consumption line is required.".into(),
        ));
    }
    let mut seen_mats = HashSet::new();
    for c in &input.consumptions {
        if c.material_item_id == input.finished_item_id {
            return Err(AppError::Validation(
                "Finished product cannot be listed as its own consumed material.".into(),
            ));
        }
        if !seen_mats.insert(c.material_item_id.clone()) {
            return Err(AppError::Validation(
                "Duplicate material in production consumption lines.".into(),
            ));
        }
        if c.actual_qty_milli < 0 || c.wastage_qty_milli.unwrap_or(0) < 0 {
            return Err(AppError::Validation(
                "Material consumption and wastage cannot be negative.".into(),
            ));
        }
    }

    let labour_cost = input.labour_cost_paise.unwrap_or(0);
    let overhead_cost = input.overhead_cost_paise.unwrap_or(0);
    let scrap_recovery = input.scrap_recovery_paise.unwrap_or(0);
    if labour_cost < 0 || overhead_cost < 0 || scrap_recovery < 0 {
        return Err(AppError::Validation(
            "Labour, overhead, and scrap recovery cannot be negative.".into(),
        ));
    }
    let labour_source = match input.labour_source.as_deref().unwrap_or("ABSORBED_INTERNAL") {
        s @ ("ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR") => s.to_string(),
        other => {
            return Err(AppError::Validation(format!(
                "Invalid labour_source '{}'",
                other
            )));
        }
    };
    let mode = input
        .mode
        .as_deref()
        .unwrap_or("PRODUCE_NOW")
        .trim()
        .to_uppercase();
    if !matches!(mode.as_str(), "DRAFT" | "START_WIP" | "PRODUCE_NOW") {
        return Err(AppError::Validation(format!(
            "Invalid production mode '{}'",
            mode
        )));
    }

    let finished_exists: bool = tx.query_row(
        "SELECT COUNT(*) > 0 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        params![input.finished_item_id],
        |r| r.get(0),
    )?;
    if !finished_exists {
        return Err(AppError::NotFound("Finished product not found.".into()));
    }
    // BOM cycle integrity is enforced at BOM creation/update time; no need to re-check on batch creation.

    let (batch_date, batch_epoch_ms) = parse_tx_date(input.batch_date.as_deref())?;
    let batch_id = Uuid::new_v4().to_string();
    let batch_no = next_batch_no_in_tx(tx, &batch_date)?;
    let now = Utc::now().to_rfc3339();

    let mut est_mat_cost = 0i64;
    for c in &input.consumptions {
        let avg_cost: i64 = tx
            .query_row(
                "SELECT avg_cost_paise FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                params![c.material_item_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| {
                AppError::NotFound(format!("Material item '{}' not found.", c.material_item_id))
            })?;
        let qty_for_est = (c.planned_qty_milli).max(c.actual_qty_milli);
        est_mat_cost += half_up_div((qty_for_est as i128) * (avg_cost as i128), 1000);
    }

    let bom_rev_id: Option<String> = match input.bom_id.as_deref() {
        Some(bid) => {
            let bom_meta: Option<(String, i64)> = tx
                .query_row(
                    "SELECT finished_item_id, is_active FROM boms WHERE id = ?1",
                    params![bid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((bom_fin_id, is_act)) = bom_meta else {
                return Err(AppError::NotFound("BOM recipe not found.".into()));
            };
            if is_act == 0 {
                return Err(AppError::Validation("Selected BOM recipe is archived/inactive.".into()));
            }
            if bom_fin_id != input.finished_item_id {
                return Err(AppError::Validation("BOM recipe does not belong to the selected finished product.".into()));
            }
            tx.query_row(
                "SELECT id FROM bom_revisions WHERE bom_id = ?1 ORDER BY revision_no DESC LIMIT 1",
                params![bid],
                |r| r.get(0),
            )
            .optional()?
        }
        None => None,
    };

    tx.execute(
        "INSERT INTO production_batches (
            id, batch_no, bom_id, bom_revision_id, finished_item_id, batch_date, batch_date_epoch_ms,
            status, planned_qty_milli, estimated_material_cost_paise,
            labour_cost_paise, overhead_cost_paise, labour_source,
            notes, idempotency_key, created_at, updated_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,'DRAFT',?8,?9,?10,?11,?12,?13,?14,?15,?15)",
        params![
            batch_id,
            batch_no,
            input.bom_id,
            bom_rev_id,
            input.finished_item_id,
            batch_date,
            batch_epoch_ms,
            input.planned_qty_milli,
            est_mat_cost,
            labour_cost,
            overhead_cost,
            labour_source,
            input.notes.clone().unwrap_or_default().trim(),
            idem_key,
            now
        ],
    )?;

    for c in &input.consumptions {
        tx.execute(
            "INSERT INTO production_consumptions (
                id, batch_id, material_item_id, planned_qty_milli, actual_qty_milli, wastage_qty_milli
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                batch_id,
                c.material_item_id,
                c.planned_qty_milli.max(0),
                c.actual_qty_milli,
                c.wastage_qty_milli.unwrap_or(0),
            ],
        )?;
    }

    if mode == "START_WIP" || mode == "PRODUCE_NOW" {
        let actual_mat_cost =
            consume_materials_into_wip_in_tx(tx, &batch_id, &batch_no, &batch_date, batch_epoch_ms)?;
        tx.execute(
            "UPDATE production_batches
             SET status = 'IN_PROGRESS', actual_material_cost_paise = ?1, updated_at = ?2
             WHERE id = ?3",
            params![actual_mat_cost, Utc::now().to_rfc3339(), batch_id],
        )?;
    }

    if mode == "PRODUCE_NOW" {
        return finalize_production_batch_in_tx(
            tx,
            CompleteProductionBatchInput {
                batch_id,
                good_qty_milli: input.good_qty_milli.unwrap_or(input.planned_qty_milli),
                wastage_qty_milli: input.wastage_qty_milli,
                damaged_qty_milli: input.damaged_qty_milli,
                scrap_qty_milli: input.scrap_qty_milli,
                scrap_recovery_paise: input.scrap_recovery_paise,
                labour_cost_paise: Some(labour_cost),
                overhead_cost_paise: Some(overhead_cost),
                labour_source: Some(labour_source),
                completion_date: Some(batch_date),
                notes: input.notes,
            },
        );
    }

    get_production_batch_detail(tx, &batch_id)
}

pub fn complete_production_batch(
    conn: &mut Connection,
    input: CompleteProductionBatchInput,
) -> AppResult<ProductionBatchRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = finalize_production_batch_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn finalize_production_batch_in_tx(
    tx: &Connection,
    input: CompleteProductionBatchInput,
) -> AppResult<ProductionBatchRecord> {
    let row: Option<(String, String, String, String, i64, i64, i64, i64, String, i64)> = tx
        .query_row(
            "SELECT batch_no, finished_item_id, status, batch_date, batch_date_epoch_ms,
                    actual_material_cost_paise, labour_cost_paise, overhead_cost_paise, labour_source, is_reversed
             FROM production_batches WHERE id = ?1",
            params![input.batch_id],
            |r| Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
            )),
        )
        .optional()?;
    let Some((batch_no, fin_id, status, orig_date, orig_epoch, mut actual_mat_cost, orig_lab, orig_oh, orig_lsrc, is_rev)) = row else {
        return Err(AppError::NotFound("Production batch not found.".into()));
    };

    if is_rev != 0 || status == "CANCELLED" {
        return Err(AppError::Conflict("Production batch has been cancelled/reversed.".into()));
    }
    if status == "COMPLETED" {
        return Err(AppError::Conflict("Production batch is already completed.".into()));
    }

    let good_qty = input.good_qty_milli;
    let waste_qty = input.wastage_qty_milli.unwrap_or(0);
    let dmg_qty = input.damaged_qty_milli.unwrap_or(0);
    let scrap_qty = input.scrap_qty_milli.unwrap_or(0);
    let scrap_recovery = input.scrap_recovery_paise.unwrap_or(0);
    if good_qty <= 0 && dmg_qty <= 0 && waste_qty <= 0 {
        return Err(AppError::Validation("Produced quantity must be positive.".into()));
    }
    if good_qty < 0 || waste_qty < 0 || dmg_qty < 0 || scrap_qty < 0 || scrap_recovery < 0 {
        return Err(AppError::Validation("Quantities and scrap recovery cannot be negative.".into()));
    }

    let labour_cost = input.labour_cost_paise.unwrap_or(orig_lab);
    let overhead_cost = input.overhead_cost_paise.unwrap_or(orig_oh);
    if labour_cost < 0 || overhead_cost < 0 {
        return Err(AppError::Validation("Labour and overhead costs cannot be negative.".into()));
    }
    let labour_source = input.labour_source.unwrap_or(orig_lsrc);
    if !matches!(labour_source.as_str(), "ABSORBED_INTERNAL" | "CASH_PAID_DIRECT" | "ACCRUED_LABOUR") {
        return Err(AppError::Validation("Invalid labour_source.".into()));
    }

    let (comp_date, comp_epoch) = if input.completion_date.is_some() {
        parse_tx_date(input.completion_date.as_deref())?
    } else {
        (orig_date, orig_epoch)
    };

    if status == "DRAFT" {
        actual_mat_cost =
            consume_materials_into_wip_in_tx(tx, &input.batch_id, &batch_no, &comp_date, comp_epoch)?;
    }

    let gross_cost = actual_mat_cost + labour_cost + overhead_cost;
    if scrap_recovery > gross_cost {
        return Err(AppError::Validation(
            "Scrap recovery value cannot exceed total production cost.".into(),
        ));
    }
    let total_actual_cost = (gross_cost - scrap_recovery).max(0);
    let unit_finished_cost = if good_qty > 0 {
        half_up_div((total_actual_cost as i128) * 1000, good_qty as i128)
    } else {
        0
    };

    if good_qty > 0 {
        let prior_max: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
                params![fin_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: fin_id.clone(),
                qty_milli_delta: good_qty,
                unit_cost_paise: unit_finished_cost,
                exact_value_paise: Some(total_actual_cost),
                linked_tx_id: Some(input.batch_id.clone()),
                reason: "PRODUCTION".to_string(),
                movement_date: comp_date.clone(),
                movement_date_epoch_ms: comp_epoch,
                notes: format!("Manufactured in batch {}", batch_no),
            },
        )?;
        if prior_max > comp_epoch {
            replay_item_chronology_in_tx(tx, &fin_id)?;
        }
    }

    let mut gl_lines = Vec::new();
    if total_actual_cost > 0 {
        gl_lines.push(JournalLineInput::debit(
            if good_qty > 0 { ACC_INVENTORY } else { ACC_INV_ADJ },
            None,
            total_actual_cost,
        ));
    }
    if scrap_recovery > 0 {
        gl_lines.push(JournalLineInput::debit(ACC_CASH, None, scrap_recovery));
    }
    if actual_mat_cost > 0 {
        gl_lines.push(JournalLineInput::credit(ACC_WIP, None, actual_mat_cost));
    }
    if labour_cost > 0 {
        let cr_lab = match labour_source.as_str() {
            "CASH_PAID_DIRECT" => ACC_CASH,
            "ACCRUED_LABOUR" => ACC_WAGES_PAYABLE,
            _ => ACC_MFG_ABSORBED,
        };
        gl_lines.push(JournalLineInput::credit(cr_lab, None, labour_cost));
    }
    if overhead_cost > 0 {
        gl_lines.push(JournalLineInput::credit(ACC_MFG_ABSORBED, None, overhead_cost));
    }
    if gl_lines.len() >= 2 {
        post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: comp_date,
                entry_date_epoch_ms: comp_epoch,
                source_type: "PRODUCTION_COMPLETE".to_string(),
                source_id: Some(input.batch_id.clone()),
                narration: format!("Production batch completed — {}", batch_no),
                is_complete_cost: true,
                idempotency_key: Some(format!("gl_prod_comp_{}", input.batch_id)),
                lines: gl_lines,
            },
        )?;
    }

    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE production_batches
         SET status = 'COMPLETED', good_qty_milli = ?1, wastage_qty_milli = ?2,
             damaged_qty_milli = ?3, scrap_qty_milli = ?4, scrap_recovery_paise = ?5,
             actual_material_cost_paise = ?6, labour_cost_paise = ?7, overhead_cost_paise = ?8,
             total_actual_cost_paise = ?9, unit_finished_cost_paise = ?10, labour_source = ?11,
             notes = COALESCE(NULLIF(?12, ''), notes), updated_at = ?13
         WHERE id = ?14",
        params![
            good_qty,
            waste_qty,
            dmg_qty,
            scrap_qty,
            scrap_recovery,
            actual_mat_cost,
            labour_cost,
            overhead_cost,
            total_actual_cost,
            unit_finished_cost,
            labour_source,
            input.notes.unwrap_or_default().trim(),
            now,
            input.batch_id,
        ],
    )?;

    get_production_batch_detail(tx, &input.batch_id)
}

pub fn reverse_production_batch(
    conn: &mut Connection,
    batch_id: &str,
    reason: &str,
) -> AppResult<ProductionBatchRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    reverse_production_batch_in_tx(&tx, batch_id, reason)?;
    tx.commit()?;
    get_production_batch_detail(conn, batch_id)
}

pub fn reverse_production_batch_in_tx(
    tx: &Connection,
    batch_id: &str,
    reason: &str,
) -> AppResult<()> {
    let row: Option<(String, String, String, String, i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT batch_no, finished_item_id, status, batch_date, batch_date_epoch_ms,
                    good_qty_milli, total_actual_cost_paise, is_reversed
             FROM production_batches WHERE id = ?1",
            params![batch_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()?;
    let Some((batch_no, fin_id, status, bdate, bepoch, good_qty, total_cost, is_rev)) = row else {
        return Err(AppError::NotFound("Production batch not found.".into()));
    };
    if is_rev != 0 || status == "CANCELLED" {
        return Err(AppError::Conflict("Production batch is already cancelled/reversed.".into()));
    }

    let mut touched_items: Vec<(String, i64)> = Vec::new();
    if status == "COMPLETED" && good_qty > 0 {
        let ucost = half_up_div((total_cost as i128) * 1000, good_qty as i128);
        let prod_tx_date: Option<(String, i64)> = tx
            .query_row(
                "SELECT tx_date, tx_date_epoch_ms FROM inventory_transactions
                 WHERE item_id = ?1 AND linked_transaction_id = ?2 AND reason = 'PRODUCTION'
                 ORDER BY tx_date_epoch_ms DESC LIMIT 1",
                params![fin_id, batch_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (rev_fin_date, rev_fin_epoch) = prod_tx_date.unwrap_or_else(|| (bdate.clone(), bepoch));
        let prior_fin: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
                params![fin_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: fin_id.clone(),
                qty_milli_delta: -good_qty,
                unit_cost_paise: ucost,
                exact_value_paise: Some(total_cost),
                linked_tx_id: Some(batch_id.to_string()),
                reason: "REVERSAL".to_string(),
                movement_date: rev_fin_date,
                movement_date_epoch_ms: rev_fin_epoch,
                notes: format!("Reverse finished output of batch {}: {}", batch_no, reason.trim()),
            },
        )?;
        touched_items.push((fin_id, prior_fin));
    }

    if status == "IN_PROGRESS" || status == "COMPLETED" {
        let mut stmt = tx.prepare(
            "SELECT material_item_id, actual_qty_milli, wastage_qty_milli, unit_cost_paise, total_cost_paise
             FROM production_consumptions WHERE batch_id = ?1",
        )?;
        let cons = stmt
            .query_map(params![batch_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        for (mat_id, act_q, wst_q, ucost, tot_c) in cons {
            let q = act_q + wst_q;
            if q > 0 {
                let prior_mat: i64 = tx
                    .query_row(
                        "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
                        params![mat_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                apply_stock_movement_in_tx(
                    tx,
                    StockMovementInput {
                        item_id: mat_id.clone(),
                        qty_milli_delta: q,
                        unit_cost_paise: ucost,
                        exact_value_paise: Some(tot_c),
                        linked_tx_id: Some(batch_id.to_string()),
                        reason: "REVERSAL".to_string(),
                        movement_date: bdate.clone(),
                        movement_date_epoch_ms: bepoch,
                        notes: format!("Restore material from reversed batch {}: {}", batch_no, reason.trim()),
                    },
                )?;
                touched_items.push((mat_id, prior_mat));
            }
        }
    }

    for (iid, prior_max) in touched_items {
        if prior_max > bepoch {
            crate::services::costing::replay_item_chronology_in_tx(tx, &iid)?;
        }
    }

    let _ = reverse_journal_by_source_in_tx(
        tx,
        "PRODUCTION_COMPLETE",
        batch_id,
        &bdate,
        bepoch,
        reason,
        &format!("prod_comp_{}", batch_id),
    )?;
    let _ = reverse_journal_by_source_in_tx(
        tx,
        "PRODUCTION_WIP",
        batch_id,
        &bdate,
        bepoch,
        reason,
        &format!("prod_wip_{}", batch_id),
    )?;

    tx.execute(
        "UPDATE production_batches SET status = 'CANCELLED', is_reversed = 1, updated_at = ?1 WHERE id = ?2",
        params![Utc::now().to_rfc3339(), batch_id],
    )?;

    Ok(())
}

pub fn get_production_batch_detail(
    conn: &Connection,
    batch_id: &str,
) -> AppResult<ProductionBatchRecord> {
    let row = conn
        .query_row(
            "SELECT pb.id, pb.batch_no, pb.bom_id, pb.finished_item_id, ii.name, ii.sku, ii.unit,
                    pb.batch_date, pb.status, pb.planned_qty_milli, pb.good_qty_milli,
                    pb.wastage_qty_milli, pb.damaged_qty_milli, pb.scrap_qty_milli, pb.scrap_recovery_paise,
                    pb.estimated_material_cost_paise, pb.actual_material_cost_paise,
                    pb.labour_cost_paise, pb.overhead_cost_paise, pb.total_actual_cost_paise,
                    pb.unit_finished_cost_paise, pb.labour_source, pb.is_reversed, pb.notes,
                    pb.created_at, pb.updated_at
             FROM production_batches pb
             JOIN inventory_items ii ON ii.id = pb.finished_item_id
             WHERE pb.id = ?1",
            params![batch_id],
            |r| {
                Ok(ProductionBatchRecord {
                    id: r.get(0)?,
                    batch_no: r.get(1)?,
                    bom_id: r.get(2)?,
                    finished_item_id: r.get(3)?,
                    finished_item_name: r.get(4)?,
                    finished_item_sku: r.get(5)?,
                    finished_item_unit: r.get(6)?,
                    batch_date: r.get(7)?,
                    status: r.get(8)?,
                    planned_qty_milli: r.get(9)?,
                    good_qty_milli: r.get(10)?,
                    wastage_qty_milli: r.get(11)?,
                    damaged_qty_milli: r.get(12)?,
                    scrap_qty_milli: r.get(13)?,
                    scrap_recovery_paise: r.get(14)?,
                    estimated_material_cost_paise: r.get(15)?,
                    actual_material_cost_paise: r.get(16)?,
                    labour_cost_paise: r.get(17)?,
                    overhead_cost_paise: r.get(18)?,
                    total_actual_cost_paise: r.get(19)?,
                    unit_finished_cost_paise: r.get(20)?,
                    labour_source: r.get(21)?,
                    is_reversed: r.get::<_, i64>(22)? != 0,
                    notes: r.get(23)?,
                    consumptions: Vec::new(),
                    created_at: r.get(24)?,
                    updated_at: r.get(25)?,
                })
            },
        )
        .optional()?;
    let Some(mut batch) = row else {
        return Err(AppError::NotFound("Production batch not found.".into()));
    };

    let mut stmt = conn.prepare(
        "SELECT pc.id, pc.batch_id, pc.material_item_id, m.name, m.sku, m.unit,
                pc.planned_qty_milli, pc.actual_qty_milli, pc.wastage_qty_milli,
                pc.unit_cost_paise, pc.total_cost_paise
         FROM production_consumptions pc
         JOIN inventory_items m ON m.id = pc.material_item_id
         WHERE pc.batch_id = ?1
         ORDER BY pc.rowid ASC",
    )?;
    batch.consumptions = stmt
        .query_map(params![batch_id], |r| {
            Ok(ProductionConsumptionRecord {
                id: r.get(0)?,
                batch_id: r.get(1)?,
                material_item_id: r.get(2)?,
                material_name: r.get(3)?,
                material_sku: r.get(4)?,
                material_unit: r.get(5)?,
                planned_qty_milli: r.get(6)?,
                actual_qty_milli: r.get(7)?,
                wastage_qty_milli: r.get(8)?,
                unit_cost_paise: r.get(9)?,
                total_cost_paise: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(batch)
}

pub fn list_production_batches(
    conn: &Connection,
    status_filter: Option<&str>,
    limit: Option<i64>,
) -> AppResult<Vec<ProductionBatchRecord>> {
    let lim = limit.unwrap_or(100).clamp(1, 500);
    let mut ids = Vec::new();
    if let Some(st) = status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        let mut stmt = conn.prepare(
            "SELECT id FROM production_batches WHERE status = ?1 ORDER BY batch_date_epoch_ms DESC, created_at DESC LIMIT ?2",
        )?;
        for r in stmt.query_map(params![st, lim], |r| r.get::<_, String>(0))? {
            ids.push(r?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT id FROM production_batches ORDER BY batch_date_epoch_ms DESC, created_at DESC LIMIT ?1",
        )?;
        for r in stmt.query_map(params![lim], |r| r.get::<_, String>(0))? {
            ids.push(r?);
        }
    }
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_production_batch_detail(conn, &id)?);
    }
    Ok(out)
}
