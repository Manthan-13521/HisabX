-- The customer is the only active ledger being changed. Historical daily rows
-- are shared across customers, so include the full daily bucket on both sides.
-- Group by day to preserve every report range, including fiscal-year boundaries.
WITH party AS MATERIALIZED (
    SELECT id, date(tx_date_epoch_ms / 1000.0, 'unixepoch', '+330 minutes') AS day,
           category, transaction_type, doc_kind, received_kind,
           amount_paise, paid_amount_paise, subtotal_paise, outward_freight_paise,
           cgst_paise, sgst_paise, igst_paise
    FROM transactions INDEXED BY idx_tx_cust_date
    WHERE customer_id = ?1 AND is_reversed = 0 AND doc_kind != 'REVERSAL'
      AND category != 'OPENING'
),
lines AS (
    SELECT p.day, SUM(
        CASE WHEN p.transaction_type = 'received' THEN -1 ELSE 1 END *
        COALESCE((ti.qty_milli * ti.direct_cost_paise + 500) / 1000, 0)
    ) AS direct_cost,
    SUM(ti.direct_cost_paise IS NOT NULL) AS costed,
    SUM(ti.direct_cost_paise IS NULL) AS uncosted
    FROM party p
    CROSS JOIN transaction_items ti INDEXED BY idx_tx_items_tx ON ti.transaction_id = p.id
    WHERE p.category = 'SALE'
      AND (p.transaction_type = 'sent'
           OR (p.transaction_type = 'received' AND p.received_kind = 'SALES_RETURN'))
    GROUP BY p.day
),
active AS (
    SELECT day,
        SUM(category = 'SALE' AND transaction_type = 'sent') AS sent_count,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN amount_paise ELSE 0 END) AS sent_amount,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN subtotal_paise ELSE 0 END) AS sent_subtotal,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN outward_freight_paise ELSE 0 END) AS sent_freight,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise ELSE 0 END) AS sent_paid,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN subtotal_paise ELSE 0 END) AS return_subtotal,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN outward_freight_paise ELSE 0 END) AS return_freight,
        SUM(category = 'SALE' AND transaction_type = 'received') AS received_count,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' THEN amount_paise ELSE 0 END) AS received_amount,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' THEN paid_amount_paise ELSE 0 END) AS received_paid,
        SUM(CASE WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise ELSE 0 END) AS payments_received,
        SUM(CASE WHEN category = 'PAYMENT' AND transaction_type IN ('paid', 'sent') THEN amount_paise ELSE 0 END) AS payments_given,
        SUM(CASE WHEN doc_kind = 'ADJ_RECEIVABLE' THEN amount_paise ELSE 0 END) AS adj_receivable,
        SUM(CASE WHEN doc_kind = 'ADJ_PAYABLE' THEN amount_paise ELSE 0 END) AS adj_payable,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN cgst_paise WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN -cgst_paise ELSE 0 END) AS cgst,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN sgst_paise WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN -sgst_paise ELSE 0 END) AS sgst,
        SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN igst_paise WHEN category = 'SALE' AND transaction_type = 'received' AND received_kind = 'SALES_RETURN' THEN -igst_paise ELSE 0 END) AS igst
    FROM party
    GROUP BY day
),
combined AS (
    SELECT active.*, COALESCE(lines.direct_cost, 0) AS direct_cost,
           COALESCE(lines.costed, 0) AS costed, COALESCE(lines.uncosted, 0) AS uncosted
    FROM active LEFT JOIN lines USING (day)
    UNION ALL
    SELECT date(summary_date_epoch_ms / 1000.0, 'unixepoch', '+330 minutes'),
           sales_sent_count, sales_sent_amount_paise, sales_sent_subtotal_paise,
           sales_sent_freight_paise, sales_sent_paid_paise,
           sales_returns_subtotal_paise, sales_returns_freight_paise,
           products_received_count, products_received_amount_paise, products_received_paid_paise,
           payments_received_paise, payments_given_paise, adj_receivable_paise, adj_payable_paise,
           cgst_paise, sgst_paise, igst_paise,
           sales_sent_direct_cost_paise - sales_returns_direct_cost_paise,
           costed_lines_count + sales_returns_costed_count,
           uncosted_lines_count + sales_returns_uncosted_count
    FROM historical_tx_daily_summaries
)
SELECT day, SUM(sent_count), SUM(sent_amount), SUM(sent_subtotal), SUM(sent_freight),
       SUM(sent_paid), SUM(return_subtotal), SUM(return_freight), SUM(received_count),
       SUM(received_amount), SUM(received_paid), SUM(payments_received), SUM(payments_given),
       SUM(adj_receivable), SUM(adj_payable), SUM(cgst), SUM(sgst), SUM(igst),
       SUM(direct_cost), SUM(costed), SUM(uncosted)
FROM combined
GROUP BY day
ORDER BY day;
