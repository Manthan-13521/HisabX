SELECT t.id, t.tx_date_epoch_ms, '' AS created_at, t.amount_paise
FROM transactions t INDEXED BY idx_tx_active_sale_amount_order
WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' AND t.category = 'SALE'
  AND t.customer_id IN (SELECT customer_id FROM parties)
ORDER BY {order}
LIMIT (CASE WHEN EXISTS (SELECT 1 FROM parties) THEN ?2 ELSE 0 END)
