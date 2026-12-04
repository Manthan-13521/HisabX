-- AquaSync Business Desktop V1 — Covering Performance Indexes (Migration v2)
-- Designed for 3.325M+ rows so analytics, dashboard, cashflow, and inventory stay sub-second.

CREATE INDEX IF NOT EXISTS idx_tx_analytics_cov
    ON transactions(category, transaction_type, tx_date_epoch_ms DESC, amount_paise, paid_amount_paise, tx_date, customer_id);

CREATE INDEX IF NOT EXISTS idx_tx_cashflow_partial
    ON transactions(tx_date_epoch_ms DESC, created_at DESC, id DESC)
    WHERE category = 'PAYMENT' OR (category = 'SALE' AND paid_amount_paise > 0);

CREATE INDEX IF NOT EXISTS idx_tx_methods_cov
    ON transactions(category, transaction_type, tx_date_epoch_ms DESC, payment_method, amount_paise);

CREATE INDEX IF NOT EXISTS idx_inv_tx_cov
    ON inventory_transactions(action, created_at_epoch_ms DESC, quantity_milli);

CREATE INDEX IF NOT EXISTS idx_inv_items_kpi_cov
    ON inventory_items(is_archived, current_stock_milli, minimum_stock_milli);

CREATE INDEX IF NOT EXISTS idx_lab_att_agg
    ON labour_attendance(labour_id, status, att_date);

CREATE INDEX IF NOT EXISTS idx_lab_pay_agg
    ON labour_payments(labour_id, amount_paise);

CREATE INDEX IF NOT EXISTS idx_lab_adv_agg
    ON labour_advances(labour_id, month, amount_paise);
