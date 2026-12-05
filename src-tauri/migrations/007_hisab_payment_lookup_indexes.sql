-- Keep the duplicate payment guard fast as the transaction history grows.
CREATE INDEX IF NOT EXISTS idx_tx_duplicate_party_date_amount
ON transactions(customer_id, tx_date, amount_paise)
WHERE is_reversed = 0 AND doc_kind != 'REVERSAL';

CREATE INDEX IF NOT EXISTS idx_tx_duplicate_reference
ON transactions(LOWER(reference_no))
WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND reference_no != '';

CREATE INDEX IF NOT EXISTS idx_tx_receipt_attachment
ON transactions(receipt_attachment_id) WHERE receipt_attachment_id IS NOT NULL;
