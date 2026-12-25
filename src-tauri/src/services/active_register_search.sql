WITH terms AS MATERIALIZED (
    SELECT phrase FROM register_search_trigram WHERE phrase LIKE ?1
),
hits(id) AS (
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_tx_short_search_notes ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.notes <> '' AND LENGTH(t.notes) <= 64
    UNION ALL
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_sale_long_notes_search ON LOWER(t.notes) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND LENGTH(t.notes) > 64
    UNION ALL
    SELECT i.transaction_id FROM terms f
    CROSS JOIN transaction_items i INDEXED BY idx_tx_items_name_tx ON LOWER(i.name) = f.phrase
    UNION ALL
    SELECT t.id FROM terms f
    CROSS JOIN transactions t INDEXED BY idx_tx_duplicate_reference ON LOWER(t.reference_no) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.reference_no <> ''
),
parties AS MATERIALIZED (
    SELECT id FROM customers WHERE name_lower LIKE ?1
),
matches(id) AS MATERIALIZED (
    SELECT DISTINCT id FROM hits LIMIT 150001
),
postings AS MATERIALIZED (
    SELECT t.id,t.tx_date_epoch_ms,t.created_at,t.category,
           t.transaction_type,t.amount_paise,t.paid_amount_paise
    FROM parties p CROSS JOIN transactions t INDEXED BY idx_payment_party_page ON t.customer_id=p.id
    WHERE t.is_reversed=0 AND t.doc_kind<>'REVERSAL'
      AND (t.category='PAYMENT' OR (t.category='SALE' AND t.paid_amount_paise>0))
      AND (?3 IS NULL OR LOWER(COALESCE(t.payment_method,''))=?3)
    UNION ALL
    SELECT t.id,t.tx_date_epoch_ms,t.created_at,t.category,
           t.transaction_type,t.amount_paise,t.paid_amount_paise
    FROM matches m CROSS JOIN transactions t INDEXED BY idx_tx_active_payment_id ON t.id=m.id
    WHERE t.is_reversed=0 AND t.doc_kind<>'REVERSAL'
      AND (t.category='PAYMENT' OR (t.category='SALE' AND t.paid_amount_paise>0))
      AND (?3 IS NULL OR LOWER(COALESCE(t.payment_method,''))=?3)
      AND NOT EXISTS (SELECT 1 FROM parties p WHERE p.id=t.customer_id)
    LIMIT 150001
),
bounded AS MATERIALIZED (
    SELECT 1 WHERE (SELECT COUNT(*) FROM matches)<=150000
               AND (SELECT COUNT(*) FROM postings)<=150000 LIMIT 1
)
