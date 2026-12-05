-- Hisab Desktop Migration 005: Smart Data Cleanup, Daily Financial Summaries,
-- Legal Hold / Statutory Protections, Closed Financial Periods, & Cleanup Audit

CREATE TABLE IF NOT EXISTS historical_tx_daily_summaries (
    id TEXT PRIMARY KEY,
    summary_date TEXT NOT NULL,
    summary_date_epoch_ms INTEGER NOT NULL,
    payment_method TEXT NOT NULL DEFAULT '',
    sales_sent_count INTEGER NOT NULL DEFAULT 0,
    sales_sent_amount_paise INTEGER NOT NULL DEFAULT 0,
    sales_sent_subtotal_paise INTEGER NOT NULL DEFAULT 0,
    sales_sent_freight_paise INTEGER NOT NULL DEFAULT 0,
    sales_sent_paid_paise INTEGER NOT NULL DEFAULT 0,
    sales_sent_direct_cost_paise INTEGER NOT NULL DEFAULT 0,
    costed_lines_count INTEGER NOT NULL DEFAULT 0,
    uncosted_lines_count INTEGER NOT NULL DEFAULT 0,
    products_received_count INTEGER NOT NULL DEFAULT 0,
    products_received_amount_paise INTEGER NOT NULL DEFAULT 0,
    products_received_paid_paise INTEGER NOT NULL DEFAULT 0,
    payments_received_paise INTEGER NOT NULL DEFAULT 0,
    payments_given_paise INTEGER NOT NULL DEFAULT 0,
    adj_receivable_paise INTEGER NOT NULL DEFAULT 0,
    adj_payable_paise INTEGER NOT NULL DEFAULT 0,
    cgst_paise INTEGER NOT NULL DEFAULT 0,
    sgst_paise INTEGER NOT NULL DEFAULT 0,
    igst_paise INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(summary_date, payment_method)
);
CREATE INDEX IF NOT EXISTS idx_htx_date_epoch
    ON historical_tx_daily_summaries(summary_date_epoch_ms DESC, summary_date DESC);

CREATE TABLE IF NOT EXISTS historical_expense_daily_summaries (
    id TEXT PRIMARY KEY,
    summary_date TEXT NOT NULL,
    summary_date_epoch_ms INTEGER NOT NULL,
    category TEXT NOT NULL,
    total_amount_paise INTEGER NOT NULL DEFAULT 0,
    paid_amount_paise INTEGER NOT NULL DEFAULT 0,
    expense_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(summary_date, category)
);
CREATE INDEX IF NOT EXISTS idx_hexp_date_epoch
    ON historical_expense_daily_summaries(summary_date_epoch_ms DESC, category);

CREATE TABLE IF NOT EXISTS closed_financial_periods (
    id TEXT PRIMARY KEY,
    period_key TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    start_epoch_ms INTEGER NOT NULL,
    end_exclusive_epoch_ms INTEGER NOT NULL,
    closed_at TEXT NOT NULL,
    cleanup_audit_id TEXT,
    closing_receivables_paise INTEGER NOT NULL DEFAULT 0,
    closing_payables_paise INTEGER NOT NULL DEFAULT 0,
    closing_wages_due_paise INTEGER NOT NULL DEFAULT 0,
    closing_worker_advances_paise INTEGER NOT NULL DEFAULT 0,
    total_sales_paise INTEGER NOT NULL DEFAULT 0,
    total_expenses_paise INTEGER NOT NULL DEFAULT 0,
    notes TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS data_cleanup_audit (
    id TEXT PRIMARY KEY,
    operation TEXT NOT NULL,
    scope_label TEXT NOT NULL,
    target_party_id TEXT,
    cutoff_date TEXT,
    period_key TEXT,
    records_deleted INTEGER NOT NULL DEFAULT 0,
    records_protected INTEGER NOT NULL DEFAULT 0,
    attachments_deleted INTEGER NOT NULL DEFAULT 0,
    summary_amount_paise INTEGER NOT NULL DEFAULT 0,
    opening_balance_before_paise INTEGER,
    opening_balance_after_paise INTEGER,
    cleanup_generation INTEGER NOT NULL DEFAULT 0,
    bytes_before INTEGER NOT NULL DEFAULT 0,
    bytes_after INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'COMMITTED',
    notes TEXT NOT NULL DEFAULT '',
    executed_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cleanup_audit_date ON data_cleanup_audit(executed_at DESC);

CREATE TABLE IF NOT EXISTS data_cleanup_previews (
    preview_id TEXT PRIMARY KEY,
    operation TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    snapshot_hash TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pending_file_deletions (
    id TEXT PRIMARY KEY,
    relative_path TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

ALTER TABLE customers ADD COLUMN legal_hold INTEGER NOT NULL DEFAULT 0 CHECK (legal_hold IN (0, 1));
ALTER TABLE customers ADD COLUMN legal_hold_reason TEXT NOT NULL DEFAULT '';

INSERT OR IGNORE INTO app_metadata (key, value) VALUES ('cleanup_generation', '0');
