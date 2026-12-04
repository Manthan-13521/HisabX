//! Product Cost Analysis & Profit Simulator Service (AquaSync V1.4)
//!
//! Pure read-only analytical service built directly on top of V1.3 manufacturing,
//! inventory costing (FIFO / MWA), purchase price history, and sales ledger records.
//! Never mutates stock, prices, or accounting entries.

use crate::error::{AppError, AppResult};
use crate::services::{
    calc_line_amount_paise, ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn half_up_div(num: i128, den: i128) -> i64 {
    if den == 0 {
        return 0;
    }
    let sign = if (num < 0) ^ (den < 0) { -1i128 } else { 1i128 };
    let a = num.abs();
    let b = den.abs();
    let q = (a + b / 2) / b;
    let signed = sign * q;
    signed.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentCostBreakdownRow {
    pub material_item_id: String,
    pub material_name: String,
    pub sku: String,
    pub unit: String,
    pub qty_per_unit_milli: i64,
    pub scrap_pct_bps: i64,
    pub effective_qty_per_unit_milli: i64,
    pub current_unit_cost_paise: i64,
    pub estimated_cost_per_unit_paise: i64,
    pub share_bps: i64,
    pub cost_source: String, // "FIFO_LOT" | "MWA_AVG" | "LAST_PURCHASE" | "MISSING"
    pub missing_cost: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchasePriceHistoryPoint {
    pub material_item_id: String,
    pub material_name: String,
    pub unit: String,
    pub tx_date: String,
    pub qty_milli: i64,
    pub unit_cost_paise: i64,
    pub reason: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCostHistoryPoint {
    pub batch_id: String,
    pub batch_no: String,
    pub batch_date: String,
    pub bom_revision_id: Option<String>,
    pub planned_qty_milli: i64,
    pub good_qty_milli: i64,
    pub wastage_qty_milli: i64,
    pub damaged_qty_milli: i64,
    pub estimated_material_cost_paise: i64,
    pub actual_material_cost_paise: i64,
    pub labour_cost_paise: i64,
    pub overhead_cost_paise: i64,
    pub scrap_recovery_paise: i64,
    pub total_actual_cost_paise: i64,
    pub unit_actual_cost_paise: i64,
    pub unit_estimated_cost_paise: i64,
    pub variance_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostChangeDriver {
    pub driver_type: String, // "MATERIAL" | "LABOUR" | "OVERHEAD" | "SCRAP_RECOVERY"
    pub item_id: Option<String>,
    pub label: String,
    pub previous_cost_paise: i64,
    pub current_cost_paise: i64,
    pub delta_paise: i64,
    pub price_effect_paise: i64,
    pub consumption_effect_paise: i64,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SellingPriceHistoryPoint {
    pub tx_id: String,
    pub tx_date: String,
    pub customer_id: String,
    pub customer_name: String,
    pub qty_milli: i64,
    pub sell_price_paise: i64,
    pub discount_paise: i64,
    pub cogs_paise: Option<i64>,
    pub gross_profit_paise: Option<i64>,
    pub cost_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductCostAnalysisResponse {
    pub item_id: String,
    pub item_name: String,
    pub sku: String,
    pub unit: String,
    pub item_type: String,
    pub valuation_method: String,
    pub has_bom: bool,
    pub bom_id: Option<String>,
    pub bom_name: Option<String>,
    pub default_sell_price_paise: i64,
    pub current_stock_milli: i64,
    pub current_avg_cost_paise: i64,
    // Cost summary per unit
    pub latest_estimated_cost_paise: i64,
    pub estimated_material_cost_paise: i64,
    pub estimated_labour_cost_paise: i64,
    pub estimated_overhead_cost_paise: i64,
    pub previous_manufacturing_cost_paise: Option<i64>,
    pub latest_actual_manufacturing_cost_paise: Option<i64>,
    pub weighted_avg_historical_cost_paise: Option<i64>,
    pub cost_change_paise: i64,
    pub cost_change_bps: i64,
    pub comparison_label: String,
    pub cost_change_summary: String,
    pub has_missing_costs: bool,
    pub missing_cost_components: Vec<String>,
    // Profitability summary
    pub total_sold_qty_milli: i64,
    pub total_sales_revenue_paise: i64,
    pub total_accounting_cogs_paise: i64,
    pub actual_gross_profit_paise: i64,
    pub actual_gross_margin_bps: i64,
    pub uncosted_sales_lines: i64,
    pub estimated_unit_profit_paise: i64,
    pub estimated_margin_bps: i64,
    // Breakdowns
    pub components: Vec<ComponentCostBreakdownRow>,
    pub cost_drivers: Vec<CostChangeDriver>,
    pub batch_history: Vec<BatchCostHistoryPoint>,
    pub material_price_history: Vec<PurchasePriceHistoryPoint>,
    pub selling_history: Vec<SellingPriceHistoryPoint>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitSimulationInput {
    pub estimated_unit_cost_paise: i64,
    pub proposed_sell_price_paise: i64,
    pub expected_qty_milli: i64,
    pub desired_margin_bps: Option<i64>,
    pub desired_profit_paise: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitSimulationResult {
    pub is_estimate: bool,
    pub estimated_unit_cost_paise: i64,
    pub proposed_sell_price_paise: i64,
    pub expected_qty_milli: i64,
    pub unit_profit_paise: i64,
    pub total_revenue_paise: i64,
    pub total_cost_paise: i64,
    pub total_gross_profit_paise: i64,
    pub gross_margin_bps: i64,
    pub required_sell_price_for_margin_paise: Option<i64>,
    pub required_sell_price_for_profit_paise: Option<i64>,
}

fn resolve_replacement_unit_cost(
    conn: &Connection,
    item_id: &str,
    valuation_method: &str,
    avg_cost_paise: i64,
) -> (i64, String, bool) {
    if valuation_method == "FIFO" {
        let lot_cost: Option<i64> = conn
            .query_row(
                "SELECT unit_cost_paise FROM inventory_lots
                 WHERE item_id = ?1 AND remaining_qty_milli > 0
                 ORDER BY lot_date_epoch_ms ASC, created_at ASC, id ASC LIMIT 1",
                params![item_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if let Some(c) = lot_cost.filter(|v| *v > 0) {
            return (c, "FIFO_LOT".to_string(), false);
        }
    }
    if avg_cost_paise > 0 {
        return (avg_cost_paise, "MWA_AVG".to_string(), false);
    }
    let last_pur: Option<i64> = conn
        .query_row(
            "SELECT unit_cost_paise FROM inventory_transactions
             WHERE item_id = ?1 AND action = 'STOCK_IN'
               AND reason IN ('PURCHASE', 'OPENING_STOCK', 'PRODUCTION')
               AND unit_cost_paise > 0
             ORDER BY tx_date_epoch_ms DESC, created_at DESC LIMIT 1",
            params![item_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if let Some(c) = last_pur {
        return (c, "LAST_PURCHASE".to_string(), false);
    }
    (0, "MISSING".to_string(), true)
}

#[derive(Clone)]
struct BatchUnitProfile {
    label: String,
    total_unit_cost: i64,
    labour_per_unit: i64,
    overhead_per_unit: i64,
    scrap_per_unit: i64,
    materials: BTreeMap<String, (String, i64, i64, i64)>, // mat_id -> (name, qty_per_unit_milli, unit_cost, cost_per_unit)
}

fn load_batch_profile(conn: &Connection, batch_id: &str, batch_no: &str, good_qty_milli: i64, labour_paise: i64, overhead_paise: i64, scrap_paise: i64, total_actual_paise: i64) -> AppResult<BatchUnitProfile> {
    let mut stmt = conn.prepare(
        "SELECT pc.material_item_id, ii.name, pc.actual_qty_milli, pc.wastage_qty_milli, pc.unit_cost_paise, pc.total_cost_paise
         FROM production_consumptions pc
         JOIN inventory_items ii ON ii.id = pc.material_item_id
         WHERE pc.batch_id = ?1",
    )?;
    let mut mats = BTreeMap::new();
    let rows = stmt.query_map(params![batch_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    let denom = good_qty_milli.max(1) as i128;
    for r in rows {
        let (mid, mname, act_qty, waste_qty, u_cost, tot_cost) = r?;
        let total_consumed = act_qty + waste_qty;
        let qty_per_unit = half_up_div((total_consumed as i128) * 1000, denom);
        let cost_per_unit = half_up_div((tot_cost as i128) * 1000, denom);
        mats.insert(mid, (mname, qty_per_unit, u_cost, cost_per_unit));
    }
    Ok(BatchUnitProfile {
        label: batch_no.to_string(),
        total_unit_cost: half_up_div((total_actual_paise as i128) * 1000, denom),
        labour_per_unit: half_up_div((labour_paise as i128) * 1000, denom),
        overhead_per_unit: half_up_div((overhead_paise as i128) * 1000, denom),
        scrap_per_unit: half_up_div((scrap_paise as i128) * 1000, denom),
        materials: mats,
    })
}

fn compare_profiles(prev: &BatchUnitProfile, curr: &BatchUnitProfile) -> Vec<CostChangeDriver> {
    let mut drivers = Vec::new();
    let mut all_mats: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in &prev.materials {
        all_mats.insert(k.clone(), v.0.clone());
    }
    for (k, v) in &curr.materials {
        all_mats.insert(k.clone(), v.0.clone());
    }
    for (mid, mname) in all_mats {
        let (p_qty, p_uc, p_cost) = prev
            .materials
            .get(&mid)
            .map(|x| (x.1, x.2, x.3))
            .unwrap_or((0, 0, 0));
        let (c_qty, c_uc, c_cost) = curr
            .materials
            .get(&mid)
            .map(|x| (x.1, x.2, x.3))
            .unwrap_or((0, 0, 0));
        let delta = c_cost - p_cost;
        if delta == 0 {
            continue;
        }
        let price_eff = if p_qty > 0 && c_qty > 0 {
            half_up_div((p_qty as i128) * ((c_uc - p_uc) as i128), 1000)
        } else {
            0
        };
        let cons_eff = delta - price_eff;
        let verb = if delta > 0 { "increased" } else { "decreased" };
        let reason_detail = if price_eff != 0 && cons_eff == 0 {
            "purchase price change".to_string()
        } else if price_eff == 0 && cons_eff != 0 {
            "quantity/wastage/recipe change".to_string()
        } else {
            format!(
                "price {:+.2} + qty/wastage {:+.2}",
                price_eff as f64 / 100.0,
                cons_eff as f64 / 100.0
            )
        };
        drivers.push(CostChangeDriver {
            driver_type: "MATERIAL".to_string(),
            item_id: Some(mid),
            label: mname.clone(),
            previous_cost_paise: p_cost,
            current_cost_paise: c_cost,
            delta_paise: delta,
            price_effect_paise: price_eff,
            consumption_effect_paise: cons_eff,
            explanation: format!(
                "{} {} by ₹{:.2} ({})",
                mname,
                verb,
                delta.abs() as f64 / 100.0,
                reason_detail
            ),
        });
    }
    let lab_delta = curr.labour_per_unit - prev.labour_per_unit;
    if lab_delta != 0 {
        drivers.push(CostChangeDriver {
            driver_type: "LABOUR".to_string(),
            item_id: None,
            label: "Labour".to_string(),
            previous_cost_paise: prev.labour_per_unit,
            current_cost_paise: curr.labour_per_unit,
            delta_paise: lab_delta,
            price_effect_paise: lab_delta,
            consumption_effect_paise: 0,
            explanation: format!(
                "Labour cost {} by ₹{:.2} per unit",
                if lab_delta > 0 { "increased" } else { "decreased" },
                lab_delta.abs() as f64 / 100.0
            ),
        });
    }
    let oh_delta = curr.overhead_per_unit - prev.overhead_per_unit;
    if oh_delta != 0 {
        drivers.push(CostChangeDriver {
            driver_type: "OVERHEAD".to_string(),
            item_id: None,
            label: "Production Overhead".to_string(),
            previous_cost_paise: prev.overhead_per_unit,
            current_cost_paise: curr.overhead_per_unit,
            delta_paise: oh_delta,
            price_effect_paise: oh_delta,
            consumption_effect_paise: 0,
            explanation: format!(
                "Overhead cost {} by ₹{:.2} per unit",
                if oh_delta > 0 { "increased" } else { "decreased" },
                oh_delta.abs() as f64 / 100.0
            ),
        });
    }
    let scrap_delta = -(curr.scrap_per_unit - prev.scrap_per_unit);
    if scrap_delta != 0 {
        drivers.push(CostChangeDriver {
            driver_type: "SCRAP_RECOVERY".to_string(),
            item_id: None,
            label: "Scrap Recovery Offset".to_string(),
            previous_cost_paise: -prev.scrap_per_unit,
            current_cost_paise: -curr.scrap_per_unit,
            delta_paise: scrap_delta,
            price_effect_paise: scrap_delta,
            consumption_effect_paise: 0,
            explanation: format!(
                "Scrap recovery offset changed net cost by {:+.2}",
                scrap_delta as f64 / 100.0
            ),
        });
    }
    drivers.sort_by(|a, b| b.delta_paise.abs().cmp(&a.delta_paise.abs()));
    drivers
}

pub fn get_product_cost_analysis(
    conn: &Connection,
    item_id: &str,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<ProductCostAnalysisResponse> {
    let start_ms = start_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ist_start_of_day_epoch_ms)
        .transpose()?;
    let end_ms = end_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ist_end_exclusive_epoch_ms)
        .transpose()?;

    let item_row: Option<(String, String, String, String, i64, i64, i64)> = conn
        .query_row(
            "SELECT name, sku, unit, item_type, default_sell_price_paise, current_stock_milli, avg_cost_paise
             FROM inventory_items WHERE id = ?1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;
    let Some((item_name, sku, unit, item_type, default_sell_price_paise, current_stock_milli, current_avg_cost_paise)) = item_row else {
        return Err(AppError::NotFound("Product not found.".into()));
    };

    let valuation_method: String = conn
        .query_row(
            "SELECT COALESCE(inventory_valuation_method, 'MWA') FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "MWA".to_string());

    // 1. Active BOM & current replacement estimated cost
    let bom_row: Option<(String, String, i64, i64, i64)> = conn
        .query_row(
            "SELECT id, name, output_qty_milli, standard_labour_paise, standard_overhead_paise
             FROM boms WHERE finished_item_id = ?1 AND is_active = 1
             ORDER BY updated_at DESC LIMIT 1",
            params![item_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let mut has_bom = false;
    let mut bom_id_opt = None;
    let mut bom_name_opt = None;
    let mut components = Vec::new();
    let mut missing_cost_components = Vec::new();
    let mut est_mat_per_unit = 0i64;
    let mut est_labour_per_unit = 0i64;
    let mut est_overhead_per_unit = 0i64;
    let mut current_bom_profile_mats: BTreeMap<String, (String, i64, i64, i64)> = BTreeMap::new();

    if let Some((bid, bname, out_qty, std_lab, std_oh)) = bom_row {
        has_bom = true;
        bom_id_opt = Some(bid.clone());
        bom_name_opt = Some(bname);
        let out_den = out_qty.max(1) as i128;
        est_labour_per_unit = half_up_div((std_lab as i128) * 1000, out_den);
        est_overhead_per_unit = half_up_div((std_oh as i128) * 1000, out_den);

        let mut b_stmt = conn.prepare(
            "SELECT bi.material_item_id, ii.name, ii.sku, ii.unit,
                    bi.qty_per_batch_milli, bi.default_scrap_pct_bps, ii.avg_cost_paise
             FROM bom_items bi
             JOIN inventory_items ii ON ii.id = bi.material_item_id
             WHERE bi.bom_id = ?1
             ORDER BY bi.rowid ASC",
        )?;
        let raw_lines = b_stmt
            .query_map(params![bid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        for (mid, mname, msku, munit, qty_batch, scrap_bps, m_avg) in raw_lines {
            let base_per_unit = half_up_div((qty_batch as i128) * 1000, out_den);
            let eff_per_unit = half_up_div((base_per_unit as i128) * ((10_000 + scrap_bps) as i128), 10_000);
            let (ucost, src, is_missing) = resolve_replacement_unit_cost(conn, &mid, &valuation_method, m_avg);
            if is_missing {
                missing_cost_components.push(mname.clone());
            }
            let est_cost = calc_line_amount_paise(eff_per_unit, ucost).unwrap_or(0);
            est_mat_per_unit += est_cost;
            current_bom_profile_mats.insert(mid.clone(), (mname.clone(), eff_per_unit, ucost, est_cost));
            components.push(ComponentCostBreakdownRow {
                material_item_id: mid,
                material_name: mname,
                sku: msku,
                unit: munit,
                qty_per_unit_milli: base_per_unit,
                scrap_pct_bps: scrap_bps,
                effective_qty_per_unit_milli: eff_per_unit,
                current_unit_cost_paise: ucost,
                estimated_cost_per_unit_paise: est_cost,
                share_bps: 0,
                cost_source: src,
                missing_cost: is_missing,
            });
        }
    } else {
        let (ucost, _src, is_missing) =
            resolve_replacement_unit_cost(conn, item_id, &valuation_method, current_avg_cost_paise);
        est_mat_per_unit = ucost;
        if is_missing {
            missing_cost_components.push(item_name.clone());
        }
    }

    let latest_estimated_cost_paise = est_mat_per_unit + est_labour_per_unit + est_overhead_per_unit;
    if latest_estimated_cost_paise > 0 {
        for c in &mut components {
            c.share_bps = half_up_div((c.estimated_cost_per_unit_paise as i128) * 10_000, latest_estimated_cost_paise as i128);
        }
    }

    // 2. Historical manufacturing batches
    let mut batch_clauses = vec![
        "finished_item_id = ?1".to_string(),
        "status = 'COMPLETED'".to_string(),
        "is_reversed = 0".to_string(),
        "good_qty_milli > 0".to_string(),
    ];
    let mut batch_binds: Vec<rusqlite::types::Value> = vec![item_id.to_string().into()];
    if let Some(s) = start_ms {
        let idx = batch_binds.len() + 1;
        batch_clauses.push(format!("batch_date_epoch_ms >= ?{idx}"));
        batch_binds.push(s.into());
    }
    if let Some(e) = end_ms {
        let idx = batch_binds.len() + 1;
        batch_clauses.push(format!("batch_date_epoch_ms < ?{idx}"));
        batch_binds.push(e.into());
    }
    let batch_agg_sql = format!(
        "SELECT COALESCE(SUM(good_qty_milli), 0), COALESCE(SUM(total_actual_cost_paise), 0)
         FROM production_batches WHERE {}",
        batch_clauses.join(" AND ")
    );
    let (agg_good_qty, agg_actual_cost): (i64, i64) = conn.query_row(
        &batch_agg_sql,
        rusqlite::params_from_iter(batch_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let batch_sql = format!(
        "SELECT id, batch_no, batch_date, bom_revision_id, planned_qty_milli, good_qty_milli,
                wastage_qty_milli, damaged_qty_milli, estimated_material_cost_paise,
                actual_material_cost_paise, labour_cost_paise, overhead_cost_paise,
                scrap_recovery_paise, total_actual_cost_paise, unit_finished_cost_paise
         FROM production_batches
         WHERE {}
         ORDER BY batch_date_epoch_ms DESC, created_at DESC
         LIMIT 50",
        batch_clauses.join(" AND ")
    );
    let mut b_hist_stmt = conn.prepare(&batch_sql)?;
    let raw_batches = b_hist_stmt
        .query_map(rusqlite::params_from_iter(batch_binds.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, i64>(13)?,
                r.get::<_, i64>(14)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut batch_history = Vec::with_capacity(raw_batches.len());
    let mut sum_good_qty = 0i128;
    let mut sum_actual_cost = 0i128;
    for b in &raw_batches {
        sum_good_qty += b.5 as i128;
        sum_actual_cost += b.13 as i128;
        let est_total = b.8 + b.10 + b.11 - b.12;
        let unit_est = half_up_div((est_total as i128) * 1000, b.5.max(1) as i128);
        batch_history.push(BatchCostHistoryPoint {
            batch_id: b.0.clone(),
            batch_no: b.1.clone(),
            batch_date: b.2.clone(),
            bom_revision_id: b.3.clone(),
            planned_qty_milli: b.4,
            good_qty_milli: b.5,
            wastage_qty_milli: b.6,
            damaged_qty_milli: b.7,
            estimated_material_cost_paise: b.8,
            actual_material_cost_paise: b.9,
            labour_cost_paise: b.10,
            overhead_cost_paise: b.11,
            scrap_recovery_paise: b.12,
            total_actual_cost_paise: b.13,
            unit_actual_cost_paise: b.14,
            unit_estimated_cost_paise: unit_est,
            variance_paise: b.13 - est_total,
        });
    }

    let latest_actual_manufacturing_cost_paise = raw_batches.first().map(|b| b.14);
    let previous_manufacturing_cost_paise = if raw_batches.len() >= 2 {
        Some(raw_batches[1].14)
    } else {
        raw_batches.first().map(|b| b.14)
    };
    let weighted_avg_historical_cost_paise = if agg_good_qty > 0 {
        Some(half_up_div((agg_actual_cost as i128) * 1000, agg_good_qty as i128))
    } else if sum_good_qty > 0 {
        Some(half_up_div(sum_actual_cost * 1000, sum_good_qty))
    } else {
        None
    };

    // Build cost change comparison: if BOM + >=1 completed batch exist, compare latest/previous batch against current estimated cost (or batch N-1 vs batch N if current BOM is absent)
    let mut cost_drivers = Vec::new();
    let mut cost_change_paise = 0i64;
    let mut cost_change_bps = 0i64;
    let mut comparison_label = "No historical batches yet".to_string();
    let mut cost_change_summary = if has_bom {
        format!(
            "Current estimated manufacturing cost for {} is ₹{:.2} per {}.",
            item_name,
            latest_estimated_cost_paise as f64 / 100.0,
            unit
        )
    } else {
        format!(
            "No manufacturing recipe (BOM) linked. Current replacement cost is ₹{:.2} per {}.",
            latest_estimated_cost_paise as f64 / 100.0,
            unit
        )
    };

    if has_bom && !raw_batches.is_empty() {
        let base_b = &raw_batches[0];
        let prev_prof = load_batch_profile(
            conn,
            &base_b.0,
            &base_b.1,
            base_b.5,
            base_b.10,
            base_b.11,
            base_b.12,
            base_b.13,
        )?;
        let curr_prof = BatchUnitProfile {
            label: "Current Estimated".to_string(),
            total_unit_cost: latest_estimated_cost_paise,
            labour_per_unit: est_labour_per_unit,
            overhead_per_unit: est_overhead_per_unit,
            scrap_per_unit: 0,
            materials: current_bom_profile_mats,
        };
        cost_drivers = compare_profiles(&prev_prof, &curr_prof);
        cost_change_paise = curr_prof.total_unit_cost - prev_prof.total_unit_cost;
        cost_change_bps = if prev_prof.total_unit_cost > 0 {
            half_up_div((cost_change_paise as i128) * 10_000, prev_prof.total_unit_cost as i128)
        } else {
            0
        };
        comparison_label = format!("Batch {} vs Current Estimated", prev_prof.label);
        if cost_change_paise != 0 {
            let top = cost_drivers
                .first()
                .map(|d| {
                    format!(
                        " {} accounts for {:+.2} of this change.",
                        d.label,
                        d.delta_paise as f64 / 100.0
                    )
                })
                .unwrap_or_default();
            cost_change_summary = format!(
                "{} now costs ₹{:.2} {} to manufacture (₹{:.2} → ₹{:.2}).{}",
                item_name,
                cost_change_paise.abs() as f64 / 100.0,
                if cost_change_paise > 0 { "more" } else { "less" },
                prev_prof.total_unit_cost as f64 / 100.0,
                curr_prof.total_unit_cost as f64 / 100.0,
                top
            );
        } else {
            cost_change_summary = format!(
                "{} estimated manufacturing cost (₹{:.2}) matches Batch {}.",
                item_name,
                curr_prof.total_unit_cost as f64 / 100.0,
                prev_prof.label
            );
        }
    } else if raw_batches.len() >= 2 {
        let curr_b = &raw_batches[0];
        let prev_b = &raw_batches[1];
        let prev_prof = load_batch_profile(conn, &prev_b.0, &prev_b.1, prev_b.5, prev_b.10, prev_b.11, prev_b.12, prev_b.13)?;
        let curr_prof = load_batch_profile(conn, &curr_b.0, &curr_b.1, curr_b.5, curr_b.10, curr_b.11, curr_b.12, curr_b.13)?;
        cost_drivers = compare_profiles(&prev_prof, &curr_prof);
        cost_change_paise = curr_prof.total_unit_cost - prev_prof.total_unit_cost;
        cost_change_bps = if prev_prof.total_unit_cost > 0 {
            half_up_div((cost_change_paise as i128) * 10_000, prev_prof.total_unit_cost as i128)
        } else {
            0
        };
        comparison_label = format!("Batch {} vs Batch {}", prev_prof.label, curr_prof.label);
    }

    // 3. Raw material purchase price history
    let mut history_items: Vec<(String, String, String)> = components
        .iter()
        .map(|c| (c.material_item_id.clone(), c.material_name.clone(), c.unit.clone()))
        .collect();
    if history_items.is_empty() {
        history_items.push((item_id.to_string(), item_name.clone(), unit.clone()));
    }
    let mut material_price_history = Vec::new();
    let mut ph_stmt = conn.prepare(
        "SELECT tx_date, quantity_milli, unit_cost_paise, reason, notes
         FROM inventory_transactions
         WHERE item_id = ?1 AND action = 'STOCK_IN'
           AND reason IN ('PURCHASE', 'OPENING_STOCK')
           AND unit_cost_paise > 0
         ORDER BY tx_date_epoch_ms DESC, created_at DESC
         LIMIT 20",
    )?;
    for (mid, mname, munit) in history_items {
        let rows = ph_stmt.query_map(params![mid], |r| {
            Ok(PurchasePriceHistoryPoint {
                material_item_id: mid.clone(),
                material_name: mname.clone(),
                unit: munit.clone(),
                tx_date: r.get(0)?,
                qty_milli: r.get(1)?,
                unit_cost_paise: r.get(2)?,
                reason: r.get(3)?,
                notes: r.get(4)?,
            })
        })?;
        for r in rows {
            material_price_history.push(r?);
        }
    }

    // 4. Historical selling prices & profitability (actual recorded net of returns; only costed lines count toward profit!)
    let mut sale_clauses = vec![
        "ti.item_id = ?1".to_string(),
        "( (t.category = 'SALE' AND t.transaction_type = 'sent' AND t.doc_kind IN ('SALE', 'LEGACY')) OR t.category = 'SALES_RETURN' )".to_string(),
        "t.is_reversed = 0".to_string(),
    ];
    let mut sale_binds: Vec<rusqlite::types::Value> = vec![item_id.to_string().into()];
    if let Some(s) = start_ms {
        let idx = sale_binds.len() + 1;
        sale_clauses.push(format!("t.tx_date_epoch_ms >= ?{idx}"));
        sale_binds.push(s.into());
    }
    if let Some(e) = end_ms {
        let idx = sale_binds.len() + 1;
        sale_clauses.push(format!("t.tx_date_epoch_ms < ?{idx}"));
        sale_binds.push(e.into());
    }
    let sale_where = sale_clauses.join(" AND ");
    let agg_sql = format!(
        "SELECT
            COALESCE(SUM(CASE WHEN t.category = 'SALES_RETURN' THEN -ti.qty_milli ELSE ti.qty_milli END), 0),
            COALESCE(SUM(CASE WHEN t.category = 'SALES_RETURN'
                THEN -(CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise)
                ELSE (CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise) END), 0),
            COALESCE(SUM(CASE WHEN ti.cogs_paise IS NOT NULL THEN
                CASE WHEN t.category = 'SALES_RETURN'
                    THEN -(CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise)
                    ELSE (CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise) END
                ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN ti.cogs_paise IS NOT NULL THEN
                CASE WHEN t.category = 'SALES_RETURN' THEN -ti.cogs_paise ELSE ti.cogs_paise END
                ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN t.category = 'SALE' AND ti.cogs_paise IS NULL THEN 1 ELSE 0 END), 0)
         FROM transaction_items ti
         JOIN transactions t ON t.id = ti.transaction_id
         WHERE {sale_where}"
    );
    let (
        total_sold_qty_milli,
        total_sales_revenue_paise,
        costed_revenue_paise,
        total_accounting_cogs_paise,
        uncosted_sales_lines,
    ): (i64, i64, i64, i64, i64) = conn.query_row(
        &agg_sql,
        rusqlite::params_from_iter(sale_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;

    let list_sale_where = format!("{sale_where} AND t.category = 'SALE'");
    let list_sales_sql = format!(
        "SELECT t.id, t.tx_date, t.customer_id, c.name, ti.qty_milli, ti.price_paise,
                ti.discount_paise, ti.cogs_paise, t.cost_status
         FROM transaction_items ti
         JOIN transactions t ON t.id = ti.transaction_id
         JOIN customers c ON c.id = t.customer_id
         WHERE {list_sale_where}
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC
         LIMIT 50"
    );
    let mut s_stmt = conn.prepare(&list_sales_sql)?;
    let selling_history = s_stmt
        .query_map(rusqlite::params_from_iter(sale_binds.iter()), |r| {
            let qty_milli: i64 = r.get(4)?;
            let price_paise: i64 = r.get(5)?;
            let discount_paise: i64 = r.get(6)?;
            let cogs_paise: Option<i64> = r.get(7)?;
            let line_rev = calc_line_amount_paise(qty_milli, price_paise).unwrap_or(0) - discount_paise;
            let gross_profit_paise = cogs_paise.map(|c| line_rev - c);
            Ok(SellingPriceHistoryPoint {
                tx_id: r.get(0)?,
                tx_date: r.get(1)?,
                customer_id: r.get(2)?,
                customer_name: r.get(3)?,
                qty_milli,
                sell_price_paise: price_paise,
                discount_paise,
                cogs_paise,
                gross_profit_paise,
                cost_status: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let actual_gross_profit_paise = costed_revenue_paise - total_accounting_cogs_paise;
    let actual_gross_margin_bps = if costed_revenue_paise > 0 {
        half_up_div((actual_gross_profit_paise as i128) * 10_000, costed_revenue_paise as i128)
    } else {
        0
    };

    let estimated_unit_profit_paise = if default_sell_price_paise > 0 {
        default_sell_price_paise - latest_estimated_cost_paise
    } else {
        0
    };
    let estimated_margin_bps = if default_sell_price_paise > 0 {
        half_up_div((estimated_unit_profit_paise as i128) * 10_000, default_sell_price_paise as i128)
    } else {
        0
    };

    Ok(ProductCostAnalysisResponse {
        item_id: item_id.to_string(),
        item_name,
        sku,
        unit,
        item_type,
        valuation_method,
        has_bom,
        bom_id: bom_id_opt,
        bom_name: bom_name_opt,
        default_sell_price_paise,
        current_stock_milli,
        current_avg_cost_paise,
        latest_estimated_cost_paise,
        estimated_material_cost_paise: est_mat_per_unit,
        estimated_labour_cost_paise: est_labour_per_unit,
        estimated_overhead_cost_paise: est_overhead_per_unit,
        previous_manufacturing_cost_paise,
        latest_actual_manufacturing_cost_paise,
        weighted_avg_historical_cost_paise,
        cost_change_paise,
        cost_change_bps,
        comparison_label,
        cost_change_summary,
        has_missing_costs: !missing_cost_components.is_empty(),
        missing_cost_components,
        total_sold_qty_milli,
        total_sales_revenue_paise,
        total_accounting_cogs_paise,
        actual_gross_profit_paise,
        actual_gross_margin_bps,
        uncosted_sales_lines,
        estimated_unit_profit_paise,
        estimated_margin_bps,
        components,
        cost_drivers,
        batch_history,
        material_price_history,
        selling_history,
    })
}

pub fn simulate_product_profit(input: ProfitSimulationInput) -> AppResult<ProfitSimulationResult> {
    if input.estimated_unit_cost_paise < 0 || input.proposed_sell_price_paise < 0 || input.expected_qty_milli <= 0 {
        return Err(AppError::Validation(
            "Cost and selling price must be non-negative, and expected quantity must be positive.".into(),
        ));
    }
    let total_revenue_paise = calc_line_amount_paise(input.expected_qty_milli, input.proposed_sell_price_paise)?;
    let total_cost_paise = calc_line_amount_paise(input.expected_qty_milli, input.estimated_unit_cost_paise)?;
    let unit_profit_paise = input.proposed_sell_price_paise - input.estimated_unit_cost_paise;
    let total_gross_profit_paise = total_revenue_paise - total_cost_paise;
    let gross_margin_bps = if total_revenue_paise > 0 {
        half_up_div((total_gross_profit_paise as i128) * 10_000, total_revenue_paise as i128)
    } else {
        0
    };

    let required_sell_price_for_margin_paise = match input.desired_margin_bps {
        Some(m_bps) if m_bps >= 0 && m_bps < 10_000 => Some(half_up_div(
            (input.estimated_unit_cost_paise as i128) * 10_000,
            (10_000 - m_bps) as i128,
        )),
        Some(m_bps) if m_bps < 0 => {
            return Err(AppError::Validation("Desired gross margin cannot be negative.".into()));
        }
        Some(_) => {
            return Err(AppError::Validation("Desired gross margin must be below 100%.".into()));
        }
        None => None,
    };

    let required_sell_price_for_profit_paise = match input.desired_profit_paise {
        Some(target_profit) if target_profit >= 0 => {
            let needed_rev = total_cost_paise
                .checked_add(target_profit)
                .ok_or_else(|| AppError::Validation("Simulated target profit exceeds limit.".into()))?;
            Some(half_up_div((needed_rev as i128) * 1000, input.expected_qty_milli as i128))
        }
        Some(_) => {
            return Err(AppError::Validation("Desired total profit cannot be negative.".into()));
        }
        None => None,
    };

    Ok(ProfitSimulationResult {
        is_estimate: true,
        estimated_unit_cost_paise: input.estimated_unit_cost_paise,
        proposed_sell_price_paise: input.proposed_sell_price_paise,
        expected_qty_milli: input.expected_qty_milli,
        unit_profit_paise,
        total_revenue_paise,
        total_cost_paise,
        total_gross_profit_paise,
        gross_margin_bps,
        required_sell_price_for_margin_paise,
        required_sell_price_for_profit_paise,
    })
}
