-- AquaSync Business Desktop V1 — Initial SQLite Schema
-- Currency: integer paise (1 INR = 100 paise)
-- Quantities: integer milli-units (1 unit = 1000 milli-units)
-- Tax rates: integer basis points (1% = 100 bps)

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS auth_account (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    must_change_password INTEGER NOT NULL DEFAULT 1,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT,
    last_login_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS auth_sessions (
    token_hash TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES auth_account(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_auth_sessions_expires ON auth_sessions(expires_at);

CREATE TABLE IF NOT EXISTS business_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    business_id TEXT NOT NULL,
    name TEXT NOT NULL,
    slug TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    gst_number TEXT NOT NULL DEFAULT '',
    invoice_description TEXT NOT NULL DEFAULT '',
    cgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (cgst_bps >= 0),
    sgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (sgst_bps >= 0),
    igst_bps INTEGER NOT NULL DEFAULT 0 CHECK (igst_bps >= 0),
    bank_name TEXT NOT NULL DEFAULT '',
    bank_branch TEXT NOT NULL DEFAULT '',
    bank_account TEXT NOT NULL DEFAULT '',
    bank_ifsc TEXT NOT NULL DEFAULT '',
    theme TEXT NOT NULL DEFAULT 'dark' CHECK (theme IN ('light', 'dark', 'system')),
    auto_backup_enabled INTEGER NOT NULL DEFAULT 1,
    backup_dir TEXT NOT NULL DEFAULT '',
    backup_retention_days INTEGER NOT NULL DEFAULT 30 CHECK (backup_retention_days >= 1),
    last_auto_backup_at TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS customers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    business_name TEXT NOT NULL DEFAULT '',
    business_name_lower TEXT NOT NULL DEFAULT '',
    gst_number TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    total_purchase_paise INTEGER NOT NULL DEFAULT 0,
    total_paid_paise INTEGER NOT NULL DEFAULT 0,
    current_due_paise INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    created_at_epoch_ms INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_customers_name ON customers(name_lower ASC, id ASC);
CREATE INDEX IF NOT EXISTS idx_customers_phone ON customers(phone);
CREATE INDEX IF NOT EXISTS idx_customers_biz ON customers(business_name_lower);
CREATE INDEX IF NOT EXISTS idx_customers_due ON customers(current_due_paise DESC, id ASC);
CREATE INDEX IF NOT EXISTS idx_customers_created ON customers(created_at_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS attachments (
    id TEXT PRIMARY KEY,
    sha256 TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes > 0),
    relative_path TEXT NOT NULL,
    thumbnail_path TEXT,
    status TEXT NOT NULL CHECK (status IN ('STAGING', 'COMMITTED', 'QUARANTINED')),
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_attachments_sha ON attachments(sha256);
CREATE INDEX IF NOT EXISTS idx_attachments_status ON attachments(status);

CREATE TABLE IF NOT EXISTS transactions (
    id TEXT PRIMARY KEY,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    tx_date TEXT NOT NULL,
    tx_date_epoch_ms INTEGER NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('SALE', 'PAYMENT')),
    transaction_type TEXT NOT NULL CHECK (transaction_type IN ('sent', 'received', 'paid')),
    amount_paise INTEGER NOT NULL CHECK (amount_paise >= 0),
    paid_amount_paise INTEGER NOT NULL DEFAULT 0 CHECK (paid_amount_paise >= 0),
    transportation_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK (transportation_cost_paise >= 0),
    payment_method TEXT CHECK (payment_method IN ('cash', 'upi') OR payment_method IS NULL),
    notes TEXT NOT NULL DEFAULT '',
    receipt_attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tx_cust_date ON transactions(customer_id, tx_date_epoch_ms DESC, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_date ON transactions(tx_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_cat_date ON transactions(category, tx_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_analytics ON transactions(category, transaction_type, tx_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS transaction_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    line_order INTEGER NOT NULL,
    name TEXT NOT NULL,
    qty_milli INTEGER NOT NULL CHECK (qty_milli >= 0),
    price_paise INTEGER NOT NULL CHECK (price_paise >= 0)
);
CREATE INDEX IF NOT EXISTS idx_tx_items_tx ON transaction_items(transaction_id, line_order);
CREATE INDEX IF NOT EXISTS idx_tx_items_name ON transaction_items(name);

CREATE TABLE IF NOT EXISTS inventory_items (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL,
    sku TEXT NOT NULL UNIQUE,
    category TEXT NOT NULL DEFAULT 'General',
    category_lower TEXT NOT NULL DEFAULT 'general',
    unit TEXT NOT NULL,
    current_stock_milli INTEGER NOT NULL DEFAULT 0 CHECK (current_stock_milli >= 0),
    minimum_stock_milli INTEGER NOT NULL DEFAULT 0 CHECK (minimum_stock_milli >= 0),
    version INTEGER NOT NULL DEFAULT 1,
    is_archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_inv_items_active_updated ON inventory_items(is_archived, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_inv_items_name ON inventory_items(name_lower);
CREATE INDEX IF NOT EXISTS idx_inv_items_cat ON inventory_items(category_lower);

CREATE TABLE IF NOT EXISTS inventory_transactions (
    id TEXT PRIMARY KEY,
    txn_code TEXT NOT NULL UNIQUE,
    item_id TEXT NOT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT,
    action TEXT NOT NULL CHECK (action IN ('STOCK_IN', 'STOCK_OUT')),
    reason TEXT NOT NULL CHECK (reason IN ('OPENING_STOCK', 'PURCHASE', 'SALE', 'CONSUMPTION', 'DAMAGE', 'WASTAGE', 'RETURN', 'ADJUSTMENT')),
    quantity_milli INTEGER NOT NULL CHECK (quantity_milli > 0),
    previous_stock_milli INTEGER NOT NULL CHECK (previous_stock_milli >= 0),
    new_stock_milli INTEGER NOT NULL CHECK (new_stock_milli >= 0),
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    created_at_epoch_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_inv_tx_item ON inventory_transactions(item_id, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_action_date ON inventory_transactions(action, created_at_epoch_ms DESC);
CREATE INDEX IF NOT EXISTS idx_inv_tx_date ON inventory_transactions(created_at_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS labour_staff (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL,
    role TEXT NOT NULL,
    salary_paise INTEGER NOT NULL CHECK (salary_paise >= 0),
    phone TEXT NOT NULL DEFAULT '',
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_labour_active_name ON labour_staff(is_active, name_lower ASC);

CREATE TABLE IF NOT EXISTS labour_attendance (
    id TEXT PRIMARY KEY,
    labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE RESTRICT,
    att_date TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('present', 'half_day', 'absent')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(labour_id, att_date)
);
CREATE INDEX IF NOT EXISTS idx_att_date ON labour_attendance(att_date DESC);
CREATE INDEX IF NOT EXISTS idx_att_labour_date ON labour_attendance(labour_id, att_date DESC);

CREATE TABLE IF NOT EXISTS labour_payments (
    id TEXT PRIMARY KEY,
    labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE RESTRICT,
    amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
    notes TEXT NOT NULL DEFAULT '',
    paid_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_lab_pay_labour_date ON labour_payments(labour_id, paid_at DESC);
CREATE INDEX IF NOT EXISTS idx_lab_pay_date ON labour_payments(paid_at DESC);

CREATE TABLE IF NOT EXISTS labour_advances (
    id TEXT PRIMARY KEY,
    labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE RESTRICT,
    month TEXT NOT NULL,
    amount_paise INTEGER NOT NULL CHECK (amount_paise >= 0),
    updated_at TEXT NOT NULL,
    UNIQUE(labour_id, month)
);

CREATE TABLE IF NOT EXISTS vehicles (
    id TEXT PRIMARY KEY,
    owner_name TEXT NOT NULL,
    vehicle_number TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_vehicles_created ON vehicles(created_at DESC);

CREATE TABLE IF NOT EXISTS invoices (
    id TEXT PRIMARY KEY,
    invoice_number TEXT NOT NULL,
    invoice_date TEXT NOT NULL,
    customer_id TEXT REFERENCES customers(id) ON DELETE SET NULL,
    customer_name TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    subtotal_paise INTEGER NOT NULL,
    cgst_paise INTEGER NOT NULL,
    sgst_paise INTEGER NOT NULL,
    igst_paise INTEGER NOT NULL,
    grand_total_paise INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_invoices_created ON invoices(created_at DESC);

CREATE TABLE IF NOT EXISTS audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_log(created_at DESC);
