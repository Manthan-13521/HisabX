WITH
parties AS MATERIALIZED (
    SELECT p.customer_id, p.sale_count, p.sent_paise, p.received_paise, p.sent_count, p.received_count
    FROM customers c
    CROSS JOIN customer_active_postings p ON p.customer_id = c.id
    WHERE c.name_lower LIKE ?1 AND p.sale_count > 0
),
terms AS MATERIALIZED (
    SELECT d.phrase, d.refs
    FROM register_search_trigram f
    CROSS JOIN register_search_terms d ON d.id = f.rowid
    WHERE f.phrase LIKE ?1
),
other_parties AS MATERIALIZED (
    SELECT customer_id, sale_count FROM customer_active_postings
    WHERE sale_count > 0 AND customer_id NOT IN (SELECT customer_id FROM parties)
),
probe_other_parties AS (
    SELECT COALESCE((SELECT SUM(refs) FROM terms), 0)
         > COALESCE((SELECT SUM(sale_count) FROM other_parties), 0) AS use_ledger
),
text_keys AS (
    SELECT phrase FROM terms WHERE NOT (SELECT use_ledger FROM probe_other_parties)
),
hits(id) AS (
    SELECT t.id FROM text_keys f
    CROSS JOIN transactions t INDEXED BY idx_tx_short_search_notes ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
      AND t.notes <> '' AND LENGTH(t.notes) <= 64
    UNION ALL
    SELECT t.id FROM text_keys f
    CROSS JOIN transactions t INDEXED BY idx_sale_long_notes_search ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE' AND LENGTH(t.notes) > 64
    UNION ALL
    SELECT t.id FROM text_keys f
    CROSS JOIN transactions t INDEXED BY idx_tx_duplicate_reference ON LOWER(t.reference_no) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE' AND t.reference_no <> ''
    UNION ALL
    SELECT t.id FROM text_keys f
    CROSS JOIN transaction_items i INDEXED BY idx_tx_items_name_tx ON LOWER(i.name) = f.phrase
    CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = i.transaction_id
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
),
-- A party match covers its entire active ledger. Sum those parties once, and
-- retain only postings found via text whose party was not already counted.
text_matches AS MATERIALIZED (
    SELECT DISTINCT * FROM (
        SELECT t.id, t.tx_date_epoch_ms, t.created_at, t.amount_paise, t.transaction_type
        FROM hits h
        CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id = h.id
        WHERE t.customer_id NOT IN (SELECT customer_id FROM parties)
        UNION ALL
        SELECT t.id, t.tx_date_epoch_ms, t.created_at, t.amount_paise, t.transaction_type
        FROM (SELECT customer_id FROM other_parties WHERE (SELECT use_ledger FROM probe_other_parties)) p
        CROSS JOIN transactions t INDEXED BY idx_tx_cust_date ON t.customer_id = p.customer_id
        WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
          AND (LOWER(t.notes) LIKE ?1 OR LOWER(t.reference_no) LIKE ?1 OR EXISTS (
              SELECT 1 FROM transaction_items i INDEXED BY idx_tx_items_tx
              WHERE i.transaction_id = t.id AND LOWER(i.name) LIKE ?1
          ))
    )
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
    {party_page}
)
SELECT (
           SELECT json_group_array(id) FROM (
               SELECT id, tx_date_epoch_ms, created_at, amount_paise FROM party_page
               UNION ALL
               SELECT id, tx_date_epoch_ms, created_at, amount_paise FROM text_matches
               ORDER BY {order}
               LIMIT ?2
           )
       ),
       p.n + t.n, p.sent + t.sent, p.received + t.received, p.nsent + t.nsent, p.nreceived + t.nreceived
FROM text_totals t CROSS JOIN party_totals p
