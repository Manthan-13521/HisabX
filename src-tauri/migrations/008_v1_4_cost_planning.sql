-- ============================================================
-- Migration 008 — AquaSync V1.4 Cost Analysis & Purchase Planning
-- Schema version: v7 -> v8
-- Adds immutable BOM revision snapshots, minimal auditable incoming
-- supply tracking, and non-destructive purchase draft staging.
-- ============================================================

PRAGMA user_version = 8;

-- 1. Historical BOM Revision Snapshots (never overwritten on future edits)
CREATE TABLE IF NOT EXISTS bom_revisions (
    id                      TEXT PRIMARY KEY,
    bom_id                  TEXT NOT NULL REFERENCES boms(id) ON DELETE CASCADE,
    revision_no             INTEGER NOT NULL CHECK(revision_no >= 1),
    finished_item_id        TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    name                    TEXT NOT NULL,
    output_qty_milli        INTEGER NOT NULL CHECK(output_qty_milli > 0),
    standard_labour_paise   INTEGER NOT NULL DEFAULT 0 CHECK(standard_labour_paise >= 0),
    standard_overhead_paise INTEGER NOT NULL DEFAULT 0 CHECK(standard_overhead_paise >= 0),
    items_json              TEXT NOT NULL,
    notes                   TEXT NOT NULL DEFAULT '',
    created_at              TEXT NOT NULL,
    UNIQUE(bom_id, revision_no)
);

CREATE INDEX IF NOT EXISTS idx_bom_revisions_bom ON bom_revisions(bom_id, revision_no DESC);
CREATE INDEX IF NOT EXISTS idx_bom_revisions_finished ON bom_revisions(finished_item_id, created_at DESC);

ALTER TABLE production_batches ADD COLUMN bom_revision_id TEXT;
CREATE INDEX IF NOT EXISTS idx_prod_batches_finished ON production_batches(finished_item_id, is_reversed, status, batch_date_epoch_ms DESC);

-- Backfill initial revision 1 for all existing BOMs
INSERT OR IGNORE INTO bom_revisions (
    id, bom_id, revision_no, finished_item_id, name, output_qty_milli,
    standard_labour_paise, standard_overhead_paise, items_json, notes, created_at
)
SELECT
    'rev1_' || b.id,
    b.id,
    1,
    b.finished_item_id,
    b.name,
    b.output_qty_milli,
    b.standard_labour_paise,
    b.standard_overhead_paise,
    COALESCE(
        (SELECT '[' || group_concat(
            json_object(
                'materialItemId', bi.material_item_id,
                'qtyPerBatchMilli', bi.qty_per_batch_milli,
                'defaultScrapPctBps', bi.default_scrap_pct_bps,
                'notes', bi.notes
            )
        ) || ']'
        FROM bom_items bi WHERE bi.bom_id = b.id),
        '[]'
    ),
    b.notes,
    b.created_at
FROM boms b;

-- 2. Minimal Auditable Incoming Supply Tracking (never invented; never mutates stock/GL)
CREATE TABLE IF NOT EXISTS incoming_supplies (
    id                      TEXT PRIMARY KEY,
    reference_no            TEXT NOT NULL DEFAULT '',
    supplier_id             TEXT REFERENCES customers(id) ON DELETE RESTRICT,
    item_id                 TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    ordered_qty_milli       INTEGER NOT NULL CHECK(ordered_qty_milli > 0),
    received_qty_milli      INTEGER NOT NULL DEFAULT 0 CHECK(received_qty_milli >= 0),
    expected_unit_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK(expected_unit_cost_paise >= 0),
    expected_date           TEXT NOT NULL DEFAULT '',
    expected_date_epoch_ms  INTEGER NOT NULL DEFAULT 0,
    lead_time_days          INTEGER NOT NULL DEFAULT 0 CHECK(lead_time_days >= 0),
    status                  TEXT NOT NULL DEFAULT 'CONFIRMED'
        CHECK(status IN ('CONFIRMED', 'PARTIALLY_RECEIVED', 'RECEIVED', 'CANCELLED')),
    notes                   TEXT NOT NULL DEFAULT '',
    idempotency_key         TEXT UNIQUE,
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_incoming_item_status ON incoming_supplies(item_id, status);
CREATE INDEX IF NOT EXISTS idx_incoming_date ON incoming_supplies(expected_date_epoch_ms);

-- 3. Non-Destructive Purchase Drafts (for owner review; never posts stock or AP)
CREATE TABLE IF NOT EXISTS purchase_drafts (
    id                      TEXT PRIMARY KEY,
    draft_no                TEXT NOT NULL UNIQUE,
    supplier_id             TEXT REFERENCES customers(id) ON DELETE RESTRICT,
    plan_fingerprint        TEXT NOT NULL DEFAULT '',
    status                  TEXT NOT NULL DEFAULT 'DRAFT'
        CHECK(status IN ('DRAFT', 'CONVERTED', 'CANCELLED')),
    total_estimated_paise   INTEGER NOT NULL DEFAULT 0 CHECK(total_estimated_paise >= 0),
    notes                   TEXT NOT NULL DEFAULT '',
    converted_tx_id         TEXT,
    idempotency_key         TEXT UNIQUE,
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_purchase_drafts_status ON purchase_drafts(status, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_purchase_drafts_fp ON purchase_drafts(plan_fingerprint, status);

CREATE TABLE IF NOT EXISTS purchase_draft_items (
    id                      TEXT PRIMARY KEY,
    draft_id                TEXT NOT NULL REFERENCES purchase_drafts(id) ON DELETE CASCADE,
    item_id                 TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    item_name               TEXT NOT NULL,
    suggested_qty_milli     INTEGER NOT NULL CHECK(suggested_qty_milli > 0),
    estimated_unit_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK(estimated_unit_cost_paise >= 0),
    estimated_total_paise   INTEGER NOT NULL DEFAULT 0 CHECK(estimated_total_paise >= 0),
    reason                  TEXT NOT NULL DEFAULT '',
    required_date           TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_purchase_draft_items_draft ON purchase_draft_items(draft_id);

-- 4. Covering indexes for fast purchase price history & cost analysis per SKU
CREATE INDEX IF NOT EXISTS idx_inv_tx_reason_item_date
    ON inventory_transactions(item_id, reason, tx_date_epoch_ms DESC, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_tx_items_item_v14_cov
    ON transaction_items(item_id, transaction_id, qty_milli, price_paise, discount_paise, cogs_paise)
    WHERE item_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_tx_v14_cost_cov
    ON transactions(id, is_reversed, category, transaction_type, doc_kind, tx_date_epoch_ms);
