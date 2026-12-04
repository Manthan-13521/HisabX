//! Lightweight reusable product name catalog (no stock quantities or valuation).

use crate::error::{AppError, AppResult};
use crate::models::{ProductCatalogItem, UpsertProductCatalogInput};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

pub fn list_products(
    conn: &Connection,
    search: Option<&str>,
    include_inactive: bool,
) -> AppResult<Vec<ProductCatalogItem>> {
    let q = search.map(str::trim).unwrap_or("").to_lowercase();
    let mut clauses = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    if !include_inactive {
        clauses.push("is_active = 1".to_string());
    }
    if !q.is_empty() {
        clauses.push(format!("(name_lower LIKE ?{} OR LOWER(hsn_code) LIKE ?{})", binds.len() + 1, binds.len() + 1));
        binds.push(format!("%{q}%"));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT id, name, unit, default_sell_price_paise, default_direct_cost_paise,
                hsn_code, default_gst_bps, is_active, last_used_at, created_at, updated_at
         FROM product_catalog
         {where_sql}
         ORDER BY CASE WHEN last_used_at IS NOT NULL THEN 0 ELSE 1 END,
                  last_used_at DESC, name_lower ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let param_refs: Vec<&dyn rusqlite::ToSql> = binds.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
    let rows = stmt
        .query_map(param_refs.as_slice(), |r| {
            Ok(ProductCatalogItem {
                id: r.get(0)?,
                name: r.get(1)?,
                unit: r.get(2)?,
                default_sell_price_paise: r.get(3)?,
                default_direct_cost_paise: r.get(4)?,
                hsn_code: r.get(5)?,
                default_gst_bps: r.get(6)?,
                is_active: r.get::<_, i64>(7)? != 0,
                last_used_at: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn upsert_product(
    conn: &mut Connection,
    input: UpsertProductCatalogInput,
) -> AppResult<ProductCatalogItem> {
    let tx = conn.transaction()?;
    let item = upsert_product_in_tx(&tx, input)?;
    tx.commit()?;
    Ok(item)
}

pub fn upsert_product_in_tx(
    tx: &Connection,
    input: UpsertProductCatalogInput,
) -> AppResult<ProductCatalogItem> {
    let name: String = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 200 {
        return Err(AppError::Validation(
            "Product name must be between 1 and 200 characters".into(),
        ));
    }
    let name_lower = name.to_lowercase();
    let unit = input
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Pcs")
        .chars()
        .take(24)
        .collect::<String>();
    let default_sell = input.default_sell_price_paise.unwrap_or(0).max(0);
    let default_cost = input.default_direct_cost_paise.flatten().map(|v| v.max(0));
    let hsn = input
        .hsn_code
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(24)
        .collect::<String>();
    let gst_bps = input.default_gst_bps.unwrap_or(0).clamp(0, 10_000);
    let is_active = input.is_active.unwrap_or(true);
    let now = Utc::now().to_rfc3339();

    if let Some(ref id) = input.id {
        let existing_id: Option<String> = tx
            .query_row("SELECT id FROM product_catalog WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        if existing_id.is_none() {
            return Err(AppError::NotFound("Product not found in catalog".into()));
        }
        let dup: Option<String> = tx
            .query_row(
                "SELECT id FROM product_catalog WHERE name_lower = ?1 AND id != ?2",
                params![name_lower, id],
                |r| r.get(0),
            )
            .optional()?;
        if dup.is_some() {
            return Err(AppError::Conflict(format!(
                "Another product named '{}' already exists",
                name
            )));
        }
        tx.execute(
            "UPDATE product_catalog
             SET name = ?1, name_lower = ?2, unit = ?3,
                 default_sell_price_paise = ?4, default_direct_cost_paise = ?5,
                 hsn_code = ?6, default_gst_bps = ?7, is_active = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                name,
                name_lower,
                unit,
                default_sell,
                default_cost,
                hsn,
                gst_bps,
                i64::from(is_active),
                now,
                id
            ],
        )?;
        return get_product_by_id(tx, id);
    }

    if let Some(existing_id) = tx
        .query_row(
            "SELECT id FROM product_catalog WHERE name_lower = ?1",
            [&name_lower],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        tx.execute(
            "UPDATE product_catalog
             SET is_active = 1,
                 unit = COALESCE(NULLIF(?1, ''), unit),
                 default_sell_price_paise = CASE WHEN ?2 > 0 THEN ?2 ELSE default_sell_price_paise END,
                 default_direct_cost_paise = COALESCE(?3, default_direct_cost_paise),
                 hsn_code = CASE WHEN ?4 != '' THEN ?4 ELSE hsn_code END,
                 updated_at = ?5
             WHERE id = ?6",
            params![unit, default_sell, default_cost, hsn, now, existing_id],
        )?;
        return get_product_by_id(tx, &existing_id);
    }

    let id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO product_catalog (
            id, name, name_lower, unit, default_sell_price_paise, default_direct_cost_paise,
            hsn_code, default_gst_bps, is_active, last_used_at, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, NULL, ?9, ?9)",
        params![id, name, name_lower, unit, default_sell, default_cost, hsn, gst_bps, now],
    )?;
    get_product_by_id(tx, &id)
}

pub fn touch_product_usage_in_tx(
    tx: &Connection,
    name: &str,
    unit: &str,
    price_paise: i64,
    direct_cost_paise: Option<i64>,
    hsn_code: &str,
    product_id_hint: Option<&str>,
) -> AppResult<String> {
    let clean: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = clean.to_lowercase();
    let now = Utc::now().to_rfc3339();
    let found_id: Option<String> = if let Some(pid) = product_id_hint.filter(|s| !s.trim().is_empty()) {
        tx.query_row("SELECT id FROM product_catalog WHERE id = ?1", [pid], |r| r.get(0))
            .optional()?
    } else {
        None
    }
    .or_else(|| {
        tx.query_row(
            "SELECT id FROM product_catalog WHERE name_lower = ?1",
            [&lower],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    });

    if let Some(id) = found_id {
        tx.execute(
            "UPDATE product_catalog
             SET last_used_at = ?1, updated_at = ?1, is_active = 1,
                 default_sell_price_paise = CASE WHEN default_sell_price_paise = 0 AND ?2 > 0 THEN ?2 ELSE default_sell_price_paise END,
                 default_direct_cost_paise = COALESCE(default_direct_cost_paise, ?3),
                 hsn_code = CASE WHEN hsn_code = '' AND ?4 != '' THEN ?4 ELSE hsn_code END
             WHERE id = ?5",
            params![now, price_paise, direct_cost_paise, hsn_code.trim(), id],
        )?;
        Ok(id)
    } else {
        let id = Uuid::new_v4().to_string();
        let clean_unit = if unit.trim().is_empty() { "Pcs" } else { unit.trim() };
        tx.execute(
            "INSERT INTO product_catalog (
                id, name, name_lower, unit, default_sell_price_paise, default_direct_cost_paise,
                hsn_code, default_gst_bps, is_active, last_used_at, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 1, ?8, ?8, ?8)",
            params![
                id,
                clean,
                lower,
                clean_unit,
                price_paise.max(0),
                direct_cost_paise.map(|c| c.max(0)),
                hsn_code.trim(),
                now
            ],
        )?;
        Ok(id)
    }
}

pub fn get_product_by_id(conn: &Connection, id: &str) -> AppResult<ProductCatalogItem> {
    conn.query_row(
        "SELECT id, name, unit, default_sell_price_paise, default_direct_cost_paise,
                hsn_code, default_gst_bps, is_active, last_used_at, created_at, updated_at
         FROM product_catalog WHERE id = ?1",
        [id],
        |r| {
            Ok(ProductCatalogItem {
                id: r.get(0)?,
                name: r.get(1)?,
                unit: r.get(2)?,
                default_sell_price_paise: r.get(3)?,
                default_direct_cost_paise: r.get(4)?,
                hsn_code: r.get(5)?,
                default_gst_bps: r.get(6)?,
                is_active: r.get::<_, i64>(7)? != 0,
                last_used_at: r.get(8)?,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound("Product not found".into()))
}
