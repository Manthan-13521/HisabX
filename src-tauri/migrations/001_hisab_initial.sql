-- Hisab Desktop V1.0.0 — Clean SQLite Schema
-- Currency: integer paise (1 INR = 100 paise)
-- Quantities: integer milli-units (1 unit = 1000 milli-units)
-- Tax rates: integer basis points (1% = 100 bps)

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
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

CREATE TABLE IF NOT EXISTS business_profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    business_id TEXT NOT NULL,
    name TEXT NOT NULL,
    slug TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    gst_number TEXT NOT NULL DEFAULT '',
    invoice_description TEXT NOT NULL DEFAULT '',
    invoice_terms TEXT NOT NULL DEFAULT '',
    cgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (cgst_bps >= 0),
    sgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (sgst_bps >= 0),
    igst_bps INTEGER NOT NULL DEFAULT 0 CHECK (igst_bps >= 0),
    gst_registration_type TEXT NOT NULL DEFAULT 'REGULAR_ITC'
        CHECK (gst_registration_type IN ('REGULAR_ITC', 'COMPOSITION', 'UNREGISTERED')),
    gst_price_mode TEXT NOT NULL DEFAULT 'EXCLUSIVE'
        CHECK (gst_price_mode IN ('EXCLUSIVE', 'INCLUSIVE')),
    bank_name TEXT NOT NULL DEFAULT '',
    bank_branch TEXT NOT NULL DEFAULT '',
    bank_account TEXT NOT NULL DEFAULT '',
    bank_ifsc TEXT NOT NULL DEFAULT '',
    currency_symbol TEXT NOT NULL DEFAULT '₹',
    financial_year_start_month INTEGER NOT NULL DEFAULT 4 CHECK (financial_year_start_month BETWEEN 1 AND 12),
    invoice_prefix TEXT NOT NULL DEFAULT 'INV-',
    invoice_next_seq INTEGER NOT NULL DEFAULT 1,
    gl_next_entry_seq INTEGER NOT NULL DEFAULT 1,
    logo_attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    payment_methods_json TEXT NOT NULL DEFAULT '["cash","bank","upi","cheque","other"]',
    report_footer_note TEXT NOT NULL DEFAULT '',
    show_gst_on_reports INTEGER NOT NULL DEFAULT 1 CHECK (show_gst_on_reports IN (0, 1)),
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
    notes TEXT NOT NULL DEFAULT '',
    opening_balance_paise INTEGER NOT NULL DEFAULT 0,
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

CREATE TABLE IF NOT EXISTS product_catalog (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL UNIQUE,
    unit TEXT NOT NULL DEFAULT 'Pcs',
    default_sell_price_paise INTEGER NOT NULL DEFAULT 0 CHECK (default_sell_price_paise >= 0),
    default_direct_cost_paise INTEGER CHECK (default_direct_cost_paise IS NULL OR default_direct_cost_paise >= 0),
    hsn_code TEXT NOT NULL DEFAULT '',
    default_gst_bps INTEGER NOT NULL DEFAULT 0 CHECK (default_gst_bps >= 0),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    last_used_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_product_catalog_active ON product_catalog(is_active, last_used_at DESC, name_lower ASC);

CREATE TABLE IF NOT EXISTS transactions (
    id TEXT PRIMARY KEY,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    tx_date TEXT NOT NULL,
    tx_date_epoch_ms INTEGER NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('SALE', 'PAYMENT', 'OPENING', 'ADJUSTMENT')),
    transaction_type TEXT NOT NULL CHECK (transaction_type IN ('sent', 'received', 'paid', 'opening', 'adjustment')),
    amount_paise INTEGER NOT NULL CHECK (amount_paise >= 0),
    paid_amount_paise INTEGER NOT NULL DEFAULT 0 CHECK (paid_amount_paise >= 0),
    transportation_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK (transportation_cost_paise >= 0),
    outward_freight_paise INTEGER NOT NULL DEFAULT 0 CHECK (outward_freight_paise >= 0),
    discount_paise INTEGER NOT NULL DEFAULT 0 CHECK (discount_paise >= 0),
    cgst_paise INTEGER NOT NULL DEFAULT 0 CHECK (cgst_paise >= 0),
    sgst_paise INTEGER NOT NULL DEFAULT 0 CHECK (sgst_paise >= 0),
    igst_paise INTEGER NOT NULL DEFAULT 0 CHECK (igst_paise >= 0),
    subtotal_paise INTEGER NOT NULL DEFAULT 0 CHECK (subtotal_paise >= 0),
    payment_method TEXT CHECK (payment_method IN ('cash', 'upi', 'bank', 'cheque', 'other') OR payment_method IS NULL),
    reference_no TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    receipt_attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    idempotency_key TEXT UNIQUE,
    doc_kind TEXT NOT NULL DEFAULT 'SALE' CHECK (doc_kind IN (
        'SALE', 'PRODUCT_RECEIVED', 'PAYMENT',
        'OPENING_RECEIVABLE', 'OPENING_PAYABLE',
        'ADJ_RECEIVABLE', 'ADJ_PAYABLE', 'REVERSAL'
    )),
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK (is_reversed IN (0, 1)),
    reversal_of_tx_id TEXT REFERENCES transactions(id),
    total_direct_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK (total_direct_cost_paise >= 0),
    gross_profit_paise INTEGER NOT NULL DEFAULT 0,
    cost_status TEXT NOT NULL DEFAULT 'NOT_APPLICABLE' CHECK (cost_status IN ('COSTED', 'PARTIAL_COST', 'MISSING_COST', 'NOT_APPLICABLE')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tx_cust_date ON transactions(customer_id, tx_date_epoch_ms DESC, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_date ON transactions(tx_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_tx_cat_date ON transactions(category, transaction_type, is_reversed, tx_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS transaction_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    line_order INTEGER NOT NULL DEFAULT 0,
    product_id TEXT REFERENCES product_catalog(id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    unit TEXT NOT NULL DEFAULT 'Pcs',
    qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
    price_paise INTEGER NOT NULL CHECK (price_paise >= 0),
    discount_paise INTEGER NOT NULL DEFAULT 0 CHECK (discount_paise >= 0),
    tax_bps INTEGER NOT NULL DEFAULT 0 CHECK (tax_bps >= 0),
    hsn_code TEXT NOT NULL DEFAULT '',
    direct_cost_paise INTEGER CHECK (direct_cost_paise IS NULL OR direct_cost_paise >= 0)
);
CREATE INDEX IF NOT EXISTS idx_tx_items_tx ON transaction_items(transaction_id, line_order ASC);
CREATE INDEX IF NOT EXISTS idx_tx_items_prod ON transaction_items(product_id, transaction_id) WHERE product_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS invoices (
    id TEXT PRIMARY KEY,
    invoice_number TEXT NOT NULL UNIQUE,
    customer_id TEXT NOT NULL REFERENCES customers(id) ON DELETE RESTRICT,
    linked_sale_tx_id TEXT REFERENCES transactions(id) ON DELETE SET NULL,
    invoice_date TEXT NOT NULL,
    invoice_date_epoch_ms INTEGER NOT NULL,
    is_gst_invoice INTEGER NOT NULL DEFAULT 1 CHECK (is_gst_invoice IN (0, 1)),
    subtotal_paise INTEGER NOT NULL CHECK (subtotal_paise >= 0),
    discount_paise INTEGER NOT NULL DEFAULT 0 CHECK (discount_paise >= 0),
    cgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (cgst_bps >= 0),
    sgst_bps INTEGER NOT NULL DEFAULT 0 CHECK (sgst_bps >= 0),
    igst_bps INTEGER NOT NULL DEFAULT 0 CHECK (igst_bps >= 0),
    cgst_paise INTEGER NOT NULL DEFAULT 0 CHECK (cgst_paise >= 0),
    sgst_paise INTEGER NOT NULL DEFAULT 0 CHECK (sgst_paise >= 0),
    igst_paise INTEGER NOT NULL DEFAULT 0 CHECK (igst_paise >= 0),
    transportation_cost_paise INTEGER NOT NULL DEFAULT 0 CHECK (transportation_cost_paise >= 0),
    total_amount_paise INTEGER NOT NULL CHECK (total_amount_paise >= 0),
    paid_amount_paise INTEGER NOT NULL DEFAULT 0 CHECK (paid_amount_paise >= 0),
    payment_method TEXT CHECK (payment_method IN ('cash', 'upi', 'bank', 'cheque', 'other') OR payment_method IS NULL),
    notes TEXT NOT NULL DEFAULT '',
    terms TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_invoices_date ON invoices(invoice_date_epoch_ms DESC, created_at DESC);
CREATE UNIQUE INDEX IF NOT EXISTS idx_invoices_sale_tx_unique ON invoices(linked_sale_tx_id) WHERE linked_sale_tx_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS invoice_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    invoice_id TEXT NOT NULL REFERENCES invoices(id) ON DELETE CASCADE,
    line_order INTEGER NOT NULL DEFAULT 0,
    product_id TEXT REFERENCES product_catalog(id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    unit TEXT NOT NULL DEFAULT 'Pcs',
    hsn_code TEXT NOT NULL DEFAULT '',
    qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
    price_paise INTEGER NOT NULL CHECK (price_paise >= 0),
    discount_paise INTEGER NOT NULL DEFAULT 0 CHECK (discount_paise >= 0),
    tax_bps INTEGER NOT NULL DEFAULT 0 CHECK (tax_bps >= 0),
    amount_paise INTEGER NOT NULL CHECK (amount_paise >= 0)
);
CREATE INDEX IF NOT EXISTS idx_inv_items_invoice ON invoice_items(invoice_id, line_order ASC);

CREATE TABLE IF NOT EXISTS expense_categories (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL UNIQUE,
    gl_account_id TEXT NOT NULL DEFAULT 'acc_opex_other',
    is_system INTEGER NOT NULL DEFAULT 0 CHECK (is_system IN (0, 1)),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS expenses (
    id TEXT PRIMARY KEY,
    expense_date TEXT NOT NULL,
    expense_date_epoch_ms INTEGER NOT NULL,
    category_id TEXT REFERENCES expense_categories(id) ON DELETE SET NULL,
    category TEXT NOT NULL,
    description TEXT NOT NULL,
    amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
    payment_method TEXT NOT NULL CHECK (payment_method IN ('cash', 'upi', 'bank', 'cheque', 'other')),
    is_paid INTEGER NOT NULL DEFAULT 1 CHECK (is_paid IN (0, 1)),
    paid_date TEXT,
    vendor_name TEXT NOT NULL DEFAULT '',
    receipt_attachment_id TEXT REFERENCES attachments(id) ON DELETE SET NULL,
    notes TEXT NOT NULL DEFAULT '',
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK (is_reversed IN (0, 1)),
    reversal_of_id TEXT REFERENCES expenses(id),
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_expenses_date ON expenses(expense_date_epoch_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_expenses_cat ON expenses(category, expense_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS labour_staff (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    name_lower TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT '',
    phone TEXT NOT NULL DEFAULT '',
    wage_type TEXT NOT NULL DEFAULT 'DAILY' CHECK (wage_type IN ('DAILY', 'MONTHLY')),
    salary_paise INTEGER NOT NULL DEFAULT 0 CHECK (salary_paise >= 0),
    notes TEXT NOT NULL DEFAULT '',
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_labour_staff_active ON labour_staff(is_active, name_lower ASC);

CREATE TABLE IF NOT EXISTS labour_attendance (
    id TEXT PRIMARY KEY,
    labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE CASCADE,
    att_date TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('present', 'absent', 'half_day')),
    daily_rate_snapshot_paise INTEGER,
    overtime_paise INTEGER NOT NULL DEFAULT 0 CHECK (overtime_paise >= 0),
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(labour_id, att_date)
);
CREATE INDEX IF NOT EXISTS idx_labour_att_date ON labour_attendance(att_date, labour_id);

CREATE TABLE IF NOT EXISTS labour_advance_entries (
    id TEXT PRIMARY KEY,
    staff_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE CASCADE,
    entry_date TEXT NOT NULL,
    entry_date_epoch_ms INTEGER NOT NULL,
    year_month TEXT NOT NULL,
    amount_paise INTEGER NOT NULL CHECK (amount_paise > 0),
    payment_method TEXT NOT NULL DEFAULT 'cash' CHECK (payment_method IN ('cash', 'upi', 'bank', 'cheque', 'other')),
    notes TEXT NOT NULL DEFAULT '',
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK (is_reversed IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_labour_adv_staff ON labour_advance_entries(staff_id, entry_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS labour_payments (
    id TEXT PRIMARY KEY,
    labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE RESTRICT,
    month TEXT NOT NULL,
    base_earned_paise INTEGER NOT NULL DEFAULT 0 CHECK (base_earned_paise >= 0),
    overtime_paise INTEGER NOT NULL DEFAULT 0 CHECK (overtime_paise >= 0),
    bonus_paise INTEGER NOT NULL DEFAULT 0 CHECK (bonus_paise >= 0),
    deduction_paise INTEGER NOT NULL DEFAULT 0 CHECK (deduction_paise >= 0),
    advance_deducted_paise INTEGER NOT NULL DEFAULT 0 CHECK (advance_deducted_paise >= 0),
    net_paid_paise INTEGER NOT NULL DEFAULT 0 CHECK (net_paid_paise >= 0),
    payment_method TEXT NOT NULL DEFAULT 'cash' CHECK (payment_method IN ('cash', 'upi', 'bank', 'cheque', 'other')),
    payment_date TEXT NOT NULL,
    payment_date_epoch_ms INTEGER NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    is_reversed INTEGER NOT NULL DEFAULT 0 CHECK (is_reversed IN (0, 1)),
    idempotency_key TEXT UNIQUE,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_labour_pay_staff ON labour_payments(labour_id, month DESC, payment_date_epoch_ms DESC);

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

CREATE TABLE IF NOT EXISTS audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT,
    details_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_log(created_at DESC);

CREATE TABLE IF NOT EXISTS keyboard_shortcuts (
    action_id TEXT PRIMARY KEY,
    keys TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
