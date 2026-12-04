# Hisab Desktop — System Architecture

## 1. Overview & Design Philosophy

**Hisab** (`Hisab — Business Made Simple`, identifier `com.hisab.business`, version `1.0.0`) is a standalone, 100% offline desktop accounting application derived from the verified AquaSync Business Desktop baseline (`350367573691f29294153e1e901bac2cdbf72ec9`). It preserves AquaSync's proven integer-precision arithmetic, double-entry general ledger, SQLite WAL persistence, crash-safe backup/restore state machine, and deterministic A4 PDF/XLSX export engines while eliminating inventory, manufacturing, BOM, purchase planning, warehouse, order, dispatch, and separate supplier modules.

---

## 2. Technology Stack

| Layer | Technology | Role |
| :--- | :--- | :--- |
| **Desktop Shell** | Tauri v2 (`tauri`) | Sandboxed webview, strict CSP, IPC command bridge (`src-tauri/src/lib.rs`) |
| **Backend Core** | Rust (Edition 2021) | Business logic, accounting engine, SQLite access, auth, backup/restore, PDF/XLSX rendering |
| **Database** | Embedded SQLite (`rusqlite 0.43`, WAL, `FOREIGN_KEYS = ON`) | ACID transactions, normalized tables, double-entry `journal_entries`/`journal_lines` |
| **Security & Auth** | Argon2id (`argon2`), SHA-256 (`sha2`), 256-bit in-memory tokens | Local credential vault, account lockout (`5` failures → `300s`), session idle expiry |
| **PDF & Excel Engine** | `pdf-writer 0.15` (A4 `595.2756 × 841.8898` pt, Helvetica), `rust_xlsxwriter 0.100` | Pixel-matched A4 statements, GST/Non-GST invoices, multi-sheet Excel workbooks |
| **Frontend UI** | React 19 + TypeScript 5.8 + Tailwind CSS v4 | 9 streamlined navigation views + login + customer detail ledger |
| **State & Routing** | `@tanstack/react-query 5`, `react-router-dom 7` (`HashRouter`) | Cached IPC queries, immediate invalidation after mutations |

---

## 3. Process & Isolation Boundaries

Hisab guarantees **complete runtime, storage, and build isolation** from AquaSync:

- **Application Identity**: `productName = "Hisab"`, bundle ID `com.hisab.business`, binary `hisab-desktop`.
- **Storage Layout** (resolved via `HISAB_DATA_DIR` override or OS Tauri app-data dir for `com.hisab.business`):
  - `data/hisab.db` (+ `-wal` / `-shm` initialized on boot, `.hisab-initialized` marker).
  - `.hisab-dataset.lock` (advisory exclusive/shared flock preventing concurrent writes to the same dataset).
  - `attachments/` (content-addressed SHA-256 staging → committed → quarantined receipt/logo storage with magic-byte validation).
  - `backups/` (zipped `.zip` archives with `hisab_backup_*` prefix and `app_id: "hisab"` inside `manifest.json`).
  - `logs/` (startup diagnostics and recovery audit trail).
- **Backup Domain Separation**: `backup.rs` explicitly validates `manifest.app_id == "hisab"` and verifies SHA-256 integrity of `data/hisab.db` and every committed attachment before touching live data. AquaSync backups (`app_id: "aquasync"`) are rejected fail-closed.

---

## 4. Precision Integer Arithmetic

Zero floating-point numbers are ever used for monetary, quantity, or tax calculations:

- **Money (`*_paise`)**: `i64` where `₹1.00 = 100 paise`.
- **Quantities (`qty_milli`)**: `i64` where `1.000 unit = 1000 milli-units`.
- **Tax / GST Rates (`*_bps`)**: `i64` basis points where `1% = 100 bps`, `18% = 1800 bps`.
- **Rounding**: Half-up integer rounding `(qty_milli * price_paise + 500) / 1000` (backend `engine.rs::calc_line_amount_paise` mirrors frontend `ipc.ts::calcLineAmountPaise`).

---

## 5. Module Topology (`src-tauri/src/` & `src/`)

### Backend (`src-tauri/src/`)
- `db.rs` / `migrations/001_hisab_initial.sql`: Schema boot, `PRAGMA integrity_check` + `foreign_key_check`, seed chart of accounts & default categories.
- `state.rs` / `dataset_lock.rs`: AppState mutex/pool management, crash-recovery markers (`.hisab-restore-staging`, `.hisab-restore-pending`, `.hisab-restore-prebackup`).
- `auth.rs` / `shortcuts.rs`: Argon2id auth, rate-limit lockout, session lifecycle, configurable 9-page keyboard shortcuts.
- `storage.rs`: Content-addressed attachment storage (magic-byte verified JPEG/PNG/PDF, thumbnail generation, quarantine cleanup).
- `backup.rs` / `restore_fault_tests.rs`: Atomic ZIP backup, fail-closed restore across 13 fault-injection points, live DB + attachment replacement.
- `services/`:
  - `accounting.rs`: Double-entry GL posting engine, reversing entries, Trial Balance computation.
  - `customers.rs`: Unified Customer party profile, opening balances (receivable `+` or payable `-`), live balance summary & filterable queries.
  - `product_catalog.rs`: Lightweight reusable product name catalog (autocomplete, default unit/rate/optional direct cost/HSN/GST — zero inventory quantities).
  - `engine.rs`: Sale (`sent` / `received`) multi-item posting, inline partial/full payments, adjustments, atomic transaction reversal, idempotency keys.
  - `ledger.rs`: Standalone `Payment Received` & `Payment Given` creation, filters, register summary, receipt linking.
  - `expenses.rs`: Custom & system expense categories, paid/unpaid status, `Mark Paid` settlement (without P&L double counting), expense reversal.
  - `labour.rs`: Daily (`DAILY`) & Monthly (`MONTHLY`) worker roster, attendance (`present`, `half_day`, `absent` + overtime), advances, salary payouts, 3-month statement.
  - `analytics.rs`: Dashboard totals & Analysis 7-tab metrics (Accrual P&L with explicit uncosted-line disclosure, actual Cash Flow, Customer Balances, Payroll, Expenses, Sales Analysis).
  - `health.rs`: Live customer-balance reconciliation vs posted transactions (`reconcile_and_check_balances`) and diagnostics.
  - `pdf.rs`, `exports.rs`, `customer_export.rs`, `report_exports.rs`: Low-level `pdf-writer` helpers, Customers/Invoice PDFs, Customer Ledger 7-column PDF/XLSX, Sales/Payments/Expenses/Payroll/Worker/Analysis PDF/XLSX, Full JSON export.

### Frontend (`src/`)
- Strictly 9 navigation items in `AppShell.tsx` + `LoginPage.tsx` + `CustomerDetailPage.tsx`:
  1. `Dashboard` (`/dashboard`)
  2. `Customers` (`/customers`, detail at `/customers/:customerId`)
  3. `Sales` (`/sales`)
  4. `Payments` (`/payments`)
  5. `Expenses` (`/expenses`)
  6. `Payroll` (`/labour`)
  7. `Invoices` (`/invoice`)
  8. `Analysis` (`/analytics`)
  9. `Business Settings` (`/settings`)
- Shared UI helpers: `Modal.tsx` (native HTML `<dialog>` with unsaved-changes discard guard), `ledgerDisplay.ts` (multi-item row expansion without duplicating transaction totals & dash placeholders on payment-only entries), `shortcuts.tsx`, `QuickNavModal.tsx`, `ProductSearchSelect.tsx`, `CustomerSearchSelect.tsx`.
