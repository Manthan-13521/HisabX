-- Schema v15: Targeted performance indexes for multi-million-row pagination/registers
-- and optimistic concurrency revision tracking.
-- Note: `transactions.revision` and `customers.revision` columns are added safely via
-- idempotent `ensure_col` in `db.rs` before executing this index batch.

CREATE INDEX IF NOT EXISTS idx_tx_active_all_sort
    ON transactions(tx_date_epoch_ms DESC, created_at DESC, id DESC)
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL';

CREATE INDEX IF NOT EXISTS idx_tx_active_cat_sort
    ON transactions(
        category,
        tx_date_epoch_ms DESC,
        created_at DESC,
        id DESC,
        transaction_type,
        amount_paise,
        paid_amount_paise
    )
    WHERE is_reversed = 0 AND doc_kind != 'REVERSAL';

CREATE INDEX IF NOT EXISTS idx_tx_active_payments_view
    ON transactions(
        tx_date_epoch_ms DESC,
        created_at DESC,
        id DESC,
        category,
        transaction_type,
        amount_paise,
        paid_amount_paise
    )
    WHERE is_reversed = 0
      AND doc_kind != 'REVERSAL'
      AND (category = 'PAYMENT' OR (category = 'SALE' AND paid_amount_paise > 0));

CREATE INDEX IF NOT EXISTS idx_expenses_active_date
    ON expenses(expense_date_epoch_ms DESC, created_at DESC, id DESC)
    WHERE is_reversed = 0;

CREATE INDEX IF NOT EXISTS idx_invoices_date_id
    ON invoices(invoice_date_epoch_ms DESC, created_at DESC, id DESC);
