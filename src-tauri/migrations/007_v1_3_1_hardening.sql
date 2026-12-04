-- ============================================================
-- Migration 007 — AquaSync V1.3.1 Hardening
-- Schema version: v6 -> v7
-- Relaxes non-negative stock CHECK constraints on inventory_items and
-- inventory_transactions so allow_negative_stock = 1 works safely when
-- explicitly enabled by the owner, while application logic continues
-- strictly blocking negative stock when allow_negative_stock = 0.
-- ============================================================

PRAGMA user_version = 7;

DROP VIEW IF EXISTS v_stock_summary;

CREATE TABLE inventory_items_v7 (
    id                      TEXT PRIMARY KEY,
    name                    TEXT NOT NULL,
    name_lower              TEXT NOT NULL,
    sku                     TEXT NOT NULL UNIQUE,
    category                TEXT NOT NULL DEFAULT 'General',
    category_lower          TEXT NOT NULL DEFAULT 'general',
    unit                    TEXT NOT NULL,
    current_stock_milli     INTEGER NOT NULL DEFAULT 0,
    minimum_stock_milli     INTEGER NOT NULL DEFAULT 0 CHECK (minimum_stock_milli >= 0),
    version                 INTEGER NOT NULL DEFAULT 1,
    is_archived             INTEGER NOT NULL DEFAULT 0,
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL,
    item_type               TEXT NOT NULL DEFAULT 'FINISHED_GOOD'
        CHECK (item_type IN ('FINISHED_GOOD','RAW_MATERIAL','COMPONENT','CONSUMABLE','PACKAGING','TRADED_GOOD','SERVICE','OTHER')),
    hsn_code                TEXT NOT NULL DEFAULT '',
    default_gst_bps         INTEGER NOT NULL DEFAULT 0,
    default_sell_price_paise INTEGER NOT NULL DEFAULT 0,
    avg_cost_paise          INTEGER NOT NULL DEFAULT 0 CHECK (avg_cost_paise >= 0),
    total_stock_value_paise INTEGER NOT NULL DEFAULT 0 CHECK (total_stock_value_paise >= 0),
    reserved_stock_milli    INTEGER NOT NULL DEFAULT 0 CHECK (reserved_stock_milli >= 0)
);

INSERT INTO inventory_items_v7 (
    id, name, name_lower, sku, category, category_lower, unit,
    current_stock_milli, minimum_stock_milli, version, is_archived,
    created_at, updated_at, item_type, hsn_code, default_gst_bps,
    default_sell_price_paise, avg_cost_paise, total_stock_value_paise,
    reserved_stock_milli
)
SELECT
    id, name, name_lower, sku, category, category_lower, unit,
    current_stock_milli, minimum_stock_milli, version, is_archived,
    created_at, updated_at, item_type, hsn_code, default_gst_bps,
    default_sell_price_paise, avg_cost_paise, total_stock_value_paise,
    COALESCE(reserved_stock_milli, 0)
FROM inventory_items;

DROP TABLE inventory_items;
ALTER TABLE inventory_items_v7 RENAME TO inventory_items;

CREATE INDEX IF NOT EXISTS idx_inv_items_active_updated ON inventory_items(is_archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_inv_items_name ON inventory_items(name_lower);
CREATE INDEX IF NOT EXISTS idx_inv_items_cat ON inventory_items(category_lower);
CREATE INDEX IF NOT EXISTS idx_inv_items_kpi_cov ON inventory_items(is_archived, current_stock_milli, minimum_stock_milli);

CREATE TABLE inventory_transactions_v7 (
    id                      TEXT PRIMARY KEY,
    txn_code                TEXT NOT NULL UNIQUE,
    item_id                 TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    action                  TEXT NOT NULL CHECK (action IN ('STOCK_IN', 'STOCK_OUT')),
    reason                  TEXT NOT NULL CHECK (
        reason IN (
            'OPENING_STOCK', 'PURCHASE', 'SALE', 'CONSUMPTION',
            'DAMAGE', 'WASTAGE', 'RETURN', 'ADJUSTMENT',
            'SALES_RETURN', 'SALES_RETURN_DAMAGED', 'PURCHASE_RETURN',
            'PRODUCTION', 'REVERSAL'
        )
    ),
    quantity_milli          INTEGER NOT NULL CHECK (quantity_milli > 0),
    previous_stock_milli    INTEGER NOT NULL,
    new_stock_milli         INTEGER NOT NULL,
    notes                   TEXT NOT NULL DEFAULT '',
    created_at              TEXT NOT NULL,
    created_at_epoch_ms     INTEGER NOT NULL,
    tx_date                 TEXT NOT NULL DEFAULT '',
    tx_date_epoch_ms        INTEGER NOT NULL DEFAULT 0,
    unit_cost_paise         INTEGER NOT NULL DEFAULT 0,
    value_delta_paise       INTEGER NOT NULL DEFAULT 0,
    stock_value_after_paise INTEGER NOT NULL DEFAULT 0,
    linked_transaction_id   TEXT,
    lot_allocations_json    TEXT NOT NULL DEFAULT '[]'
);

INSERT INTO inventory_transactions_v7 (
    id, txn_code, item_id, action, reason, quantity_milli,
    previous_stock_milli, new_stock_milli, notes, created_at, created_at_epoch_ms,
    tx_date, tx_date_epoch_ms, unit_cost_paise, value_delta_paise,
    stock_value_after_paise, linked_transaction_id, lot_allocations_json
)
SELECT
    id, txn_code, item_id, action, reason, quantity_milli,
    previous_stock_milli, new_stock_milli, notes, created_at, created_at_epoch_ms,
    tx_date, tx_date_epoch_ms, unit_cost_paise, value_delta_paise,
    stock_value_after_paise, linked_transaction_id, lot_allocations_json
FROM inventory_transactions;

DROP TABLE inventory_transactions;
ALTER TABLE inventory_transactions_v7 RENAME TO inventory_transactions;

CREATE INDEX IF NOT EXISTS idx_inv_tx_item ON inventory_transactions(item_id, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_action_date ON inventory_transactions(action, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_date ON inventory_transactions(created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_cov ON inventory_transactions(action, created_at_epoch_ms DESC, quantity_milli);
CREATE INDEX IF NOT EXISTS idx_inv_tx_item_chrono ON inventory_transactions(item_id, tx_date_epoch_ms ASC, created_at ASC, id ASC);

-- Recreate v_stock_summary (dropped when inventory_items table was rebuilt)
DROP VIEW IF EXISTS v_stock_summary;
CREATE VIEW v_stock_summary AS
SELECT
    id,
    name,
    sku,
    category,
    unit,
    item_type,
    hsn_code,
    default_gst_bps,
    default_sell_price_paise,
    current_stock_milli,
    reserved_stock_milli,
    MAX(0, current_stock_milli - reserved_stock_milli) AS available_stock_milli,
    minimum_stock_milli,
    avg_cost_paise,
    total_stock_value_paise,
    CASE
        WHEN current_stock_milli <= 0 THEN 'OUT_OF_STOCK'
        WHEN current_stock_milli <= minimum_stock_milli AND minimum_stock_milli > 0 THEN 'LOW_STOCK'
        ELSE 'HEALTHY'
    END AS stock_health,
    CASE WHEN minimum_stock_milli > 0 AND current_stock_milli <= minimum_stock_milli THEN 1 ELSE 0 END AS is_low_stock,
    version,
    updated_at
FROM inventory_items
WHERE is_archived = 0;
