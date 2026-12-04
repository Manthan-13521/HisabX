-- AquaSync Business Desktop V1 — Covering Indexes for Product & Range Analytics (Migration v3)

CREATE INDEX IF NOT EXISTS idx_tx_items_cov
    ON transaction_items(transaction_id, name, qty_milli, price_paise);

CREATE INDEX IF NOT EXISTS idx_tx_sale_sent_id_cov
    ON transactions(category, transaction_type, tx_date_epoch_ms DESC, id);

CREATE INDEX IF NOT EXISTS idx_lab_pay_date_cov
    ON labour_payments(paid_at, amount_paise);
