-- ============================================================
-- AquaSync Business Desktop V1.3 — ERP Core & Double-Entry GL (Schema v6)
-- Additive & non-destructive migration preserving all V1–V1.2 data.
-- ============================================================

-- 1. Inventory reservation support (physical - reserved = available)
ALTER TABLE inventory_items ADD COLUMN reserved_stock_milli INTEGER NOT NULL DEFAULT 0 CHECK(reserved_stock_milli >= 0);

-- 2. Extend transactions with optional source_order_id
ALTER TABLE transactions ADD COLUMN source_order_id TEXT;

-- 3. Extend expenses for audit-safe reversals & idempotency
ALTER TABLE expenses ADD COLUMN is_reversed INTEGER NOT NULL DEFAULT 0 CHECK(is_reversed IN (0, 1));
ALTER TABLE expenses ADD COLUMN reversal_of_id TEXT;
ALTER TABLE expenses ADD COLUMN idempotency_key TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_expenses_idem
    ON expenses(idempotency_key) WHERE idempotency_key IS NOT NULL;

-- 4. Extend labour_payments for payment method, reversal & idempotency
ALTER TABLE labour_payments ADD COLUMN payment_method TEXT NOT NULL DEFAULT 'cash';
ALTER TABLE labour_payments ADD COLUMN is_reversed INTEGER NOT NULL DEFAULT 0 CHECK(is_reversed IN (0, 1));
ALTER TABLE labour_payments ADD COLUMN idempotency_key TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_labour_pay_idem
    ON labour_payments(idempotency_key) WHERE idempotency_key IS NOT NULL;

-- 5. Business profile V1.3 sequence & GL cutover flags
ALTER TABLE business_profile ADD COLUMN gl_backfilled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE business_profile ADD COLUMN gl_next_entry_seq INTEGER NOT NULL DEFAULT 1;
ALTER TABLE business_profile ADD COLUMN order_next_seq INTEGER NOT NULL DEFAULT 1;
ALTER TABLE business_profile ADD COLUMN prod_next_seq INTEGER NOT NULL DEFAULT 1;
ALTER TABLE business_profile ADD COLUMN stock_verify_next_seq INTEGER NOT NULL DEFAULT 1;

-- 6. Double-Entry Chart of Accounts & Immutable General Ledger
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    account_type TEXT NOT NULL CHECK(account_type IN ('ASSET', 'LIABILITY', 'EQUITY', 'INCOME', 'EXPENSE')),
    sub_type TEXT NOT NULL,
    is_system INTEGER NOT NULL DEFAULT 1 CHECK(is_system IN (0, 1)),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0, 1)),
    opening_balance_paise INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS journal_entries (
    id TEXT PRIMARY KEY,
    entry_no INTEGER NOT NULL UNIQUE,
    entry_date TEXT NOT NULL,
    entry_date_epoch_ms INTEGER NOT NULL,
    source_type TEXT NOT NULL,
    source_id TEXT,
    narration TEXT NOT NULL,
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK(is_reversed IN (0, 1)),
    reversal_of_entry_id TEXT REFERENCES journal_entries(id),
    is_complete_cost INTEGER NOT NULL DEFAULT 1 CHECK(is_complete_cost IN (0, 1)),
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_je_date_epoch ON journal_entries(entry_date_epoch_ms DESC, entry_no DESC);
CREATE INDEX IF NOT EXISTS idx_je_source ON journal_entries(source_type, source_id);

CREATE TABLE IF NOT EXISTS journal_lines (
    id TEXT PRIMARY KEY,
    entry_id TEXT NOT NULL REFERENCES journal_entries(id) ON DELETE CASCADE,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    party_id TEXT REFERENCES customers(id) ON DELETE SET NULL,
    debit_paise INTEGER NOT NULL DEFAULT 0 CHECK(debit_paise >= 0),
    credit_paise INTEGER NOT NULL DEFAULT 0 CHECK(credit_paise >= 0),
    CHECK((debit_paise > 0 AND credit_paise = 0) OR (credit_paise > 0 AND debit_paise = 0))
);

CREATE INDEX IF NOT EXISTS idx_jl_entry ON journal_lines(entry_id);
CREATE INDEX IF NOT EXISTS idx_jl_account ON journal_lines(account_id);
CREATE INDEX IF NOT EXISTS idx_jl_party ON journal_lines(party_id);

-- 7. Manufacturing: BOMs, Production Batches & Consumed Materials
CREATE TABLE IF NOT EXISTS boms (
    id TEXT PRIMARY KEY,
    finished_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    output_qty_milli INTEGER NOT NULL CHECK(output_qty_milli > 0),
    standard_labour_paise INTEGER NOT NULL DEFAULT 0 CHECK(standard_labour_paise >= 0),
    standard_overhead_paise INTEGER NOT NULL DEFAULT 0 CHECK(standard_overhead_paise >= 0),
    notes TEXT NOT NULL DEFAULT '',
    is_active INTEGER NOT NULL DEFAULT 1 CHECK(is_active IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_boms_finished_item ON boms(finished_item_id, is_active);

CREATE TABLE IF NOT EXISTS bom_items (
    id TEXT PRIMARY KEY,
    bom_id TEXT NOT NULL REFERENCES boms(id) ON DELETE CASCADE,
    material_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    qty_per_batch_milli INTEGER NOT NULL CHECK(qty_per_batch_milli > 0),
    default_scrap_pct_bps INTEGER NOT NULL DEFAULT 0 CHECK(default_scrap_pct_bps >= 0 AND default_scrap_pct_bps <= 5000),
    notes TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_bom_items_bom ON bom_items(bom_id);

CREATE TABLE IF NOT EXISTS production_batches (
    id TEXT PRIMARY KEY,
    batch_no TEXT NOT NULL UNIQUE,
    bom_id TEXT REFERENCES boms(id) ON DELETE RESTRICT,
    finished_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    batch_date TEXT NOT NULL,
    batch_date_epoch_ms INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('DRAFT', 'IN_PROGRESS', 'COMPLETED', 'CANCELLED')),
    planned_qty_milli INTEGER NOT NULL CHECK(planned_qty_milli > 0),
    good_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(good_qty_milli >= 0),
    wastage_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(wastage_qty_milli >= 0),
    damaged_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(damaged_qty_milli >= 0),
    scrap_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(scrap_qty_milli >= 0),
    scrap_recovery_paise INTEGER NOT NULL DEFAULT 0 CHECK(scrap_recovery_paise >= 0),
    estimated_material_cost_paise INTEGER NOT NULL DEFAULT 0,
    actual_material_cost_paise INTEGER NOT NULL DEFAULT 0,
    labour_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK(labour_cost_paise >= 0),
    overhead_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK(overhead_cost_paise >= 0),
    total_actual_cost_paise INTEGER NOT NULL DEFAULT 0,
    unit_finished_cost_paise INTEGER NOT NULL DEFAULT 0,
    labour_source TEXT NOT NULL DEFAULT 'ABSORBED_INTERNAL' CHECK(labour_source IN ('ABSORBED_INTERNAL', 'CASH_PAID_DIRECT', 'ACCRUED_LABOUR')),
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK(is_reversed IN (0, 1)),
    reversal_of_batch_id TEXT,
    notes TEXT NOT NULL DEFAULT '',
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_prod_batches_date ON production_batches(batch_date_epoch_ms DESC, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_prod_batches_status ON production_batches(status);

CREATE TABLE IF NOT EXISTS production_consumptions (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES production_batches(id) ON DELETE CASCADE,
    material_item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    planned_qty_milli INTEGER NOT NULL DEFAULT 0,
    actual_qty_milli INTEGER NOT NULL DEFAULT 0,
    wastage_qty_milli INTEGER NOT NULL DEFAULT 0,
    unit_cost_paise INTEGER NOT NULL DEFAULT 0,
    total_cost_paise INTEGER NOT NULL DEFAULT 0,
    inventory_tx_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_prod_cons_batch ON production_consumptions(batch_id);

-- 8. Orders, Stock Reservations & Partial Dispatches
CREATE TABLE IF NOT EXISTS orders (
    id TEXT PRIMARY KEY,
    order_no TEXT NOT NULL UNIQUE,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    order_date TEXT NOT NULL,
    order_date_epoch_ms INTEGER NOT NULL,
    expected_delivery_date TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL CHECK(status IN ('PENDING', 'CONFIRMED', 'PARTIALLY_DISPATCHED', 'DISPATCHED', 'DELIVERED', 'CANCELLED')),
    reserve_stock INTEGER NOT NULL DEFAULT 1 CHECK(reserve_stock IN (0, 1)),
    total_amount_paise INTEGER NOT NULL DEFAULT 0 CHECK(total_amount_paise >= 0),
    advance_paid_paise INTEGER NOT NULL DEFAULT 0 CHECK(advance_paid_paise >= 0),
    advance_payment_method TEXT CHECK(advance_payment_method IN ('cash', 'upi', 'bank') OR advance_payment_method IS NULL),
    dispatched_amount_paise INTEGER NOT NULL DEFAULT 0 CHECK(dispatched_amount_paise >= 0),
    notes TEXT NOT NULL DEFAULT '',
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_orders_cust ON orders(customer_id, order_date_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_orders_status ON orders(status, order_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS order_items (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    item_id TEXT REFERENCES inventory_items(id) ON DELETE RESTRICT,
    name TEXT NOT NULL,
    ordered_qty_milli INTEGER NOT NULL CHECK(ordered_qty_milli > 0),
    dispatched_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(dispatched_qty_milli >= 0),
    reserved_qty_milli INTEGER NOT NULL DEFAULT 0 CHECK(reserved_qty_milli >= 0),
    agreed_price_paise INTEGER NOT NULL CHECK(agreed_price_paise >= 0),
    hsn_code TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_order_items_order ON order_items(order_id);
CREATE INDEX IF NOT EXISTS idx_order_items_item ON order_items(item_id);

CREATE TABLE IF NOT EXISTS order_dispatches (
    id TEXT PRIMARY KEY,
    order_id TEXT NOT NULL REFERENCES orders(id) ON DELETE RESTRICT,
    dispatch_date TEXT NOT NULL,
    dispatch_date_epoch_ms INTEGER NOT NULL,
    sale_transaction_id TEXT REFERENCES transactions(id) ON DELETE RESTRICT,
    outward_freight_paise INTEGER NOT NULL DEFAULT 0 CHECK(outward_freight_paise >= 0),
    delivery_status TEXT NOT NULL DEFAULT 'DISPATCHED' CHECK(delivery_status IN ('DISPATCHED', 'DELIVERED')),
    delivered_at TEXT,
    notes TEXT NOT NULL DEFAULT '',
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_order_dispatches_order ON order_dispatches(order_id);

CREATE TABLE IF NOT EXISTS order_dispatch_items (
    id TEXT PRIMARY KEY,
    dispatch_id TEXT NOT NULL REFERENCES order_dispatches(id) ON DELETE CASCADE,
    order_item_id TEXT NOT NULL REFERENCES order_items(id) ON DELETE RESTRICT,
    item_id TEXT REFERENCES inventory_items(id) ON DELETE RESTRICT,
    dispatched_qty_milli INTEGER NOT NULL CHECK(dispatched_qty_milli > 0)
);

-- 9. Physical Stock Verification & Adjustments
CREATE TABLE IF NOT EXISTS stock_verifications (
    id TEXT PRIMARY KEY,
    verification_no TEXT NOT NULL UNIQUE,
    verification_date TEXT NOT NULL,
    verification_date_epoch_ms INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('DRAFT', 'APPLIED', 'REJECTED')),
    total_variance_paise INTEGER NOT NULL DEFAULT 0,
    authorized_by_owner INTEGER NOT NULL DEFAULT 0 CHECK(authorized_by_owner IN (0, 1)),
    notes TEXT NOT NULL DEFAULT '',
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL,
    applied_at TEXT
);

CREATE TABLE IF NOT EXISTS stock_verification_items (
    id TEXT PRIMARY KEY,
    verification_id TEXT NOT NULL REFERENCES stock_verifications(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    system_qty_at_count_milli INTEGER NOT NULL,
    system_version_at_count INTEGER NOT NULL,
    counted_qty_milli INTEGER NOT NULL CHECK(counted_qty_milli >= 0),
    diff_qty_milli INTEGER NOT NULL,
    unit_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK(unit_cost_paise >= 0),
    variance_value_paise INTEGER NOT NULL DEFAULT 0,
    reason TEXT NOT NULL CHECK(reason IN ('DAMAGE', 'SHRINKAGE', 'THEFT', 'COUNTING_ERROR', 'FOUND_STOCK', 'EXPIRED', 'OTHER')),
    notes TEXT NOT NULL DEFAULT '',
    inventory_tx_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_sv_items_ver ON stock_verification_items(verification_id);

-- 10. Business Health Deterministic Auditing Rules & Issues
CREATE TABLE IF NOT EXISTS business_health_rules (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    unusual_expense_multiplier_bps INTEGER NOT NULL DEFAULT 25000,
    unusual_expense_abs_paise INTEGER NOT NULL DEFAULT 5000000,
    low_margin_threshold_bps INTEGER NOT NULL DEFAULT 0,
    duplicate_window_days INTEGER NOT NULL DEFAULT 3,
    scan_on_startup INTEGER NOT NULL DEFAULT 1 CHECK(scan_on_startup IN (0, 1)),
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO business_health_rules (
    id, unusual_expense_multiplier_bps, unusual_expense_abs_paise,
    low_margin_threshold_bps, duplicate_window_days, scan_on_startup, updated_at
) VALUES (1, 25000, 5000000, 0, 3, 1, datetime('now'));

CREATE TABLE IF NOT EXISTS business_health_issues (
    id TEXT PRIMARY KEY,
    scan_id TEXT NOT NULL,
    rule_code TEXT NOT NULL,
    severity TEXT NOT NULL CHECK(severity IN ('CRITICAL', 'WARNING', 'INFO')),
    title TEXT NOT NULL,
    what_happened TEXT NOT NULL,
    why_it_matters TEXT NOT NULL,
    how_to_resolve TEXT NOT NULL,
    entity_type TEXT NOT NULL DEFAULT '',
    entity_id TEXT NOT NULL DEFAULT '',
    nav_route TEXT NOT NULL DEFAULT '/dashboard',
    status TEXT NOT NULL DEFAULT 'OPEN' CHECK(status IN ('OPEN', 'ACKNOWLEDGED', 'RESOLVED')),
    detected_at TEXT NOT NULL,
    resolved_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_bh_status_sev ON business_health_issues(status, severity, detected_at DESC);

-- 11. Rebuild proposal_items to allow V1.3 operations ('create_order', 'create_production_batch')
DROP TABLE IF EXISTS proposal_items_v13;
CREATE TABLE proposal_items_v13 (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES proposal_batches(id) ON DELETE CASCADE,
    item_index INTEGER NOT NULL,
    operation_type TEXT NOT NULL CHECK(operation_type IN (
        'create_customer', 'update_customer', 'create_sale', 'create_payment',
        'create_purchase', 'create_sales_return', 'create_purchase_return', 'create_expense',
        'create_order', 'create_production_batch',
        'attach_receipt', 'create_inventory_item', 'update_inventory_item',
        'stock_in', 'stock_out', 'archive_inventory_item',
        'create_labour_staff', 'update_labour_staff', 'archive_labour_staff',
        'mark_attendance', 'pay_labour', 'update_advance', 'create_vehicle',
        'compensating_reversal'
    )),
    target_entity_type TEXT,
    target_entity_id TEXT,
    payload_json TEXT NOT NULL,
    uncertain_fields_json TEXT NOT NULL DEFAULT '[]',
    verified_by_owner INTEGER NOT NULL DEFAULT 0 CHECK(verified_by_owner IN (0, 1)),
    row_status TEXT NOT NULL CHECK(row_status IN ('PENDING', 'BLOCKED_VERIFICATION', 'APPROVED', 'REJECTED', 'APPLIED', 'FAILED', 'SKIPPED')),
    warnings_json TEXT NOT NULL DEFAULT '[]',
    preview_json TEXT NOT NULL DEFAULT '{}',
    row_sha256 TEXT NOT NULL,
    result_entity_id TEXT,
    result_json TEXT,
    error_message TEXT,
    updated_at TEXT NOT NULL,
    UNIQUE(batch_id, item_index)
);

INSERT INTO proposal_items_v13 SELECT * FROM proposal_items;
DROP TABLE proposal_items;
ALTER TABLE proposal_items_v13 RENAME TO proposal_items;
CREATE INDEX IF NOT EXISTS idx_proposal_items_batch ON proposal_items(batch_id, row_status);

-- 12. Refresh derived stock summary view with reserved & available quantities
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

PRAGMA user_version = 6;
