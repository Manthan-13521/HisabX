# AquaSync V1.2 — Complete Business Logic Research & Architecture Audit

**Repository:** `/Users/manthanjaiswal/AquaSync-Desktop` (`v1.1-ai-automation`, baseline commit `9d0fd59`, schema `v4`)  
**Business Profile:** Single fan manufacturing & trading business primarily selling to dealers  
**Status:** Research & Architecture Plan Only — **Zero implementation changes made; awaiting explicit owner sign-off**

---

## 1. Existing Business Logic Audit (Code-Verified Trace)

Every data flow below was traced directly across the React UI (`src/`), typed IPC wrappers ([src/lib/ipc.ts](file:///Users/manthanjaiswal/AquaSync-Desktop/src/lib/ipc.ts)), Rust backend services (`src-tauri/src/`), companion CLI ([aquasync_agent.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/bin/aquasync_agent.rs)), and SQLite migrations (`src-tauri/migrations/001–004`).

### 1.1 Units & Rounding Precision
- **Currency:** Integer `i64` paise (`1 INR = 100 paise`).
- **Quantities:** Integer `i64` milli-units (`1.000 = 1000`).
- **Tax Rates:** Integer basis points (`1% = 100 bps`).
- **Rounding Helpers (`calc_line_amount_paise`, `calc_tax_paise`):** Defined symmetrically in [src/lib/ipc.ts](file:///Users/manthanjaiswal/AquaSync-Desktop/src/lib/ipc.ts#L850-L859) and [src-tauri/src/services/mod.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/mod.rs#L261-L283) using half-up integer math:
  - `line_paise = (qty_milli * price_paise + 500) / 1000`
  - `tax_paise = (subtotal_paise * rate_bps + 5000) / 10_000`
- **UI Parsing Edge Case:** [src/lib/ipc.ts](file:///Users/manthanjaiswal/AquaSync-Desktop/src/lib/ipc.ts#L825-L840) converts strings using `parseFloat(val) * 100` (`rupeesToPaise`) and `* 1000` (`parseQtyMilli`). Binary floating-point representation can misround edge inputs (e.g., `1.005 * 100 = 100.49999999999999 -> 100`). Same `parseFloat * 100` pattern appears for GST bps in [InvoicePage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/InvoicePage.tsx#L85-L87) and [SettingsPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/SettingsPage.tsx#L124-L126).

### 1.2 Products Sent, Products Received, Sales & Purchase-Like Transactions
- **UI Entry Points:**
  - [SalesPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/SalesPage.tsx#L52-L70) (`#L382-L390`) & [CustomerDetailPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/CustomerDetailPage.tsx#L62) (`#L485-L493`) expose `saleType` as `"sent"` (*Product Sent (Sale)*) or `"received"` (*Product Received (Purchase)* in `SalesPage` / *Product Received (Purchase/Return)* in `CustomerDetailPage`).
  - Line items are entered as **free-text strings** (`<input placeholder="Product">`) mapped to `TransactionItemDto { name, qtyMilli, pricePaise }` ([ipc.ts](file:///Users/manthanjaiswal/AquaSync-Desktop/src/lib/ipc.ts#L128-L132)). `transaction_items` ([001_initial.sql](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/migrations/001_initial.sql#L115-L124)) stores `(transaction_id, line_order, name, qty_milli, price_paise)` with **zero foreign key to `inventory_items`**.
- **Backend Execution (`create_sale_in_tx` in [ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L76-L237)):**
  - Computes `total_paise = SUM(line_paise) + transportation_cost_paise` ([L126-L128](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L126-L128)).
  - Enforces `0 <= paid_amount_paise <= total_paise` and `idempotency_key` (`8..=128` chars).
  - Inserts into `transactions` with `category = 'SALE'`, `transaction_type = sale_type`, `payment_method = NULL` ([L174-L192](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L174-L192)).
  - Updates `customers` cached counters (`delta = total_paise - paid_amount_paise`, [L202-L217](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L202-L217)):
    - `sale_type == "sent"`: `total_purchase_paise += total_paise`, `total_paid_paise += paid_amount_paise`, `current_due_paise += delta`.
    - `sale_type == "received"`: `total_purchase_paise += 0`, **`total_paid_paise += 0`**, `current_due_paise -= delta`.
  - **Inventory side effect:** **None.** Neither `inventory_items` nor `inventory_transactions` is read or modified.

### 1.3 Payments Received, Payments Given & Customer Balance / Clearing
- **UI Entry Points:** [PaymentsPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/PaymentsPage.tsx#L293-L383) and [CustomerDetailPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/CustomerDetailPage.tsx#L589-L633) allow recording `"received"` (*Payment Received*) or `"paid"` (*Payment Given*) via `"cash"` or `"upi"`, plus free-text `notes` and optional receipt attachment.
- **Backend Execution (`create_payment_in_tx` in [ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L249-L373)):**
  - Inserts `category = 'PAYMENT'`, `transaction_type = payment_type` (`'received' | 'paid' | 'sent'`), `paid_amount_paise = 0`, `transportation_cost_paise = 0`, `payment_method IN ('cash', 'upi')`.
  - Updates `customers` (`L340-L353`):
    - `payment_type == "received"`: `total_paid_paise += amount_paise`, `current_due_paise -= amount_paise`.
    - `payment_type IN ("paid", "sent")`: `total_paid_paise -= amount_paise`, `current_due_paise += amount_paise`.
- **Canonical Customer Balance Reconciliation ([customers.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/customers.rs#L357-L410), [#L456-L477](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/customers.rs#L456-L477)):**
  - `product_sent = SUM(amount_paise WHERE category='SALE' AND transaction_type='sent')`
  - `product_received = SUM(amount_paise WHERE category='SALE' AND transaction_type='received')`
  - `pay_rec = SUM(amount_paise WHERE category='PAYMENT' AND transaction_type='received') + SUM(paid_amount_paise WHERE category='SALE' AND transaction_type='sent')`
  - `pay_giv = SUM(amount_paise WHERE category='PAYMENT' AND transaction_type IN ('paid','sent')) + SUM(paid_amount_paise WHERE category='SALE' AND transaction_type='received')`
  - **`current_balance_paise = (product_sent - product_received) - (pay_rec - pay_giv)`**
  - Positive balance = Customer Receivable (`has_due` filter checks `current_due_paise > 0`); Negative balance = Advance / Payable (`analytics.rs:357` sums `-current_due_paise WHERE current_due_paise < 0`).
- **Clearing Convention Audit:** There is **no** separate `'CLEARANCE'` transaction category or bill-allocation table anywhere in SQLite (`001_initial.sql:98-99` restricts `category` to `'SALE' | 'PAYMENT'`). "Customer clearing" in current AquaSync usage means settling `current_due_paise` toward `₹0.00` using a `PAYMENT (received)` or `PAYMENT (paid)` entry (or an offsetting `SALE (received)` credit) rather than invoice-by-invoice matching.

### 1.4 Stock Quantities & Valuation
- **Tables:** `inventory_items` + `inventory_transactions` ([001_initial.sql](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/migrations/001_initial.sql#L126-L160)).
- **Operations ([inventory.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/inventory.rs)):**
  - `create_inventory_item_in_tx` creates an item with `current_stock_milli = 0` (`StockPage` has no opening-stock field in `Add Product` modal).
  - `apply_stock_movement_in_tx` ([L312-L407](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/inventory.rs#L312-L407)) enforces `version` optimistic locking (`expected_version`) and strictly forbids negative stock (`AppError::InsufficientStock` + SQLite `CHECK (current_stock_milli >= 0)`).
  - Allowed reasons: `OPENING_STOCK, PURCHASE, RETURN, ADJUSTMENT` (`STOCK_IN`), and `SALE, CONSUMPTION, DAMAGE, WASTAGE, RETURN?, ADJUSTMENT` (`STOCK_OUT` — note UI `STOCK_OUT_REASONS` in [StockPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/StockPage.tsx#L27-L28) are `SALE, CONSUMPTION, DAMAGE, WASTAGE, ADJUSTMENT`).
- **Valuation & Cost Price:** **Completely absent.** Neither `inventory_items` nor `inventory_transactions` stores any cost price, valuation rate, selling price, HSN code, or link to suppliers/sales.

### 1.5 Invoices Creation, Printing & Posting
- **Standalone Flow ([InvoicePage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/InvoicePage.tsx), [exports.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/exports.rs#L411-L743)):**
  - Pulls only company defaults/bank info from `business_profile`, optional customer profile via `CustomerSearchSelect`, and vehicle number suggestions from `vehicles`.
  - User re-types line items (`desc`, `hsn`, `qty`, `rate`), CGST/SGST/IGST %, DC/Order/Vehicle/Waybill numbers manually.
  - `generate_invoice_pdf` saves a record into `invoices` (`subtotal_paise`, `cgst_paise`, `sgst_paise`, `igst_paise`, `grand_total_paise = subtotal + cgst + sgst + igst`) and writes a PDF file.
  - **Side Effects:** **Zero** effect on `transactions`, `customers.current_due_paise`, `inventory_items`, or `analytics`. No fields exist for `transaction_id`, `transportation_cost_paise`, `discount_paise`, or `paid_amount_paise`. `invoices.invoice_number` is not unique in SQLite and defaults to `Date.now().toString().slice(-6)` in UI.

### 1.6 Labour Attendance, Wages & Advances
- **Model ([labour.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/labour.rs)):** Strictly **daily-wage** (`salary_paise` = daily rate).
- **Attendance:** Upserts `(labour_id, att_date)` in `labour_attendance` (`'present' | 'half_day' | 'absent'`).
- **Earned Wage ([labour.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/labour.rs#L44-L46)):** `((present_days * 2 + half_days) * current_daily_rate_paise) / 2`. Uses *current* `labour_staff.salary_paise` across all historical attendance dates.
- **Advances & Payments:** `update_advance` overwrites `labour_advances(labour_id, month)` (rather than recording dated advance transactions); `pay_labour` appends to `labour_payments(amount_paise, paid_at)`.
- **Due Calculation:** `lifetime_earned - SUM(labour_payments) - SUM(labour_advances)`.
- **Analytics Integration ([analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L257-L279, #L348-L352)):** `labour_payments` (by `paid_at`) are summed into `total_expenses_paise`, `net_profit_paise`, and `cash_out_paise`, while `labour_advances` are excluded from both expenses and cashflow.

### 1.7 Dashboard, Analytics & Transportation Charges
- **Dashboard ([analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L61-L131)):**
  - `daily/monthly/yearly_sales_paise`: `SUM(amount_paise)` for `SALE (sent)` in IST day/month/calendar-year (`Jan 1..today`, not Apr–Mar FY). Includes `transportation_cost_paise`.
  - `total_receivables_paise`: `SUM(current_due_paise WHERE current_due_paise > 0)`.
  - `low_stock_alert_count`: `COUNT(*) WHERE is_archived = 0 AND current_stock_milli <= minimum_stock_milli`.
- **Advanced Analytics ([analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L284-L563)):**
  - `total_revenue_paise = SUM(SALE sent amount_paise)` (includes transport).
  - `total_expenses_paise = SUM(SALE received amount_paise) + SUM(labour_payments)`.
  - **`net_profit_paise = total_revenue_paise - total_expenses_paise`** (cash/purchase-outflow basis, NOT accrual/COGS profit!).
  - `cash_in_paise = PAYMENT received + SALE sent paid_amount_paise`.
  - `cash_out_paise = PAYMENT (paid|sent) + SALE received paid_amount_paise + labour_payments`.

### 1.8 AI Proposals & Human-in-the-Loop Execution
- Implemented cleanly across [proposals.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/proposals.rs) and [aquasync_agent.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/bin/aquasync_agent.rs):
  - Agent logs in with `read` or `propose` scope (4h TTL); owner approvals strictly require `auth_sessions` inside desktop UI (`require_owner_approval_session`).
  - Staged batches bind `content_sha256`, `db_instance_id`, captured `preconditions_json`, and `BLOCKED_VERIFICATION` flags for `uncertainFields` or AI vs calculated total mismatches.
  - Approved execution runs in `BEGIN IMMEDIATE` via shared `*_in_tx` Rust services (`ledger`, `customers`, `inventory`, `labour`), preserving `count_balance_mismatches == 0`.
  - `compensating_reversal` handles erroneous entries by posting an opposite-type `SALE` or `PAYMENT`.

---

## 2. Current Loopholes & Defects (Ranked by Severity)

| # | Severity | Finding & Source Location | Concrete Financial / Operational Impact |
| --- | --- | --- | --- |
| 1 | **Critical** | **Sales, Purchases, Stock & Profit are completely decoupled** ([ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L76-L237), [inventory.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/inventory.rs), [analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L348-L349)) | Selling 10 fans does not deduct stock; `inventory_items` has no cost price; "Net Profit" treats every `SALE (received)` immediately as a 100% period expense (`Revenue - Purchases - LabourPaid`) rather than deducting Cost of Goods Sold (COGS) when sold. Buying ₹5,00,000 of motors/fans makes profit look deeply negative even when closing stock equals ₹5,00,000. |
| 2 | **Critical** | **`compensating_reversal` corrupts `total_purchase_paise`, `total_paid_paise`, Analytics, and doubles transport on empty items** ([proposals.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/proposals.rs#L2621-L2680)) | Reversing a `SALE (sent)` inserts a `SALE (received)`. `current_due_paise` nets out, passing `count_balance_mismatches`, **but**: (a) `total_purchase_paise` and `total_paid_paise` remain inflated; (b) `analytics` still counts the erroneous sale in Revenue & `top_products` and counts the reversal in Expenses; (c) if `orig.items` is empty, fallback creates a synthetic item with `orig.amount_paise` (already containing transport) AND re-adds `transportation_cost_paise`, double-reversing freight; (d) no duplicate-reversal check prevents reversing the same `original_transaction_id` twice. |
| 3 | **High** | **`SALE (received)` with `paid_amount_paise > 0` leaves `customers.total_paid_paise` unupdated** ([ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L202-L207) vs [customers.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/customers.rs#L388-L391)) | `create_sale_in_tx` sets `inc_paid = 0` for `"received"`, whereas `compute_customer_financials` & `list_payments_with_summary` count `SALE (received).paid_amount_paise` in `payment_given_paise`. |
| 4 | **High** | **Invoice module is completely disconnected from Ledger & Stock** ([InvoicePage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/InvoicePage.tsx), [exports.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/exports.rs#L411-L743)) | Users must re-enter items twice (once in Sales, once in Invoice); invoices do not affect stock or customer dues; no `transaction_id` link, no freight/discount fields, `invoice_number` is not unique, CGST+SGST vs IGST isn't guarded, and long invoices lack multi-page PDF pagination. |
| 5 | **High** | **Transportation cost is baked into product Revenue & Customer Purchases** ([ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L126-L128), [analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L201, #L470-L480)) | Outbound transport charged in `create_sale` inflates `total_revenue_paise` and makes `SUM(top_products) != total_revenue_paise`; inward freight on `SALE (received)` is treated as period expense instead of capitalized into inventory cost (as required by AS 2). |
| 6 | **High** | **Retroactive wage mutation & missing Advances in Analytics** ([labour.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/labour.rs#L44-L46, #L172, #L554-L579), [analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L257-L279)) | Editing `labour_staff.salary_paise` retroactively recalculates all past attendance earnings; odd half-day rates truncate 0.5 paise down; `labour_advances` overwrite monthly totals (no audit dates) and are absent from `cash_out_paise`/`total_expenses_paise`; archived staff (`is_active = 0`) dues are hidden from `get_labour_list` summary while `pay_labour` doesn't enforce `is_active`. |
| 7 | **High** | **Inline Sale Payment has `payment_method = NULL` & breaks Cash/UPI splits** ([ledger.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/ledger.rs#L178), [analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L498-L516)) | `CreateSaleInput` lacks `paymentMethod`; `methods_breakdown` ignores `SALE.paid_amount_paise`, making `SUM(methods_breakdown) != total_payments_received_paise`. Frontend `SalesPage` & `CustomerDetailPage` also lack `paidAmount <= total` UI validation. |
| 8 | **Medium** | **Stale React Query cache & missing cross-module invalidations** ([SalesPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/SalesPage.tsx#L88, #L116-L118), [ApprovalsPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/ApprovalsPage.tsx#L76-L86), [CustomerDetailPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/CustomerDetailPage.tsx#L152-L154), [PaymentsPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/PaymentsPage.tsx#L80-L82)) | `SalesPage` queries `["sales-list", filter]` while `ApprovalsPage` invalidates `["transactions"]` (`30s` stale delay observed during V1.1 acceptance); `CustomerDetailPage`/`PaymentsPage`/`LabourPage` omit `["advanced-analytics"]` and sibling list keys. |
| 9 | **Medium** | **Low-Stock KPI mismatch & `top_customers` silent timeframe fallback** ([analytics.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/analytics.rs#L88-L90, #L435-L450) vs [inventory.rs](file:///Users/manthanjaiswal/AquaSync-Desktop/src-tauri/src/services/inventory.rs#L128-L131)) | Dashboard counts `current <= min` (including `min` = Near Minimum), while Stock page classifies `current == min` as `near_minimum`; Analytics `top_customers` falls back silently to all-time totals when period sales = 0; `AnalyticsPage` omits `<Area dataKey="Expenses">` from its chart ([L122-L129](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/AnalyticsPage.tsx#L122-L129)). |
| 10 | **Low** | **Idempotency key regenerated inside `mutationFn`, sign-blind balance display, and float parsing** ([SalesPage.tsx](file:///Users/manthanjaiswal/AquaSync-Desktop/src/pages/SalesPage.tsx#L106, #L235), [ipc.ts](file:///Users/manthanjaiswal/AquaSync-Desktop/src/lib/ipc.ts#L825-L840)) | Retrying a failed mutation creates a fresh `idempotencyKey`; `SalesPage` shows `amount - paid` without direction sign for `received`; `parseFloat * 100` risks 1-paisa truncation on edge decimals; `StockPage` & `LabourPage` vitest mocks use stale field names (`summary`, `totalAdvancesPaise`). |

---

## 3. Authoritative Accounting & ERP Research Summary

| System / Standard | Valuation Methods | Perpetual Inventory & COGS | Returns, Taxes & Manufacturing | Relevant Official Documentation |
| --- | --- | --- | --- | --- |
| **ICAI AS 2 / Ind AS 2** (Indian Standards) | Lower of Cost and NRV. Permits **FIFO** and **Weighted Average** consistently per inventory class; **LIFO prohibited**. | Cost of Purchase = Purchase price + non-refundable taxes + inward freight/handling - trade discounts. Recoverable **GST ITC is excluded** from inventory cost. | Cost of Conversion = direct labour + systematic fixed/variable production overheads based on normal capacity; abnormal waste expensed; immaterial scrap NRV deducted from main cost. | [ICAI AS 2 Standard](https://www.icai.org) |
| **Indian GST (Sec 34 CGST Act)** | Tax liability tracked separately from stock cost (Output GST liability vs Input Tax Credit asset). | Taxable value excludes GST when registered regular taxpayer recovers ITC; non-ITC/composition tax capitalizes into cost. | Sales return/rate shortfall requires a **Credit Note** (due by Nov 30 after FY or GSTR-9; reported in GSTR-1 Table 9B / Table 7, adjusting GSTR-3B Table 4). | [CBIC CGST Act / Portal](https://www.cbic.gov.in) |
| **TallyPrime** | Per-item selectable costing: **Average Cost** (default), **FIFO**, **FIFO Perpetual**, Last Purchase, Standard Cost. | Stock Items track Qty + Cost Rate; Sales Vouchers reduce stock and show voucher-level & period **Gross Profit = Net Sales - COGS**. | Stock Journal / Manufacturing Voucher with **Bill of Materials (BoM)** consumes raw materials at active valuation rate + additional manufacturing costs (`labour`/`overhead`) into finished goods. | [TallyPrime Help Docs](https://help.tallysolutions.com) |
| **ERPNext** | Configurable per Item/Company: **FIFO** (queue of `[qty, rate]` layers) or **Moving Average** (recalculated on each inward receipt). | Every stock-affecting doc posts an immutable **Stock Ledger Entry (SLE)** `(item, qty_delta, valuation_rate, stock_value)`; Sales Invoice (*Update Stock*) debits COGS and credits Stock Asset simultaneously with Sales Revenue vs Customer AR. Backdated entries trigger chronological SLE reposting. | Sales Return (Credit Note) & Purchase Return (Debit Note); BoM + Stock Entry (*Manufacture*) consumes components and adds conversion cost to finished goods. | [ERPNext Stock Docs](https://docs.frappe.io/erpnext) |
| **Zoho Books / Inventory** | Strict **FIFO Cost Lot Tracking** per warehouse/item; FIFO Cost Lot Tracking report links every outward sale line to its consumed purchase lot. | Purchase Orders reserve order qty (zero ledger effect); Purchase **Bills** add stock + Accounts Payable + create FIFO lot; **Invoices** deduct stock + post Inventory Asset -> COGS. | Sales Returns restock usable items at original invoice FIFO lot cost; **Credit Notes** credit AR & reduce revenue/GST cleanly. | [Zoho Inventory & Books Docs](https://www.zoho.com/in/inventory/help/) |
| **Odoo Inventory & Accounting** | Product-Category **FIFO** or **AVCO** (Moving Weighted Average); Automated Perpetual Valuation. | Incoming receipts create positive stock valuation layers; deliveries consume layers (`FIFO` oldest layer / `AVCO` blended rate) to post COGS vs Stock Asset. | Manufacturing Orders (BoM) consume components at FIFO/AVCO + optionally add Work Center labour/overhead costs into the finished unit layer. | [Odoo Inventory Docs](https://www.odoo.com/documentation) |

### Practical Fit for a Single Fan Manufacturing & Dealer Trading Business
- **Avoid enterprise bloat:** No multi-warehouse bin transfers, multi-currency FX, cost-center dimensions, or full multi-company general ledger chart-of-accounts UI needed in V1.2.
- **Adopt the clean ERP core:** Single authoritative **Stock Ledger** + clear separation between **Trading Revenue**, **Receivables/Payables**, **COGS**, **Cash/Bank Cashflow**, and **Tax (GST)**.
- **Valuation recommendation:**
  - **Moving Weighted Average (MWA)** is simplest for interchangeable raw materials/components (copper wire, capacitors, bearings, packaging) and traded finished fans bought at changing prices (`O(1)` incremental update per receipt).
  - **FIFO** is easy to support alongside MWA if the owner buys distinct batches with varying fan costs and wants batch-exact margins (`lot_layers` table). Supporting a global/per-item setting (`WEIGHTED_AVG` default, `FIFO` optional) costs little schema complexity if modeled cleanly from day one, **with chronological validation / deterministic replay for backdated entries**.

---

## 4. Recommended Business Rules (V1.2+)

### 4.1 Semantic Separation of Transactions (Fixing `Products Sent` vs `Products Received`)
Instead of overloading `SALE (received)` for everything coming back or bought in, introduce explicit transaction sub-types (`doc_kind` / `biz_type`) while preserving AquaSync's familiar labels in the UI:

| User-Facing Action | Internal Direction | Stock Effect | Party Account Effect | Profit / P&L Impact |
| --- | --- | --- | --- | --- |
| **Sale / Dispatch (Taxable / Credit / Cash)** (`Products Sent -> Sale`) | Outbound (`SALE`) | **Deduct** linked SKU qty at active valuation cost (blocked if insufficient stock) | **Customer Receivable `+total_payable`** (`-paid_now`) | **Revenue `+net_sale`**, **COGS `+cost_of_sold`**, **Gross Profit `= net_sale - COGS`** |
| **Purchase / Supplier Bill** (`Products Received -> Purchase`) | Inbound (`PURCHASE`) | **Add** linked SKU qty at **Landed Cost** (`base_unit_cost + allocated_inward_freight + non_ITC_tax - discount`) | **Supplier Payable `+total_payable`** (`-paid_now`) | **No immediate profit/loss** (value enters Inventory Asset!) |
| **Sales Return (Usable)** (`Products Received -> Sales Return`) | Inbound Credit (`SALES_RETURN`) | **Restore** SKU qty into stock (restores original sold unit cost / layer) | **Customer Receivable `-credit_amount`** (Credit Note) | **Reverses original Revenue & COGS** (`Gross Profit -= returned_profit`) |
| **Sales Return (Damaged/Defective)** (`Products Received -> Defective Return`) | Non-sellable (`SALES_RETURN_SCRAP`) | Moves to Scrap / Damage (does **not** inflate good sellable stock) | **Customer Receivable `-credit_amount`** | **Reverses Revenue** + writes off unrecoverable cost as **Damage/Warranty Loss** |
| **Purchase Return** (`Products Sent -> Purchase Return`) | Outbound Debit (`PURCHASE_RETURN`) | **Deduct** SKU qty from stock at original purchase lot / average cost | **Supplier Payable `-debit_amount`** | **Zero trading profit** (adjusts stock valuation if return price differs) |
| **Non-Sale Dispatch / Receipt (Repair, Warranty Swap, Branch/Sample)** | Non-trading (`REPAIR_IN`, `REPAIR_OUT`, `WARRANTY_REPLACEMENT`, `FREE_SAMPLE`) | Warranty swap/Sample **deducts** replacement stock; Repair loan tracks physical memo stock without inflating revenue | **Zero trading revenue** (unless repair fee billed separately) | Warranty/Sample cost goes to **Warranty / Marketing Expense** |
| **Payment Received (from Customer)** | Cash/Bank In (`PAYMENT received`) | **None** | **Customer Receivable `-amount`** | **Zero profit** (collects cash only) |
| **Payment Given (to Supplier / Customer Refund)** | Cash/Bank Out (`PAYMENT paid`) | **None** | **Supplier Payable `-amount`** (or reduces Customer advance/credit) | **Zero trading profit / expense** (settles liability) |
| **Customer Clearing / Settlement** | Flagged Settlement (`PAYMENT` allocated to due / or write-off/rounding discount) | **None** | Clears receivable; small `₹1–₹10` rounding write-off goes to **Discount/Round-off Expense**, NOT fake sales return | Discount allowed reduces Net Sales / Profit honestly |
| **Stock Write-Off / Damage / Adjustment** | Adjustment (`STOCK_WRITE_OFF`, `STOCK_ADJUSTMENT`) | **Deduct** or adjust SKU qty | **None** | Write-off loss debited to **Stock Loss / Shrinkage Expense** |
| **Standalone / Linked GST Invoice** | Document (`invoices.sale_transaction_id`) | **Never double-deducts!** If linked to existing `SALE`, generates PDF only (`stock_deducted_by_sale`). If created directly as Invoice+Sale, creates one `SALE` transaction + one stock deduction atomically. | Links 1:1 to that `SALE` (`0` duplicate AR) | Links 1:1 to that `SALE` |

### 4.2 Legacy & Free-Text Handling Rules
- Sales lines may optionally link `item_id -> inventory_items(id)`.
- In V1.2:
  - Inventory-linked items **always** auto-deduct stock and record COGS (`cost_status = 'COSTED'`).
  - Free-text / service lines (e.g., custom repair charge or unlinked legacy item) are explicitly labeled **`UNLINKED_SERVICE` / `MISSING_COST`** so reports distinguish **Verified Gross Profit (Costed Sales)** from **Uncosted Sales Revenue** rather than pretending missing cost = ₹0 (100% fake profit!).

---

## 5. Exact Financial Formulas & Worked Examples

All arithmetic uses integer **`i64` paise**, **`i64` milli-units**, **`i64` bps**, and half-up integer division (`(num * factor + half) / factor`).

### 5.1 Core Formulas

1. **Line Amount & Net Sales (Excluding Recoverable GST):**
   $$\text{LineGross} = \left\lfloor \frac{\text{qtyMilli} \times \text{unitSellPricePaise} + 500}{1000} \right\rfloor$$
   $$\text{LineNet} = \text{LineGross} - \text{lineDiscountPaise}$$
   $$\text{NetSales} = \sum \text{LineNet} - \text{billDiscountPaise} + \text{billedOutwardFreightPaise}^{*}$$
   *\*Note on Freight:* Keep `billedOutwardFreightPaise` as a separate column/line so **Product Net Sales** (`top_products`) never mixes freight with fan revenue, while **Total Invoice Receivable** = `NetSales + OutwardFreight + CGST + SGST + IGST`.
2. **GST (Input Tax Credit vs Non-Recoverable):**
   $$\text{TaxPaise} = \left\lfloor \frac{\text{TaxableBasePaise} \times \text{rateBps} + 5000}{10000} \right\rfloor$$
   - **If Regular GST Dealer (ITC Eligible):** Recoverable Input GST is tracked in `input_gst_paise` and **excluded** from Purchase Landed Cost; Output GST is tracked in `output_gst_paise` and **excluded** from Sales Revenue & Gross Profit.
   - **If Unregistered / Composition / Blocked ITC:** Non-refundable Input GST IS added directly to Purchase Landed Cost.
3. **Purchase Landed Cost (AS 2 Compliant):**
   $$\text{PurchaseLandedTotal} = \sum (\text{LinePurchaseNet}) + \text{inwardFreightPaise} + \text{handlingPaise} + \text{nonRecoverableTaxPaise}$$
   - Inward freight allocates proportionally by line value (or weight/qty) across purchased SKUs:
     $$\text{UnitLandedCost}_{i} = \left\lfloor \frac{\text{LineLandedCost}_{i} \times 1000 + \frac{\text{qtyMilli}_i}{2}}{\text{qtyMilli}_i} \right\rfloor$$
4. **Moving Weighted Average (MWA) Valuation:**
   - Before purchase: $(Q_0, V_0)$ where $V_0 = \text{current inventory asset value (paise)}$.
   - On Purchase of $(Q_p, V_p)$:
     $$Q_1 = Q_0 + Q_p, \qquad V_1 = V_0 + V_p, \qquad \text{AvgCostPaisePerUnit} = \left\lfloor \frac{V_1 \times 1000 + \frac{Q_1}{2}}{Q_1} \right\rfloor$$
   - On Sale of $Q_s$ ($Q_s \le Q_1$):
     $$\text{COGS} = \begin{cases} V_1 & \text{if } Q_s = Q_1 \text{ (exact zero-out!)} \\ \left\lfloor \frac{V_1 \times Q_s + \frac{Q_1}{2}}{Q_1} \right\rfloor & \text{otherwise} \end{cases}$$
     $$V_2 = V_1 - \text{COGS}, \qquad Q_2 = Q_1 - Q_s$$
     *(Computing `COGS` directly from remaining `(V_1, Q_1)` and zeroing `V_2 = 0` when `Q_2 == 0` eliminates cumulative 1-paisa rounding drift forever!)*
5. **FIFO Valuation:**
   - Each Purchase/Opening/Production batch pushes a lot `(lot_id, remaining_qty_milli, unit_cost_paise, remaining_value_paise)` into chronological queue `(tx_date_epoch_ms ASC, created_at ASC, id ASC)`.
   - On Sale of $Q_s$: consume oldest lots where `remaining_qty_milli > 0` in order until $Q_s$ satisfied; `COGS = SUM(consumed_value_paise)` (taking exact `remaining_value_paise` when exhausting a lot so zero residual paise are stranded).
6. **Gross Profit, Operating Expenses, Net Profit & Cashflow:**
   $$\text{GrossProfit} = \text{ProductNetSales} - \text{COGS}$$
   $$\text{GrossMargin \%} = \frac{\text{GrossProfit}}{\text{ProductNetSales}} \times 100$$
   $$\text{OperatingExpenses} = \text{OutwardFreightPaid} + \text{NonInventoryLabourWagesPaid} + \text{Rent} + \text{Electricity} + \text{OtherOpEx} + \text{StockWriteOffLoss}$$
   $$\text{NetProfit} = \text{GrossProfit} + \text{FreightRecoveredFromCustomers} - \text{OperatingExpenses}$$
   $$\text{PeriodCashFlow} = (\text{CustomerCashReceipts} + \text{SaleInlinePaid}) - (\text{SupplierPayments} + \text{ExpensePayments} + \text{LabourPayments} + \text{LabourAdvancesPaid})$$

---

### 5.2 Worked Numerical Examples

#### Example A: Automatic Stock Deduction & Payment Timing (From Owner Specification)
- Opening Stock: `100` Ceiling Fans @ `₹700` (`70,000` paise) -> Stock Value = `₹70,000.00`
- **Event 1:** Sell `10` fans to Dealer A @ `₹1,000` (`₹10,000.00`), additional transport `₹500.00` borne by business (not billed extra), `₹0` paid now:
  - Stock Qty: `100 - 10 = 90` fans
  - Stock Cost Value: `₹70,000 - (10 × ₹700) = ₹63,000.00`
  - Sales Revenue: `₹10,000.00`
  - COGS: `₹7,000.00`
  - **Gross Profit:** `₹10,000 - ₹7,000 = ₹3,000.00` (**`30.00%` Gross Margin**)
  - Profit after ₹500 expense: `₹3,000 - ₹500 = ₹2,500.00`
  - Dealer A Receivable: `₹10,000.00`
- **Event 2:** Next day, Dealer A pays `₹4,000.00` (`PAYMENT received`, Cash):
  - Dealer A Receivable: `₹10,000 - ₹4,000 = ₹6,000.00`
  - Cash In: `+₹4,000.00`
  - **Gross Profit change:** **`₹0.00`** (stays `₹3,000.00`; cash collection != profit).

#### Example B: Changing Purchase Prices — FIFO vs Moving Weighted Average (MWA)
- Purchase 1 (Nov 01): `100` fans @ `₹600` = `₹60,000.00`
- Purchase 2 (Nov 10): `100` fans @ `₹800` = `₹80,000.00` -> Pool: `200` fans, Total Asset = `₹1,40,000.00` (`₹700.00` avg)
- **Sale (Nov 15):** Sell `50` fans @ `₹1,000` = `₹50,000.00` revenue:
  - **Under FIFO:**
    - Consumes `50` from Purchase 1 (`@ ₹600`) -> `COGS = ₹30,000.00`
    - Gross Profit = `₹50,000 - ₹30,000 = ₹20,000.00` (`40.00%`)
    - Closing Stock (`150` fans): `(50 × ₹600) + (100 × ₹800) = ₹1,10,000.00`
  - **Under Moving Weighted Average:**
    - `COGS = 50 × (₹1,40,000 / 200) = ₹35,000.00`
    - Gross Profit = `₹50,000 - ₹35,000 = ₹15,000.00` (`30.00%`)
    - Closing Stock (`150` fans): `₹1,40,000 - ₹35,000 = ₹1,05,000.00` (`₹700.00`/fan)

#### Example C: Purchase Landed Cost + Recoverable GST (AS 2)
- Buy `100` Fan Motors: Supplier base price `₹400/motor = ₹40,000.00`, 18% Recoverable GST `₹7,200.00`, Supplier Invoice Total = `₹47,200.00`. Pay separate Inward Tempo Freight `₹1,500.00`.
- **Supplier Payable:** `₹47,200.00` (if unpaid)
- **Input GST Credit Asset:** `₹7,200.00` (excluded from cost!)
- **Inventory Cost Added:** `₹40,000 + ₹1,500 = ₹41,500.00` (`₹415.00` per motor landed cost!)

#### Example D: Sales Return (Usable vs Damaged) Under MWA
- Continuing Example B (MWA after Nov 15 sale): Remaining stock = `150` fans, Asset Value = `₹1,05,000.00` (`₹700/fan`), Customer owes `₹50,000.00`.
- **Case 1 — Return `10` Usable Fans:**
  - Revenue Reversed: `-₹10,000.00` (`Credit Note`), Customer Balance: `₹50,000 - ₹10,000 = ₹40,000.00`.
  - Stock Restored at original sale COGS rate (`₹700/fan`): `150 + 10 = 160` fans; Asset Value: `₹1,05,000 + ₹7,000 = ₹1,12,000.00`.
  - Gross Profit impact: `-(₹10,000 - ₹7,000) = -₹3,000.00` (remaining profit on `40` net sold fans = `₹12,000.00`).
- **Case 2 — Return `10` Damaged / Unsellable Fans:**
  - Revenue Reversed & Credit Note: `-₹10,000.00`, Customer Balance = `₹40,000.00`.
  - Usable Stock remains `150` fans (`₹1,05,000.00`); `₹7,000.00` is recorded as **Damaged Return Write-Off** (not added to sellable stock). Net Profit drops by both lost margin (`₹3,000`) and damaged goods loss (`₹7,000`) = `-₹10,000.00`.

#### Example E: Backdated Purchase Recalculation (Determinism Rule)
- Nov 10: Opening Stock `0`; Nov 12: Buy `10 @ ₹600` (`₹6,000`); Nov 15: Sell `10 @ ₹1,000` -> `COGS = ₹6,000`, `GP = ₹4,000`.
- Later, user enters a **backdated Nov 11 Purchase** of `10 @ ₹500` (`₹5,000`):
  - Replaying SKU timeline `(Nov 11: +10@500 -> Nov 12: +10@600 -> Nov 15: -10)`:
    - Under MWA: Nov 12 pool becomes `20` fans = `₹11,000` (`₹550/fan`) -> Nov 15 COGS becomes `₹5,500`, `GP = ₹4,500`, Closing `10` = `₹5,500`.
    - Under FIFO: Nov 15 consumes Nov 11 batch (`10 @ ₹500`) -> COGS becomes `₹5,000`, `GP = ₹5,000`, Closing `10` = `₹6,000`.
  - *Invariant:* Only transactions for **that affected `item_id` on/after `Nov 11`** need deterministic replay inside a SQLite `BEGIN IMMEDIATE` transaction (typically `< 5 ms` per SKU!).

#### Example F: Fan Manufacturing (BoM + Direct Labour Without Double Counting — V1.4 Design)
- To assemble `10` Ceiling Fans:
  - Components consumed: `10` Motors (`@ ₹415 = ₹4,150`), `10` Blade Sets (`@ ₹150 = ₹1,500`), `10` Capacitors+Cartons (`@ ₹65 = ₹650`) -> Material Cost = `₹6,300.00`.
  - Direct assembly wages attributed to batch = `₹700.00` (`labour_payments` marked `allocation_type = 'DIRECT_PRODUCTION_WIP'`).
  - Overhead allocation (normal capacity) = `₹200.00`.
  - Total Batch Cost = `₹6,300 + ₹700 + ₹200 = ₹7,200.00` -> Finished Fan Cost = **`₹720.00/fan`**.
  - **Double-Counting Prevention:** Those `₹700` assembly wages & `₹200` absorbed overheads sit inside **Inventory Asset (`₹7,200`)** until the fans are sold (entering P&L via `COGS = ₹720/fan`), so they MUST NOT be counted a second time inside Operating Expenses (`labour_paid_opex` excludes `DIRECT_PRODUCTION_WIP` / capitalized wages).

---

## 6. Proposed Database & Backend Architecture (Schema `v5` & Roadmap Extensions)

### 6.1 Lightweight Balanced Sub-Ledger vs Full ERP Double-Entry
- **Recommendation:** Keep AquaSync's intuitive party/stock/cash workflow while adding **balanced accounting invariants inside Rust services** (not a complex arbitrary Chart-of-Accounts editor):
  1. Every commercial transaction writes to authoritative operational tables (`transactions`, `transaction_items`, `inventory_ledger`, `inventory_lots`, `expenses`).
  2. Business-wide financial consistency checks verify:
     - Customer AR == `(Sales + Debits) - (Returns + CashReceipts)`
     - Supplier AP == `(Purchases + Credits) - (PurchaseReturns + CashPaid)`
     - Inventory Asset == `SUM(item.stock_value_paise)` == `SUM(active inventory_lots.remaining_value_paise)`
     - Gross Profit == `SUM(costed_sale_lines.net_sales - costed_sale_lines.cogs_paise)`

### 6.2 Proposed SQLite Schema `v5` Additions (V1.2 Focus)

1. **`business_profile` extensions:**
   - `inventory_valuation_method TEXT NOT NULL DEFAULT 'WEIGHTED_AVG' CHECK (IN ('WEIGHTED_AVG', 'FIFO'))`
   - `allow_negative_stock INTEGER NOT NULL DEFAULT 0`
   - `gst_registration_type TEXT NOT NULL DEFAULT 'REGULAR' CHECK (IN ('REGULAR', 'COMPOSITION', 'UNREGISTERED'))`
   - `financial_year_start_month INTEGER NOT NULL DEFAULT 4 CHECK (BETWEEN 1 AND 12)` *(supports Apr–Mar Indian FY alongside calendar views!)*
   - `invoice_next_seq INTEGER NOT NULL DEFAULT 1`, `invoice_prefix TEXT NOT NULL DEFAULT 'AS-'`
2. **`parties` / `customers` extension (`party_role`):**
   - Add `party_role TEXT NOT NULL DEFAULT 'CUSTOMER' CHECK (IN ('CUSTOMER', 'SUPPLIER', 'BOTH'))` to `customers` (keep table name or expose `Supplier` queries) + separate `supplier_total_purchase_paise`, `supplier_total_paid_paise`, `supplier_payable_paise` so a dealer who *also* supplies scrap/parts never scrambles Customer Receivable vs Supplier Payable!
3. **`inventory_items` extensions:**
   - `item_type TEXT NOT NULL DEFAULT 'FINISHED_GOOD' CHECK (IN ('RAW_MATERIAL', 'COMPONENT', 'FINISHED_GOOD', 'CONSUMABLE', 'PACKAGING'))`
   - `hsn_code TEXT NOT NULL DEFAULT ''`
   - `default_gst_bps INTEGER NOT NULL DEFAULT 1800`
   - `default_sell_price_paise INTEGER NOT NULL DEFAULT 0`
   - `avg_cost_paise INTEGER NOT NULL DEFAULT 0` *(MWA unit cost)*
   - `total_stock_value_paise INTEGER NOT NULL DEFAULT 0 CHECK (total_stock_value_paise >= 0)` *(exact remaining asset value)*
   - `valuation_method TEXT NULL CHECK (valuation_method IS NULL OR valuation_method IN ('WEIGHTED_AVG', 'FIFO'))` *(optional override)*
4. **`inventory_lots` (FIFO & Batch Costing Table):**
   - `id TEXT PK`, `item_id FK -> inventory_items(id)`, `source_type IN ('OPENING','PURCHASE','SALES_RETURN','MANUFACTURE','ADJUSTMENT')`, `source_tx_id TEXT`, `lot_date TEXT`, `lot_date_epoch_ms INTEGER`, `initial_qty_milli INTEGER > 0`, `remaining_qty_milli INTEGER >= 0`, `unit_cost_paise INTEGER >= 0`, `initial_value_paise INTEGER >= 0`, `remaining_value_paise INTEGER >= 0`, `created_at TEXT`.
   - Index: `idx_inv_lots_fifo(item_id, lot_date_epoch_ms ASC, created_at ASC, id ASC) WHERE remaining_qty_milli > 0`.
5. **`inventory_transactions` extensions (Single Authoritative Stock Ledger):**
   - Add `tx_date TEXT`, `tx_date_epoch_ms INTEGER`, `unit_cost_paise INTEGER NOT NULL DEFAULT 0`, `value_delta_paise INTEGER NOT NULL DEFAULT 0`, `stock_value_after_paise INTEGER NOT NULL DEFAULT 0`, `linked_transaction_id TEXT REFERENCES transactions(id)`, `lot_allocations_json TEXT NOT NULL DEFAULT '[]'` *(exact FIFO lots consumed/restored for audit & returns!)*.
6. **`transactions` & `transaction_items` extensions:**
   - On `transactions`:
     - `doc_kind TEXT NOT NULL DEFAULT 'LEGACY' CHECK (IN ('SALE','PURCHASE','SALES_RETURN','SALES_RETURN_DAMAGED','PURCHASE_RETURN','REPAIR_OUT','REPAIR_IN','WARRANTY_SWAP','FREE_SAMPLE','PAYMENT_RECEIVED','PAYMENT_GIVEN','CLEARING_SETTLEMENT','REVERSAL','LEGACY'))`
     - `reversal_of_tx_id TEXT REFERENCES transactions(id)`, `is_reversed INTEGER NOT NULL DEFAULT 0` *(blocks double reversals & excludes reversed pairs cleanly from sales/profit analytics!)*
     - `linked_sale_tx_id TEXT REFERENCES transactions(id)` *(for returns & clearing/payment allocations)*
     - `subtotal_paise`, `discount_paise`, `taxable_paise`, `cgst_paise`, `sgst_paise`, `igst_paise`, `inward_freight_paise`, `outward_freight_paise`
     - `total_cogs_paise INTEGER NULL`, `gross_profit_paise INTEGER NULL`
     - `cost_status TEXT NOT NULL DEFAULT 'LEGACY_UNTRACKED' CHECK (IN ('COSTED','PARTIAL_COST','MISSING_COST','LEGACY_UNTRACKED','NOT_APPLICABLE'))`
     - Require valid `payment_method IN ('cash', 'upi', 'bank')` whenever `paid_amount_paise > 0`!
   - On `transaction_items`:
     - `item_id TEXT NULL REFERENCES inventory_items(id) ON DELETE RESTRICT`
     - `hsn_code TEXT DEFAULT ''`, `discount_paise DEFAULT 0`, `gst_bps DEFAULT 0`, `tax_paise DEFAULT 0`, `unit_cost_paise NULL`, `cogs_paise NULL`, `returned_qty_milli DEFAULT 0`.
7. **`invoices` link:**
   - Add `sale_transaction_id TEXT UNIQUE REFERENCES transactions(id)` + `stock_handled_by_sale INTEGER NOT NULL DEFAULT 0` + `UNIQUE(invoice_number)`.
   - Rule: Creating an invoice from an existing Sale sets `sale_transaction_id` -> **zero** duplicate AR or stock movement. Creating a standalone Tax Invoice creates one `SALE` transaction + deducts stock atomically in the same SQLite transaction and links `sale_transaction_id`.
8. **Future-Phase Tables (`V1.3` & `V1.4` cleanly scoped):**
   - `V1.3`: `expenses` (`category IN ('TRANSPORT','ELECTRICITY','RENT','MAINTENANCE','SALARY','MARKETING','BANK_CHARGES','OTHER')`, `payment_method IN ('cash','upi','bank')`, `is_direct_factory_overhead`, `gst_itc_paise`), `cash_bank_ledger` / opening cash & bank balances.
   - `V1.4`: `bom_headers`, `bom_components`, `production_orders`, `labour_attendance.daily_rate_snapshot_paise`, `labour_advance_entries` (append-only dated advance payouts instead of overwrite).

### 6.3 Chronological Stock Replay Service (Backdated & Return Integrity)
- When a stock-affecting transaction (`PURCHASE`, `SALE`, `RETURN`, `ADJUSTMENT`) is inserted at `tx_date_epoch_ms`:
  - **Fast path (`tx_date_epoch_ms >= MAX(inventory_transactions.tx_date_epoch_ms)` for that SKU):** `O(1)` incremental update for MWA or `O(lots_consumed)` pop for FIFO inside `BEGIN IMMEDIATE`.
  - **Backdated path (`tx_date_epoch_ms < MAX(...)`):** Replay all `inventory_transactions` for **only that `item_id`** ordered `(tx_date_epoch_ms ASC, created_at ASC, id ASC)`, recomputing `unit_cost_paise`, `value_delta_paise`, `inventory_lots`, and updating affected `transaction_items.cogs_paise` + `transactions.total_cogs_paise` & `gross_profit_paise`, aborting cleanly with rollback if any historical step dips below `0` stock (`InsufficientStock` on replay)!

---

## 7. Proposed Frontend Changes

1. **`SalesPage.tsx` & `CustomerDetailPage.tsx` (Unified Sales & Returns Drawer/Modal):**
   - Replace free-text item `<input>` with an **Inventory Item Combobox** (`inventory_items`) showing **Available Stock**, **Unit**, and **Default Sell Rate** (while permitting an explicit `"Service / Unlinked Charge"` option marked clearly as non-stock).
   - Add explicit operation selector: `Sale (Dispatch)`, `Sales Return (Usable -> Restock)`, `Sales Return (Damaged -> Write-Off)`, `Warranty Swap / Repair` — replacing ambiguous `"Product Received (Purchase/Return)"`.
   - Add mandatory `Payment Method` (`Cash` / `UPI` / `Bank`) when `Paid Inline > 0`, `paidAmount <= grandTotal` validation, `Bill/Line Discount (₹)`, `Freight (₹)` (clearly marked billed vs internal), and **"Generate GST Invoice"** checkbox option so one entry can post Sale + Stock Deduction + GST Invoice PDF atomically!
   - Add **"Reverse / Credit Note"** button on committed transactions (dispatches `compensating_reversal`, disabled once `is_reversed = 1`).
   - Fix `idempotencyKey` to live in modal draft state (created on modal open, rotated only on success/new form) and unify React Query invalidation across `["sales-list"]`, `["payments-list"]`, `["customers"]`, `["customer-detail"]`, `["inventory"]`, `["dashboard-stats"]`, `["advanced-analytics"]`.
2. **`PurchasesPage.tsx` & `Suppliers` View (New V1.2 Tab/Filter):**
   - Dedicated **Purchases / Stock Receipts** workflow selecting Supplier (`party_role IN ('SUPPLIER','BOTH')`), items, supplier unit cost, GST (`ITC Eligible` vs `Capitalize`), Inward Freight (`allocated into landed cost`), and Supplier Paid Now (`Cash/UPI/Bank`).
3. **`StockPage.tsx`:**
   - Add `Opening Stock Qty` + `Opening Cost Price (₹)` + `Default Selling Price (₹)` + `HSN` + `Item Type` to `Add/Edit Product`.
   - Display **Avg Unit Cost (₹)**, **Total Stock Asset Value (₹)**, **Valuation Method badge** (`Weighted Avg` / `FIFO`), and full **Stock Ledger** columns (`Unit Cost`, `Value Delta`, `Linked Sale/Purchase`).
4. **`InvoicePage.tsx`:**
   - Add **"Link to Existing Sale"** picker (auto-populates customer, items, qty, rates, freight, GST; generates PDF with **zero** duplicate stock/AR mutation) OR **"Post New Sale & Print Invoice"** single action; enforce mutual exclusion (`CGST+SGST` vs `IGST`).
5. **`DashboardPage.tsx` & `AnalyticsPage.tsx`:**
   - Display **Verified Gross Profit**, **COGS**, **Gross Margin %**, **Inventory Asset Value**, **Supplier Payables**, and an explicit **"Uncosted Revenue Warning"** badge if legacy/unlinked items lack cost data.
   - Render the `<Area dataKey="Expenses">` series cleanly in `AnalyticsPage`'s chart and remove silent all-time fallback on empty period `top_customers`.
6. **Preserve Existing Keyboard Productivity:** Keep all 18 V1.1 shortcuts (`F1–F12`, `Ctrl+S/F/P/N/K`, `Esc`, `Tab`), extending `F6` cleanly to open **New Purchase Receipt** and mapping quick focus inside SKU comboboxes.

---

## 8. AI Integration & External CLI Changes (`aquasync-agent.exe`)

- **Strict Offline & Zero-Embedded-AI Guarantee Unchanged:** Zero AI, OCR, LLM, or external API dependencies. Antigravity and Codex remain external readers inspecting photos/PDFs and calling `aquasync-agent.exe`.
- **New Read Commands (`read` / `propose` scope):**
  - `products search` returns `id`, `sku`, `name`, `unit`, `currentStockMilli`, `avgCostPaise`, `totalStockValuePaise`, `defaultSellPricePaise`, `hsnCode`.
  - `suppliers search`, `purchases list`, `profit summary [--from ...] [--to ...]` (reporting Costed Revenue, COGS, Gross Profit, Uncosted Revenue).
- **Updated Proposal Operations & Ambiguity Handling:**
  - `create_sale` accepts `items[].itemId` (optional SKU ref) + `items[].productQuery` (triggers fuzzy match lookup); if an incoming handwritten item name matches multiple SKUs or `0` SKUs, or a returned product could be `PURCHASE` vs `SALES_RETURN` vs `REPAIR_IN`, the agent MUST emit `uncertainFields` -> `BLOCKED_VERIFICATION`!
  - New `create_purchase` & `create_sales_return` structured ops (`create_invoice_from_sale` optional PDF-only op).
  - Prohibited list continues blocking all destructive/SQL/backup/settings/password ops.
- **Enhanced Approvals Preview UI (`ApprovalsPage.tsx`):**
  - Alongside Customer Before/After Balance, every item card in `Approvals` shows:
    - **Stock Impact:** e.g., `Water Can 20L: 100 -> 90 (-10)` (or red `INSUFFICIENT_STOCK` precondition warning!)
    - **Cost & Profit Preview:** `COGS ₹7,000.00 • Est. Gross Profit ₹3,000.00 (30.0%)` (or amber `"MISSING_COST"` warning).
- **Hidden Guidance Updates (`.aquasync-ai/` & bundled `agent-guide\`):**
  - Update `START_HERE.md`, `OPERATIONS.md`, `FINANCIAL_RULES.md`, `DATA_DICTIONARY.md`, `HANDWRITING_GUIDE.md`, `aquasync-agent-schema.json`, and `examples/` atomically in sync with `generated_cli_schema_json()` (`test_v1_1_cli_e2e_and_docs_schema_contract` extended for `schemaVersion = "1.2.0"` / DB `v5`).

---

## 9. Safe Backward-Compatible Migration Strategy (`v4 -> v5`)

1. **Mandatory Pre-Migration Verified Backup:** Reuse V1.1's `create_backup(..., "pre_migration_v4")` + SHA-256 manifest verification before `005_v1_2_business_logic.sql` touches the database.
2. **Non-Destructive Historical Preservation:**
   - Zero alteration to any existing `customers.current_due_paise`, `transactions.amount_paise`, `inventory_items.current_stock_milli`, or `attachments`.
   - All pre-V1.2 `transactions` receive `doc_kind = 'LEGACY'`, `cost_status = 'LEGACY_UNTRACKED'`.
   - Existing `inventory_items` with `current_stock_milli > 0` default to `avg_cost_paise = 0`, `total_stock_value_paise = 0`, and emit an explicit **"Set Opening Cost for N Existing Stock Items"** prompt in **Settings / Stock** so opening asset valuation is explicitly confirmed by the owner (never fabricated!).
   - Analytics separates **V1.2 Costed Gross Profit** (`cost_status = 'COSTED'`) from **Legacy / Uncosted Revenue** (`cost_status IN ('LEGACY_UNTRACKED','MISSING_COST')`) so historical V1/V1.1 sales don't suddenly show fake 100% margins or broken COGS!

---

## 10. Complete V1.2 Testing Matrix & Numerical Benchmarks

Every V1.2 test must verify expected integer values independently in Rust unit/integration suites, Vitest UI tests, and live Windows VM E2E + soak:

| # | Scenario | Independent Expected Assertions |
| --- | --- | --- |
| 1 | Cash & Credit Sales (`10 @ ₹1,000`, cost `₹700`, `₹4,000` cash paid) | `stock: 100->90`, `asset: ₹70,000->₹63,000`, `COGS=₹7,000`, `GP=₹3,000 (30%)`, `AR=₹6,000`, `cash_in=₹4,000` (method `'cash'`). |
| 2 | Subsequent Payment (`₹4,000` UPI next day) | `stock` unchanged (`90`), `AR: ₹6,000->₹2,000`, `GP` unchanged (`₹3,000`), `cash_in` `+₹4,000` (`upi`). |
| 3 | Advance Payment (Overpayment `₹12,000` on `₹10,000` sale) | `current_due_paise = -200_000` (`₹2,000` Customer Credit/Advance), `GP` stays `₹3,000`. |
| 4 | Sale + Linked Invoice Duplicate Prevention | Linked Invoice prints PDF with **zero** extra stock deduction or AR increase (`balance=₹10,000`, `stock=90`); standalone Invoice creates exactly 1 Sale + 1 stock deduction. |
| 5 | Changing Purchase Prices (MWA vs FIFO) | `100@₹600 + 100@₹800`, sell `50@₹1,000`: MWA `COGS=₹35,000`, `GP=₹15,000`, `asset=₹1,05,000`; FIFO `COGS=₹30,000`, `GP=₹20,000`, `asset=₹1,10,000`. |
| 6 | Partial & Full Sales Returns (Usable vs Damaged) | Usable return restores `stock +10` (`₹7,000`), `AR -₹10,000`, `GP -₹3,000`; Damaged return writes off `₹7,000` to Damage Loss without incrementing sellable stock. |
| 7 | Purchase Return | Outbound debit deducts `stock`, reduces `supplier_payable`, `0` trading profit. |
| 8 | Recoverable vs Non-Recoverable GST, Discounts & Freight | Regular GST (`18%` ITC): `₹40,000` motor + `₹7,200` GST + `₹1,500` inward freight -> `AP=₹47,200`, `Inventory Asset=+₹41,500` (`₹415/unit`), `ITC=+₹7,200`. Unregistered: `Asset=+₹48,700` (`₹487/unit`). |
| 9 | Manufacturing & Direct Labour (V1.4 test spec) | `₹6,300` materials + `₹700` direct assembly wages + `₹200` overhead -> `10` fans @ `₹720/unit`; `₹700` wages excluded from standalone OpEx until sold via COGS (`0` double-counting). |
| 10 | Negative Stock Prevention | Selling `95` when `90` on hand returns `INSUFFICIENT_STOCK` (`400`/`Conflict`) and rolls back entire Sale + AR + ledger atomically. |
| 11 | Backdated Purchase Entry | Inserting `Nov 11` purchase before `Nov 15` sale replays `item_id` chronologically, updating `Nov 15` COGS & closing asset cleanly; backdated sale exceeding historical stock on that date is rejected. |
| 12 | Reversal (`compensating_reversal`) | Reversing a Sale sets `is_reversed=1`, restores stock, decrements `total_purchase_paise`/`total_paid_paise`, excludes pair from net Revenue/COGS/top-products, and blocks a second reversal (`409 Conflict`). |
| 13 | Concurrent UI & CLI Proposals | Simultaneous UI sale + CLI `proposals create` / UI `approve_and_apply` on same SKU either serialize cleanly via `BEGIN IMMEDIATE` or reject stale stock precondition (`PreconditionFailed`). |
| 14 | Approval Bypass & Prohibited Ops | CLI `proposals apply` unapproved, `--scope approve`, tampered hash, or `delete_*/raw_sql` all rejected + audited. |
| 15 | Interrupted Tx, Migration & Backup/Restore | Induced failure mid-batch rolls back SQLite (`0` partial stock/ledger rows); `v4->v5` migration creates `pre_migration_v4` backup; restore preserves `inventory_lots` & exact `db_instance_id` checks. |
| 16 | Performance Regression (`100K` & `3.325M`) | Verify Dashboard (`<= 35 ms` `100K`, `< 1s` `3.325M`), Search (`<= 6 ms`), Analytics, Backup/Restore stay within V1.1 regression envelopes. |

---

## 11. Prioritized Implementation Roadmap

- **V1.2 (Immediate Next Version — Core Trading, Stock & Gross Profit):**
  1. Schema `v5` (`item_id` FK on `transaction_items`, `inventory_items` cost/asset/type/HSN columns, `inventory_lots`, `inventory_transactions` valuation fields, `transactions.doc_kind`/`is_reversed`/tax/freight/COGS, `party_role`, `invoices.sale_transaction_id`).
  2. Unified `post_sale_in_tx`, `post_purchase_in_tx`, `post_sales_return_in_tx`, `post_purchase_return_in_tx`, `reverse_transaction_in_tx`, and per-SKU chronological replay engine (supporting MWA + FIFO).
  3. Linked `InvoicePage` (from Sale or atomic Sale+Invoice), fixed `payment_method` on inline sale cash, separated Freight & GST, React Query cache synchronization.
  4. Updated `ApprovalsPage` previews (Stock + COGS + Gross Profit delta), `aquasync-agent.exe` v1.2 CLI/schema, and `.aquasync-ai/` docs.
- **V1.3 (Expenses, Cash & Bank, P&L):**
  - Standalone `expenses` module (transport, electricity, rent, maintenance, bank charges), Cash & Bank account opening/transfer/closing balances, full accrual Income Statement (Net Profit & Loss + Cashflow Statement) and Financial Year (`Apr–Mar`) selector.
- **V1.4 (Fan Manufacturing & Actual Production Costing):**
  - Multi-level or flat `BoM` (`raw_materials` + `components` -> `finished_goods`), `Production Batch` / `WIP`, `daily_rate_snapshot_paise` on attendance, append-only dated `labour_advances`, direct assembly wage capitalization without double-counting, normal-capacity overhead & scrap NRV deduction.
- **V1.5 (Advanced Reporting & Full Audit Reconciliation):**
  - Full GSTR-1 / Table 9B Credit Note export helpers, FIFO lot aging & slow-moving stock reports, end-to-end automated sub-ledger cross-reconciliation suite (AR + AP + Inventory Asset + Cash/Bank + Net Profit).

---

## 12. Estimated Complexity & Performance Impact (`100K` & `3.325M` Scale)

- **Complexity:** Medium-High (`~12–16` backend/migration/CLI modules, `~9` frontend pages/components, `~40+` new/updated tests). Reusing V1.1's `*_in_tx` transactional service boundary avoids duplicating code between UI and AI proposals.
- **Storage & Query Latency Impact:**
  - Precomputing `total_cogs_paise` and `gross_profit_paise` on `transactions` at write time (rather than joining 1M+ `transaction_items` + `inventory_lots` dynamically on Dashboard load!) keeps **`Dashboard` at ~`30 ms` (`100K`) / `< 600 ms` (`3.325M`)** and actually makes **Analytics Profit** *faster* (`O(idx_tx_analytics)` covering scan)!
  - Moving Weighted Average stock updates are **`O(1)`** per line item inside the transaction. FIFO consumes `1–2` lot rows on average (`O(1)` via partial covering index `WHERE remaining_qty_milli > 0`).
  - Only **backdated** entries trigger per-SKU replay (`O(movements_for_that_SKU)` — negligible in interactive usage if indexed on `(item_id, tx_date_epoch_ms ASC, created_at ASC, id ASC)`).

---

## 13. Open Business-Owner Decisions Required Before V1.2 Implementation

Please confirm these **8 owner policy questions** before any V1.2 code is written:

1. **Costing & Valuation Policy:** Should AquaSync default to **Moving Weighted Average** (simpler for mixed fan components/models) or **FIFO** (exact batch/lot profit), or allow choosing per item?
2. **Finished Fan Source (Trading vs Manufacturing Scope for V1.2):** For V1.2 (before V1.4 full BoM manufacturing), when you sell fans you manufactured in-house, how will their unit cost enter stock first — via an **Opening/Production Cost per fan** entered manually at stock-in, or solely via **Finished Fan Purchases**?
3. **Splitting `Products Received`:** Confirm renaming/splitting the current `"Product Received"` workflow into explicit buttons: **(a) Purchase from Supplier**, **(b) Customer Sales Return (Usable / Damaged)**, and **(c) Customer Repair / Warranty Swap** (non-trading stock movement).
4. **Customer vs Supplier Dual-Role:** Can the same party (dealer) both *buy* finished fans from you AND *sell* components/scrap back to you, or are Customers and Suppliers separate? If the same party can do both, confirm tracking `Customer Receivable` and `Supplier Payable` as either netted balance or separate sub-balances.
5. **GST Registration & Pricing Mode:** Are you a **Regular GST registered business** (prices exclude recoverable ITC GST on purchases, output GST excluded from revenue/profit), **Composition dealer**, or **Unregistered**? And when typing sale rates in UI, are entered prices **GST-exclusive** or **GST-inclusive**?
6. **Negative Stock Policy:** Should AquaSync **strictly block** creating a Sale if available stock is lower than sold quantity (`0` negative stock, current rule), OR allow an owner-confirmed override for backorders later fulfilled by same-day purchases?
7. **Transportation / Freight Accounting:**
   - When you add `Transport Cost (₹)` on a Sale: is that **recovered from the customer on the bill** (increasing customer balance) or **paid out-of-pocket by your business** (an expense reducing profit)?
   - Should inward freight on Purchases be allocated automatically into product landed cost (AS 2)?
8. **Legacy Data Handling (`V1/V1.1` Records):** Confirm keeping existing historical V1/V1.1 transactions untouched as `LEGACY_UNTRACKED` (and entering current **Opening Cost per unit** for existing stock quantities during V1.2 upgrade) rather than retroactively modifying past customer balances or stock counts.
