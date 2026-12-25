-- A one-line invoice allocates its full subtotal to that line unless its
-- line net is zero. Never approximate multi-line invoice rounding in SQL.
CREATE VIEW product_analysis_source AS
SELECT t.id AS tx, i.name AS product,
       CASE WHEN t.transaction_type='received' THEN -1 ELSE 1 END *
       CASE WHEN ((i.qty_milli*i.price_paise+500)/1000) > i.discount_paise
            THEN t.subtotal_paise ELSE 0 END AS revenue,
       CASE WHEN t.transaction_type='received' THEN -i.qty_milli ELSE i.qty_milli END AS units,
       EXISTS(SELECT 1 FROM transaction_items x WHERE x.transaction_id=t.id AND x.id<>i.id) AS multiple
FROM transactions t
JOIN transaction_items i ON i.id=(
    SELECT x.id FROM transaction_items x WHERE x.transaction_id=t.id ORDER BY x.line_order,x.id LIMIT 1
)
WHERE t.category='SALE' AND t.is_reversed=0 AND t.doc_kind<>'REVERSAL'
  AND (t.transaction_type='sent' OR (t.transaction_type='received' AND t.received_kind='SALES_RETURN'));

CREATE TABLE product_analysis_multi(tx TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
CREATE TABLE product_analysis_single(
    product TEXT PRIMARY KEY,
    n INTEGER NOT NULL CHECK(n>=0),
    rev_hi INTEGER NOT NULL, rev_lo INTEGER NOT NULL,
    qty_hi INTEGER NOT NULL, qty_lo INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

INSERT INTO product_analysis_multi SELECT tx FROM product_analysis_source WHERE multiple;
INSERT INTO product_analysis_single
SELECT product, COUNT(*), SUM(revenue/1000000000), SUM(revenue%1000000000),
       SUM(units/1000000000), SUM(units%1000000000)
FROM product_analysis_source WHERE NOT multiple GROUP BY product;

-- Resolve a matched party's active payments without fetching every sale.
CREATE INDEX idx_payment_party_page ON transactions(
    customer_id,id,tx_date_epoch_ms,created_at,category,transaction_type,
    amount_paise,paid_amount_paise,payment_method
) WHERE is_reversed=0 AND doc_kind<>'REVERSAL'
    AND (category='PAYMENT' OR (category='SALE' AND paid_amount_paise>0));
