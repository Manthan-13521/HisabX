-- Exact daily active Sales amounts and counts for chronological register pages.
-- These are ledger amounts, including tax and other invoice amounts.
CREATE TABLE sales_register_daily_totals (
    bucket_epoch_ms INTEGER PRIMARY KEY,
    sale_count INTEGER NOT NULL CHECK (sale_count >= 0),
    sent_count INTEGER NOT NULL CHECK (sent_count >= 0),
    received_count INTEGER NOT NULL CHECK (received_count >= 0),
    sent_paise INTEGER NOT NULL CHECK (sent_paise >= 0),
    received_paise INTEGER NOT NULL CHECK (received_paise >= 0)
) STRICT;

CREATE VIEW active_sales_register_posting AS
SELECT t.rowid AS source_row,
       t.tx_date_epoch_ms - ((t.tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AS bucket_epoch_ms,
       t.transaction_type = 'sent' AS sent_count,
       t.transaction_type = 'received' AS received_count,
       CASE WHEN t.transaction_type = 'sent' THEN t.amount_paise ELSE 0 END AS sent_paise,
       CASE WHEN t.transaction_type = 'received' THEN t.amount_paise ELSE 0 END AS received_paise
FROM transactions t
WHERE t.category = 'SALE' AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL';

INSERT INTO sales_register_daily_totals
SELECT bucket_epoch_ms, COUNT(*), SUM(sent_count), SUM(received_count), SUM(sent_paise), SUM(received_paise)
FROM active_sales_register_posting GROUP BY bucket_epoch_ms;

-- Literal spaces and a long literal both provide safe prefilters for LIKE.
CREATE INDEX idx_tx_reference_narrow ON transactions(LOWER(reference_no), id)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'
      AND (INSTR(reference_no, ' ') > 0 OR LENGTH(LOWER(reference_no)) >= 20);

-- Join item IDs to a small active-payment index without loading unrelated sales.
CREATE INDEX idx_tx_active_payment_id ON transactions(id)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'
      AND (category = 'PAYMENT' OR (category = 'SALE' AND paid_amount_paise > 0));

CREATE TRIGGER sales_register_daily_insert AFTER INSERT ON transactions
WHEN NEW.category = 'SALE' AND NEW.is_reversed = 0 AND NEW.doc_kind != 'REVERSAL'
BEGIN
    INSERT INTO sales_register_daily_totals
    SELECT bucket_epoch_ms, 1, sent_count, received_count, sent_paise, received_paise
    FROM active_sales_register_posting WHERE source_row = NEW.rowid
    ON CONFLICT(bucket_epoch_ms) DO UPDATE SET
        sale_count = sale_count + excluded.sale_count,
        sent_count = sent_count + excluded.sent_count,
        received_count = received_count + excluded.received_count,
        sent_paise = sent_paise + excluded.sent_paise,
        received_paise = received_paise + excluded.received_paise;
END;

CREATE TRIGGER sales_register_daily_delete BEFORE DELETE ON transactions
WHEN OLD.category = 'SALE' AND OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL'
BEGIN
    UPDATE sales_register_daily_totals SET
        sale_count = sale_count - 1,
        sent_count = sales_register_daily_totals.sent_count - posting.sent_count,
        received_count = sales_register_daily_totals.received_count - posting.received_count,
        sent_paise = sales_register_daily_totals.sent_paise - posting.sent_paise,
        received_paise = sales_register_daily_totals.received_paise - posting.received_paise
    FROM active_sales_register_posting posting
    WHERE posting.source_row = OLD.rowid
      AND sales_register_daily_totals.bucket_epoch_ms = posting.bucket_epoch_ms;
    SELECT CASE WHEN changes() <> 1 THEN RAISE(ABORT, 'Missing daily Sales register totals') END;
    DELETE FROM sales_register_daily_totals WHERE bucket_epoch_ms = OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AND sale_count = 0;
END;

CREATE TRIGGER sales_register_daily_update_old BEFORE UPDATE OF tx_date_epoch_ms, category, transaction_type, amount_paise, is_reversed, doc_kind ON transactions
WHEN OLD.category = 'SALE' AND OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL'
BEGIN
    UPDATE sales_register_daily_totals SET
        sale_count = sale_count - 1,
        sent_count = sales_register_daily_totals.sent_count - posting.sent_count,
        received_count = sales_register_daily_totals.received_count - posting.received_count,
        sent_paise = sales_register_daily_totals.sent_paise - posting.sent_paise,
        received_paise = sales_register_daily_totals.received_paise - posting.received_paise
    FROM active_sales_register_posting posting
    WHERE posting.source_row = OLD.rowid
      AND sales_register_daily_totals.bucket_epoch_ms = posting.bucket_epoch_ms;
    SELECT CASE WHEN changes() <> 1 THEN RAISE(ABORT, 'Missing daily Sales register totals') END;
    DELETE FROM sales_register_daily_totals WHERE bucket_epoch_ms = OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AND sale_count = 0;
END;

CREATE TRIGGER sales_register_daily_update_new AFTER UPDATE OF tx_date_epoch_ms, category, transaction_type, amount_paise, is_reversed, doc_kind ON transactions
WHEN NEW.category = 'SALE' AND NEW.is_reversed = 0 AND NEW.doc_kind != 'REVERSAL'
BEGIN
    INSERT INTO sales_register_daily_totals
    SELECT bucket_epoch_ms, 1, sent_count, received_count, sent_paise, received_paise
    FROM active_sales_register_posting WHERE source_row = NEW.rowid
    ON CONFLICT(bucket_epoch_ms) DO UPDATE SET
        sale_count = sale_count + excluded.sale_count,
        sent_count = sent_count + excluded.sent_count,
        received_count = received_count + excluded.received_count,
        sent_paise = sent_paise + excluded.sent_paise,
        received_paise = received_paise + excluded.received_paise;
END;
