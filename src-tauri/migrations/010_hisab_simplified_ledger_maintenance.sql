-- Hisab Desktop Migration 010: Simplified Customer/Supplier Ledger Counters,
-- Permanent Party-Wise Historical Summaries, Resumable Auto-Maintenance State,
-- and Per-Provider Sanitized Backup Pending Tracking.

CREATE TABLE IF NOT EXISTS historical_party_daily_summaries (
    id TEXT PRIMARY KEY,
    customer_id TEXT NOT NULL,
    customer_name TEXT NOT NULL DEFAULT '',
    summary_date TEXT NOT NULL,
    summary_date_epoch_ms INTEGER NOT NULL,
    sales_sent_amount_paise INTEGER NOT NULL DEFAULT 0,
    products_received_amount_paise INTEGER NOT NULL DEFAULT 0,
    payments_received_paise INTEGER NOT NULL DEFAULT 0,
    payments_given_paise INTEGER NOT NULL DEFAULT 0,
    adj_receivable_paise INTEGER NOT NULL DEFAULT 0,
    adj_payable_paise INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(customer_id, summary_date)
);
CREATE INDEX IF NOT EXISTS idx_hparty_cust_date
    ON historical_party_daily_summaries(customer_id, summary_date_epoch_ms DESC);

CREATE TABLE IF NOT EXISTS maintenance_job_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    phase TEXT NOT NULL DEFAULT 'IDLE',
    status_label TEXT NOT NULL DEFAULT 'Maintenance completed',
    target_cleanup_generation INTEGER NOT NULL DEFAULT 0,
    pending_attachments INTEGER NOT NULL DEFAULT 0 CHECK (pending_attachments IN (0, 1)),
    pending_optimize INTEGER NOT NULL DEFAULT 0 CHECK (pending_optimize IN (0, 1)),
    pending_local_backup INTEGER NOT NULL DEFAULT 0 CHECK (pending_local_backup IN (0, 1)),
    pending_cloud_backup INTEGER NOT NULL DEFAULT 0 CHECK (pending_cloud_backup IN (0, 1)),
    cloud_cleanup_pending INTEGER NOT NULL DEFAULT 0 CHECK (cloud_cleanup_pending IN (0, 1)),
    last_error TEXT,
    started_at TEXT,
    updated_at TEXT NOT NULL,
    completed_at TEXT
);
