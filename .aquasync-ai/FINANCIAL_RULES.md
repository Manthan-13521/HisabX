# Financial Rules & Exact Accounting Conventions

Preserve all V1 calculations in integer `i64` paise (`₹1 = 100`) and milli-units (`1.000 = 1000`):

1. **Line Amount Formula:**
   `line_paise = (qty_milli * price_paise + 500) / 1000` (checked arithmetic, no float drift).
2. **Sale Total:**
   `total_paise = sum(line_paise) + transportation_cost_paise`
   Constraint: `0 <= paid_amount_paise <= total_paise`. Never assume a sale is automatically paid (`paidAmountPaise: 0` unless explicitly paid inline on invoice/bill).
3. **Customer Balance Invariant (`current_due_paise`):**
   `balance = (product_sent - product_received) - (payment_received - payment_given)`
   - `SALE sent` (Products Sent to Customer): adds `+(total - paid_inline)` to customer receivable.
   - `SALE received` (Incoming Purchase/Return from Party): adds `-(total - paid_inline)` to customer balance.
   - `PAYMENT received` (Payment Received from Customer): adds `-amount` to receivable.
   - `PAYMENT paid` or `sent` (Payment Given to Party): adds `+amount` to balance.
   Positive balance = amount owed **to** the business (Receivable); negative = amount owed **by** the business (Payable/Credit).
4. **Connected Stock & Valuation Rules (V1.2):**
   - Linked sales (`create_sale` with `itemId`) automatically deduct `inventory_items` on save, record COGS using the active policy (`WEIGHTED_AVG` or `FIFO`), and block negative physical stock (`allow_negative_stock = 0`).
   - Purchases (`create_purchase`) add stock, capitalize `inwardFreightPaise` proportionally into unit landed cost, and update `supplier_payable_paise` (never mixed into customer AR).
   - Valid manual stock `reason` values: `OPENING_STOCK`, `PURCHASE`, `SALE`, `CONSUMPTION`, `DAMAGE`, `WASTAGE`, `RETURN`, `ADJUSTMENT`.
   - `gross_profit_paise = items_subtotal_after_discount - total_cogs_paise`; outward freight is pass-through in `amount_paise` and excluded from product gross profit.
   - `sales_return` credits customer AR and restores stock only when `isDamaged == false`. `purchase_return` reduces sellable stock and supplier AP.
   - Linked GST Tax Invoices (`saleTransactionId`) bind 1:1 without duplicating stock deduction or receivable balances; CGST+SGST vs IGST are mutually exclusive.
5. **Labour Wages & Advances:**
   - Attendance snapshots `daily_rate_snapshot_paise` per day so future salary edits do not rewrite past payroll. Half-day rounding uses `(rate + 1) / 2`.
6. **GST Tax Rates:**
   - Stored in integer basis points (`9% = 900`, `18% = 1800`): `tax_paise = (taxable_paise * rate_bps + 5000) / 10000`.
7. **Corrections & Double-Entry GL (V1.3):**
   - Every transaction, order advance, manufacturing batch, physical stock adjustment, labour payment, and operating expense automatically writes balanced Double-Entry GL journal rows (`SUM(debit_paise) == SUM(credit_paise)`).
   - Selling price defaults to `inventory_items.default_sell_price_paise`, shows the latest customer-specific actual price from history without overriding product defaults, and warns on below-cost prices without dealer/bulk price rules.
   - Manufacturing transfers value strictly from consumed materials (`ACC_INVENTORY` -> `ACC_WIP`) and capitalized conversion costs into finished products without creating artificial sales revenue or profit.
   - Confirmed orders reserve `inventory_items.reserved_stock_milli` so unreserved sales cannot oversell committed stock.
   - Never hard-delete committed transactions, expenses, or production batches. Use `compensating_reversal` pointing to `originalTransactionId` (duplicate reversals are blocked and reversed rows are excluded from revenue/profit analytics and GL balances).
