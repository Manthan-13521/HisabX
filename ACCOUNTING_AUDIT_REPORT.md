# Hisab Desktop — Accounting Logic Audit & Verification Report

**Audit Scope:** Dashboard, Customers, Sales, Payments, Expenses, Payroll, Business Analysis (Overview, P&L, Cash Flow, Trial Balance), Carry Forward Balance / Cutoff Cleanup, and PDF / Excel Exports  
**Schema Version:** `12` (`012_hisab_accounting_audit_fixes.sql` + idempotent `db::run_migrations` column guards)  
**Date:** 2026-12-08

---

## 1. Accounting Formulas Verified & Enforced

| Metric / Report Line | Verified Double-Entry & Accrual Formula | Verification Basis |
| --- | --- | --- |
| **Net Sales** | $\text{Gross Sales (after line \& bill discounts, ex-GST)} - \text{Sales Returns (ex-GST)}$ | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs), [analytics.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/analytics.rs) |
| **Net Revenue** | $\text{Net Sales} + \text{Freight / Transport Recovered (net of returns)}$ (excludes GST, customer payments/recoveries, opening balances, and carry-forward balances) | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs), [AnalyticsPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/AnalyticsPage.tsx) |
| **Cost of Goods Sold (COGS)** | $\sum(\text{Costed Sold Qty} \times \text{Unit Cost}) - \sum(\text{Costed Sales Return Qty} \times \text{Unit Cost})$ (`PURCHASE` and `OTHER` receipts never enter COGS) | [engine.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/engine.rs), [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs) |
| **Gross Profit** | $\text{Net Revenue} - \text{COGS}$ (strictly flagged `Incomplete — Missing Unit Cost` unless all lines in scope carry a unit cost) | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs), [report_exports.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/report_exports.rs) |
| **Net Profit Before Tax** | $\text{Gross Profit} + \text{Adjustments (Receivable)} - \text{Adjustments (Payable)} - \text{Accrued Operating Expenses} - \text{Accrued Payroll Wages}$ | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs) |
| **Customer Receivable** | $\text{Opening Balance} + \text{Billed Credit Sales (incl. GST \& freight)} - \text{Sales Returns} - \text{Payments Received} \pm \text{Adjustments}$ | [customers.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/customers.rs), [engine.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/engine.rs) |
| **Supplier Payable** | $\text{Opening Payable} + \text{Credit Purchases} - \text{Payments Given} \pm \text{Adjustments}$ | [customers.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/customers.rs), [ledger.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/ledger.rs) |
| **Net Cash Flow** | Actual cash/bank/UPI inflows (customer payments received + inline sale receipts) $-$ actual cash/bank/UPI outflows (supplier payouts + inline purchase payouts + paid/settled expenses + payroll wage/advance payouts) | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs), [ledger.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/ledger.rs) |
| **Trial Balance** | Consolidated double-entry GL (`ACC_SALES`, `ACC_FREIGHT_RECOVERED`, `ACC_OUTPUT_CGST/SGST/IGST`, `ACC_OPENING_EQUITY`, Receivables/Payables, Cash/Bank/UPI, Expense/Wage accounts) must balance (`is_balanced == true`) across all active and historical consolidated periods | [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs) |

---

## 2. Independent Expected vs. Actual Results

### A. Real-World 1,000-Fan Accrual vs. Cash Flow & Recovery Invariance
Test case: `audit_real_world_1000_fans_accrual_vs_cashflow_and_recovery_invariance` in [hisab_accounting_audit.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/tests/hisab_accounting_audit.rs#L56-L231) and live Windows UI `cdp_audit.ps1`.

- **Inputs:** Credit sale of 1,000 units @ ₹550 (₹5,50,000), unit cost ₹500 (₹5,00,000 COGS), customer payment ₹3,00,000, paid business expense ₹20,000, accrued & paid payroll ₹10,000 (not included in manufacturing cost).

| Stage / Metric | Independent Expected | Observed Backend & Windows UI Actual |
| --- | ---: | ---: |
| Net Revenue (`sales_revenue_paise` / `net_revenue_paise`) | ₹5,50,000 (`55,000,000` p) | ₹5,50,000 (`55,000,000` p) |
| Gross Profit (`gross_profit_paise`, `has_complete_cost_data = true`) | ₹50,000 (`5,000,000` p) | ₹50,000 (`5,000,000` p) |
| Net Profit Before Tax (`net_profit_paise`) | ₹20,000 (`2,000,000` p) | ₹20,000 (`2,000,000` p) |
| Customer Receivable (`current_balance_paise`, `total_receivables_paise`) | ₹2,50,000 (`25,000,000` p) | ₹2,50,000 (`25,000,000` p) |
| Net Cash Flow (`net_cash_flow_paise` & Dashboard `net_cash_movement_paise`) | ₹2,70,000 (`27,000,000` p) | ₹2,70,000 (`27,000,000` p) |
| **After next-day recovery of remaining ₹2,50,000:** Net Revenue | ₹5,50,000 (unchanged) | ₹5,50,000 (unchanged) |
| **After next-day recovery:** Gross Profit / Net Profit | ₹50,000 / ₹20,000 (unchanged) | ₹50,000 / ₹20,000 (unchanged) |
| **After next-day recovery:** Customer Receivable / Net Cash Flow | ₹0 / ₹5,20,000 (`52,000,000` p) | ₹0 / ₹5,20,000 (`52,000,000` p) |
| Trial Balance (`is_balanced`) & party balance mismatch count | `true` / `0` mismatches | `true` / `0` mismatches |

### B. Opening Balances, Discounts, GST, Purchases vs. Sales Returns, Products & Trends
Test case: `audit_gst_discounts_openings_and_sales_returns_vs_purchases` in [hisab_accounting_audit.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/tests/hisab_accounting_audit.rs#L234-L419).

- **Inputs:** Opening balances (₹50,000 receivable, ₹30,000 payable); sale of 100 units @ ₹1,000 (`direct_cost = ₹600`) with ₹5,000 line discount, ₹5,000 bill discount, ₹2,000 transport, and 18% GST (CGST ₹8,280 + SGST ₹8,280 = ₹16,560; grand billed ₹1,08,560); `PURCHASE` receipt ₹40,000 with ₹10,000 inline cash paid; `SALES_RETURN` of 10 units @ ₹900 (`direct_cost = ₹600`) + 18% GST ₹1,620 (₹10,620 gross return).

| Metric | Independent Expected | Observed Actual |
| --- | ---: | ---: |
| Opening balances effect on P&L, Dashboard Sales & Cash Flow | ₹0 / ₹0 / ₹0 | ₹0 / ₹0 / ₹0 |
| Gross Sales (after discounts, ex-GST) | ₹90,000 (`9,000,000` p) | ₹90,000 (`9,000,000` p) |
| Sales Returns (ex-GST) | ₹9,000 (`900,000` p) | ₹9,000 (`900,000` p) |
| Dashboard `total_sales_sent_paise` & P&L Net Sales (`sales_revenue_paise`) | ₹81,000 (`8,100,000` p) | ₹81,000 (`8,100,000` p) |
| P&L Net Revenue (Net Sales + ₹2,000 Freight) | ₹83,000 (`8,300,000` p) | ₹83,000 (`8,300,000` p) |
| COGS (`recorded_direct_cost_paise`) | ₹54,000 (`5,400,000` p) | ₹54,000 (`5,400,000` p) |
| Gross Profit / Net Profit | ₹29,000 / ₹29,000 | ₹29,000 / ₹29,000 |
| Customer Receivable / Supplier Payable | ₹1,47,940 / ₹60,000 payable (`-6,000,000` p) | ₹1,47,940 / `-6,000,000` p |
| Net Cash Flow | `-₹10,000` (`-1,000,000` p) | `-₹10,000` (`-1,000,000` p) |
| `top_products[0]` revenue / net units sold | ₹81,000 (`8,100,000` p) / `90` (`90,000` milli) | `8,100,000` p / `90,000` milli |
| Sum of `trend_data[].sales_paise` | ₹81,000 (`8,100,000` p) | `8,100,000` p |

### C. Partial / Missing Unit Costs
Test case: `audit_partial_and_missing_unit_costs_flag_incomplete_profit_and_exports` in [hisab_accounting_audit.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/tests/hisab_accounting_audit.rs#L422-L520) and live Windows UI `cdp_audit.ps1`.

- **Expected & Observed:** A multi-line sale with 1 costed item and 1 uncosted item persists `cost_status = 'PARTIAL_COST'` and per-transaction `gross_profit_paise = 0` (does not fabricate partial-line profit as complete); `get_profit_and_loss` reports `has_complete_cost_data = false`, `costed_lines_count = 1`, `uncosted_lines_count = 1`; Business Analysis UI & `export_analysis_pdf` explicitly label `Incomplete - Missing Unit Cost` / `Incomplete — Missing Unit Cost` without misleading 100% margins.

### D. Cross-FY Reconciliation, Carry Forward Balance, Statutory Archive & Register Parity
Test case: `audit_cross_fy_reconciliation_carry_forward_cutoff_and_register_parity` in [hisab_accounting_audit.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/tests/hisab_accounting_audit.rs#L523-L808).

- **Expected & Observed:**
  - Opening ₹10,000 + FY 2025-26 sale ₹2,00,000 (COGS ₹1,40,000) + 18% GST ₹36,000 − payment ₹1,00,000; unpaid rent ₹15,000 accrued on `2026-03-31` and cash-settled on `2026-04-02`; FY 2026-27 `SALES_RETURN` ₹50,000 (COGS ₹35,000) + 18% GST ₹9,000, rebate adjustment ₹5,000, plus a mistaken sale reversed on `2026-04-11`.
  - **FY 2025-26** P&L Net Sales `20,000,000` p, Gross Profit `6,000,000` p, Net Profit `4,500,000` p, Cash Flow `10,000,000` p.
  - **FY 2026-27** P&L Sales Returns `5,000,000` p, Net Sales `-5,000,000` p, Net Profit `-2,000,000` p, Cash Flow `-1,500,000` p.
  - After `RESET_CUSTOMER_WITH_BALANCE` (Carry Forward Balance): active party `product_sent_paise = 0`, exact `current_balance_paise` preserved, FY 2025-26 / FY 2026-27 / All-Time P&L, Cash Flow, Dashboard totals, Trial Balance (`is_balanced == true`), and Payment Register `net_cashflow_paise` (including historical receipts & disbursements) remain **100% identical** before and after Carry Forward, and Sales/Payments register PDF exports preserve totals across active + archived/historical summaries.

---

## 3. Confirmed Defects Found & Fixed

1. **Misleading `"Net Revenue (Sales + Recoveries)"` label** — [AnalyticsPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/AnalyticsPage.tsx)  
   Renamed to `"Net Revenue"` with subtitle `"Net sales + freight (excl. GST & opening)"` so users are not misled into thinking customer payment recoveries are counted as revenue.
2. **`Product Received` lacked `Purchase` vs `Sales Return` vs `Other Receipt` classification** — [012_hisab_accounting_audit_fixes.sql](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/migrations/012_hisab_accounting_audit_fixes.sql), [db.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/db.rs), [models.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/models.rs), [engine.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/engine.rs), [accounting.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/accounting.rs), [data_management.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/data_management.rs), [exports.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/exports.rs), [customer_export.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/customer_export.rs), [ledger.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/ledger.rs), [report_exports.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/report_exports.rs), [ipc.ts](file:///Users/manthanjaiswal/Hisab-Desktop/src/lib/ipc.ts), [ledgerDisplay.ts](file:///Users/manthanjaiswal/Hisab-Desktop/src/lib/ledgerDisplay.ts), [SaleTransactionModal.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/components/SaleTransactionModal.tsx), [SalesPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/SalesPage.tsx), [PaymentTransactionModal.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/components/PaymentTransactionModal.tsx), [ExpensesPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/ExpensesPage.tsx), [CustomerDetailPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/CustomerDetailPage.tsx)  
   Added `received_kind` (`PURCHASE` | `SALES_RETURN` | `OTHER`), statutory archive + historical daily summary `sales_returns_*` columns (guarded idempotently in `db::run_migrations`), GL reversal of `ACC_SALES` / `ACC_FREIGHT_RECOVERED` / `ACC_OUTPUT_*` on `SALES_RETURN`, P&L subtraction of returned sales & returned COGS, UI `Receipt Classification` dropdown + optional `Unit Cost`, and `[hisab-analysis]` query invalidation on writes.
3. **Dashboard `total_sales_sent_paise` included GST & freight** — [analytics.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/analytics.rs)  
   Updated `get_dashboard_stats` across both active and historical records to report Net Sales (`subtotal_paise` less `SALES_RETURN` `subtotal_paise`), excluding GST, freight, and opening/carry-forward balances.
4. **Partial/missing unit costs presented misleading final profit** — [engine.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/engine.rs), [AnalyticsPage.tsx](file:///Users/manthanjaiswal/Hisab-Desktop/src/pages/AnalyticsPage.tsx), [report_exports.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/report_exports.rs)  
   Fixed `transactions.gross_profit_paise` to store `0` unless `costed_lines == total_lines`, and explicitly disclosed `Incomplete — Missing Unit Cost` in Business Analysis UI, PDF, and XLSX exports whenever `!has_complete_cost_data`.
5. **`trend_data` and `top_products` GST/bill-discount/COGS mismatches** — [analytics.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/analytics.rs)  
   Fixed `top_products` to allocate `bill_discount_paise` proportionally per transaction and deduct `SALES_RETURN` items; fixed `trend_data` to compute ex-GST net sales minus recorded COGS and operating expenses.
6. **`PaymentsPage` & Register summary/export historical mismatches** — [ledger.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/ledger.rs), [report_exports.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/services/report_exports.rs)  
   Corrected `payments_register` filtering (`PAYMENT_RECEIVED` / `PAYMENT_GIVEN`) and `net_cashflow_paise` inclusion of `historical_receipts_paise - historical_disbursements_paise`, and updated Sales/Payments register PDF & XLSX exports to reflect historical totals and `Sales Return` labels.
7. **Schema v12 migration idempotency for legacy schema-7 restore edge case** — [db.rs](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/src/db.rs), [012_hisab_accounting_audit_fixes.sql](file:///Users/manthanjaiswal/Hisab-Desktop/src-tauri/migrations/012_hisab_accounting_audit_fixes.sql)  
   Used a shared `ensure_col` `PRAGMA table_info(...)` guard in `db::run_migrations` so partial/legacy schema restores never fail with `duplicate column name: received_kind`.

---

## 4. Test & Verification Results

### A. Frontend TypeScript & Vitest Suite
Command: `pnpm run typecheck && pnpm test`
- `tsc --noEmit`: **0 errors**
- Vitest (`3` files, `33` tests): **33 passed, 0 failed**
  - `tests/qa-ipc.test.ts`: `3` passed
  - `tests/auth.test.tsx`: `3` passed
  - `tests/frontend.test.tsx`: `27` passed (including audit UI tests)

### B. Rust Backend Release Suite (`--release --test-threads=1 --skip randomized_100k_lifecycle_stress`)
All `12` test targets passed with **95 passed, 0 failed, 1 intentionally filtered (`randomized_100k_lifecycle_stress`)**:

| Test Target | Passed | Failed | Filtered | Notes |
| --- | ---: | ---: | ---: | --- |
| `src/lib.rs` (unit tests) | 14 | 0 | 0 | Crypto, restore fault recovery, PDF, retention, balance snapshots |
| `hisab_accounting_audit` | 4 | 0 | 0 | 1,000-fan accrual/cashflow, GST/returns, partial cost, cross-FY/carry-forward |
| `hisab_attachment_compression` | 3 | 0 | 0 | Deduplication, blob compression, schema-7 backup restore |
| `hisab_backup_retention` | 6 | 0 | 0 | Local & retention policies |
| `hisab_cloud_backup_recovery` | 11 | 0 | 0 | Google Drive / R2 / crypto recovery parity |
| `hisab_exports_and_pdf_parity` | 4 | 0 | 0 | PDF/XLSX export validity & register parity |
| `hisab_isolation_and_security` | 8 | 0 | 0 | Auth, PIN, tenant/path isolation |
| `hisab_payroll_attendance_upgrade` | 12 | 0 | 0 | Daily/monthly attendance accrual, wage rates, advances |
| `hisab_simplified_ledger_acceptance` | 7 | 0 | 0 | Carry Forward Balance, cutoff cleanup, statutory archive |
| `hisab_smart_data_management` | 6 | 0 | 0 | Data cleanup, expense payment-day cash, shared receipts |
| `hisab_transactions_and_reconciliation` | 5 | 0 | 0 | Reversals, accrual P&L vs cashflow, non-COGS purchases |
| `hisab_unified_lifecycle_validation` | 15 | 0 | 1 | `randomized_100k_lifecycle_stress` filtered for release fast-gate |

### C. Windows x64 Build & Live VM WebView2 Acceptance Test
- **NSIS Installer:** `Hisab_1.0.0_x64-setup.exe` (`6,155,771` bytes / `5.87 MiB`, SHA-256 `5cf242f28815ea214adfc33f6ff1aede2213e6a410c312864e9bea1dab6eb0f1`), installed `hisab-desktop.exe` (`24,422,912` bytes) on Windows 11 VM (`manth` interactive session).
- **Live Isolated Acceptance (`HISAB_FORBID_DEFAULT_DATA_DIR=1`, `HISAB_SECRET_BACKEND=memory`, CDP WebView2):**
  - Seeded isolated **Schema v11** SQLite database -> verified clean startup migration to **Schema v12** & login (`LOGGED_IN_OK`).
  - Drove full React UI end-to-end for **1,000 Fans** (`SALE_1000_FANS_OK`, `PAYMENT_300K_OK`, `EXPENSE_20K_OK`, `PAYROLL_10K_OK`): verified Dashboard (`5,50,000`, `2,50,000`, `2,70,000`), Overview (`Net Revenue`, no `Sales + Recoveries`, Trial Balance `Balanced`), P&L (`5,50,000`, `50,000`, `20,000`), Cash Flow (`2,70,000`).
  - Executed next-day ₹2,50,000 payment recovery: verified P&L revenue/gross/net profit unchanged and Cash Flow updated to `5,20,000` (`STEP_RECOVERY_INVARIANCE`).
  - Entered `sales_return` (`100` units @ ₹550, cost ₹500) + uncosted sale (`1` unit @ ₹1,000): verified UI displayed `Incomplete` unit-cost warning and ₹55,000 `Sales Return` deduction (`STEP_RETURN_AND_INCOMPLETE`).
  - Removed all temporary QA data and scheduled tasks cleanly (`CLEANUP_OK: exists=False`).

---

## 5. Remaining Limitations & Operational Notes

1. **Legacy pre-v12 `Product Received` records:** Existing `Product Received` transactions created before Schema v12 have `received_kind = NULL` and continue to be treated as inventory purchases (`PURCHASE`), never retroactively reclassified as `SALES_RETURN` or `COGS`. Any past sales return recorded before Schema v12 would need a reversing entry or fresh `Sales Return from Customer` transaction to adjust revenue/returns.
2. **Unsigned Windows installer:** Built from macOS via `cargo-xwin` (`x86_64-pc-windows-msvc`), so `Hisab_1.0.0_x64-setup.exe` is unsigned (SmartScreen prompt on Windows until Authenticode-signed on a Windows host).
3. **VM emulation & filtered stress benchmark:** Live Windows acceptance testing ran on a Windows 11 ARM VM with x64 emulation rather than bare-metal x86_64 Windows hardware, and the long-running `randomized_100k_lifecycle_stress` benchmark test was skipped during the release test pass.
