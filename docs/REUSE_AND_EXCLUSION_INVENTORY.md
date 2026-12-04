# Hisab — Reuse & Exclusion Inventory

- **Source Baseline**: AquaSync Business Desktop (`git commit 350367573691f29294153e1e901bac2cdbf72ec9`), imported on `main` at baseline commit `441428c`.
- **Target Application**: **Hisab Desktop V1.0.0** (`com.hisab.business`), completely isolated from AquaSync source, binaries, and datasets.

---

## 1. Reused & Adapted Subsystems (Backend Rust)

| AquaSync Source | Hisab Status | Adaptation Summary |
| :--- | :--- | :--- |
| `src-tauri/src/auth.rs` | Reused & Cleaned | Preserved Argon2id hashing, lockout timing, SHA-256 session tokens, PIN change; stripped `agent_sessions` & AI CLI token endpoints. |
| `src-tauri/src/backup.rs` | Reused & Isolated | Preserved atomic ZIP backup, SHA-256 manifest verification, crash-safe restore stages; changed prefix to `hisab_backup_` and enforced `app_id == "hisab"` (rejecting `aquasync`). |
| `src-tauri/src/dataset_lock.rs` / `state.rs` / `db.rs` | Reused & Isolated | Renamed lock to `.hisab-dataset.lock`, DB to `data/hisab.db`, markers to `.hisab-restore-*` / `.hisab-initialized`, reset `SCHEMA_VERSION = 1` with clean initial SQLite migration. |
| `src-tauri/src/storage.rs` | Reused Intact | Preserved SHA-256 content-addressed staging/commit/quarantine storage, PNG/JPEG/PDF magic-byte verification, thumbnail generation. |
| `src-tauri/src/services/accounting.rs` | Reused & Streamlined | Preserved double-entry GL engine, reversal postings, and `TrialBalance` checks across Sales, Payments, Expenses, Payroll. Removed inventory/manufacturing/supplier GL accounts. |
| `src-tauri/src/services/customers.rs` | Reused & Unified | Unified receivable and payable tracking per party (`Product Sent`, `Product Received`, `Payment Received`, `Payment Given`, `Opening Balance`, `Adjustment`). |
| `src-tauri/src/services/engine.rs` | Adapted | Streamlined to Product Sent & Product Received multi-item sales without stock movement / FIFO deduction hooks; added optional unit direct-cost annotation (`cost_status`). |
| `src-tauri/src/services/ledger.rs` | Reused & Adapted | Customer payment posting (`received` / `paid`), filterable register, inline payment deduplication helpers. |
| `src-tauri/src/services/expenses.rs` | Adapted | Added customizable `expense_categories`, Paid vs Unpaid workflow, and `mark_expense_paid` without double-counting accrual expense in P&L. |
| `src-tauri/src/services/labour.rs` | Reused Intact | Preserved Daily & Monthly payroll calculation, attendance tracking, advances, bonus/overtime/deductions, and Payout vs Earned expense accounting. |
| `src-tauri/src/services/analytics.rs` | Rewritten for Hisab | Accrual P&L (`ProfitAndLossReport`) strictly separated from actual Cash Flow (`CashFlowReport`), explicit missing direct-cost completeness disclosure, unified customer balance summary. |
| `src-tauri/src/services/health.rs` | Reused & Simplified | Reconciles `customers` cached balances vs `transactions` sums without stock checks. |
| `src-tauri/src/services/pdf.rs` | Reused Intact | Preserved `pdf-writer 0.15` A4 (`595.2756 × 841.8898` pt) Helvetica layout engine; branded creator to `"Hisab Desktop"`. |
| `src-tauri/src/services/exports.rs` | Adapted | Rebuilt for Hisab (`friendly_tx_label`, normalized `invoices` + `invoice_items`, GST Tax Invoice & Non-GST Bill of Supply, linked-to-sale non-duplicating invoices, full JSON export). |
| `src-tauri/src/services/customer_export.rs` | Rewritten for Hisab | Redesigned Customer Ledger PDF & XLSX with 6 clean export columns (`Date | Transaction Type | Particulars / Product | Qty | Unit Price | Total`), multi-item separation, payment dashes, combinable filters. |
| `src-tauri/src/services/report_exports.rs` | Written for Hisab | Unified PDF & XLSX generator for Sales Register, Payments Register, Expenses Register, Payroll Register, Worker Statements, and all 7 Analysis tabs. |
| *(New)* `src-tauri/src/services/product_catalog.rs` | New Service | Lightweight reusable product catalog (autocomplete, default price/unit/optional direct cost/HSN/GST) with zero inventory tracking. |

---

## 2. Reused & Simplified Frontend (`src/`)

| Component / Page | Hisab Status | Notes |
| :--- | :--- | :--- |
| `src/components/Modal.tsx` | Upgraded | Upgraded to native HTML `<dialog>` (`showModal()`, `closedby`, `aria-labelledby`, unsaved-changes discard warning). |
| `src/components/AppShell.tsx`, `QuickNavModal.tsx`, `ShortcutHelpModal.tsx` | Simplified | Strictly limited to the 9 Hisab primary destinations (`Dashboard`, `Customers`, `Sales`, `Payments`, `Expenses`, `Payroll`, `Invoices`, `Analysis`, `Business Settings`). |
| `src/lib/ipc.ts`, `src/lib/ledgerDisplay.ts` | Adapted | Integer arithmetic helpers + 7-column Customer Detail ledger expansion logic (`Date | Transaction Type | Particulars / Product | Qty | Unit Price | Total | Receipt`). |
| 9 Page Components (`DashboardPage`, `CustomersPage`, `CustomerDetailPage`, `SalesPage`, `PaymentsPage`, `ExpensesPage`, `LabourPage`, `InvoicePage`, `AnalyticsPage`, `SettingsPage`, `LoginPage`) | Rebuilt / Adapted | Compact modern styling consistent across every page, keyboard shortcuts, desktop responsiveness, receipt previews, PDF & Excel export buttons. |

---

## 3. Completely Excluded Modules (Removed & Verified Absent)

- `src-tauri/src/proposals.rs` & AI agent session CLI (`aquasync-agent`)
- `src-tauri/src/services/inventory.rs`, `stock_verify.rs`, `manufacturing.rs`, `orders.rs`, `planning.rs`, `costing.rs`, `pricing.rs`, `cost_analysis.rs`
- All supplier-only backend tables & frontend pages (`SuppliersPage.tsx`)
- `StockPage.tsx`, `PurchasesPage.tsx`, `ReturnsPage.tsx`, `ManufacturingPage.tsx`, `OrdersPage.tsx`, `AccountsPage.tsx`, `BusinessHealthPage.tsx`, `ApprovalsPage.tsx`
- All Enterprise ERP workflows: BOMs, WIP, warehouses, FIFO batches/allocations, purchase planning, dispatch manifests, manual Journal Entry UI, and AI approval queues.
