# AquaSync Business Desktop V1.4 — Runtime & Automated Test Results

**Commit Tested:** `3b77969` (`v1.4-cost-planning`)

---

## 1. Automated Unit, Integration & Frontend Test Results

| Suite | Command | Result | Details |
|---|---|---|---|
| **TypeScript Typecheck** | `pnpm exec tsc --noEmit` | **PASS** | Exit code `0` |
| **Frontend Vitest Suite** | `pnpm test` (`vitest run`) | **24 / 24 PASS** | `2.71s`; includes `AuthProvider` React Query cache clear on `logout()`, P3-UI-01/02/03 focus & price autofill guards, and all V1.0–V1.4 UI suites |
| **Rust Unit Tests (`src/lib.rs`)** | `cargo test --lib --tests` | **5 / 5 PASS** | Costing precision (FIFO, MWA, half-up rounding, zero-stock, full sellout drift) |
| **Rust Core Suite** | `tests/core_suite.rs` | **20 / 20 PASS** | Auth lockout, GST/precision, IST calendar, backups, attachments, payroll, SQLi/traversal |
| **Rust Security Audit Suite (New)** | `tests/security_audit_suite.rs` | **5 / 5 PASS** | Negative-stock deficit GL split, multi-row sales return reversal, custom invoice seq & GST bounds, proposal tamper / purchase attachment SHA / stale preconditions, `change_password` lockout, storage/backup symlinks & size caps, pagination overflow, reversed labour wage exclusion |
| **Rust V1.1 AI & Proposals Suite** | `tests/v1_1_suite.rs` | **7 / 7 PASS** | Migration, prohibited ops, receipt batch, ambiguous verification, replay/tamper/expiry/scopes, CLI contract |
| **Rust V1.2 Accounting & Costing Suite** | `tests/v1_2_suite.rs` | **7 / 7 PASS** | FIFO, MWA, landed cost, returns, GST mutual exclusion, 1:1 linked invoice gate, labour rate snapshots |
| **Rust V1.3 ERP Suite** | `tests/v1_3_suite.rs` | **5 / 5 PASS** | Manufacturing BOM/WIP, orders/reservations, stock verification, health scan, CLI parity |
| **Rust V1.4 Cost & MRP Suite** | `tests/v1_4_suite.rs` | **6 / 6 PASS** (`1` ignored) | `bench_v1_4_scale_normal_100k_and_3m` is `#[ignore]`d micro-benchmark; all 6 functional/WAL/CLI/MRP tests passed |

**Total Automated Non-Ignored Tests Passed After Final Edit:** **79 / 79** (`55` Rust + `24` Vitest), `0` failed, `0` warnings.

---

## 2. Live Windows 11 ARM Runtime, CLI & SQLite Verification (`v14_sec_test`)

Executed on Windows 11 ARM (UTM) against isolated `AQUASYNC_DATA_DIR=C:\Users\manth\Desktop\v14_sec_test\data_dir`:

- **Runtime Security & Token Isolation:** `localStorage` = `[]`, `sessionStorage` = `[]`, `opener` plugin global = `false`, inline `<script>` injection blocked (`inlineScriptBlocked: true` under `script-src` CSP). Zero unexpected console errors or uncaught `pageErrors`.
- **UI Account Lockout (`60s` escalation):** 5 wrong passwords locked the account, valid password remained blocked during the lockout window, and login succeeded cleanly after lockout expiry.
- **Navigation Latencies & Focus Guards:** All `18` top-level routes (`308ms`–`349ms`), `/customers/:id` detail route, `F1` Help, `Ctrl+K` QuickNav, and `P3-UI-02` early SKU inner focus passed.
- **Business Transactions, PDF Viewer & Exports:** Supplier, Customer, Raw Material, Finished Good, BOM Recipe, Production Batch, Purchase, Sale with uploaded `test_receipt.pdf`, `AttachmentViewer` modal rendering (`iframe=1, object=0` under `object-src 'none'`), custom invoice download (`invoice_INV-CUSTOM-95191.pdf`) leaving `INV-0001` sequence unchanged, and `aquasync_customers.pdf` export all succeeded.
- **Adversarial CLI (`aquasync-agent.exe`):**
  - Session file verified in `data_dir\.aquasync_agent_session` (absent from `logs\`).
  - `--scope read` blocked on `proposals create` (`FORBIDDEN`).
  - `"agentSource": "desktop-ui"` blocked by CLI & backend (`Validation`).
  - `CreatePurchase` proposal populated `preview.attachmentInspection.sha256`.
  - Unapproved CLI `proposals approve` / `proposals apply` rejected.
  - Windows `mklink` symlink `sym_prop.json` rejected (`"Validation error: Proposal file must be a regular non-symlink file"`).
  - Corrupt backup folder disabled `Restore` button on `/settings`.
- **Memory, Handles & Graceful Exit WAL Recovery:**
  - Process sample start -> end: Desktop `36.92 MB` (`330` handles) -> `25.83 MB` (`326` handles); WebView2 `743.29 MB` (`12` procs) -> `819.84 MB` (`13` procs).
  - `CloseMainWindow()` graceful exit: `CLOSED=True WAL_BYTES=0`; `Daybreak Retail` persisted after restart.
- **Isolated Test DB SQLite Diagnostics (`v14_sec_test.db`):**
  - `PRAGMA integrity_check`: `ok`
  - `PRAGMA foreign_key_check`: `0` violations
  - `PRAGMA journal_mode`: `wal`
  - `customers=2`, `inventory_items=2`, `transactions=8`, `journal_entries=12`, `unbalanced_entries=0`, `SUM(debit_paise) = 1257500 = SUM(credit_paise)`.
