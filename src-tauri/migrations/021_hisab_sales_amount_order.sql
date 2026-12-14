CREATE INDEX idx_tx_active_sale_amount_order
ON transactions(amount_paise DESC, tx_date_epoch_ms DESC, id DESC, customer_id)
WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND category = 'SALE';
