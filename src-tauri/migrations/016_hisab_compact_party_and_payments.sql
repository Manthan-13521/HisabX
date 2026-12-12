CREATE TABLE IF NOT EXISTS historical_party_daily_compact (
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
    PRIMARY KEY(customer_id, summary_date)
) WITHOUT ROWID;
INSERT INTO historical_party_daily_compact (customer_id, customer_name, summary_date, summary_date_epoch_ms, sales_sent_amount_paise, products_received_amount_paise, payments_received_paise, payments_given_paise, adj_receivable_paise, adj_payable_paise, created_at, updated_at)
SELECT customer_id, customer_name, summary_date, summary_date_epoch_ms, sales_sent_amount_paise, products_received_amount_paise, payments_received_paise, payments_given_paise, adj_receivable_paise, adj_payable_paise, created_at, updated_at FROM historical_party_daily_summaries;

CREATE TABLE payment_daily_rollups (
    bucket_epoch_ms INTEGER NOT NULL,
    payment_method TEXT NOT NULL,
    category TEXT NOT NULL,
    transaction_type TEXT NOT NULL,
    row_count INTEGER NOT NULL CHECK(typeof(row_count) = 'integer' AND row_count >= 0),
    receipt_paise INTEGER NOT NULL CHECK(typeof(receipt_paise) = 'integer' AND receipt_paise >= 0),
    disbursement_paise INTEGER NOT NULL CHECK(typeof(disbursement_paise) = 'integer' AND disbursement_paise >= 0),
    PRIMARY KEY(bucket_epoch_ms, payment_method, category, transaction_type)
) WITHOUT ROWID;

-- Buckets end at 18:30 UTC. Callers with boundaries that do not align
-- (including historical IST offsets) use the original transaction scan.
INSERT INTO payment_daily_rollups
SELECT (t.tx_date_epoch_ms - ((t.tx_date_epoch_ms % 86400000 + 106200000) % 86400000)), LOWER(COALESCE(t.payment_method, '')), t.category, t.transaction_type,
       COUNT(*), SUM(CASE WHEN t.category = 'PAYMENT' AND t.transaction_type = 'received' THEN t.amount_paise WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.paid_amount_paise ELSE 0 END), SUM(CASE WHEN t.category = 'PAYMENT' AND t.transaction_type IN ('paid', 'sent') THEN t.amount_paise WHEN t.category = 'SALE' AND t.transaction_type = 'received' THEN t.paid_amount_paise ELSE 0 END)
FROM transactions t
WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND (t.category = 'PAYMENT' OR (t.category = 'SALE' AND t.paid_amount_paise > 0))
GROUP BY 1, 2, 3, 4;

CREATE TRIGGER payment_rollup_insert AFTER INSERT ON transactions
WHEN NEW.is_reversed = 0 AND NEW.doc_kind != 'REVERSAL' AND (NEW.category = 'PAYMENT' OR (NEW.category = 'SALE' AND NEW.paid_amount_paise > 0))
BEGIN
    INSERT INTO payment_daily_rollups
    SELECT (NEW.tx_date_epoch_ms - ((NEW.tx_date_epoch_ms % 86400000 + 106200000) % 86400000)), LOWER(COALESCE(NEW.payment_method, '')), NEW.category, NEW.transaction_type,
           1, CASE WHEN NEW.category = 'PAYMENT' AND NEW.transaction_type = 'received' THEN NEW.amount_paise WHEN NEW.category = 'SALE' AND NEW.transaction_type = 'sent' THEN NEW.paid_amount_paise ELSE 0 END, CASE WHEN NEW.category = 'PAYMENT' AND NEW.transaction_type IN ('paid', 'sent') THEN NEW.amount_paise WHEN NEW.category = 'SALE' AND NEW.transaction_type = 'received' THEN NEW.paid_amount_paise ELSE 0 END
    WHERE 1
    ON CONFLICT(bucket_epoch_ms, payment_method, category, transaction_type) DO UPDATE SET
        row_count = row_count + 1,
        receipt_paise = receipt_paise + excluded.receipt_paise,
        disbursement_paise = disbursement_paise + excluded.disbursement_paise;
END;

CREATE TRIGGER payment_rollup_delete AFTER DELETE ON transactions
WHEN OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL' AND (OLD.category = 'PAYMENT' OR (OLD.category = 'SALE' AND OLD.paid_amount_paise > 0))
BEGIN
    UPDATE payment_daily_rollups SET
        row_count = row_count - 1,
        receipt_paise = receipt_paise - (CASE WHEN OLD.category = 'PAYMENT' AND OLD.transaction_type = 'received' THEN OLD.amount_paise WHEN OLD.category = 'SALE' AND OLD.transaction_type = 'sent' THEN OLD.paid_amount_paise ELSE 0 END),
        disbursement_paise = disbursement_paise - (CASE WHEN OLD.category = 'PAYMENT' AND OLD.transaction_type IN ('paid', 'sent') THEN OLD.amount_paise WHEN OLD.category = 'SALE' AND OLD.transaction_type = 'received' THEN OLD.paid_amount_paise ELSE 0 END)
    WHERE bucket_epoch_ms = (OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000))
      AND payment_method = LOWER(COALESCE(OLD.payment_method, ''))
      AND category = OLD.category AND transaction_type = OLD.transaction_type AND 1;
    SELECT CASE WHEN (1) AND changes() <> 1 THEN RAISE(ABORT, 'Missing payments daily rollup') END;
    DELETE FROM payment_daily_rollups WHERE bucket_epoch_ms = (OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000))
      AND payment_method = LOWER(COALESCE(OLD.payment_method, ''))
      AND category = OLD.category AND transaction_type = OLD.transaction_type AND row_count = 0;
END;

CREATE TRIGGER payment_rollup_update
AFTER UPDATE OF tx_date_epoch_ms, payment_method, category, transaction_type, is_reversed, doc_kind, amount_paise, paid_amount_paise ON transactions
WHEN (OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL' AND (OLD.category = 'PAYMENT' OR (OLD.category = 'SALE' AND OLD.paid_amount_paise > 0)) OR NEW.is_reversed = 0 AND NEW.doc_kind != 'REVERSAL' AND (NEW.category = 'PAYMENT' OR (NEW.category = 'SALE' AND NEW.paid_amount_paise > 0)))
BEGIN
    UPDATE payment_daily_rollups SET
        row_count = row_count - 1,
        receipt_paise = receipt_paise - (CASE WHEN OLD.category = 'PAYMENT' AND OLD.transaction_type = 'received' THEN OLD.amount_paise WHEN OLD.category = 'SALE' AND OLD.transaction_type = 'sent' THEN OLD.paid_amount_paise ELSE 0 END),
        disbursement_paise = disbursement_paise - (CASE WHEN OLD.category = 'PAYMENT' AND OLD.transaction_type IN ('paid', 'sent') THEN OLD.amount_paise WHEN OLD.category = 'SALE' AND OLD.transaction_type = 'received' THEN OLD.paid_amount_paise ELSE 0 END)
    WHERE bucket_epoch_ms = (OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000))
      AND payment_method = LOWER(COALESCE(OLD.payment_method, ''))
      AND category = OLD.category AND transaction_type = OLD.transaction_type AND OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL' AND (OLD.category = 'PAYMENT' OR (OLD.category = 'SALE' AND OLD.paid_amount_paise > 0));
    SELECT CASE WHEN (OLD.is_reversed = 0 AND OLD.doc_kind != 'REVERSAL' AND (OLD.category = 'PAYMENT' OR (OLD.category = 'SALE' AND OLD.paid_amount_paise > 0))) AND changes() <> 1 THEN RAISE(ABORT, 'Missing payments daily rollup') END;
    DELETE FROM payment_daily_rollups WHERE bucket_epoch_ms = (OLD.tx_date_epoch_ms - ((OLD.tx_date_epoch_ms % 86400000 + 106200000) % 86400000))
      AND payment_method = LOWER(COALESCE(OLD.payment_method, ''))
      AND category = OLD.category AND transaction_type = OLD.transaction_type AND row_count = 0;
    INSERT INTO payment_daily_rollups
    SELECT (NEW.tx_date_epoch_ms - ((NEW.tx_date_epoch_ms % 86400000 + 106200000) % 86400000)), LOWER(COALESCE(NEW.payment_method, '')), NEW.category, NEW.transaction_type,
           1, CASE WHEN NEW.category = 'PAYMENT' AND NEW.transaction_type = 'received' THEN NEW.amount_paise WHEN NEW.category = 'SALE' AND NEW.transaction_type = 'sent' THEN NEW.paid_amount_paise ELSE 0 END, CASE WHEN NEW.category = 'PAYMENT' AND NEW.transaction_type IN ('paid', 'sent') THEN NEW.amount_paise WHEN NEW.category = 'SALE' AND NEW.transaction_type = 'received' THEN NEW.paid_amount_paise ELSE 0 END
    WHERE NEW.is_reversed = 0 AND NEW.doc_kind != 'REVERSAL' AND (NEW.category = 'PAYMENT' OR (NEW.category = 'SALE' AND NEW.paid_amount_paise > 0))
    ON CONFLICT(bucket_epoch_ms, payment_method, category, transaction_type) DO UPDATE SET
        row_count = row_count + 1,
        receipt_paise = receipt_paise + excluded.receipt_paise,
        disbursement_paise = disbursement_paise + excluded.disbursement_paise;
END;
