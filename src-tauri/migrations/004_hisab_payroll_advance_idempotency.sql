-- Hisab Desktop Migration 004: Advance Entry Idempotency Key for Duplicate-Click Protection

ALTER TABLE labour_advance_entries ADD COLUMN idempotency_key TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_ladv_idemp
  ON labour_advance_entries(idempotency_key)
  WHERE idempotency_key IS NOT NULL;
