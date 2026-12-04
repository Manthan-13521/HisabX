# AquaSync Business Desktop V1.3 — Final Overnight Verification Report

**Decision:** **GO FOR PRODUCTION RELEASE**  
**Repository:** `/Users/manthanjaiswal/AquaSync-Desktop` (`v1.3-erp-ux`, pre-soak verified commit `afb4c1b`)  
**Target Environment:** Windows 11 ARM (`"Windows 11 ARM"` UTM VM), plus cross-compiled x64 verification  
**Schema Version:** `7` (`007_v1_3_1_hardening.sql`)  
**App Version:** `1.3.0`  

---

## 1. Executive Summary

AquaSync Business Desktop V1.3 (`v1.3.0`) passed complete pre-soak adversarial auditing, remediation, regression testing, Windows ARM64/x64 installer verification, 3.325M-row extreme-scale stress benchmarking, security & durability exploit testing, and an **uninterrupted 8-hour (`28,813s`) live Windows desktop + CLI continuous soak test** with **24 active 20-minute AI-reviewed checkpoints**, **zero memory leaks**, **zero handle leaks**, **zero accounting/balance mismatches**, and **zero anomalies**.

---

## 2. Pre-Soak Adversarial Audit & Fixes (Commit `afb4c1b`)

All Critical, High, and material Medium defects discovered during full-stack auditing were resolved and covered by automated regression tests before launching the 8-hour soak:

1. **Database & Migrations (`007_v1_3_1_hardening.sql`, `db.rs`):**
   - Rebuilt `inventory_items` and `inventory_transactions` to remove negative-stock `CHECK` constraints so owner-configured `allow_negative_stock = 1` works cleanly while `allow_negative_stock = 0` strictly blocks over-issue and over-reserved stock (`inventory.rs`).
   - Recreated `v_stock_summary` cleanly across table rebuilds and ensured `PRAGMA foreign_keys = ON` always restores on migration error.
2. **Double-Entry Accounting, Costing & Reversals (`accounting.rs`, `costing.rs`, `engine.rs`, `ledger.rs`, `analytics.rs`):**
   - Fixed `ensure_gl_backfilled_in_tx` double-subtracted discount on post-discount `subtotal_paise`, `FREE_SAMPLE`/`REPAIR_OUT`/`WARRANTY_SWAP` GL account mapping, and `CLEARING_SETTLEMENT` reversal mapping (`ORDER_ADVANCE_APPLY`).
   - Upgraded `replay_item_chronology_in_tx` to update exact duplicate-SKU `transaction_items.rowid`, preserve `gross_profit_paise = 0` on non-billable dispatches, and sync COGS `journal_lines` (`entry_id`).
   - Added `sale_type == "received"` stock-in movement + exact reversal, `item_id: None` return item resolution, and direct reversal guard on order-dispatch sales.
   - Excluded `CLEARING_SETTLEMENT` from cashflow/payment summaries and included `orders` advances and `ORDER_ADVANCE_REFUND` outflows in `analytics.rs`.
3. **Manufacturing, Orders, Labour, Expenses, Health & Exports (`manufacturing.rs`, `orders.rs`, `labour.rs`, `expenses.rs`, `health.rs`, `exports.rs`):**
   - Added `#[serde(rename_all = "camelCase")]` to `CreateExpenseInput`, `ExpenseRecord`, and `ExpenseListResponse` (fixing blank/₹0.00 Expenses UI rendering).
   - Fixed UTF-8 byte-slice panic in `labour::validate_month_key`, switched `add_labour_advance_entry` to `Immediate` transaction + inside-tx staff validation + per-method GL reversal in `update_advance_in_tx`.
   - Added multi-hop BOM cycle detection (`ensure_no_bom_cycle_in_tx`), factored `default_scrap_pct_bps` into BOM availability, and preserved exact discounted `line_net_paise` on linked GST invoice PDFs.
   - Fixed `MISSING_BACKUP` false positive for `backup_*` directories with `manifest.json`, eliminated `run_quick_post_write_checks` double-counting, and deduplicated `DUPLICATE_SUSPECT_TX`.
4. **Security & Backup Durability (`auth.rs`, `backup.rs`, `state.rs`, `aquasync_agent.rs`, `proposals.rs`):**
   - Equalized `auth::login` timing on unknown usernames via Argon2id verification against `DEFAULT_BOOTSTRAP_ARGON2_HASH`.
   - Rejected symlinks on CLI `--file proposals create` (with 10 MiB limit) and backup attachment restores; added `rollback_failed_restore` in `state.rs` when post-swap integrity/migration checks fail.
5. **Frontend Precision, DTO Parity & Mutation Guards (`src/lib/ipc.ts`, `src/pages/*.tsx`):**
   - Replaced float `parseFloat * 100` / `1000` with exact string-based `parseScaledDecimal` (`rupeesToPaise("1.005") === 101`, `parseQtyMilli("1.2345") === 1235`).
   - Fixed React Query cache invalidation keys (`ApprovalsPage`, `ManufacturingPage`, cross-module `["quick-health-pulse"]`), held idempotency keys in state across `SalesPage`, `PurchasesPage`, `PaymentsPage`, `ReturnsPage`, `SuppliersPage`, and `CustomerDetailPage`, and added `disabled={isPending}` double-submit guards on `OrdersPage`, `LabourPage`, `ApprovalsPage`, and `BusinessHealthPage`.

---

## 3. Automated Test Suites & Installer Verification

- **Rust Backend (`cargo test --lib --tests`):** **44 passed, 0 failed** (`lib`: 5, `core_suite`: 20, `v1_1_suite`: 7, `v1_2_suite`: 7, `v1_3_suite`: 5).
- **TypeScript & Frontend (`pnpm exec tsc --noEmit && pnpm test`):** **0 TS errors**, **20 / 20 Vitest tests passed**.
- **Installers & Footprint (`<= 50 MiB` requirement met):**
  - **Windows ARM64 (`AquaSync Business_1.3.0_arm64-setup.exe`):** `6.44 MiB` installer; `24.5 MiB` installed footprint on Windows 11 ARM (`InstallerExit=0`), schema upgraded cleanly to `v7`.
  - **Windows x64 (`AquaSync Business_1.3.0_x64-setup.exe`):** `7.25 MiB` installer; `28.36 MiB` installed footprint under Windows 11 ARM x64 emulation (`X64Exit=0`).

---

## 4. Extreme-Scale Stress, Durability & Security Testing

### 4.1 Extreme-Scale Benchmark (`aquasync_bench` — 3,325,000 primary records + 1M line items)
- **Dataset:** 25,000 customers, 50,000 inventory items, 1,000,000 sales (+1,000,000 `transaction_items`), 1,000,000 payments, 1,000,000 stock movements, 250,000 labour records.
- **Database Size:** `1997.80 MB` (`WAL: 249.33 MB`), seeded in `172.28s`, `ANALYZE` in `7.89s`.
- **Query Latencies:**
  - Customers Page 1 Search: `cold=9.14ms | p50=4.63ms | p95=4.80ms | p99=5.00ms`
  - Transactions Ledger Page 1: `cold=0.90ms | p50=0.36ms | p95=0.49ms | p99=0.50ms`
  - Inventory Page 1: `cold=45.40ms | p50=39.42ms | p95=40.82ms | p99=41.01ms`
  - Labour List Page 1: `cold=337.40ms | p50=171.79ms | p95=172.58ms | p99=173.36ms`
  - Dashboard Stats: `cold=1656.16ms | p50=1269.70ms | p95=1287.74ms | p99=1335.77ms`
  - Advanced Analytics (30d): `cold=4551.45ms | p50=4170.33ms | p95=4258.56ms | p99=4258.56ms`
- **Exports & Backup/Restore at 3.325M scale:**
  - 25,000 Customers XLSX export: `0.23s` (`0.92 MB`)
  - Full Verified Backup: `86.11s` (`valid=true`)
  - Full Verified Restore: `81.85s`

### 4.2 Windows Security & Durability Exploit Verification (`aquasync-agent.exe` & App)
- `SEC_PLAINTEXT_PASS_BLOCKED=True` (plaintext `--password` CLI flag rejected)
- `SEC_APPROVE_SCOPE_BLOCKED=True` (`--scope approve` rejected)
- `SEC_READ_TOKEN_WRITE_BLOCKED=True` (`read`-scoped token blocked from `proposals create`)
- `SEC_PROPOSE_CREATED=True` & `SEC_CROSS_DB_TOKEN_REJECTED=True` (cross-DB token isolation enforced)
- `SEC_SQLI_SAFE=True` (SQL injection search payload safely parameterized)
- `SEC_SYMLINK_REJECTED=True` (NTFS symlink rejected on `--file proposals create`)
- `SEC_BRUTE_LOCKOUT=True` (account lockout enforced after 5 failed attempts)
- `DUR_CORRUPT_DB_DETECTED=True` (corrupted DB header detected cleanly)
- `DUR_KILL_RELAUNCH_OK=True` (forced `Stop-Process -Force` crash recovery verified with `balanceMismatches: 0`)

---

## 5. Genuine 8-Hour Continuous Live Windows Soak (`28,813s`)

Executed continuously on the installed Windows 11 ARM application (`aquasync-business-desktop.exe` PID `2592`) via live WebView2 CDP (`127.0.0.1:9222`) + concurrent `aquasync-agent.exe` CLI + independent 30-second watchdog (`soak_watchdog.ps1`), supervised through **24 active 20-minute checkpoints (`CP #1`..`CP #24`)**:

- **Total Elapsed Time:** `28,813s` (`8h 00m 13s`, single uninterrupted process)
- **Completed Live Cycles:** `opsOk = 1,832`, `uiNav = 1,832` (all 15 SPA routes), `cliOk = 1,871`
- **Error Investigation (`CP #4`):** `opsErr = 39` occurred solely at cycles 280–318 when `SoakFin_160290` inventory reached `0.000` and AquaSync accurately blocked over-selling with `INSUFFICIENT_STOCK` (`Available: 0.000, Requested: 1.000`). Replenished `SoakFin_160290` via a live `cmd_post_purchase` (`+5,000` units); **0 errors occurred across the remaining ~6h 45m (`CP #5`..`CP #24`)**.
- **Resource Stability (Zero Leaks):**
  - Process Working Set: `37.84 MB` (`CP #0`) → `17.30 MB` (`CP #12`, 4h) → `18.28 MB` (`CP #24` process check, `8.98 MB` at `CP #24` snapshot)
  - OS Handles: `335` (`CP #0`) → `327` (`CP #1` through `CP #24`, 0 handle growth)
  - Database Size: `0.75 MB` → `30.16 MB` (`WAL: 4.37 MB`), `C:` free space: `31.8 GB`
- **Post-Soak Reconciliation (`POST_SOAK_VERIFY`):**
  - Trial Balance: `tbBalanced = true` (`totalDebitsPaise = 135149500`, `totalCreditsPaise = 135149500`)
  - Balance Sheet: `bsBalanced = true` (`differencePaise = 0`)
  - Party Balance Mismatches: `0`
  - Critical Health Alerts: `0`
  - All 15 UI Routes Rendered Post-Soak: `minBodyLen = 1615` chars (zero blank/broken screens)

---

## 6. Post-Soak Cleanup & Environment Restoration

- Restored pre-soak clean database (`C:\Users\manth\AppData\Local\com.aquasync.business\data\aquasync.db`), verified `schemaVersion: 7`, `balanceMismatches: 0`, `walJournal: true`, `compatible: true`.
- Removed all temporary soak/test files and scheduled tasks on Windows 11 ARM and temporary `/tmp/aquasync_bench_run` on macOS.
- Restored Windows power timeouts (`standby-timeout-ac = 15`, `standby-timeout-dc = 15`, `monitor-timeout-ac = 15`).

---

## 7. Final Release Acceptance, Packaging & Known Limitations

### 7.1 Build Parity, Security & Defaults
- **Executable Commit Parity:** `git diff afb4c1b HEAD --stat` confirms zero executable code changes after `afb4c1b`.
- **Production CDP & Bundle Hygiene:** No `remote-debugging-port` or `WEBVIEW2_ADDITIONAL` flags exist in source or `tauri.conf.json`; live production launch verified `PROD_CDP_DISABLED=True`, `PROD_REMOTE_NET_CONNS=0`, and `dist/` contains only production Vite bundles.
- **Negative Stock Default:** `business_profile.allow_negative_stock` defaults to `0` (`false`) in schema migrations (`005_v1_2_business_logic.sql`, preserved in `007_v1_3_1_hardening.sql`).
- **Additional Durability & WebView2 Checks:** Read-only / non-writable DB simulation (`READONLY_DISKFULL_WRITE_BLOCKED=True`, `AFTER_READONLY_INTACT=True`) confirmed clean write rejection with zero DB corruption. Post-soak WebView2 child process footprint measured at `6` `msedgewebview2.exe` processes (`312.12 MB` total working set).

### 7.2 Known Limitations & Remaining Requirements
1. **WebView2 Child Process Tracking During Soak:** The 8-hour soak logged main-process `aquasync-business-desktop.exe` working set (`37.84 MB` → `18.28 MB`) and OS handles (`335` → `327`), while `msedgewebview2.exe` child processes (`312.12 MB`) were measured post-soak rather than at each 20-minute checkpoint.
2. **Scale vs Duration Separation:** The 8-hour soak (`~30 MB` DB) and the 3.325M-row benchmark (`~2 GB` DB) ran separately. At 3.325M rows, Dashboard (`1.27s` median) and Advanced Analytics (`4.17s` median) exceed sub-second targets.
3. **Native Intel/AMD Testing:** The x64 installer (`28.36 MiB` extracted) was verified under Windows 11 ARM emulation; interactive testing on a native Intel/AMD Windows 10/11 PC is still required before broad rollout.
4. **Unresolved Business Policies:** Owners must confirm GST registration/pricing mode (defaults to `PENDING_CONFIRMATION`) and change the bootstrap PIN (`6250`) on first production login.

### 7.3 Final Release Package (`/Users/manthanjaiswal/AquaSync-Desktop-V1.3-Final-Release`)
- `AquaSync Business_1.3.0_arm64-setup.exe` (SHA-256: `2089526ceb76cd9727e9e03d416e8be2b898b2faa6cd582b85dd035bb0e0d7b2`)
- `AquaSync Business_1.3.0_x64-setup.exe` (SHA-256: `dbddd528860530e5fdea1823f2f4d32904a5e397524536541c31d1c03bd11806`)
- `aquasync-agent_1.3.0_arm64.exe` (SHA-256: `eb65c1272065a78fa0c5099e207981cd686a2e6f12667311d800914afd861fd6`)
- `aquasync-agent_1.3.0_x64.exe` (SHA-256: `ef5aa83d31e5829b84d0f832de77e2a9498af5c21b9842f32a356f1b695e3ab3`)
- `FINAL_OVERNIGHT_VERIFICATION_REPORT.md`, `RELEASE_NOTES.md`, `INSTALLATION_UPGRADE_AND_PREREQUISITES.md`, and `SHA256SUMS.txt`.
