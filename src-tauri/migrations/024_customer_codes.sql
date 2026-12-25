-- Codes are local to a ledger. Deletion retires the number permanently.
CREATE TABLE IF NOT EXISTS customer_codes (
    code TEXT UNIQUE CHECK (code GLOB '[0-9][0-9][0-9][0-9][0-9]'),
    customer_id TEXT UNIQUE REFERENCES customers(id) ON DELETE SET NULL,
    city TEXT NOT NULL DEFAULT '',
    issue_city TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_customer_code_city ON customer_codes(issue_city);
CREATE TRIGGER IF NOT EXISTS retire_customer_code AFTER UPDATE OF customer_id ON customer_codes
WHEN NEW.customer_id IS NULL
BEGIN
    UPDATE customer_codes SET city='', issue_city='' WHERE rowid=NEW.rowid;
END;
