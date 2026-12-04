// ============================================================
// src-tauri/src/services/pricing.rs
// Editable Default Pricing & Per-Customer Selling Price History (V1.3)
// Strictly NO dealer tiers and NO bulk pricing rules.
// ============================================================

use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductPriceContext {
    pub item_id: String,
    pub item_name: String,
    pub sku: String,
    pub unit: String,
    pub hsn_code: String,
    pub default_gst_bps: i64,
    pub default_sell_price_paise: i64,
    pub avg_cost_paise: i64,
    pub physical_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub available_stock_milli: i64,
    pub last_customer_price_paise: Option<i64>,
    pub last_customer_sale_date: Option<String>,
    pub last_customer_tx_id: Option<String>,
}

pub fn get_product_price_context(
    conn: &Connection,
    customer_id: Option<&str>,
    item_id: &str,
) -> AppResult<ProductPriceContext> {
    let item_row: Option<(String, String, String, String, i64, i64, i64, i64, i64)> = conn
        .query_row(
            "SELECT name, sku, unit, hsn_code, default_gst_bps, default_sell_price_paise,
                    avg_cost_paise, current_stock_milli, COALESCE(reserved_stock_milli, 0)
             FROM inventory_items
             WHERE id = ?1 AND is_archived = 0",
            params![item_id],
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
        .optional()?;

    let Some((
        item_name,
        sku,
        unit,
        hsn_code,
        default_gst_bps,
        default_sell_price_paise,
        avg_cost_paise,
        physical_stock_milli,
        reserved_stock_milli,
    )) = item_row
    else {
        return Err(AppError::NotFound("Product not found.".into()));
    };

    let available_stock_milli = (physical_stock_milli - reserved_stock_milli).max(0);

    let (last_price, last_date, last_tx_id) =
        if let Some(cid) = customer_id.map(str::trim).filter(|s| !s.is_empty()) {
            let hist: Option<(i64, String, String)> = conn
                .query_row(
                    "SELECT ti.price_paise, t.tx_date, t.id
                     FROM transaction_items ti
                     JOIN transactions t ON t.id = ti.transaction_id
                     WHERE t.customer_id = ?1
                       AND ti.item_id = ?2
                       AND t.category = 'SALE'
                       AND t.transaction_type = 'sent'
                       AND t.is_reversed = 0
                       AND t.doc_kind IN ('LEGACY', 'SALE')
                     ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC
                     LIMIT 1",
                    params![cid, item_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            match hist {
                Some((p, d, tid)) => (Some(p), Some(d), Some(tid)),
                None => (None, None, None),
            }
        } else {
            (None, None, None)
        };

    Ok(ProductPriceContext {
        item_id: item_id.to_string(),
        item_name,
        sku,
        unit,
        hsn_code,
        default_gst_bps,
        default_sell_price_paise,
        avg_cost_paise,
        physical_stock_milli,
        reserved_stock_milli,
        available_stock_milli,
        last_customer_price_paise: last_price,
        last_customer_sale_date: last_date,
        last_customer_tx_id: last_tx_id,
    })
}
