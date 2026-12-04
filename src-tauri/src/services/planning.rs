//! Automatic Purchase & Production Planning Service (AquaSync V1.4)
//!
//! Deterministic Material Requirements Planning (MRP) engine integrated with Orders,
//! Manufacturing BOMs, Inventory (physical/reserved/available), and auditable
//! Incoming Supplies. Never invents incoming stock and never mutates inventory
//! or accounting balances during planning or draft creation.

use crate::error::{AppError, AppResult};
use crate::services::manufacturing::{
    create_production_batch, BomAvailabilityCheck, CreateProductionBatchInput,
    ProductionBatchRecord, ProductionConsumptionInput,
};
use crate::services::{calc_line_amount_paise, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

fn half_up_div(num: i128, den: i128) -> i64 {
    if den == 0 {
        return 0;
    }
    let sign = if (num < 0) ^ (den < 0) { -1i128 } else { 1i128 };
    let q = (num.abs() + den.abs() / 2) / den.abs();
    (sign * q) as i64
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulatedProductionInput {
    pub finished_item_id: String,
    pub qty_milli: i64,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GeneratePlanInput {
    pub customer_id: Option<String>,
    pub product_id: Option<String>,
    pub include_min_stock: Option<bool>,
    #[serde(default)]
    pub additional_production: Vec<SimulatedProductionInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionRequirementRow {
    pub item_id: String,
    pub item_name: String,
    pub sku: String,
    pub unit: String,
    pub pending_order_qty_milli: i64,
    pub physical_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub reserved_for_open_orders_milli: i64,
    pub available_stock_milli: i64,
    pub min_stock_milli: i64,
    pub planned_or_wip_qty_milli: i64,
    pub simulated_qty_milli: i64,
    pub net_production_required_milli: i64,
    pub has_bom: bool,
    pub bom_id: Option<String>,
    pub has_circular_bom: bool,
    pub earliest_due_date: String,
    pub feasibility_status: String, // "READY" | "SHORTAGE" | "NO_BOM" | "CIRCULAR_BOM"
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseSuggestionRow {
    pub item_id: String,
    pub item_name: String,
    pub sku: String,
    pub unit: String,
    pub required_qty_milli: i64,
    pub expected_wastage_milli: i64,
    pub physical_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub available_stock_milli: i64,
    pub incoming_qty_milli: i64,
    pub min_stock_milli: i64,
    pub shortage_qty_milli: i64,
    pub suggested_purchase_qty_milli: i64,
    pub latest_purchase_price_paise: i64,
    pub estimated_purchase_cost_paise: i64,
    pub missing_cost: bool,
    pub preferred_supplier_id: Option<String>,
    pub preferred_supplier_name: String,
    pub urgency: String, // "CRITICAL" | "HIGH" | "NORMAL"
    pub required_date: String,
    pub earliest_incoming_date: String,
    pub reason: String,
    pub contributing_products: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanningResult {
    pub generated_at: String,
    pub state_fingerprint: String,
    pub include_min_stock: bool,
    pub total_pending_orders_count: i64,
    pub total_estimated_purchase_budget_paise: i64,
    pub missing_cost_items_count: i64,
    pub warnings: Vec<String>,
    pub production_requirements: Vec<ProductionRequirementRow>,
    pub purchase_suggestions: Vec<PurchaseSuggestionRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStalenessCheck {
    pub is_stale: bool,
    pub current_fingerprint: String,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateIncomingSupplyInput {
    pub reference_no: Option<String>,
    pub supplier_id: Option<String>,
    pub item_id: String,
    pub ordered_qty_milli: i64,
    pub expected_unit_cost_paise: Option<i64>,
    pub expected_date: Option<String>,
    pub lead_time_days: Option<i64>,
    pub notes: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingSupplyRecord {
    pub id: String,
    pub reference_no: String,
    pub supplier_id: Option<String>,
    pub supplier_name: String,
    pub item_id: String,
    pub item_name: String,
    pub unit: String,
    pub ordered_qty_milli: i64,
    pub received_qty_milli: i64,
    pub remaining_qty_milli: i64,
    pub expected_unit_cost_paise: i64,
    pub expected_date: String,
    pub lead_time_days: i64,
    pub status: String,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseDraftItemInput {
    pub item_id: String,
    pub suggested_qty_milli: i64,
    pub estimated_unit_cost_paise: Option<i64>,
    pub reason: Option<String>,
    pub required_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePurchaseDraftInput {
    pub supplier_id: Option<String>,
    pub plan_fingerprint: Option<String>,
    pub notes: Option<String>,
    pub idempotency_key: String,
    pub items: Vec<PurchaseDraftItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseDraftItemRecord {
    pub id: String,
    pub item_id: String,
    pub item_name: String,
    pub suggested_qty_milli: i64,
    pub estimated_unit_cost_paise: i64,
    pub estimated_total_paise: i64,
    pub reason: String,
    pub required_date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseDraftRecord {
    pub id: String,
    pub draft_no: String,
    pub supplier_id: Option<String>,
    pub supplier_name: String,
    pub plan_fingerprint: String,
    pub status: String,
    pub total_estimated_paise: i64,
    pub notes: String,
    pub created_at: String,
    pub items: Vec<PurchaseDraftItemRecord>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProductionPlanDraftInput {
    pub bom_id: String,
    pub planned_qty_milli: i64,
    pub batch_date: Option<String>,
    pub notes: Option<String>,
    pub idempotency_key: String,
}

pub fn compute_planning_fingerprint(conn: &Connection) -> AppResult<String> {
    let inv_sig: String = conn.query_row(
        "SELECT COALESCE(COUNT(*),0) || ':' || COALESCE(SUM(current_stock_milli),0) || ':' || COALESCE(SUM(reserved_stock_milli),0) || ':' || COALESCE(MAX(updated_at),'') FROM inventory_items WHERE is_archived = 0",
        [],
        |r| r.get(0),
    )?;
    let ord_sig: String = conn.query_row(
        "SELECT COALESCE(COUNT(*),0) || ':' || COALESCE(SUM(MAX(0, ordered_qty_milli - dispatched_qty_milli)),0) || ':' || COALESCE(MAX(o.expected_delivery_date),'') || ':' || COALESCE(MAX(o.updated_at),'')
         FROM orders o JOIN order_items oi ON oi.order_id = o.id
         WHERE o.status IN ('PENDING','CONFIRMED','PARTIALLY_DISPATCHED')",
        [],
        |r| r.get(0),
    )?;
    let bom_sig: String = conn.query_row(
        "SELECT COALESCE(COUNT(DISTINCT b.id),0) || ':' || COALESCE(COUNT(bi.id),0) || ':' || COALESCE(SUM(bi.qty_per_batch_milli),0) || ':' || COALESCE(MAX(b.updated_at),'')
         FROM boms b LEFT JOIN bom_items bi ON bi.bom_id = b.id WHERE b.is_active = 1",
        [],
        |r| r.get(0),
    )?;
    let batch_sig: String = conn.query_row(
        "SELECT COALESCE(COUNT(*),0) || ':' || COALESCE(SUM(planned_qty_milli),0) || ':' || COALESCE(MAX(updated_at),'')
         FROM production_batches WHERE status IN ('DRAFT','IN_PROGRESS') AND is_reversed = 0",
        [],
        |r| r.get(0),
    )?;
    let inc_sig: String = conn.query_row(
        "SELECT COALESCE(COUNT(*),0) || ':' || COALESCE(SUM(MAX(0, ordered_qty_milli - received_qty_milli)),0) || ':' || COALESCE(MAX(expected_date),'') || ':' || COALESCE(MAX(updated_at),'')
         FROM incoming_supplies WHERE status IN ('CONFIRMED','PARTIALLY_RECEIVED')",
        [],
        |r| r.get(0),
    )?;
    let raw = format!("{inv_sig}|{ord_sig}|{bom_sig}|{batch_sig}|{inc_sig}");
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    Ok(hex::encode(hasher.finalize())[..16].to_string())
}

pub fn check_plan_staleness(conn: &Connection, expected_fingerprint: &str) -> AppResult<PlanStalenessCheck> {
    let current = compute_planning_fingerprint(conn)?;
    let fp = expected_fingerprint.trim();
    if fp.is_empty() {
        return Ok(PlanStalenessCheck {
            is_stale: true,
            current_fingerprint: current,
            reasons: vec!["Plan snapshot fingerprint is missing; please refresh the plan.".to_string()],
        });
    }
    let is_stale = fp != current;
    let reasons = if is_stale {
        vec!["Inventory stock, open orders, BOM recipes, WIP batches, or incoming supplies changed after this plan was generated.".to_string()]
    } else {
        vec![]
    };
    Ok(PlanStalenessCheck {
        is_stale,
        current_fingerprint: current,
        reasons,
    })
}

struct MatReqAccum {
    base_required_milli: i64,
    wastage_milli: i64,
    res_for_open_milli: i64,
    earliest_date: String,
    reasons: BTreeSet<String>,
    products: BTreeSet<String>,
}

fn explode_bom_recursive(
    conn: &Connection,
    finished_item_id: &str,
    needed_qty_milli: i64,
    root_product_label: &str,
    due_date: &str,
    visiting: &mut HashSet<String>,
    sub_avail_pool: &mut BTreeMap<String, i64>,
    accum: &mut BTreeMap<String, MatReqAccum>,
    circular_detected: &mut bool,
) -> AppResult<bool> {
    if needed_qty_milli <= 0 {
        return Ok(false);
    }
    if !visiting.insert(finished_item_id.to_string()) {
        *circular_detected = true;
        return Ok(false);
    }

    let bom_row: Option<(String, i64)> = conn
        .query_row(
            "SELECT id, output_qty_milli FROM boms WHERE finished_item_id = ?1 AND is_active = 1
             ORDER BY updated_at DESC LIMIT 1",
            params![finished_item_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let Some((bom_id, output_qty_milli)) = bom_row else {
        visiting.remove(finished_item_id);
        return Ok(false);
    };

    let mut stmt = conn.prepare(
        "SELECT bi.material_item_id, ii.name, bi.qty_per_batch_milli, bi.default_scrap_pct_bps
         FROM bom_items bi
         JOIN inventory_items ii ON ii.id = bi.material_item_id
         WHERE bi.bom_id = ?1 AND ii.is_archived = 0",
    )?;
    let lines = stmt
        .query_map(params![bom_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let out_den = output_qty_milli.max(1) as i128;
    for (mat_id, mat_name, qty_per_batch, scrap_bps) in lines {
        let base_qty = half_up_div((needed_qty_milli as i128) * (qty_per_batch as i128), out_den);
        let scrap_qty = half_up_div((base_qty as i128) * (scrap_bps as i128), 10_000);
        let total_mat_qty = base_qty + scrap_qty;

        // Check if sub-assembly itself has an active BOM; if yes, explode sub-assembly shortfall/requirements too,
        // otherwise accumulate as direct raw material/component purchase requirement.
        let sub_has_bom: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM boms WHERE finished_item_id = ?1 AND is_active = 1",
                params![mat_id],
                |r| r.get(0),
            )
            .unwrap_or(false);

        if sub_has_bom {
            let pool_avail = if let Some(&v) = sub_avail_pool.get(&mat_id) {
                v
            } else {
                let (sub_phy, sub_res): (i64, i64) = conn
                    .query_row(
                        "SELECT current_stock_milli, COALESCE(reserved_stock_milli, 0) FROM inventory_items WHERE id = ?1",
                        params![mat_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap_or((0, 0));
                let sub_wip: i64 = conn
                    .query_row(
                        "SELECT COALESCE(SUM(planned_qty_milli), 0) FROM production_batches
                         WHERE finished_item_id = ?1 AND status IN ('DRAFT','IN_PROGRESS') AND is_reversed = 0",
                        params![mat_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                (sub_phy - sub_res).max(0) + sub_wip
            };
            let used = total_mat_qty.min(pool_avail);
            sub_avail_pool.insert(mat_id.clone(), pool_avail - used);
            let sub_shortfall = (total_mat_qty - used).max(0);
            if sub_shortfall > 0 {
                let _ = explode_bom_recursive(
                    conn,
                    &mat_id,
                    sub_shortfall,
                    &format!("{} -> {}", root_product_label, mat_name),
                    due_date,
                    visiting,
                    sub_avail_pool,
                    accum,
                    circular_detected,
                )?;
            }
        } else {
            let entry = accum.entry(mat_id).or_insert_with(|| MatReqAccum {
                base_required_milli: 0,
                wastage_milli: 0,
                res_for_open_milli: 0,
                earliest_date: due_date.to_string(),
                reasons: BTreeSet::new(),
                products: BTreeSet::new(),
            });
            entry.base_required_milli += base_qty;
            entry.wastage_milli += scrap_qty;
            if !due_date.is_empty() && (entry.earliest_date.is_empty() || due_date < entry.earliest_date.as_str()) {
                entry.earliest_date = due_date.to_string();
            }
            entry.reasons.insert(format!("Production of {}", root_product_label));
            entry.products.insert(root_product_label.to_string());
        }
    }

    visiting.remove(finished_item_id);
    Ok(true)
}

fn resolve_latest_purchase_cost_and_supplier(
    conn: &Connection,
    item_id: &str,
    avg_cost_paise: i64,
) -> (i64, bool, Option<String>, String) {
    let last_pur: Option<(i64, Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT it.unit_cost_paise, t.customer_id, c.name
             FROM inventory_transactions it
             LEFT JOIN transactions t ON t.id = it.linked_transaction_id
             LEFT JOIN customers c ON c.id = t.customer_id
             WHERE it.item_id = ?1 AND it.action = 'STOCK_IN'
               AND it.reason IN ('PURCHASE', 'OPENING_STOCK')
               AND it.unit_cost_paise > 0
             ORDER BY it.tx_date_epoch_ms DESC, it.created_at DESC
             LIMIT 1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .unwrap_or(None);

    if let Some((uc, sup_id, sup_name)) = last_pur {
        return (uc, false, sup_id, sup_name.unwrap_or_default());
    }
    if avg_cost_paise > 0 {
        return (avg_cost_paise, false, None, String::new());
    }
    (0, true, None, String::new())
}

pub fn generate_purchase_and_production_plan(
    conn: &Connection,
    input: &GeneratePlanInput,
) -> AppResult<PlanningResult> {
    let include_min = input.include_min_stock.unwrap_or(true);
    let fingerprint = compute_planning_fingerprint(conn)?;
    let today = parse_tx_date(None)?.0;
    let mut warnings = Vec::new();

    // 1. Aggregate pending customer order demand per item_id
    let mut ord_clauses = vec![
        "o.status IN ('PENDING', 'CONFIRMED', 'PARTIALLY_DISPATCHED')".to_string(),
        "oi.item_id IS NOT NULL".to_string(),
        "oi.ordered_qty_milli > oi.dispatched_qty_milli".to_string(),
    ];
    let mut ord_binds: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(cid) = input.customer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let idx = ord_binds.len() + 1;
        ord_clauses.push(format!("o.customer_id = ?{idx}"));
        ord_binds.push(cid.to_string().into());
    }
    if let Some(pid) = input.product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let idx = ord_binds.len() + 1;
        ord_clauses.push(format!("oi.item_id = ?{idx}"));
        ord_binds.push(pid.to_string().into());
    }

    let ord_sql = format!(
        "SELECT oi.item_id,
                SUM(oi.ordered_qty_milli - oi.dispatched_qty_milli) AS pending_qty,
                SUM(oi.reserved_qty_milli) AS res_qty,
                MIN(CASE WHEN o.expected_delivery_date != '' THEN o.expected_delivery_date ELSE '9999-12-31' END) AS min_due,
                COUNT(DISTINCT o.id) AS ord_cnt
         FROM order_items oi
         JOIN orders o ON o.id = oi.order_id
         WHERE {}
         GROUP BY oi.item_id",
        ord_clauses.join(" AND ")
    );
    let mut ord_demand: BTreeMap<String, (i64, i64, String)> = BTreeMap::new();
    let mut ord_stmt = conn.prepare(&ord_sql)?;
    for r in ord_stmt.query_map(rusqlite::params_from_iter(ord_binds.iter()), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })? {
        let (iid, pqty, rqty, min_due, _cnt) = r?;
        let clean_due = if min_due == "9999-12-31" { String::new() } else { min_due };
        ord_demand.insert(iid, (pqty, rqty, clean_due));
    }
    let distinct_ord_sql = format!(
        "SELECT COUNT(DISTINCT o.id)
         FROM order_items oi
         JOIN orders o ON o.id = oi.order_id
         WHERE {}",
        ord_clauses.join(" AND ")
    );
    let total_pending_orders_count: i64 = conn
        .query_row(&distinct_ord_sql, rusqlite::params_from_iter(ord_binds.iter()), |r| r.get(0))
        .unwrap_or(0);

    // 2. Simulated additional production map
    let mut sim_map: BTreeMap<String, i64> = BTreeMap::new();
    for s in &input.additional_production {
        if s.qty_milli > 0 && !s.finished_item_id.trim().is_empty() {
            *sim_map.entry(s.finished_item_id.clone()).or_insert(0) += s.qty_milli;
        }
    }

    // 3. Collect all candidate finished/order items
    let mut candidate_items: BTreeSet<String> = BTreeSet::new();
    for k in ord_demand.keys() {
        candidate_items.insert(k.clone());
    }
    for k in sim_map.keys() {
        candidate_items.insert(k.clone());
    }
    if let Some(pid) = input.product_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        candidate_items.insert(pid.to_string());
    } else if include_min {
        let mut min_stmt = conn.prepare(
            "SELECT DISTINCT ii.id
             FROM inventory_items ii
             JOIN boms b ON b.finished_item_id = ii.id AND b.is_active = 1
             WHERE ii.is_archived = 0 AND ii.minimum_stock_milli > 0
               AND (ii.current_stock_milli - COALESCE(ii.reserved_stock_milli, 0)) < ii.minimum_stock_milli",
        )?;
        for r in min_stmt.query_map([], |r| r.get::<_, String>(0))? {
            candidate_items.insert(r?);
        }
    }

    let mut prod_reqs = Vec::new();
    let mut mat_accum: BTreeMap<String, MatReqAccum> = BTreeMap::new();
    let mut sub_avail_pool: BTreeMap<String, i64> = BTreeMap::new();

    for iid in candidate_items {
        let item_row: Option<(String, String, String, i64, i64, i64)> = conn
            .query_row(
                "SELECT name, sku, unit, current_stock_milli, COALESCE(reserved_stock_milli, 0), minimum_stock_milli
                 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                params![iid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((iname, isku, iunit, phy_stk, res_stk, min_stk)) = item_row else {
            continue;
        };
        let (pending_ord, res_for_open, due_date) = ord_demand
            .get(&iid)
            .cloned()
            .unwrap_or((0, 0, String::new()));
        let sim_qty = sim_map.get(&iid).copied().unwrap_or(0);
        let wip_qty: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(planned_qty_milli), 0) FROM production_batches
                 WHERE finished_item_id = ?1 AND status IN ('DRAFT','IN_PROGRESS') AND is_reversed = 0",
                params![iid],
                |r| r.get(0),
            )
            .unwrap_or(0);

        // Never double-subtract the open order's own reservation!
        let reserved_other = (res_stk - res_for_open).max(0);
        let avail_for_demand = phy_stk - reserved_other;
        let min_target = if include_min { min_stk } else { 0 };
        let total_target = pending_ord + min_target + sim_qty;
        let net_prod_req = (total_target - (avail_for_demand + wip_qty)).max(0);

        let bom_id: Option<String> = conn
            .query_row(
                "SELECT id FROM boms WHERE finished_item_id = ?1 AND is_active = 1
                 ORDER BY updated_at DESC LIMIT 1",
                params![iid],
                |r| r.get(0),
            )
            .optional()?;
        let has_bom = bom_id.is_some();
        let mut has_circular = false;

        // If net_prod_req == 0, any excess free stock + WIP remains available in sub_avail_pool
        // in case a parent finished good also uses this item as a sub-assembly.
        let excess_sub_avail = ((avail_for_demand + wip_qty) - total_target).max(0);
        sub_avail_pool.insert(iid.clone(), excess_sub_avail);

        if net_prod_req > 0 {
            if has_bom {
                let mut visiting = HashSet::new();
                let _ = explode_bom_recursive(
                    conn,
                    &iid,
                    net_prod_req,
                    &iname,
                    &due_date,
                    &mut visiting,
                    &mut sub_avail_pool,
                    &mut mat_accum,
                    &mut has_circular,
                )?;
                if has_circular {
                    warnings.push(format!("Circular BOM dependency detected while expanding '{}'.", iname));
                }
            } else {
                // Traded good without BOM: directly needs purchasing (avoid double-subtracting res_for_open!)
                let entry = mat_accum.entry(iid.clone()).or_insert_with(|| MatReqAccum {
                    base_required_milli: 0,
                    wastage_milli: 0,
                    res_for_open_milli: 0,
                    earliest_date: due_date.clone(),
                    reasons: BTreeSet::new(),
                    products: BTreeSet::new(),
                });
                entry.base_required_milli += pending_ord + sim_qty;
                entry.res_for_open_milli += res_for_open;
                entry.reasons.insert(format!("Direct customer demand for {}", iname));
                entry.products.insert(iname.clone());
                warnings.push(format!("'{}' has demand but no active manufacturing BOM.", iname));
            }
        }

        let feas = if has_circular {
            "CIRCULAR_BOM"
        } else if net_prod_req > 0 && !has_bom {
            "NO_BOM"
        } else if net_prod_req > 0 {
            "SHORTAGE"
        } else {
            "READY"
        };

        prod_reqs.push(ProductionRequirementRow {
            item_id: iid,
            item_name: iname,
            sku: isku,
            unit: iunit,
            pending_order_qty_milli: pending_ord,
            physical_stock_milli: phy_stk,
            reserved_stock_milli: res_stk,
            reserved_for_open_orders_milli: res_for_open,
            available_stock_milli: (phy_stk - res_stk).max(0),
            min_stock_milli: min_stk,
            planned_or_wip_qty_milli: wip_qty,
            simulated_qty_milli: sim_qty,
            net_production_required_milli: net_prod_req,
            has_bom,
            bom_id,
            has_circular_bom: has_circular,
            earliest_due_date: due_date,
            feasibility_status: feas.to_string(),
            notes: if wip_qty > 0 {
                format!("Includes {:.3} units already planned/in WIP.", wip_qty as f64 / 1000.0)
            } else {
                String::new()
            },
        });
    }

    // Also include low-stock materials below minimum_stock_milli when includeMinStock = true and unfiltered
    if include_min && input.product_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
        let mut low_stmt = conn.prepare(
            "SELECT ii.id, ii.name FROM inventory_items ii
             WHERE ii.is_archived = 0 AND ii.minimum_stock_milli > 0
               AND ii.item_type IN ('RAW_MATERIAL','COMPONENT','CONSUMABLE','PACKAGING','TRADED_GOOD','OTHER')
               AND NOT EXISTS (SELECT 1 FROM boms b WHERE b.finished_item_id = ii.id AND b.is_active = 1)
               AND (ii.current_stock_milli - COALESCE(ii.reserved_stock_milli, 0)) < ii.minimum_stock_milli
             LIMIT 100",
        )?;
        for r in low_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (mid, mname) = r?;
            mat_accum.entry(mid).or_insert_with(|| {
                let mut reasons = BTreeSet::new();
                reasons.insert(format!("Below minimum stock threshold ({})", mname));
                MatReqAccum {
                    base_required_milli: 0,
                    wastage_milli: 0,
                    res_for_open_milli: 0,
                    earliest_date: String::new(),
                    reasons,
                    products: BTreeSet::new(),
                }
            });
        }
    }

    // 4. Build consolidated Purchase Suggestions
    let mut purchase_suggestions = Vec::new();
    let mut total_budget = 0i64;
    let mut missing_cost_items_count = 0i64;

    for (mid, req) in mat_accum {
        let row: Option<(String, String, String, i64, i64, i64, i64)> = conn
            .query_row(
                "SELECT name, sku, unit, current_stock_milli, COALESCE(reserved_stock_milli, 0),
                        minimum_stock_milli, avg_cost_paise
                 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                params![mid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((mname, msku, munit, phy, res, min_stk, avg_cost)) = row else {
            continue;
        };

        let reserved_other = (res - req.res_for_open_milli).max(0);
        let avail = (phy - reserved_other).max(0);
        let (incoming_qty, earliest_inc_raw): (i64, String) = conn
            .query_row(
                "SELECT COALESCE(SUM(MAX(0, ordered_qty_milli - received_qty_milli)), 0),
                        COALESCE(MIN(CASE WHEN expected_date != '' THEN expected_date ELSE '9999-12-31' END), '9999-12-31')
                 FROM incoming_supplies
                 WHERE item_id = ?1 AND status IN ('CONFIRMED','PARTIALLY_RECEIVED')",
                params![mid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((0, "9999-12-31".to_string()));
        let earliest_inc = if earliest_inc_raw == "9999-12-31" {
            String::new()
        } else {
            earliest_inc_raw
        };

        let total_req = req.base_required_milli + req.wastage_milli;
        let min_target = if include_min { min_stk } else { 0 };
        let shortage = (total_req - avail).max(0);
        let suggested = ((total_req + min_target) - (avail + incoming_qty)).max(0);
        let (last_price, missing_cost, sup_id, sup_name) =
            resolve_latest_purchase_cost_and_supplier(conn, &mid, avg_cost);
        if suggested > 0 && missing_cost {
            missing_cost_items_count += 1;
        }
        let est_cost = calc_line_amount_paise(suggested, last_price).unwrap_or(0);
        total_budget = total_budget.saturating_add(est_cost);

        let urgency = if shortage > 0 && (!req.earliest_date.is_empty() && req.earliest_date <= today) {
            "CRITICAL"
        } else if shortage > 0 {
            "HIGH"
        } else {
            "NORMAL"
        };

        let reason_str = req.reasons.into_iter().collect::<Vec<_>>().join("; ");
        purchase_suggestions.push(PurchaseSuggestionRow {
            item_id: mid,
            item_name: mname,
            sku: msku,
            unit: munit,
            required_qty_milli: total_req,
            expected_wastage_milli: req.wastage_milli,
            physical_stock_milli: phy,
            reserved_stock_milli: res,
            available_stock_milli: avail,
            incoming_qty_milli: incoming_qty,
            min_stock_milli: min_stk,
            shortage_qty_milli: shortage,
            suggested_purchase_qty_milli: suggested,
            latest_purchase_price_paise: last_price,
            estimated_purchase_cost_paise: est_cost,
            missing_cost,
            preferred_supplier_id: sup_id,
            preferred_supplier_name: sup_name,
            urgency: urgency.to_string(),
            required_date: req.earliest_date,
            earliest_incoming_date: earliest_inc,
            reason: reason_str,
            contributing_products: req.products.into_iter().collect(),
        });
    }

    purchase_suggestions.sort_by(|a, b| {
        let rank = |u: &str| match u {
            "CRITICAL" => 0,
            "HIGH" => 1,
            _ => 2,
        };
        rank(&a.urgency)
            .cmp(&rank(&b.urgency))
            .then_with(|| b.suggested_purchase_qty_milli.cmp(&a.suggested_purchase_qty_milli))
    });

    Ok(PlanningResult {
        generated_at: Utc::now().to_rfc3339(),
        state_fingerprint: fingerprint,
        include_min_stock: include_min,
        total_pending_orders_count,
        total_estimated_purchase_budget_paise: total_budget,
        missing_cost_items_count,
        warnings,
        production_requirements: prod_reqs,
        purchase_suggestions,
    })
}

pub fn create_incoming_supply(
    conn: &mut Connection,
    input: CreateIncomingSupplyInput,
) -> AppResult<IncomingSupplyRecord> {
    let idem = input.idempotency_key.trim().to_string();
    if idem.len() < 8 || idem.len() > 128 {
        return Err(AppError::Validation("Valid idempotency key required.".into()));
    }
    if input.ordered_qty_milli <= 0 {
        return Err(AppError::Validation("Ordered quantity must be positive.".into()));
    }
    let exp_cost = input.expected_unit_cost_paise.unwrap_or(0);
    if exp_cost < 0 {
        return Err(AppError::Validation("Expected unit cost cannot be negative.".into()));
    }
    let lead_days = input.lead_time_days.unwrap_or(0).max(0);
    let (exp_date, exp_epoch) = match input.expected_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => parse_tx_date(Some(d))?,
        None => (String::new(), 0),
    };

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM incoming_supplies WHERE idempotency_key = ?1",
            params![idem],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        tx.commit()?;
        return get_incoming_supply_by_id(conn, &existing_id);
    }

    let item_exists: bool = tx.query_row(
        "SELECT COUNT(*) > 0 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
        params![input.item_id],
        |r| r.get(0),
    )?;
    if !item_exists {
        return Err(AppError::NotFound("Inventory item not found.".into()));
    }
    if let Some(ref sid) = input.supplier_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let sup_ok: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM customers WHERE id = ?1 AND party_role IN ('SUPPLIER', 'BOTH')",
            params![sid],
            |r| r.get(0),
        )?;
        if !sup_ok {
            return Err(AppError::NotFound("Supplier not found.".into()));
        }
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO incoming_supplies (
            id, reference_no, supplier_id, item_id, ordered_qty_milli, received_qty_milli,
            expected_unit_cost_paise, expected_date, expected_date_epoch_ms, lead_time_days,
            status, notes, idempotency_key, created_at, updated_at
         ) VALUES (?1,?2,?3,?4,?5,0,?6,?7,?8,?9,'CONFIRMED',?10,?11,?12,?12)",
        params![
            id,
            input.reference_no.unwrap_or_default().trim(),
            input.supplier_id,
            input.item_id,
            input.ordered_qty_milli,
            exp_cost,
            exp_date,
            exp_epoch,
            lead_days,
            input.notes.unwrap_or_default().trim(),
            idem,
            now
        ],
    )?;
    tx.commit()?;
    get_incoming_supply_by_id(conn, &id)
}

fn get_incoming_supply_by_id(conn: &Connection, id: &str) -> AppResult<IncomingSupplyRecord> {
    conn.query_row(
        "SELECT ins.id, ins.reference_no, ins.supplier_id, COALESCE(c.name, ''),
                ins.item_id, ii.name, ii.unit, ins.ordered_qty_milli, ins.received_qty_milli,
                MAX(0, ins.ordered_qty_milli - ins.received_qty_milli),
                ins.expected_unit_cost_paise, ins.expected_date, ins.lead_time_days,
                ins.status, ins.notes, ins.created_at
         FROM incoming_supplies ins
         JOIN inventory_items ii ON ii.id = ins.item_id
         LEFT JOIN customers c ON c.id = ins.supplier_id
         WHERE ins.id = ?1",
        params![id],
        |r| {
            Ok(IncomingSupplyRecord {
                id: r.get(0)?,
                reference_no: r.get(1)?,
                supplier_id: r.get(2)?,
                supplier_name: r.get(3)?,
                item_id: r.get(4)?,
                item_name: r.get(5)?,
                unit: r.get(6)?,
                ordered_qty_milli: r.get(7)?,
                received_qty_milli: r.get(8)?,
                remaining_qty_milli: r.get(9)?,
                expected_unit_cost_paise: r.get(10)?,
                expected_date: r.get(11)?,
                lead_time_days: r.get(12)?,
                status: r.get(13)?,
                notes: r.get(14)?,
                created_at: r.get(15)?,
            })
        },
    )
    .map_err(|_| AppError::NotFound("Incoming supply record not found.".into()))
}

pub fn list_incoming_supplies(
    conn: &Connection,
    include_closed: bool,
) -> AppResult<Vec<IncomingSupplyRecord>> {
    let where_sql = if include_closed {
        ""
    } else {
        "WHERE ins.status IN ('CONFIRMED', 'PARTIALLY_RECEIVED')"
    };
    let sql = format!(
        "SELECT ins.id, ins.reference_no, ins.supplier_id, COALESCE(c.name, ''),
                ins.item_id, ii.name, ii.unit, ins.ordered_qty_milli, ins.received_qty_milli,
                MAX(0, ins.ordered_qty_milli - ins.received_qty_milli),
                ins.expected_unit_cost_paise, ins.expected_date, ins.lead_time_days,
                ins.status, ins.notes, ins.created_at
         FROM incoming_supplies ins
         JOIN inventory_items ii ON ii.id = ins.item_id
         LEFT JOIN customers c ON c.id = ins.supplier_id
         {where_sql}
         ORDER BY ins.expected_date_epoch_ms ASC, ins.created_at DESC
         LIMIT 200"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(IncomingSupplyRecord {
                id: r.get(0)?,
                reference_no: r.get(1)?,
                supplier_id: r.get(2)?,
                supplier_name: r.get(3)?,
                item_id: r.get(4)?,
                item_name: r.get(5)?,
                unit: r.get(6)?,
                ordered_qty_milli: r.get(7)?,
                received_qty_milli: r.get(8)?,
                remaining_qty_milli: r.get(9)?,
                expected_unit_cost_paise: r.get(10)?,
                expected_date: r.get(11)?,
                lead_time_days: r.get(12)?,
                status: r.get(13)?,
                notes: r.get(14)?,
                created_at: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn update_incoming_supply_status(
    conn: &mut Connection,
    id: &str,
    status: &str,
    received_qty_milli: Option<i64>,
) -> AppResult<IncomingSupplyRecord> {
    let clean_status = status.trim().to_uppercase();
    if !matches!(
        clean_status.as_str(),
        "CONFIRMED" | "PARTIALLY_RECEIVED" | "RECEIVED" | "CANCELLED"
    ) {
        return Err(AppError::Validation("Invalid incoming supply status.".into()));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current: Option<(String, i64, i64)> = tx
        .query_row(
            "SELECT status, ordered_qty_milli, received_qty_milli FROM incoming_supplies WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((cur_status, ordered_qty, cur_rec)) = current else {
        return Err(AppError::NotFound("Incoming supply not found.".into()));
    };
    if matches!(cur_status.as_str(), "RECEIVED" | "CANCELLED") {
        return Err(AppError::Conflict(format!(
            "Incoming supply is already {} and cannot be modified.",
            cur_status
        )));
    }
    let rec_qty = if clean_status == "RECEIVED" {
        received_qty_milli.unwrap_or(ordered_qty).max(0)
    } else {
        received_qty_milli.unwrap_or(cur_rec).max(0)
    };
    if rec_qty > ordered_qty {
        return Err(AppError::Validation(
            "Received quantity cannot exceed ordered quantity.".into(),
        ));
    }
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "UPDATE incoming_supplies
         SET status = ?1,
             received_qty_milli = ?2,
             updated_at = ?3
         WHERE id = ?4",
        params![clean_status, rec_qty, now, id],
    )?;
    tx.commit()?;
    get_incoming_supply_by_id(conn, id)
}

pub fn create_purchase_draft_from_plan(
    conn: &mut Connection,
    input: CreatePurchaseDraftInput,
) -> AppResult<PurchaseDraftRecord> {
    let idem = input.idempotency_key.trim().to_string();
    if idem.len() < 8 || idem.len() > 128 {
        return Err(AppError::Validation("Valid idempotency key required.".into()));
    }
    if input.items.is_empty() {
        return Err(AppError::Validation("At least one purchase item is required.".into()));
    }
    let fp = input.plan_fingerprint.as_deref().unwrap_or("").trim().to_string();

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM purchase_drafts WHERE idempotency_key = ?1",
            params![idem],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        tx.commit()?;
        return get_purchase_draft_by_id(conn, &existing_id);
    }

    let stale = check_plan_staleness(&tx, &fp)?;
    if stale.is_stale {
        return Err(AppError::Conflict(
            "Plan is stale because stock, orders, BOMs, or incoming supplies changed. Refresh the plan before creating a draft.".into(),
        ));
    }

    let dup: bool = tx.query_row(
        "SELECT COUNT(*) > 0 FROM purchase_drafts WHERE plan_fingerprint = ?1 AND status = 'DRAFT'",
        params![fp],
        |r| r.get(0),
    )?;
    if dup {
        return Err(AppError::Conflict(
            "An active Purchase Draft already exists for this exact plan snapshot.".into(),
        ));
    }

    let supplier_id_clean = input
        .supplier_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(ref sid) = supplier_id_clean {
        let sup_ok: bool = tx.query_row(
            "SELECT COUNT(*) > 0 FROM customers WHERE id = ?1 AND party_role IN ('SUPPLIER', 'BOTH')",
            params![sid],
            |r| r.get(0),
        )?;
        if !sup_ok {
            return Err(AppError::NotFound("Supplier not found for purchase draft.".into()));
        }
    }

    let id = Uuid::new_v4().to_string();
    let suffix = &id[..6].to_uppercase();
    let seq: i64 = tx.query_row("SELECT COALESCE(MAX(rowid), 0) + 1 FROM purchase_drafts", [], |r| r.get(0))?;
    let draft_no = format!("PD-{}-{:04}-{}", parse_tx_date(None)?.0.replace('-', ""), seq, suffix);
    let now = Utc::now().to_rfc3339();
    let mut total_est = 0i64;
    let mut resolved_items = Vec::with_capacity(input.items.len());

    for it in &input.items {
        if it.suggested_qty_milli <= 0 {
            return Err(AppError::Validation("Suggested purchase quantity must be positive.".into()));
        }
        let (iname, avg_cost): (String, i64) = tx
            .query_row(
                "SELECT name, avg_cost_paise FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                params![it.item_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("Item not found for purchase draft.".into()))?;
        let unit_cost = it.estimated_unit_cost_paise.unwrap_or(avg_cost).max(0);
        let line_est = calc_line_amount_paise(it.suggested_qty_milli, unit_cost)?;
        total_est = total_est
            .checked_add(line_est)
            .ok_or_else(|| AppError::Validation("Purchase draft total exceeds limit.".into()))?;
        resolved_items.push((
            it.item_id.clone(),
            iname,
            it.suggested_qty_milli,
            unit_cost,
            line_est,
            it.reason.clone().unwrap_or_default(),
            it.required_date.clone().unwrap_or_default(),
        ));
    }

    tx.execute(
        "INSERT INTO purchase_drafts (
            id, draft_no, supplier_id, plan_fingerprint, status,
            total_estimated_paise, notes, idempotency_key, created_at, updated_at
         ) VALUES (?1,?2,?3,?4,'DRAFT',?5,?6,?7,?8,?8)",
        params![
            id,
            draft_no,
            supplier_id_clean,
            fp,
            total_est,
            input.notes.unwrap_or_default().trim(),
            idem,
            now
        ],
    )?;

    for (iid, iname, qty, uc, tot, reason, req_d) in resolved_items {
        tx.execute(
            "INSERT INTO purchase_draft_items (
                id, draft_id, item_id, item_name, suggested_qty_milli,
                estimated_unit_cost_paise, estimated_total_paise, reason, required_date
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![Uuid::new_v4().to_string(), id, iid, iname, qty, uc, tot, reason, req_d],
        )?;
    }

    tx.commit()?;
    get_purchase_draft_by_id(conn, &id)
}

fn get_purchase_draft_by_id(conn: &Connection, id: &str) -> AppResult<PurchaseDraftRecord> {
    let head: (String, String, Option<String>, String, String, String, i64, String, String) = conn
        .query_row(
            "SELECT pd.id, pd.draft_no, pd.supplier_id, COALESCE(c.name, ''), pd.plan_fingerprint,
                    pd.status, pd.total_estimated_paise, pd.notes, pd.created_at
             FROM purchase_drafts pd
             LEFT JOIN customers c ON c.id = pd.supplier_id
             WHERE pd.id = ?1",
            params![id],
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
                ))
            },
        )
        .map_err(|_| AppError::NotFound("Purchase draft not found.".into()))?;

    let mut stmt = conn.prepare(
        "SELECT id, item_id, item_name, suggested_qty_milli, estimated_unit_cost_paise,
                estimated_total_paise, reason, required_date
         FROM purchase_draft_items WHERE draft_id = ?1 ORDER BY rowid ASC",
    )?;
    let items = stmt
        .query_map(params![id], |r| {
            Ok(PurchaseDraftItemRecord {
                id: r.get(0)?,
                item_id: r.get(1)?,
                item_name: r.get(2)?,
                suggested_qty_milli: r.get(3)?,
                estimated_unit_cost_paise: r.get(4)?,
                estimated_total_paise: r.get(5)?,
                reason: r.get(6)?,
                required_date: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(PurchaseDraftRecord {
        id: head.0,
        draft_no: head.1,
        supplier_id: head.2,
        supplier_name: head.3,
        plan_fingerprint: head.4,
        status: head.5,
        total_estimated_paise: head.6,
        notes: head.7,
        created_at: head.8,
        items,
    })
}

pub fn list_purchase_drafts(conn: &Connection) -> AppResult<Vec<PurchaseDraftRecord>> {
    let mut stmt = conn.prepare("SELECT id FROM purchase_drafts ORDER BY created_at DESC LIMIT 100")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_purchase_draft_by_id(conn, &id)?);
    }
    Ok(out)
}

pub fn cancel_purchase_draft(conn: &mut Connection, draft_id: &str) -> AppResult<PurchaseDraftRecord> {
    let now = Utc::now().to_rfc3339();
    let changed = conn.execute(
        "UPDATE purchase_drafts SET status = 'CANCELLED', updated_at = ?1 WHERE id = ?2 AND status = 'DRAFT'",
        params![now, draft_id],
    )?;
    if changed == 0 {
        return Err(AppError::Conflict("Only active DRAFT purchase plans can be cancelled.".into()));
    }
    get_purchase_draft_by_id(conn, draft_id)
}

pub fn create_production_plan_draft(
    conn: &mut Connection,
    input: CreateProductionPlanDraftInput,
) -> AppResult<ProductionBatchRecord> {
    let avail: BomAvailabilityCheck =
        crate::services::manufacturing::check_bom_availability(conn, &input.bom_id, input.planned_qty_milli)?;
    let bom = crate::services::manufacturing::get_bom_detail(conn, &input.bom_id)?;
    let consumptions = avail
        .materials
        .into_iter()
        .map(|m| ProductionConsumptionInput {
            material_item_id: m.material_item_id,
            planned_qty_milli: m.required_qty_milli,
            actual_qty_milli: m.required_qty_milli,
            wastage_qty_milli: Some(0),
        })
        .collect();
    create_production_batch(
        conn,
        CreateProductionBatchInput {
            bom_id: Some(input.bom_id),
            finished_item_id: bom.finished_item_id,
            batch_date: input.batch_date,
            mode: Some("DRAFT".to_string()),
            planned_qty_milli: input.planned_qty_milli,
            good_qty_milli: None,
            wastage_qty_milli: None,
            damaged_qty_milli: None,
            scrap_qty_milli: None,
            scrap_recovery_paise: None,
            labour_cost_paise: Some(avail.estimated_labour_paise),
            overhead_cost_paise: Some(avail.estimated_overhead_paise),
            labour_source: Some("ABSORBED_INTERNAL".to_string()),
            notes: input.notes,
            idempotency_key: input.idempotency_key,
            consumptions,
        },
    )
}
