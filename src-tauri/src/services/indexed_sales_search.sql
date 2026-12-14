WITH
parties AS MATERIALIZED (
    SELECT p.customer_id, p.sale_count, p.sent_paise, p.received_paise, p.sent_count, p.received_count
    FROM customers c
    CROSS JOIN customer_active_postings p ON p.customer_id = c.id
    WHERE c.name_lower LIKE ?1 AND p.sale_count > 0
),
terms AS MATERIALIZED (
    SELECT phrase FROM register_search_trigram WHERE phrase LIKE ?1
),
hits(id) AS (
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_tx_short_search_notes ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
      AND t.notes <> '' AND LENGTH(t.notes) <= 64
    UNION ALL
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_sale_long_notes_search ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE' AND LENGTH(t.notes) > 64
    UNION ALL
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_tx_duplicate_reference ON LOWER(t.reference_no) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE' AND t.reference_no <> ''
    UNION ALL
    SELECT t.id FROM terms f
    CROSS JOIN transaction_items i INDEXED BY idx_tx_items_name_tx ON LOWER(i.name) = f.phrase
    CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = i.transaction_id
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
),
-- A party match covers its entire active ledger. Sum those parties once, and
-- retain only postings found via text whose party was not already counted.
text_matches AS MATERIALIZED (
    SELECT DISTINCT t.id, t.tx_date_epoch_ms, t.created_at, t.amount_paise, t.transaction_type
    FROM hits h
    CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = h.id
    WHERE t.customer_id NOT IN (SELECT customer_id FROM parties)
    LIMIT 150001
),
text_totals AS (
    SELECT COUNT(*) n,
           COALESCE(SUM(amount_paise) FILTER (WHERE transaction_type = 'sent'), 0) sent,
           COALESCE(SUM(amount_paise) FILTER (WHERE transaction_type = 'received'), 0) received,
           COUNT(*) FILTER (WHERE transaction_type = 'sent') nsent,
           COUNT(*) FILTER (WHERE transaction_type = 'received') nreceived
    FROM text_matches
    HAVING COUNT(*) <= 150000
),
party_totals AS (
    SELECT COALESCE(SUM(sale_count), 0) n, COALESCE(SUM(sent_paise), 0) sent,
           COALESCE(SUM(received_paise), 0) received,
           COALESCE(SUM(sent_count), 0) nsent, COALESCE(SUM(received_count), 0) nreceived
    FROM parties
),
party_page AS (
    -- A row outside an individual party's top N cannot enter the global top N.
    SELECT t.id, t.tx_date_epoch_ms, t.created_at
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
)
SELECT (
           SELECT json_group_array(id) FROM (
               SELECT id, tx_date_epoch_ms, created_at FROM party_page
               UNION ALL
               SELECT id, tx_date_epoch_ms, created_at FROM text_matches
               ORDER BY tx_date_epoch_ms {dir}, created_at {dir}, id {dir}
               LIMIT ?2
           )
       ),
       p.n + t.n, p.sent + t.sent, p.received + t.received, p.nsent + t.nsent, p.nreceived + t.nreceived
FROM text_totals t CROSS JOIN party_totals p
