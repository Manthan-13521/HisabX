-- Hisab Desktop Migration 003: Payroll Attendance Register, Wage Rate History,
-- Monthly Retention Summaries, & Payment/Advance Reversal Audit Columns

CREATE TABLE IF NOT EXISTS labour_wage_history (
  id TEXT PRIMARY KEY,
  labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE CASCADE,
  effective_from TEXT NOT NULL,
  wage_type TEXT NOT NULL CHECK(wage_type IN ('DAILY','MONTHLY')),
  daily_rate_paise INTEGER NOT NULL CHECK(daily_rate_paise >= 0),
  notes TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  UNIQUE(labour_id, effective_from)
);
CREATE INDEX IF NOT EXISTS idx_lwh_labour_eff
  ON labour_wage_history(labour_id, effective_from DESC);

CREATE TABLE IF NOT EXISTS labour_monthly_summaries (
  id TEXT PRIMARY KEY,
  labour_id TEXT NOT NULL REFERENCES labour_staff(id) ON DELETE CASCADE,
  year_month TEXT NOT NULL,
  present_days INTEGER NOT NULL DEFAULT 0,
  half_days INTEGER NOT NULL DEFAULT 0,
  absent_days INTEGER NOT NULL DEFAULT 0,
  unmarked_days INTEGER NOT NULL DEFAULT 0,
  earned_wages_paise INTEGER NOT NULL DEFAULT 0,
  overtime_paise INTEGER NOT NULL DEFAULT 0,
  is_finalized INTEGER NOT NULL DEFAULT 0 CHECK(is_finalized IN (0,1)),
  finalized_at TEXT,
  retention_purged_at TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE(labour_id, year_month)
);
CREATE INDEX IF NOT EXISTS idx_lms_month_purged
  ON labour_monthly_summaries(year_month, retention_purged_at);
CREATE INDEX IF NOT EXISTS idx_lms_labour_month
  ON labour_monthly_summaries(labour_id, year_month DESC);

ALTER TABLE labour_attendance ADD COLUMN updated_at TEXT NOT NULL DEFAULT '';
UPDATE labour_attendance SET updated_at = created_at WHERE updated_at = '';
CREATE INDEX IF NOT EXISTS idx_labour_att_labour_date
  ON labour_attendance(labour_id, att_date);

ALTER TABLE labour_payments ADD COLUMN settled_wages_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE labour_payments ADD COLUMN excess_to_advance_paise INTEGER NOT NULL DEFAULT 0;
ALTER TABLE labour_payments ADD COLUMN reversal_of_id TEXT;
ALTER TABLE labour_payments ADD COLUMN reversed_at TEXT;
ALTER TABLE labour_payments ADD COLUMN reversal_reason TEXT NOT NULL DEFAULT '';

ALTER TABLE labour_advance_entries ADD COLUMN reversal_of_id TEXT;
ALTER TABLE labour_advance_entries ADD COLUMN reversed_at TEXT;
ALTER TABLE labour_advance_entries ADD COLUMN reversal_reason TEXT NOT NULL DEFAULT '';
