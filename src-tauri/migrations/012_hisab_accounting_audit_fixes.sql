-- Hisab Desktop Migration 012: Product Received Classification (Purchase vs Sales Return vs Other)
-- and Statutory Archive / Historical Summary Parity
-- (New columns added idempotently via db::run_migrations ensure_col guard.)

CREATE INDEX IF NOT EXISTS idx_tx_received_kind
    ON transactions(category, transaction_type, received_kind, is_reversed, tx_date_epoch_ms);
