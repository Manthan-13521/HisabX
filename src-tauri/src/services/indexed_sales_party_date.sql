-- A row outside an individual party's top N cannot enter the global top N.
SELECT t.id, t.tx_date_epoch_ms, t.created_at, t.amount_paise
FROM parties p
CROSS JOIN json_each((
    SELECT json_group_array(id) FROM (
        SELECT s.id FROM transactions s INDEXED BY idx_tx_cust_date
        WHERE s.customer_id = p.customer_id AND s.is_reversed = 0
          AND s.doc_kind != 'REVERSAL' AND s.category = 'SALE'
        ORDER BY s.tx_date_epoch_ms {dir}, s.created_at {dir}, s.id {dir}
        LIMIT ?2
    )
)) AS page
CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = page.value
