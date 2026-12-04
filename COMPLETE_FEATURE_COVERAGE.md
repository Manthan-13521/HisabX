# AquaSync Business Desktop V1.4 — Complete Feature & Verification Coverage

**Build Verified:** Commit `3b77969` (`AquaSync Business Desktop v1.4.0`, schema v8, Windows 11 ARM64 + Rust/Vitest)

| # | Route / Subsystem | Coverage Method | Key Scenarios Verified | Status |
|---|---|---|---|---|
| 1 | Login & Session Vault (`/`, `auth.rs`) | Vitest + Rust (`core_suite`, `security_audit_suite`) + Live Windows UI | Argon2id login (`business`/`6250`), RAM-only token, 5-attempt 60s UI lockout + recovery, `change_password` lockout + session revocation | **PASS** |
| 2 | Dashboard (`/dashboard`) | Vitest + Live Windows UI | KPI cards (`₹0.00` on fresh reset; live sales/cogs/stock/receivables/payables when active) | **PASS** |
| 3 | Customers & Detail (`/customers`, `/customers/:id`) | Vitest + Rust + Live Windows UI | Customer creation, detail route navigation, PDF/Excel export, pagination overflow guard | **PASS** |
| 4 | Sales (`/sales`, `engine.rs`) | Vitest + Rust + Live Windows UI | Multi-line SKU sale, COGS/profit calculation, receipt PDF upload & `AttachmentViewer`, P3-UI-03 rate autofill protection | **PASS** |
| 5 | Orders (`/orders`, `orders.rs`) | Vitest + Rust + Live Windows UI | Reservation, dispatch overflow-safe bill calculation, cancel keeping advance credit (`OrdersPage` option) or cash refund | **PASS** |
| 6 | Purchases (`/purchases`, `engine.rs`) | Vitest + Rust + Live Windows UI | Purchase stock-in, proportional freight clamping, negative-stock deficit settlement COGS/Inventory GL split | **PASS** |
| 7 | Purchase Planner (`planning.rs`) | Vitest + Live CLI (`planning generate`) + Live UI route | Shortages, BOM component rollup, purchase draft creation, route latency `319ms` | **PASS** |
| 8 | Suppliers (`/suppliers`) | Live Windows UI + CLI (`suppliers search`) | Supplier creation (`Daybreak Mills`), role assignment, balance tracking | **PASS** |
| 9 | Sales & Purchase Returns (`/returns`, `engine.rs`) | Vitest + Rust (`v1_2_suite`, `v1_3_suite`, `security_audit_suite`) | Usable/damaged sales returns, purchase returns, sequential multi-row return reversals clearing `returned_qty_milli` accurately | **PASS** |
| 10 | Expenses (`/expenses`, `expenses.rs`) | Vitest + Live Windows UI + CLI approval | Category validation, pagination bounds, error propagation on journal reversal | **PASS** |
| 11 | Payments (`/payments`) | Vitest + Rust + Live Windows UI | Receipt/payment ledger balance updates and cash/bank GL postings | **PASS** |
| 12 | Labour & Fleet (`/labour`, `labour.rs`) | Vitest + Rust (`core_suite`, `security_audit_suite`) | Attendance snapshot, overflow-safe half-day wages, `is_reversed = 0` wage exclusion | **PASS** |
| 13 | Manufacturing (`/manufacturing`, `manufacturing.rs`) | Vitest + Rust + Live Windows UI | BOM creation (`Pump Assembly Sec`), `PRODUCE_NOW` & WIP completion costing | **PASS** |
| 14 | Stock & Cost Analysis (`/stock`, `inventory.rs`, `cost_analysis.rs`) | Vitest + Rust + Live Windows UI + CLI (`cost-analysis --item-id`) | Stock creation, P3-UI-02 early inner modal focus, transactional v2 metadata updates | **PASS** |
| 15 | Accounting (`/accounts`, `accounting.rs`) | Vitest + Rust + Live Windows UI + CLI | Trial Balance (`Debits = Credits ✓`) and Balance Sheet (`Balanced ✓`) with zero drift | **PASS** |
| 16 | Analytics (`/analytics`) | Vitest + Live Windows UI | FY analytics route (`326ms`), zero console/page errors | **PASS** |
| 17 | Invoices (`/invoice`, `exports.rs`) | Vitest + Rust + Live Windows UI | Custom invoice number (`INV-CUSTOM-*`) preserves `invoice_next_seq`, GST `0..=10_000` validation, duplicate number & `sale_transaction_id` rejection | **PASS** |
| 18 | AI Approvals (`/approvals`, `proposals.rs`, `aquasync-agent.exe`) | Rust (`v1_1_suite`, `security_audit_suite`) + Live UI & CLI | Read-scope block, `desktop-ui` anti-spoof, `CreatePurchase` attachment hash capture, payload tamper & stale precondition rejection, UI approve & apply | **PASS** |
| 19 | Business Health (`/health`, `health.rs`) | Vitest + Rust + Live CLI (`health scan`) | Live scan `ok: true`, zero unbalanced entries, zero subledger mismatches | **PASS** |
| 20 | Settings, Backup, Shortcuts & PDF Viewer (`/settings`, F1, Ctrl+K) | Vitest + Rust + Live Windows UI | Corrupt backup disabled in Restore UI, F1 Help & Ctrl+K QuickNav, `AttachmentViewer` PDF `<iframe>` rendering under `object-src 'none'`, React Query cache cleared on `logout()` | **PASS** |
