-- Compact, transactional projections for date-bounded financial reports.
-- Each bucket is the UTC timestamp of midnight in Asia/Kolkata.
-- Split amounts into integer billions and remainders. Gross totals can exceed
-- signed 64-bit even when every entry and the customer's net balance are valid.
CREATE TABLE journal_daily_totals (
    day_ms INTEGER NOT NULL,
    account_id TEXT NOT NULL,
    debit_billions INTEGER NOT NULL,
    debit_remainder INTEGER NOT NULL,
    credit_billions INTEGER NOT NULL,
    credit_remainder INTEGER NOT NULL,
    PRIMARY KEY (day_ms, account_id)
) STRICT, WITHOUT ROWID;

CREATE VIEW journal_daily_contribution AS
SELECT l.id AS line_id, e.id AS entry_id, l.account_id, l.debit_paise, l.credit_paise,
       e.entry_date_epoch_ms - ((e.entry_date_epoch_ms % 86400000 + 106200000) % 86400000) AS day_ms
FROM journal_lines l JOIN journal_entries e ON e.id = l.entry_id;

INSERT INTO journal_daily_totals
SELECT day_ms, account_id,
       SUM(debit_paise / 1000000000), SUM(debit_paise % 1000000000),
       SUM(credit_paise / 1000000000), SUM(credit_paise % 1000000000)
FROM journal_daily_contribution GROUP BY day_ms, account_id;

CREATE TABLE pnl_daily_totals (
    day_ms INTEGER PRIMARY KEY,
    gross_billions INTEGER NOT NULL,
    gross_remainder INTEGER NOT NULL,
    returns_billions INTEGER NOT NULL,
    returns_remainder INTEGER NOT NULL,
    freight_billions INTEGER NOT NULL,
    freight_remainder INTEGER NOT NULL,
    adjustments_billions INTEGER NOT NULL,
    adjustments_remainder INTEGER NOT NULL,
    cost_billions INTEGER NOT NULL,
    cost_remainder INTEGER NOT NULL,
    costed_count INTEGER NOT NULL,
    uncosted_count INTEGER NOT NULL
) STRICT;

CREATE VIEW pnl_posting_contribution AS
SELECT id AS transaction_id,
       tx_date_epoch_ms - ((tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AS day_ms,
       CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN subtotal_paise ELSE 0 END AS gross_paise,
       CASE WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN'
            THEN subtotal_paise ELSE 0 END AS returns_paise,
       CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN outward_freight_paise
            WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN'
            THEN -outward_freight_paise ELSE 0 END AS freight_paise,
       CASE WHEN doc_kind = 'ADJ_RECEIVABLE' THEN amount_paise
            WHEN doc_kind = 'ADJ_PAYABLE' THEN -amount_paise ELSE 0 END AS adjustments_paise,
       0 AS cost_paise, 0 AS costed_count, 0 AS uncosted_count
FROM transactions
WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND (category = 'SALE' OR doc_kind IN ('ADJ_RECEIVABLE', 'ADJ_PAYABLE'));

CREATE VIEW pnl_item_contribution AS
SELECT i.id AS item_id, t.id AS transaction_id,
       t.tx_date_epoch_ms - ((t.tx_date_epoch_ms % 86400000 + 106200000) % 86400000) AS day_ms,
       0 AS gross_paise, 0 AS returns_paise, 0 AS freight_paise, 0 AS adjustments_paise,
       CASE WHEN t.transaction_type = 'received' THEN -1 ELSE 1 END *
       COALESCE(
           (i.qty_milli / 1000) * i.direct_cost_paise
           + (i.qty_milli % 1000) * (i.direct_cost_paise / 1000)
           + (((i.qty_milli % 1000) * (i.direct_cost_paise % 1000)) + 500) / 1000,
           0
       ) AS cost_paise,
       i.direct_cost_paise IS NOT NULL AS costed_count, i.direct_cost_paise IS NULL AS uncosted_count
FROM transaction_items i JOIN transactions t ON t.id = i.transaction_id
WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
  AND (t.transaction_type = 'sent' OR (t.transaction_type = 'received' AND t.received_kind = 'SALES_RETURN'));

INSERT INTO pnl_daily_totals
SELECT day_ms,
       SUM(gross_paise / 1000000000), SUM(gross_paise % 1000000000),
       SUM(returns_paise / 1000000000), SUM(returns_paise % 1000000000),
       SUM(freight_paise / 1000000000), SUM(freight_paise % 1000000000),
       SUM(adjustments_paise / 1000000000), SUM(adjustments_paise % 1000000000),
       SUM(cost_paise / 1000000000), SUM(cost_paise % 1000000000),
       SUM(costed_count), SUM(uncosted_count)
FROM (
    SELECT day_ms, gross_paise, returns_paise, freight_paise, adjustments_paise, cost_paise, costed_count, uncosted_count
    FROM pnl_posting_contribution
    UNION ALL
    SELECT day_ms, gross_paise, returns_paise, freight_paise, adjustments_paise, cost_paise, costed_count, uncosted_count
    FROM pnl_item_contribution
)
GROUP BY day_ms;
