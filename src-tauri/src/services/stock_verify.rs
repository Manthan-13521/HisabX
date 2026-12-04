// ============================================================
// src-tauri/src/services/stock_verify.rs
// Physical Stock Verification & Concurrency-Guarded Adjustments (V1.3)
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::accounting::{
    post_journal_entry_in_tx, JournalLineInput, PostJournalInput, ACC_DAMAGED_LOSS,
    ACC_INVENTORY, ACC_INV_ADJ,
};
use crate::services::costing::{
    apply_stock_movement_in_tx, replay_item_chronology_in_tx, StockMovementInput,
};
use crate::services::{calc_line_amount_paise_safe, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockVerificationItemInput {
    pub item_id: String,
    pub system_qty_at_count_milli: i64,
    pub system_version_at_count: i64,
    pub counted_qty_milli: i64,
    pub reason: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateStockVerificationInput {
    pub verification_date: Option<String>,
    pub apply_now: bool,
    pub authorized_by_owner: bool,
    pub notes: Option<String>,
    pub items: Vec<StockVerificationItemInput>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockVerificationItemView {
    pub id: String,
    pub verification_id: String,
    pub item_id: String,
    pub item_name: String,
    pub item_sku: String,
    pub item_unit: String,
    pub system_qty_at_count_milli: i64,
    pub system_version_at_count: i64,
    pub counted_qty_milli: i64,
    pub diff_qty_milli: i64,
    pub unit_cost_paise: i64,
    pub variance_value_paise: i64,
    pub reason: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockVerificationRecord {
    pub id: String,
    pub verification_no: String,
    pub verification_date: String,
    pub status: String,
    pub total_variance_paise: i64,
    pub authorized_by_owner: bool,
    pub notes: String,
    pub items: Vec<StockVerificationItemView>,
    pub created_at: String,
    pub applied_at: Option<String>,
}

const VALID_VERIFY_REASONS: &[&str] = &[
    "DAMAGE",
    "SHRINKAGE",
    "THEFT",
    "COUNTING_ERROR",
    "FOUND_STOCK",
    "EXPIRED",
    "OTHER",
];

fn next_verify_no_in_tx(tx: &Connection, verify_date: &str) -> AppResult<String> {
    let seq: i64 = tx
        .query_row(
            "SELECT COALESCE(stock_verify_next_seq, 1) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    tx.execute(
        "UPDATE business_profile SET stock_verify_next_seq = COALESCE(stock_verify_next_seq, 1) + 1 WHERE id = 1",
        [],
    )?;
    let compact: String = verify_date.chars().filter(|c| c.is_ascii_digit()).collect();
    Ok(format!("SV-{}-{:04}", compact, seq))
}

pub fn create_stock_verification(
    conn: &mut Connection,
    input: CreateStockVerificationInput,
) -> AppResult<StockVerificationRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = create_stock_verification_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(rec)
}

pub fn create_stock_verification_in_tx(
    tx: &Connection,
    input: CreateStockVerificationInput,
) -> AppResult<StockVerificationRecord> {
    let idem_key = input.idempotency_key.trim().to_string();
    if idem_key.len() < 8 || idem_key.len() > 128 {
        return Err(AppError::Validation(
            "Valid idempotency key (8-128 chars) required.".into(),
        ));
    }
    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM stock_verifications WHERE idempotency_key = ?1",
            params![idem_key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return get_stock_verification_detail(tx, &existing_id);
    }

    if input.items.is_empty() || input.items.len() > 200 {
        return Err(AppError::Validation(
            "Stock verification must contain 1 to 200 products.".into(),
        ));
    }
    if input.apply_now && !input.authorized_by_owner {
        return Err(AppError::Forbidden(
            "Owner authorization is required to adjust physical stock.".into(),
        ));
    }

    let mut seen = HashSet::new();
    for it in &input.items {
        if !seen.insert(it.item_id.clone()) {
            return Err(AppError::Validation(
                "Duplicate product in stock verification list.".into(),
            ));
        }
        if it.counted_qty_milli < 0 {
            return Err(AppError::Validation(
                "Counted physical stock cannot be negative.".into(),
            ));
        }
        let reason_norm = it.reason.trim().to_uppercase();
        if !VALID_VERIFY_REASONS.contains(&reason_norm.as_str()) {
            return Err(AppError::Validation(format!(
                "Invalid stock count reason '{}'.",
                it.reason
            )));
        }
    }

    let (vdate, vepoch) = parse_tx_date(input.verification_date.as_deref())?;
    let vid = Uuid::new_v4().to_string();
    let vno = next_verify_no_in_tx(tx, &vdate)?;
    let now = Utc::now().to_rfc3339();

    tx.execute(
        "INSERT INTO stock_verifications (
            id, verification_no, verification_date, verification_date_epoch_ms,
            status, total_variance_paise, authorized_by_owner, notes, idempotency_key, created_at
         ) VALUES (?1,?2,?3,?4,'DRAFT',0,0,?5,?6,?7)",
        params![
            vid,
            vno,
            vdate,
            vepoch,
            input.notes.unwrap_or_default().trim(),
            idem_key,
            now
        ],
    )?;

    let mut total_variance = 0i64;
    for it in &input.items {
        let row: Option<(String, i64, i64, i64)> = tx
            .query_row(
                "SELECT name, current_stock_milli, version, avg_cost_paise
                 FROM inventory_items WHERE id = ?1 AND is_archived = 0",
                params![it.item_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((iname, cur_qty, cur_ver, avg_cost)) = row else {
            return Err(AppError::NotFound("Product not found.".into()));
        };

        if cur_ver != it.system_version_at_count || cur_qty != it.system_qty_at_count_milli {
            return Err(AppError::Conflict(format!(
                "Stock for '{}' changed while you were counting (expected version {}, current {}). Please refresh stock before counting.",
                iname, it.system_version_at_count, cur_ver
            )));
        }

        let diff = it.counted_qty_milli - cur_qty;
        let abs_val = calc_line_amount_paise_safe(diff.abs(), avg_cost.max(0));
        let signed_val = if diff >= 0 { abs_val } else { -abs_val };
        total_variance += signed_val;

        tx.execute(
            "INSERT INTO stock_verification_items (
                id, verification_id, item_id, system_qty_at_count_milli, system_version_at_count,
                counted_qty_milli, diff_qty_milli, unit_cost_paise, variance_value_paise, reason, notes
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                Uuid::new_v4().to_string(),
                vid,
                it.item_id,
                cur_qty,
                cur_ver,
                it.counted_qty_milli,
                diff,
                avg_cost.max(0),
                signed_val,
                it.reason.trim().to_uppercase(),
                it.notes.as_deref().unwrap_or("").trim(),
            ],
        )?;
    }

    tx.execute(
        "UPDATE stock_verifications SET total_variance_paise = ?1 WHERE id = ?2",
        params![total_variance, vid],
    )?;

    if input.apply_now {
        return apply_stock_verification_in_tx(tx, &vid, input.authorized_by_owner);
    }

    get_stock_verification_detail(tx, &vid)
}

pub fn apply_stock_verification(
    conn: &mut Connection,
    verification_id: &str,
    authorized_by_owner: bool,
) -> AppResult<StockVerificationRecord> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let rec = apply_stock_verification_in_tx(&tx, verification_id, authorized_by_owner)?;
    tx.commit()?;
    Ok(rec)
}

pub fn apply_stock_verification_in_tx(
    tx: &Connection,
    verification_id: &str,
    authorized_by_owner: bool,
) -> AppResult<StockVerificationRecord> {
    if !authorized_by_owner {
        return Err(AppError::Forbidden(
            "Owner authorization is required before applying physical stock adjustments.".into(),
        ));
    }

    let hdr: Option<(String, String, i64, String)> = tx
        .query_row(
            "SELECT verification_no, verification_date, verification_date_epoch_ms, status
             FROM stock_verifications WHERE id = ?1",
            params![verification_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((vno, vdate, vepoch, status)) = hdr else {
        return Err(AppError::NotFound("Stock verification not found.".into()));
    };
    if status != "DRAFT" {
        return Err(AppError::Conflict(format!(
            "Stock verification is already {}.",
            status
        )));
    }

    let mut stmt = tx.prepare(
        "SELECT svi.id, svi.item_id, ii.name, svi.system_version_at_count, svi.counted_qty_milli,
                svi.diff_qty_milli, svi.unit_cost_paise, svi.reason, svi.notes,
                ii.version, ii.current_stock_milli, COALESCE(ii.reserved_stock_milli, 0)
         FROM stock_verification_items svi
         JOIN inventory_items ii ON ii.id = svi.item_id
         WHERE svi.verification_id = ?1
         ORDER BY svi.rowid ASC",
    )?;
    let lines = stmt
        .query_map(params![verification_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let now = Utc::now().to_rfc3339();
    let mut total_variance = 0i64;
    let mut touched = HashSet::new();

    for (line_id, item_id, iname, expected_ver, counted_qty, diff_qty, ucost, reason, notes, cur_ver, _cur_qty, cur_res) in lines {
        if cur_ver != expected_ver {
            return Err(AppError::Conflict(format!(
                "Stock for '{}' changed since physical count (counted at version {}, now version {}). Re-count required.",
                iname, expected_ver, cur_ver
            )));
        }
        if counted_qty < cur_res {
            return Err(AppError::Conflict(format!(
                "Physical count for '{}' ({:.3}) is less than stock reserved for open orders ({:.3}). Resolve or cancel open orders first.",
                iname,
                counted_qty as f64 / 1000.0,
                cur_res as f64 / 1000.0
            )));
        }
        if diff_qty == 0 {
            continue;
        }

        let prior_max: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(tx_date_epoch_ms), 0) FROM inventory_transactions WHERE item_id = ?1",
                params![item_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let mv_reason = if diff_qty < 0 && matches!(reason.as_str(), "DAMAGE" | "EXPIRED") {
            "DAMAGE"
        } else {
            "ADJUSTMENT"
        };

        let cost_res = apply_stock_movement_in_tx(
            tx,
            StockMovementInput {
                item_id: item_id.clone(),
                qty_milli_delta: diff_qty,
                unit_cost_paise: ucost.max(0),
                exact_value_paise: None,
                linked_tx_id: Some(verification_id.to_string()),
                reason: mv_reason.to_string(),
                movement_date: vdate.clone(),
                movement_date_epoch_ms: vepoch,
                notes: format!(
                    "Physical stock count {} ({}){}",
                    vno,
                    reason,
                    if notes.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", notes)
                    }
                ),
            },
        )?;
        touched.insert((item_id.clone(), prior_max));

        let actual_var_paise = if diff_qty > 0 {
            crate::services::calc_line_amount_paise(diff_qty, ucost.max(0))?
        } else {
            -cost_res.cogs_paise
        };
        total_variance = total_variance
            .checked_add(actual_var_paise)
            .ok_or_else(|| AppError::Validation("Stock verification variance overflow".into()))?;
        tx.execute(
            "UPDATE stock_verification_items SET variance_value_paise = ?1 WHERE id = ?2",
            params![actual_var_paise, line_id],
        )?;

        if actual_var_paise != 0 {
            let abs_v = actual_var_paise.abs();
            let (dr, cr) = if actual_var_paise > 0 {
                (ACC_INVENTORY, ACC_INV_ADJ)
            } else if mv_reason == "DAMAGE" {
                (ACC_DAMAGED_LOSS, ACC_INVENTORY)
            } else {
                (ACC_INV_ADJ, ACC_INVENTORY)
            };
            post_journal_entry_in_tx(
                tx,
                PostJournalInput {
                    entry_date: vdate.clone(),
                    entry_date_epoch_ms: vepoch,
                    source_type: "STOCK_VERIFY".to_string(),
                    source_id: Some(verification_id.to_string()),
                    narration: format!("Stock verification {} — {} ({})", vno, iname, reason),
                    is_complete_cost: true,
                    idempotency_key: Some(format!("gl_sv_{}_{}", verification_id, line_id)),
                    lines: vec![
                        JournalLineInput::debit(dr, None, abs_v),
                        JournalLineInput::credit(cr, None, abs_v),
                    ],
                },
            )?;
        }
    }

    for (iid, prior_max) in touched {
        if prior_max > vepoch {
            replay_item_chronology_in_tx(tx, &iid)?;
        }
    }

    tx.execute(
        "UPDATE stock_verifications
         SET status = 'APPLIED', authorized_by_owner = 1, total_variance_paise = ?1, applied_at = ?2
         WHERE id = ?3",
        params![total_variance, now, verification_id],
    )?;

    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('STOCK_VERIFICATION_APPLIED', 'stock_verifications', ?1, ?2, ?3)",
        params![
            verification_id,
            serde_json::json!({ "verificationNo": vno, "totalVariancePaise": total_variance }).to_string(),
            now
        ],
    )?;

    get_stock_verification_detail(tx, verification_id)
}

pub fn reject_stock_verification(
    conn: &Connection,
    verification_id: &str,
) -> AppResult<StockVerificationRecord> {
    let changed = conn.execute(
        "UPDATE stock_verifications SET status = 'REJECTED' WHERE id = ?1 AND status = 'DRAFT'",
        params![verification_id],
    )?;
    if changed == 0 {
        return Err(AppError::Conflict(
            "Only DRAFT stock verifications can be rejected.".into(),
        ));
    }
    get_stock_verification_detail(conn, verification_id)
}

pub fn get_stock_verification_detail(
    conn: &Connection,
    verification_id: &str,
) -> AppResult<StockVerificationRecord> {
    let row = conn
        .query_row(
            "SELECT id, verification_no, verification_date, status, total_variance_paise,
                    authorized_by_owner, notes, created_at, applied_at
             FROM stock_verifications WHERE id = ?1",
            params![verification_id],
            |r| {
                Ok(StockVerificationRecord {
                    id: r.get(0)?,
                    verification_no: r.get(1)?,
                    verification_date: r.get(2)?,
                    status: r.get(3)?,
                    total_variance_paise: r.get(4)?,
                    authorized_by_owner: r.get::<_, i64>(5)? != 0,
                    notes: r.get(6)?,
                    items: Vec::new(),
                    created_at: r.get(7)?,
                    applied_at: r.get(8)?,
                })
            },
        )
        .optional()?;
    let Some(mut rec) = row else {
        return Err(AppError::NotFound("Stock verification not found.".into()));
    };

    let mut stmt = conn.prepare(
        "SELECT svi.id, svi.verification_id, svi.item_id, ii.name, ii.sku, ii.unit,
                svi.system_qty_at_count_milli, svi.system_version_at_count, svi.counted_qty_milli,
                svi.diff_qty_milli, svi.unit_cost_paise, svi.variance_value_paise, svi.reason, svi.notes
         FROM stock_verification_items svi
         JOIN inventory_items ii ON ii.id = svi.item_id
         WHERE svi.verification_id = ?1
         ORDER BY svi.rowid ASC",
    )?;
    rec.items = stmt
        .query_map(params![verification_id], |r| {
            Ok(StockVerificationItemView {
                id: r.get(0)?,
                verification_id: r.get(1)?,
                item_id: r.get(2)?,
                item_name: r.get(3)?,
                item_sku: r.get(4)?,
                item_unit: r.get(5)?,
                system_qty_at_count_milli: r.get(6)?,
                system_version_at_count: r.get(7)?,
                counted_qty_milli: r.get(8)?,
                diff_qty_milli: r.get(9)?,
                unit_cost_paise: r.get(10)?,
                variance_value_paise: r.get(11)?,
                reason: r.get(12)?,
                notes: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(rec)
}

pub fn list_stock_verifications(
    conn: &Connection,
    limit: Option<i64>,
) -> AppResult<Vec<StockVerificationRecord>> {
    let lim = limit.unwrap_or(50).clamp(1, 200);
    let mut stmt = conn.prepare(
        "SELECT id FROM stock_verifications ORDER BY verification_date_epoch_ms DESC, created_at DESC LIMIT ?1",
    )?;
    let ids = stmt
        .query_map(params![lim], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_stock_verification_detail(conn, &id)?);
    }
    Ok(out)
}
