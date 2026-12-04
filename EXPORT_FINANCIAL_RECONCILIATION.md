# AquaSync V1.4 — Universal Report Export Financial Reconciliation & Verification

**Assessment Date:** 2026-12-03 IST  
**Backend Implementation:** `src-tauri/src/services/report_exports.rs` (`3,629` lines), `src-tauri/src/services/customer_export.rs`, `src-tauri/src/services/pdf.rs` (`pdf-writer 0.15`), `rust_xlsxwriter 0.100.0`  
**Regression Evidence:**
- `src-tauri/tests/v1_4_suite.rs::test_v1_4_universal_report_exports_and_financial_reconciliation` (**PASS** under SQLite `PRAGMA query_only = ON`)
- `tests/frontend.test.tsx` (`26/26` PASS, including `invokes un-paginated PDF and Excel exports across all remaining ERP modules`)
- Live installed Windows 11 ARM64 CFG binary acceptance (`scratch/p8_windows_exports_result.json`, **`"passed": true`**, `14/14` live UI XLSX+PDF download flows verified with `504b0304` ZIP & `%PDF-` magic headers + `15` `perf_large` ~`186 MB` DB timings)

---

## 1. Automated Read-Only Reconciliation Matrix (`v1_4_suite.rs`)

All exporters execute inside `PRAGMA query_only = ON` regression checks, ensuring zero database side effects (`accounts` seeding/posting never runs during report reads).

| Export Target | Verified Invariant & Cross-Module Tie-Out | Visual & XML Inspection Result |
|---|---|---|
| **Suppliers Summary** (`cmd_export_suppliers_*`) | Un-paginated vendor listing (`Copper Winding Vendors` + `SECRET HIDDEN VENDOR`): Total Bought `Rs. 36,050.00`, Paid `Rs. 9,550.00`, Total Balance To Pay `Rs. 24,600.00` = `GL 2000 Supplier Payables`. | `suppliers_summary.pdf.png` crisp layout; `11` numeric XLSX cells. |
| **Supplier Statement** (`cmd_export_supplier_history_*`) | Date-filtered range carries forward pre-period payable (`Rs. 15,000.00`) and settles at exact closing payable (`Rs. 21,600.00` = `24,600.00 - 3,000.00`); dual-sheet XLSX (`Summary` + `Supplier Statement`). | `supplier_history_lifetime.pdf.png` clean running balance column; `28` numeric/date XLSX cells. |
| **Sales Register** (`cmd_export_sales_register_*`) | Includes posted sales & line items (`INV-UNI-001` linked GST reference) while excluding both rows of reversed sale pairs (`is_reversed = 1`) from `Net Sales: Rs. 7,850.00` (`4` valid + `2` reversed listed, net excludes reversed). | `sales_register.pdf.png` clean GST/freight/profit columns; `31` numeric/date XLSX cells. |
| **Payments & Cashflow** (`cmd_export_payments_register_*`) | Triggers multi-page PDF pagination (`>35` entries, repeating table header on page 2+) and reconciles exact `Receipts (IN): Rs. 2,320.00` and `Disbursements (OUT): Rs. 9,550.00` (`Net Cashflow: -Rs. 7,230.00`). | `payments_register.pdf.png` clean multi-line refs; `110` numeric/date XLSX cells. |
| **Purchases Register** (`cmd_export_purchases_register_*`) | Un-paginated purchase bills + supplier payouts: `Purchase Bills: 3 | Supplier Payments: 1 | Total Billed: Rs. 36,050.00 | Total Paid: Rs. 9,550.00 | Net Payable Added: Rs. 26,500.00`. | `purchases_register.pdf.png` clean wrapping; `39` numeric/date XLSX cells. |
| **Inventory Valuation** (`cmd_export_inventory_summary_*`) | Covers `RAW_MATERIAL`, `COMPONENT`, `FINISHED_GOOD` (and all 8 backend item types): exact total valuation **`Rs. 29,607.94`** matches `GL 1200 Inventory Stock Asset` (`29,607.94`) to the exact paisa. | `inventory_summary.pdf.png` zero clipping; `22` numeric XLSX cells. |
| **Inventory Movements** (`cmd_export_inventory_movements_*`) | Un-paginated `STOCK_IN` / `STOCK_OUT` ledger (`+28/-10`, Closing Qty `18`, Value Net `Rs. 16,565.30`); 2-sheet XLSX (`Summary` + `Movements`). | `inventory_movements.pdf.png` clean; `43` numeric/date XLSX cells. |
| **Accounting (All 7 Views)** (`cmd_export_accounting_*`) | **Trial Balance:** Debits = Credits (`39,739.41`, `YES`); **P&L:** Net Revenue `Rs. 6,290.00`, COGS `Rs. 3,681.18`, Net Profit `Rs. 1,747.94`; **Balance Sheet:** Assets `Rs. 26,847.94` = `Liab (25,100.00) + Eq (0.00) + Profit (1,747.94)` = **`Rs. 26,847.94` (`Difference: Rs. 0.00`)**; **Cash Flow**, **Day Book**, **GL** (`acc_cash`), and **COA** all pass. | Inspected visual BS/P&L/TB PNGs after fixing `bs.total_liabilities_paise + bs.total_equity_and_profit_paise` in both PDF and XLSX; BS XLSX string & PDF totals tie out to `26,847.94`. |
| **Orders Register** (`cmd_export_orders_*`) | Lists all orders (`ORD-20261115-0001` OPEN/CONFIRMED + `ORD-20261116-0002` CANCELLED) while excluding cancelled orders from `Total Value (Excl Cancelled): Rs. 6,400.00`, `Advances: Rs. 500.00`, `Remaining Backlog: Rs. 6,400.00`. | `orders_register.pdf.png` clean; `22` numeric/date XLSX cells. |
| **Returns Register** (`cmd_export_returns_*`) | Lists Sales Returns (`Credit: Rs. 1,560.00`) and Purchase Returns (`Credit: Rs. 1,900.00`), linked sale ID (`866cb8d1-81d`), condition flags, and stock cost impact (`Rs. 1,840.59`). | Fixed `"Purchase Ret."` column overlap visually caught on first render; `returns_register.pdf.png` clean; `8` numeric/date XLSX cells. |
| **Analytics & Profitability** (`cmd_export_analytics_*`) | Timeframe-aware KPI totals, Top Products / Profitability margins, Top Customers, Monthly Trends, Payment Methods (`4` XLSX sheets). | `analytics_fy.pdf.png` clean; `59` numeric XLSX cells. |

---

## 2. Live Windows 11 ARM64 Installed UI & `186 MB` Large-Dataset Acceptance (`p8_windows_exports_result.json`)

- **Target Binary:** Newly built CFG-hardened Windows 11 ARM64 installer (`arm64_setup` SHA-256 `27f441122ba6122b4758507a14ca3685b082df800db3c805209584b8da7df653`), installed into isolated temp directory with live `aquasync-agent.exe` AI proposal smoke test (`APPLIED`).
- **UI Downloads Verified (All `14` XLSX + PDF Pairs = `28` Browser Blob Captures):** Verified valid `504b030414` ZIP headers on all `14` XLSX downloads and `%PDF-` (`255044462d`) headers on all `14` PDF downloads (`customerHistory`, `suppliersSummary`, `supplierStatement`, `salesRegister`, `paymentsRegister`, `purchasesRegister`, `inventorySummary`, `inventoryMovements`, `accountingPnl`, `accountingBs`, `accountingTb`, `ordersRegister`, `returnsRegister`, `analytics`).
- **`perf_large` (`~186 MB` DB: `2,500` customers, `2,500` items, `90,000` sales, `60,000` payments, `90,000` movements) Report Timings:**

| Benchmark Call | Latency (`ms`) | Payload Size (`Bytes`) |
|---|---:|---:|
| `customerHistoryPdf` / `customerHistoryXlsx` | `16.8` / `17.4` | `73,092` / `19,236` |
| `suppliersPdf` / `suppliersXlsx` | `5.7` / `4.6` | `1,876` / `5,926` |
| `supplierHistoryPdf` | `4.4` | `3,224` |
| `salesRegisterPdfFiltered` / `salesRegisterXlsxFiltered` | `11.9` / `11.4` | `49,212` / `9,806` |
| `inventorySummaryPdf` / `inventorySummaryXlsx` (`2,500` SKUs) | `122.6` / `85.8` | `1,353,003` / `124,277` |
| `accountingTbPdf` / `accountingTbXlsx` | `5.8` / `5.1` | `3,725` / `6,135` |
| `accountingPnlPdf` / `accountingBsPdf` | `3.2` / `2.8` | `3,356` / `3,224` |
| `ordersPdf` | `5.0` | `3,263` |
| `analyticsPdf` (full-year `90,000`-sale aggregation) | `1,783.8` | `26,893` |

- **Shutdown & Data Integrity:** `forced: 0` (`CloseMainWindow` clean exit), `walBytes: 0`, `balanceMismatches: 0`, VM original install SHA-256 `06757d1f7274e176f34038c4385f133178c9d76f6e2fd219b6cf95fad2977360` untouched.
