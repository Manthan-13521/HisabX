WITH RECURSIVE
-- Jump between distinct indexed values when many postings share the same text.
-- For free-form values, fall back to scanning the covering index.
note_keys(value, ordinal) AS (
    SELECT (
        SELECT MIN(LOWER(notes)) FROM transactions INDEXED BY idx_tx_short_search_notes
        WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND notes <> '' AND LENGTH(notes) <= 64
    ), 1
    UNION ALL
    SELECT (
        SELECT MIN(LOWER(notes)) FROM transactions INDEXED BY idx_tx_short_search_notes
        WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND notes <> '' AND LENGTH(notes) <= 64
          AND LOWER(notes) > note_keys.value
    ), ordinal + 1
    FROM note_keys WHERE ordinal <= 128 AND value IS NOT NULL
),
item_keys(value, ordinal) AS (
    SELECT (SELECT MIN(LOWER(name)) FROM transaction_items INDEXED BY idx_tx_items_name_tx), 1
    UNION ALL
    SELECT (
        SELECT MIN(LOWER(name)) FROM transaction_items INDEXED BY idx_tx_items_name_tx
        WHERE LOWER(name) > item_keys.value
    ), ordinal + 1
    FROM item_keys WHERE ordinal <= 128 AND value IS NOT NULL
),
hits(id) AS (
    SELECT t.id
    FROM note_keys k CROSS JOIN transactions t INDEXED BY idx_tx_short_search_notes
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.notes <> '' AND LENGTH(t.notes) <= 64
      AND LOWER(t.notes) = k.value AND k.value LIKE ?1
      AND NOT EXISTS (SELECT 1 FROM note_keys WHERE ordinal = 129 AND value IS NOT NULL)
    UNION ALL
    SELECT t.id
    FROM (SELECT 1 WHERE EXISTS (SELECT 1 FROM note_keys WHERE ordinal = 129 AND value IS NOT NULL) LIMIT 1) scan
    CROSS JOIN transactions t INDEXED BY idx_tx_short_search_notes
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.notes <> '' AND LENGTH(t.notes) <= 64
      AND LOWER(t.notes) LIKE ?1
    UNION ALL
    SELECT id FROM transactions INDEXED BY idx_tx_long_search_notes
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND LENGTH(notes) > 64 AND LOWER(notes) LIKE ?1
    UNION ALL
    SELECT i.transaction_id
    FROM item_keys k CROSS JOIN transaction_items i INDEXED BY idx_tx_items_name_tx
    WHERE LOWER(i.name) = k.value AND k.value LIKE ?1
      AND NOT EXISTS (SELECT 1 FROM item_keys WHERE ordinal = 129 AND value IS NOT NULL)
    UNION ALL
    SELECT i.transaction_id
    FROM (SELECT 1 WHERE EXISTS (SELECT 1 FROM item_keys WHERE ordinal = 129 AND value IS NOT NULL) LIMIT 1) scan
    CROSS JOIN transaction_items i INDEXED BY idx_tx_items_name_tx
    WHERE LOWER(i.name) LIKE ?1
    UNION ALL
    SELECT t.id
    FROM (SELECT 1 WHERE ?3 = 1 LIMIT 1) multiword
    CROSS JOIN transactions t INDEXED BY idx_tx_reference_narrow
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND (INSTR(t.reference_no, ' ') > 0 OR LENGTH(LOWER(t.reference_no)) >= 20)
      AND LOWER(t.reference_no) LIKE ?1
    UNION ALL
    SELECT t.id
    FROM (SELECT phrase FROM register_search_trigram
          WHERE ?3 = 0 AND phrase LIKE ?1) f
    CROSS JOIN transactions t INDEXED BY idx_tx_duplicate_reference
        ON LOWER(t.reference_no) = f.phrase
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.reference_no != ''
      AND LOWER(t.reference_no) LIKE ?1
    UNION ALL
    -- A short literal or wildcard-only pattern cannot use trigram matching.
    SELECT t.id
    FROM (SELECT 1 WHERE ?3 = 2 LIMIT 1) short_pattern
    CROSS JOIN transactions t INDEXED BY idx_tx_duplicate_reference
    WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.reference_no != ''
      AND LOWER(t.reference_no) LIKE ?1
    UNION ALL
    SELECT t.id FROM customers c
    CROSS JOIN transactions t INDEXED BY idx_tx_cust_date ON t.customer_id = c.id
    WHERE c.name_lower LIKE ?1
),
-- Stop collecting IDs for very large matches. The normal register query handles
-- those searches without retaining all the IDs in memory.
matches(id) AS MATERIALIZED (
    SELECT DISTINCT id FROM hits LIMIT 150001
),
bounded AS MATERIALIZED (
    SELECT 1 WHERE (SELECT COUNT(*) FROM matches) <= 150000 LIMIT 1
)
