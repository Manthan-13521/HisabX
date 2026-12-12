-- Drive exact product filters from matching items, including legacy items without a catalog ID.
CREATE INDEX idx_tx_items_name_tx ON transaction_items(LOWER(name), transaction_id);

-- Keep arbitrary-length notes out of the text index. The long-note index is
-- only a list of transaction IDs, and search still reads each complete note.
CREATE INDEX idx_tx_short_search_notes ON transactions(LOWER(notes), id)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND notes <> '' AND LENGTH(notes) <= 64;
CREATE INDEX idx_tx_long_search_notes ON transactions(id)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND LENGTH(notes) > 64;
CREATE INDEX idx_tx_active_sale_search_total ON transactions(id, transaction_type, amount_paise)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND category = 'SALE';

-- Date bounds use midnight in Asia/Kolkata. Count all physical transaction rows for System Health.
CREATE VIEW dashboard_posting_values AS
SELECT rowid AS source_row,
       tx_date_epoch_ms - ((tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AS bucket_epoch_ms,
       CASE WHEN is_reversed = 0 AND doc_kind != 'REVERSAL' AND category = 'SALE' THEN
           CASE WHEN transaction_type = 'sent' THEN subtotal_paise
                WHEN transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN -subtotal_paise ELSE 0 END
           ELSE 0 END AS sales_sent_paise,
       CASE WHEN is_reversed = 0 AND doc_kind != 'REVERSAL' AND category = 'SALE' AND transaction_type = 'received'
           THEN amount_paise ELSE 0 END AS products_received_paise,
       CASE WHEN is_reversed = 0 AND doc_kind != 'REVERSAL' THEN
           CASE WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise
                WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise ELSE 0 END
           ELSE 0 END AS payments_received_paise,
       CASE WHEN is_reversed = 0 AND doc_kind != 'REVERSAL' THEN
           CASE WHEN category = 'PAYMENT' AND transaction_type IN ('paid', 'sent') THEN amount_paise
                WHEN category = 'SALE' AND transaction_type = 'received' THEN paid_amount_paise ELSE 0 END
           ELSE 0 END AS payments_given_paise
FROM transactions;

CREATE TABLE dashboard_daily_totals (
    bucket_epoch_ms INTEGER PRIMARY KEY,
    transaction_count INTEGER NOT NULL CHECK (transaction_count >= 0),
    sales_sent_paise INTEGER NOT NULL,
    products_received_paise INTEGER NOT NULL,
    payments_received_paise INTEGER NOT NULL,
    payments_given_paise INTEGER NOT NULL
) STRICT;

INSERT INTO dashboard_daily_totals
SELECT bucket_epoch_ms, COUNT(*), SUM(sales_sent_paise), SUM(products_received_paise),
       SUM(payments_received_paise), SUM(payments_given_paise)
FROM dashboard_posting_values GROUP BY bucket_epoch_ms;

-- Subtract the persisted values before an update or delete. Add the new values in the same statement.

CREATE TRIGGER dashboard_daily_insert AFTER INSERT ON transactions
BEGIN
    INSERT INTO dashboard_daily_totals
    SELECT bucket_epoch_ms, 1, sales_sent_paise, products_received_paise, payments_received_paise, payments_given_paise
    FROM dashboard_posting_values WHERE source_row = NEW.rowid
    ON CONFLICT(bucket_epoch_ms) DO UPDATE SET
        transaction_count = transaction_count + 1,
        sales_sent_paise = sales_sent_paise + excluded.sales_sent_paise,
        products_received_paise = products_received_paise + excluded.products_received_paise,
        payments_received_paise = payments_received_paise + excluded.payments_received_paise,
        payments_given_paise = payments_given_paise + excluded.payments_given_paise;
END;

CREATE TRIGGER dashboard_daily_delete BEFORE DELETE ON transactions
BEGIN
    UPDATE dashboard_daily_totals SET
        transaction_count = dashboard_daily_totals.transaction_count - 1,
        sales_sent_paise = dashboard_daily_totals.sales_sent_paise - old_values.sales_sent_paise,
        products_received_paise = dashboard_daily_totals.products_received_paise - old_values.products_received_paise,
        payments_received_paise = dashboard_daily_totals.payments_received_paise - old_values.payments_received_paise,
        payments_given_paise = dashboard_daily_totals.payments_given_paise - old_values.payments_given_paise
    FROM dashboard_posting_values AS old_values
    WHERE old_values.source_row = OLD.rowid AND dashboard_daily_totals.bucket_epoch_ms = old_values.bucket_epoch_ms;
    SELECT CASE WHEN changes() <> 1 THEN RAISE(ABORT, 'Missing dashboard daily totals') END;
    DELETE FROM dashboard_daily_totals
    WHERE bucket_epoch_ms = OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000)
      AND transaction_count = 0;
END;

CREATE TRIGGER dashboard_daily_update_old BEFORE UPDATE OF tx_date_epoch_ms, is_reversed, doc_kind, category, transaction_type, received_kind, subtotal_paise, amount_paise, paid_amount_paise ON transactions
BEGIN
    UPDATE dashboard_daily_totals SET
        transaction_count = dashboard_daily_totals.transaction_count - 1,
        sales_sent_paise = dashboard_daily_totals.sales_sent_paise - old_values.sales_sent_paise,
        products_received_paise = dashboard_daily_totals.products_received_paise - old_values.products_received_paise,
        payments_received_paise = dashboard_daily_totals.payments_received_paise - old_values.payments_received_paise,
        payments_given_paise = dashboard_daily_totals.payments_given_paise - old_values.payments_given_paise
    FROM dashboard_posting_values AS old_values
    WHERE old_values.source_row = OLD.rowid AND dashboard_daily_totals.bucket_epoch_ms = old_values.bucket_epoch_ms;
    SELECT CASE WHEN changes() <> 1 THEN RAISE(ABORT, 'Missing dashboard daily totals') END;
    DELETE FROM dashboard_daily_totals
    WHERE bucket_epoch_ms = OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000)
      AND transaction_count = 0;
END;

CREATE TRIGGER dashboard_daily_update_new AFTER UPDATE OF tx_date_epoch_ms, is_reversed, doc_kind, category, transaction_type, received_kind, subtotal_paise, amount_paise, paid_amount_paise ON transactions
BEGIN
    INSERT INTO dashboard_daily_totals
    SELECT bucket_epoch_ms, 1, sales_sent_paise, products_received_paise, payments_received_paise, payments_given_paise
    FROM dashboard_posting_values WHERE source_row = NEW.rowid
    ON CONFLICT(bucket_epoch_ms) DO UPDATE SET
        transaction_count = transaction_count + 1,
        sales_sent_paise = sales_sent_paise + excluded.sales_sent_paise,
        products_received_paise = products_received_paise + excluded.products_received_paise,
        payments_received_paise = payments_received_paise + excluded.payments_received_paise,
        payments_given_paise = payments_given_paise + excluded.payments_given_paise;
END;
