-- Schema v11: Separate Statutory Archive for Legally Retained Customer/Supplier Records
-- Allows active customer & supplier ledgers to start fresh ("Carry Forward Balance" and
-- "Delete Records Before Date") across any financial/calendar date while keeping statutorily
-- required GST / Companies Act records and their attachments completely intact outside the active ledger.

CREATE TABLE IF NOT EXISTS statutory_archived_transactions (
    id TEXT PRIMARY KEY,
    customer_id TEXT NOT NULL,
    tx_date TEXT NOT NULL,
    tx_date_epoch_ms INTEGER NOT NULL DEFAULT 0,
    category TEXT NOT NULL,
    transaction_type TEXT NOT NULL,
    doc_kind TEXT NOT NULL,
    amount_paise INTEGER NOT NULL,
    paid_amount_paise INTEGER NOT NULL DEFAULT 0,
    transportation_cost_paise INTEGER NOT NULL DEFAULT 0,
    outward_freight_paise INTEGER NOT NULL DEFAULT 0,
    discount_paise INTEGER NOT NULL DEFAULT 0,
    cgst_paise INTEGER NOT NULL DEFAULT 0,
    sgst_paise INTEGER NOT NULL DEFAULT 0,
    igst_paise INTEGER NOT NULL DEFAULT 0,
    subtotal_paise INTEGER NOT NULL DEFAULT 0,
    payment_method TEXT,
    reference_no TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    receipt_attachment_id TEXT,
    is_reversed INTEGER NOT NULL DEFAULT 0,
    reversal_of_tx_id TEXT,
    total_direct_cost_paise INTEGER NOT NULL DEFAULT 0,
    gross_profit_paise INTEGER NOT NULL DEFAULT 0,
    cost_status TEXT NOT NULL DEFAULT 'NOT_APPLICABLE',
    linked_invoice_id TEXT,
    linked_invoice_number TEXT,
    retention_reason TEXT NOT NULL,
    retention_until_date TEXT,
    cleanup_audit_id TEXT NOT NULL DEFAULT '',
    cleanup_generation INTEGER NOT NULL DEFAULT 0,
    original_created_at TEXT NOT NULL,
    archived_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_stat_arch_tx_cust
    ON statutory_archived_transactions(customer_id, tx_date, id);
CREATE INDEX IF NOT EXISTS idx_stat_arch_tx_att
    ON statutory_archived_transactions(receipt_attachment_id)
    WHERE receipt_attachment_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_stat_arch_tx_until
    ON statutory_archived_transactions(retention_until_date);

CREATE TABLE IF NOT EXISTS statutory_archived_transaction_items (
    id TEXT PRIMARY KEY,
    archived_tx_id TEXT NOT NULL REFERENCES statutory_archived_transactions(id) ON DELETE CASCADE,
    line_order INTEGER NOT NULL DEFAULT 0,
    product_id TEXT,
    name TEXT NOT NULL,
    unit TEXT NOT NULL,
    qty_milli INTEGER NOT NULL,
    price_paise INTEGER NOT NULL,
    discount_paise INTEGER NOT NULL DEFAULT 0,
    tax_bps INTEGER NOT NULL DEFAULT 0,
    hsn_code TEXT NOT NULL DEFAULT '',
    direct_cost_paise INTEGER
);

CREATE INDEX IF NOT EXISTS idx_stat_arch_items_tx
    ON statutory_archived_transaction_items(archived_tx_id, line_order ASC);
