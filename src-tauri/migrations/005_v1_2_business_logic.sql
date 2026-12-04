-- ============================================================
-- Migration 005 — AquaSync V1.2 Business Logic
-- Schema version: v4 -> v5
-- Preserves all existing records as LEGACY / LEGACY_UNTRACKED.
-- Run with PRAGMA foreign_keys = OFF before opening transaction,
-- followed by PRAGMA foreign_keys = ON and foreign_key_check.
-- ============================================================

PRAGMA user_version = 5;

-- ----------------------------------------------------------------
-- 1. inventory_items — add costing + catalogue fields
-- ----------------------------------------------------------------
ALTER TABLE inventory_items ADD COLUMN item_type TEXT NOT NULL DEFAULT 'FINISHED_GOOD'
    CHECK (item_type IN ('FINISHED_GOOD','RAW_MATERIAL','COMPONENT','CONSUMABLE','PACKAGING','TRADED_GOOD','SERVICE','OTHER'));
ALTER TABLE inventory_items ADD COLUMN hsn_code TEXT NOT NULL DEFAULT '';
ALTER TABLE inventory_items ADD COLUMN default_gst_bps INTEGER NOT NULL DEFAULT 0;
ALTER TABLE inventory_items ADD COLUMN default_sell_price_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE inventory_items ADD COLUMN avg_cost_paise INTEGER NOT NULL DEFAULT 0
    CHECK (avg_cost_paise >= 0);
ALTER TABLE inventory_items ADD COLUMN total_stock_value_paise INTEGER NOT NULL DEFAULT 0
    CHECK (total_stock_value_paise >= 0);

-- ----------------------------------------------------------------
-- 2. inventory_lots — FIFO & return lot tracking
-- ----------------------------------------------------------------
CREATE TABLE IF NOT EXISTS inventory_lots (
    id                      TEXT PRIMARY KEY,
    item_id                 TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    lot_date                TEXT NOT NULL,
    lot_date_epoch_ms       INTEGER NOT NULL,
    source_tx_id            TEXT,
    source_type             TEXT NOT NULL DEFAULT 'PURCHASE'
        CHECK (source_type IN ('OPENING_STOCK','PURCHASE','SALES_RETURN','PRODUCTION','ADJUSTMENT')),
    initial_qty_milli       INTEGER NOT NULL CHECK (initial_qty_milli > 0),
    remaining_qty_milli     INTEGER NOT NULL CHECK (remaining_qty_milli >= 0),
    unit_cost_paise         INTEGER NOT NULL DEFAULT 0 CHECK (unit_cost_paise >= 0),
    total_lot_value_paise   INTEGER NOT NULL DEFAULT 0 CHECK (total_lot_value_paise >= 0),
    remaining_value_paise   INTEGER NOT NULL DEFAULT 0 CHECK (remaining_value_paise >= 0),
    reason                  TEXT NOT NULL DEFAULT 'PURCHASE',
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_inventory_lots_item_date
    ON inventory_lots (item_id, lot_date_epoch_ms ASC, created_at ASC, id ASC);
CREATE INDEX IF NOT EXISTS idx_inventory_lots_active_fifo
    ON inventory_lots (item_id, lot_date_epoch_ms ASC, id ASC)
    WHERE remaining_qty_milli > 0;

-- ----------------------------------------------------------------
-- 3. inventory_transactions — rebuild to widen reason CHECK + add V1.2 valuation columns
-- ----------------------------------------------------------------
CREATE TABLE inventory_transactions_v5 (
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
    previous_stock_milli    INTEGER NOT NULL CHECK (previous_stock_milli >= 0),
    new_stock_milli         INTEGER NOT NULL CHECK (new_stock_milli >= 0),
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

INSERT INTO inventory_transactions_v5 (
    id, txn_code, item_id, action, reason, quantity_milli,
    previous_stock_milli, new_stock_milli, notes, created_at, created_at_epoch_ms,
    tx_date, tx_date_epoch_ms, unit_cost_paise, value_delta_paise,
    stock_value_after_paise, linked_transaction_id, lot_allocations_json
)
SELECT
    id, txn_code, item_id, action, reason, quantity_milli,
    previous_stock_milli, new_stock_milli, notes, created_at, created_at_epoch_ms,
    substr(created_at, 1, 10), created_at_epoch_ms, 0, 0, 0, NULL, '[]'
FROM inventory_transactions;

DROP TABLE inventory_transactions;
ALTER TABLE inventory_transactions_v5 RENAME TO inventory_transactions;

CREATE INDEX IF NOT EXISTS idx_inv_tx_item ON inventory_transactions(item_id, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_action_date ON inventory_transactions(action, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_date ON inventory_transactions(created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_cov ON inventory_transactions(action, created_at_epoch_ms DESC, quantity_milli);
CREATE INDEX IF NOT EXISTS idx_inv_tx_item_chrono ON inventory_transactions(item_id, tx_date_epoch_ms ASC, created_at ASC, id ASC);

-- ----------------------------------------------------------------
-- 4. transactions — rebuild to widen category/type/payment_method CHECKs + add V1.2 columns
-- ----------------------------------------------------------------
CREATE TABLE transactions_v5 (
    id                        TEXT PRIMARY KEY,
    customer_id               TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    tx_date                   TEXT NOT NULL,
    tx_date_epoch_ms          INTEGER NOT NULL,
    category                  TEXT NOT NULL CHECK (
        category IN ('SALE', 'PAYMENT', 'PURCHASE', 'SALES_RETURN', 'PURCHASE_RETURN')
    ),
    transaction_type          TEXT NOT NULL CHECK (
        transaction_type IN (
            'sent', 'received', 'paid',
            'purchase_in', 'purchase_out', 'return_in', 'return_out'
        )
    ),
    amount_paise              INTEGER NOT NULL CHECK (amount_paise >= 0),
    paid_amount_paise         INTEGER NOT NULL DEFAULT 0 CHECK (paid_amount_paise >= 0),
    transportation_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK (transportation_cost_paise >= 0),
    payment_method            TEXT CHECK (payment_method IN ('cash', 'upi', 'bank') OR payment_method IS NULL),
    notes                     TEXT NOT NULL DEFAULT '',
    receipt_attachment_id     TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    idempotency_key           TEXT UNIQUE,
    created_at                TEXT NOT NULL,
    updated_at                TEXT NOT NULL,
    -- V1.2 business document & costing fields
    doc_kind                  TEXT NOT NULL DEFAULT 'LEGACY' CHECK (
        doc_kind IN (
            'LEGACY', 'SALE', 'PURCHASE',
            'SALES_RETURN', 'SALES_RETURN_DAMAGED', 'PURCHASE_RETURN',
            'REPAIR_OUT', 'REPAIR_IN', 'WARRANTY_SWAP', 'FREE_SAMPLE',
            'PAYMENT_RECEIVED', 'PAYMENT_MADE', 'CLEARING_SETTLEMENT', 'REVERSAL'
        )
    ),
    reversal_of_tx_id         TEXT REFERENCES transactions_v5(id),
    is_reversed               INTEGER NOT NULL DEFAULT 0 CHECK (is_reversed IN (0, 1)),
    linked_sale_tx_id         TEXT REFERENCES transactions_v5(id),
    subtotal_paise            INTEGER NOT NULL DEFAULT 0,
    discount_paise            INTEGER NOT NULL DEFAULT 0,
    taxable_paise             INTEGER NOT NULL DEFAULT 0,
    cgst_paise                INTEGER NOT NULL DEFAULT 0,
    sgst_paise                INTEGER NOT NULL DEFAULT 0,
    igst_paise                INTEGER NOT NULL DEFAULT 0,
    outward_freight_paise     INTEGER NOT NULL DEFAULT 0,
    inward_freight_paise      INTEGER NOT NULL DEFAULT 0,
    total_cogs_paise          INTEGER NOT NULL DEFAULT 0,
    gross_profit_paise        INTEGER NOT NULL DEFAULT 0,
    cost_status               TEXT NOT NULL DEFAULT 'LEGACY_UNTRACKED' CHECK (
        cost_status IN ('COSTED', 'PARTIAL_COST', 'MISSING_COST', 'LEGACY_UNTRACKED', 'NOT_APPLICABLE')
    )
);

INSERT INTO transactions_v5 (
    id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
    amount_paise, paid_amount_paise, transportation_cost_paise, payment_method,
    notes, receipt_attachment_id, idempotency_key, created_at, updated_at,
    doc_kind, reversal_of_tx_id, is_reversed, linked_sale_tx_id,
    subtotal_paise, discount_paise, taxable_paise,
    cgst_paise, sgst_paise, igst_paise,
    outward_freight_paise, inward_freight_paise,
    total_cogs_paise, gross_profit_paise, cost_status
)
SELECT
    id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type,
    amount_paise, paid_amount_paise, transportation_cost_paise, payment_method,
    notes, receipt_attachment_id, idempotency_key, created_at, updated_at,
    'LEGACY', NULL, 0, NULL,
    CASE WHEN amount_paise >= transportation_cost_paise THEN amount_paise - transportation_cost_paise ELSE amount_paise END,
    0, 0,
    0, 0, 0,
    transportation_cost_paise, 0,
    0, 0,
    CASE WHEN category = 'PAYMENT' THEN 'NOT_APPLICABLE' ELSE 'LEGACY_UNTRACKED' END
FROM transactions;

DROP TABLE transactions;
ALTER TABLE transactions_v5 RENAME TO transactions;

CREATE INDEX IF NOT EXISTS idx_tx_cust_date ON transactions(customer_id, tx_date_epoch_ms DESC, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_date ON transactions(tx_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_cat_date ON transactions(category, tx_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_analytics ON transactions(category, transaction_type, tx_date_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_tx_analytics_cov ON transactions(category, transaction_type, tx_date_epoch_ms DESC, amount_paise, paid_amount_paise, tx_date, customer_id);
CREATE INDEX IF NOT EXISTS idx_tx_cashflow_partial ON transactions(tx_date_epoch_ms DESC, created_at DESC, id DESC) WHERE category = 'PAYMENT' OR (category = 'SALE' AND paid_amount_paise > 0);
CREATE INDEX IF NOT EXISTS idx_tx_methods_cov ON transactions(category, transaction_type, tx_date_epoch_ms DESC, payment_method, amount_paise);
CREATE INDEX IF NOT EXISTS idx_tx_sale_sent_id_cov ON transactions(category, transaction_type, tx_date_epoch_ms DESC, id);
CREATE INDEX IF NOT EXISTS idx_tx_reversal ON transactions(reversal_of_tx_id) WHERE reversal_of_tx_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_tx_doc_kind_cost ON transactions(doc_kind, cost_status, is_reversed, tx_date_epoch_ms DESC);

-- ----------------------------------------------------------------
-- 5. transaction_items — link to inventory + costing
-- ----------------------------------------------------------------
ALTER TABLE transaction_items ADD COLUMN item_id TEXT REFERENCES inventory_items(id) ON DELETE RESTRICT;
ALTER TABLE transaction_items ADD COLUMN hsn_code TEXT NOT NULL DEFAULT '';
ALTER TABLE transaction_items ADD COLUMN discount_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transaction_items ADD COLUMN gst_bps INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transaction_items ADD COLUMN tax_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transaction_items ADD COLUMN unit_cost_paise INTEGER;
ALTER TABLE transaction_items ADD COLUMN cogs_paise INTEGER;
ALTER TABLE transaction_items ADD COLUMN returned_qty_milli INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_tx_items_item ON transaction_items(item_id) WHERE item_id IS NOT NULL;

-- ----------------------------------------------------------------
-- 6. customers / parties — add supplier role columns
-- ----------------------------------------------------------------
ALTER TABLE customers ADD COLUMN party_role TEXT NOT NULL DEFAULT 'CUSTOMER'
    CHECK (party_role IN ('CUSTOMER','SUPPLIER','BOTH'));
ALTER TABLE customers ADD COLUMN supplier_total_purchase_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE customers ADD COLUMN supplier_total_paid_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE customers ADD COLUMN supplier_payable_paise INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_customers_role ON customers(party_role, name_lower ASC);

-- ----------------------------------------------------------------
-- 7. invoices — link 1:1 to sale transactions (UNIQUE via partial index)
-- ----------------------------------------------------------------
ALTER TABLE invoices ADD COLUMN sale_transaction_id TEXT REFERENCES transactions(id);
ALTER TABLE invoices ADD COLUMN stock_handled_by_sale INTEGER NOT NULL DEFAULT 0 CHECK (stock_handled_by_sale IN (0,1));
CREATE UNIQUE INDEX IF NOT EXISTS idx_invoices_sale_tx
    ON invoices(sale_transaction_id) WHERE sale_transaction_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_invoices_number ON invoices(invoice_number);

-- ----------------------------------------------------------------
-- 8. expenses — new V1.2 operating expenses module
-- ----------------------------------------------------------------
CREATE TABLE IF NOT EXISTS expenses (
    id                    TEXT PRIMARY KEY,
    expense_date          TEXT NOT NULL,
    expense_date_epoch_ms INTEGER NOT NULL,
    category              TEXT NOT NULL DEFAULT 'OTHER'
        CHECK (category IN ('RENT','ELECTRICITY','TRANSPORT','MAINTENANCE','WAGES','PURCHASE_FREIGHT','MARKETING','BANK_CHARGES','OTHER')),
    description           TEXT NOT NULL DEFAULT '',
    amount_paise          INTEGER NOT NULL CHECK (amount_paise > 0),
    payment_method        TEXT NOT NULL DEFAULT 'cash'
        CHECK (payment_method IN ('cash','upi','bank','cheque','other')),
    vendor_name           TEXT NOT NULL DEFAULT '',
    receipt_attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    notes                 TEXT NOT NULL DEFAULT '',
    created_at            TEXT NOT NULL,
    updated_at            TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_expenses_date ON expenses (expense_date_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_expenses_category ON expenses (category, expense_date_epoch_ms DESC);

-- ----------------------------------------------------------------
-- 9. labour_advance_entries — append-only dated entries + backfill
-- ----------------------------------------------------------------
CREATE TABLE IF NOT EXISTS labour_advance_entries (
    id                  TEXT PRIMARY KEY,
    staff_id            TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE RESTRICT,
    entry_date          TEXT NOT NULL,
    entry_date_epoch_ms INTEGER NOT NULL,
    year_month          TEXT NOT NULL,
    amount_paise        INTEGER NOT NULL CHECK (amount_paise > 0),
    payment_method      TEXT NOT NULL DEFAULT 'cash',
    notes               TEXT NOT NULL DEFAULT '',
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_labour_adv_staff_month
    ON labour_advance_entries (staff_id, year_month);
CREATE INDEX IF NOT EXISTS idx_labour_adv_date
    ON labour_advance_entries (entry_date_epoch_ms DESC);

INSERT OR IGNORE INTO labour_advance_entries (
    id, staff_id, entry_date, entry_date_epoch_ms, year_month,
    amount_paise, payment_method, notes, created_at, updated_at
)
SELECT
    'legacy-adv-' || id,
    labour_id,
    month || '-01',
    CAST(strftime('%s', month || '-01T12:00:00Z') AS INTEGER) * 1000,
    month,
    amount_paise,
    'cash',
    'Migrated legacy monthly advance',
    updated_at,
    updated_at
FROM labour_advances
WHERE amount_paise > 0;

ALTER TABLE labour_attendance ADD COLUMN daily_rate_snapshot_paise INTEGER;

-- ----------------------------------------------------------------
-- 10. business_profile — V1.2 configuration fields
--     BLOCKED defaults for gst_registration_type and gst_price_mode
--     until explicitly confirmed by the business owner.
-- ----------------------------------------------------------------
ALTER TABLE business_profile ADD COLUMN inventory_valuation_method TEXT NOT NULL DEFAULT 'WEIGHTED_AVG'
    CHECK (inventory_valuation_method IN ('WEIGHTED_AVG','FIFO'));
ALTER TABLE business_profile ADD COLUMN allow_negative_stock INTEGER NOT NULL DEFAULT 0
    CHECK (allow_negative_stock IN (0,1));
ALTER TABLE business_profile ADD COLUMN gst_registration_type TEXT NOT NULL DEFAULT 'PENDING_CONFIRMATION'
    CHECK (gst_registration_type IN ('PENDING_CONFIRMATION','REGULAR_ITC','COMPOSITION','UNREGISTERED'));
ALTER TABLE business_profile ADD COLUMN gst_price_mode TEXT NOT NULL DEFAULT 'PENDING_CONFIRMATION'
    CHECK (gst_price_mode IN ('PENDING_CONFIRMATION','EXCLUSIVE','INCLUSIVE'));
ALTER TABLE business_profile ADD COLUMN financial_year_start_month INTEGER NOT NULL DEFAULT 4
    CHECK (financial_year_start_month BETWEEN 1 AND 12);
ALTER TABLE business_profile ADD COLUMN invoice_next_seq INTEGER NOT NULL DEFAULT 1;
ALTER TABLE business_profile ADD COLUMN invoice_prefix TEXT NOT NULL DEFAULT 'INV-';

-- ----------------------------------------------------------------
-- 11. proposal_items — rebuild to add V1.2 structured AI operations
-- ----------------------------------------------------------------
CREATE TABLE proposal_items_v5 (
    id                   TEXT PRIMARY KEY,
    batch_id             TEXT NOT NULL REFERENCES proposal_batches(id) ON DELETE CASCADE,
    item_index           INTEGER NOT NULL,
    operation_type       TEXT NOT NULL CHECK (
        operation_type IN (
            'create_customer',
            'update_customer',
            'create_sale',
            'create_purchase',
            'create_sales_return',
            'create_purchase_return',
            'create_expense',
            'create_payment',
            'attach_receipt',
            'create_inventory_item',
            'update_inventory_item',
            'stock_in',
            'stock_out',
            'archive_inventory_item',
            'create_labour_staff',
            'update_labour_staff',
            'archive_labour_staff',
            'mark_attendance',
            'pay_labour',
            'update_advance',
            'create_vehicle',
            'compensating_reversal'
        )
    ),
    target_entity_type   TEXT,
    target_entity_id     TEXT,
    payload_json         TEXT NOT NULL,
    uncertain_fields_json TEXT NOT NULL DEFAULT '[]',
    verified_by_owner    INTEGER NOT NULL DEFAULT 0,
    row_status           TEXT NOT NULL CHECK (
        row_status IN (
            'PENDING',
            'BLOCKED_VERIFICATION',
            'APPROVED',
            'REJECTED',
            'APPLIED',
            'FAILED',
            'SKIPPED'
        )
    ),
    warnings_json        TEXT NOT NULL DEFAULT '[]',
    preview_json         TEXT NOT NULL,
    row_sha256           TEXT NOT NULL,
    result_entity_id     TEXT,
    result_json          TEXT,
    error_message        TEXT,
    updated_at           TEXT NOT NULL
);

INSERT INTO proposal_items_v5 SELECT * FROM proposal_items;
DROP TABLE proposal_items;
ALTER TABLE proposal_items_v5 RENAME TO proposal_items;
CREATE INDEX IF NOT EXISTS idx_proposal_items_batch_idx ON proposal_items(batch_id, item_index ASC);

-- ----------------------------------------------------------------
-- 12. Derived views
-- ----------------------------------------------------------------
DROP VIEW IF EXISTS v_stock_summary;
CREATE VIEW v_stock_summary AS
SELECT
    ii.id,
    ii.name,
    ii.sku,
    ii.unit,
    ii.current_stock_milli,
    ii.minimum_stock_milli,
    ii.avg_cost_paise,
    ii.total_stock_value_paise,
    ii.default_sell_price_paise,
    ii.item_type,
    ii.hsn_code,
    CASE
        WHEN ii.minimum_stock_milli > 0
         AND ii.current_stock_milli <= ii.minimum_stock_milli THEN 1
        ELSE 0
    END AS is_low_stock
FROM inventory_items ii
WHERE ii.is_archived = 0;
