-- Schema v6: Final Unified Data Lifecycle, Journal Consolidation, Payroll Reset,
-- Duplicate Detection, Statutory Retention & Maintenance Scheduler.

ALTER TABLE business_profile ADD COLUMN entity_type TEXT NOT NULL DEFAULT 'PROPRIETORSHIP'
    CHECK(entity_type IN ('PROPRIETORSHIP', 'PARTNERSHIP', 'LLP', 'PRIVATE_LIMITED', 'COMPANY'));

ALTER TABLE labour_staff ADD COLUMN legal_hold INTEGER NOT NULL DEFAULT 0 CHECK(legal_hold IN (0, 1));
ALTER TABLE labour_staff ADD COLUMN legal_hold_reason TEXT NOT NULL DEFAULT '';
ALTER TABLE labour_staff ADD COLUMN opening_net_balance_paise INTEGER NOT NULL DEFAULT 0;

ALTER TABLE attachments ADD COLUMN dhash TEXT NOT NULL DEFAULT '';
CREATE INDEX IF NOT EXISTS idx_attachments_dhash ON attachments(dhash) WHERE dhash != '';

ALTER TABLE audit_log ADD COLUMN log_category TEXT NOT NULL DEFAULT 'OPERATIONAL';
CREATE INDEX IF NOT EXISTS idx_audit_category_date ON audit_log(log_category, created_at DESC);

CREATE TABLE IF NOT EXISTS historical_payroll_daily_summaries (
    id TEXT PRIMARY KEY,
    summary_date TEXT NOT NULL UNIQUE,
    summary_date_epoch_ms INTEGER NOT NULL,
    earned_wages_paise INTEGER NOT NULL DEFAULT 0,
    payments_net_paise INTEGER NOT NULL DEFAULT 0,
    advances_given_paise INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_hist_payroll_epoch ON historical_payroll_daily_summaries(summary_date_epoch_ms);

CREATE TABLE IF NOT EXISTS historical_payment_fingerprints (
    id TEXT PRIMARY KEY,
    fingerprint_hash TEXT NOT NULL,
    tx_date TEXT NOT NULL,
    amount_paise INTEGER NOT NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_hist_pay_fp_hash ON historical_payment_fingerprints(fingerprint_hash);
CREATE INDEX IF NOT EXISTS idx_hist_pay_fp_exp ON historical_payment_fingerprints(expires_at);

CREATE TABLE IF NOT EXISTS maintenance_scheduler_state (
    task_key TEXT PRIMARY KEY,
    last_run_at TEXT NOT NULL,
    next_due_at TEXT NOT NULL,
    last_status TEXT NOT NULL DEFAULT 'OK',
    summary_json TEXT NOT NULL DEFAULT '{}'
);

ALTER TABLE journal_entries ADD COLUMN consolidation_key TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_je_consolidation_key ON journal_entries(consolidation_key)
    WHERE consolidation_key IS NOT NULL;

-- Full FK indexes (SQLite FK enforcement cannot use partial indexes) so bulk deletion is O(N)
CREATE INDEX IF NOT EXISTS idx_tx_reversal_of ON transactions(reversal_of_tx_id);
CREATE INDEX IF NOT EXISTS idx_je_reversal_of ON journal_entries(reversal_of_entry_id);
CREATE INDEX IF NOT EXISTS idx_exp_reversal_of ON expenses(reversal_of_id);
