-- Hisab Schema v14: Lightweight rolling 7-day data-entry activity metadata.
-- Stores ONLY transaction reference, IST entry date key, exact IST timestamp, and monotonic sequence.
-- Never duplicates financial records, line items, or attachments, and never backfills historical timestamps.
CREATE TABLE IF NOT EXISTS entry_activity_log (
    entry_seq      INTEGER PRIMARY KEY AUTOINCREMENT,
    tx_id          TEXT    NOT NULL UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
    entry_date_ist TEXT    NOT NULL,
    entered_at     TEXT    NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_entry_activity_date_seq
    ON entry_activity_log(entry_date_ist, entry_seq DESC, tx_id);
