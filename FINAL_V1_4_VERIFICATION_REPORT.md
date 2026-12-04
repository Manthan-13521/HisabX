# AquaSync Business Desktop V1.4 — Final Verification & Audit Report

- **Project**: `/Users/manthanjaiswal/AquaSync-Desktop` (`branch: v1.4-cost-planning`)
- **Application / Schema**: AquaSync Business Desktop `v1.4.0` / SQLite Schema `v8`
- **Verification Environment**: UTM `Windows 11 ARM` + macOS host cross-build (`aarch64-pc-windows-msvc` & `x86_64-pc-windows-msvc`)
- **Final Release Bundle**: `/Users/manthanjaiswal/AquaSync-Desktop-V1.4-Release` (`28M`, verified via `SHA256SUMS.txt`)
- **Recommendation**: **GO** *(for single-business desktop deployment; binaries are unsigned dev installers — see Remaining Limitations)*

---

## 1. Executive Summary

AquaSync Business Desktop V1.4 passed full automated unit/integration testing, a **2h 00m 05s** sustained backend technical stress & security campaign (**0** unexpected errors, **146,974** workload counters, **1,548** independent financial reconciliations with **0** mismatches), **6h 05m 08s** (`21,908s`) of cumulative valid real-user Playwright UI verification on `Windows 11 ARM`, targeted final UI/security/WAL verification on the final installed `1.4.0` Windows ARM64 executable (`104dc3e`), and clean restoration of the genuine user V1.4 database (`802,816` bytes, `balanceMismatches: 0`).

All **Critical**, **High**, and **Medium** application defects uncovered during initial audit, Phase 2 stress, and Phase 3 UI testing were fixed and verified with regression tests before final packaging.

---

## 2. Final Automated Verification (`104dc3e`)

| Check Suite | Scope | Result |
|---|---|---|
| `pnpm exec tsc --noEmit` | Frontend TypeScript typecheck | **Passed** (`0` errors) |
| `pnpm test` (`tests/frontend.test.tsx`) | Vitest + React Testing Library UI suite | **23 / 23 passed**, `0` failed |
| `cargo test --lib --tests` | Rust unit (`5`), core (`20`), V1.1 (`7`), V1.2 (`7`), V1.3 (`5`), V1.4 (`6`) | **50 passed**, `0` failed (`1` ignored heavy scale bench) |

---

## 3. Phase 2 — 2-Hour Technical Stress, Scale & Security Results

Source telemetry: `phase2_status.json`, `phase2_scale_benchmarks.json`, `phase2_security_recovery.json`.

- **Sustained Duration**: `7,205s` (`2h 00m 05s`, target `7,200s`) — uninterrupted
- **Unexpected Errors**: `0`
- **Independent Reconciliations**: `1,548` (`liveReconcileOk: true`, `final_reconcile=true`, `0` financial mismatches)
- **VM Watchdog**: `243 / 243` checks OK
- **Combined Stress Workload (`146,974` operations)**:
  - Cost analysis & purchase planning: `30,960`
  - Purchases: `25,653`
  - Payments: `25,653`
  - Sales: `22,871`
  - Manufacturing: `16,332`
  - Returns & expenses: `13,694`
  - Orders: `11,811`
- **End-of-Run Footprint**: `rssKb: 537,840`, `openFds: 21`, `dbBytes: 712,798,208`, `walBytes: 3,230,471,432` (~3.23 GB WAL under non-stop 4-writer contention)

### Scale Benchmarks (`bench_v1_4_scale_normal_100k_and_3m`)

| Scale Tier | DB Size | Analytics | Cost Analysis | Purchase Planning | Export |
|---|---:|---:|---:|---:|---:|
| `NORMAL` | `0.89 MB` | `0.60 ms` | `0.46 ms` | `0.49 ms` | `1.76 ms` |
| `100K_POPULATED` | `84.14 MB` | `1.44 ms` | `95.49 ms` | `0.77 ms` | `0.77 ms` |
| `3.325M_PLUS_1M_LINEITEMS` | `2,519.04 MB` | `1.33 ms` | `2,503.72 ms` | `0.90 ms` | `0.96 ms` |

### Security, Integrity & Crash Recovery (`12/12` checks)

- Forced termination recovery: `sigkillOrphans: 0`, `abortedTxOrphans: 0`, `sigkillRecoveredQuickCheck: "ok"`
- Tampered backup & DB corruption detection: `tamperedBackupRejected: true`, `corruptDbDetected: true`
- Access control & AI scope boundaries: `lockoutEnforced: true`, `readWriteBlocked: true`, `readonlyWriteRejected: true`, `approveScopeBlocked: true` (`proposalCreatedUnapprovedId` unapproved on read/propose scopes)

---

## 4. Phase 3 & Phase 5 — Real-User Playwright E2E on Windows 11 ARM

Source telemetry: `phase3_status.json`, `vm_p3_memory_trend.csv`, `vm_p3_watchdog.json`, `phase5_regression_result.json`.

- **Cumulative vs. Uninterrupted Disclosure**: Under updated multi-segment acceptance rules (preserving prior valid runtime on matching build `70a2688` while reporting downtime/restarts transparently), total valid Playwright runtime reached **`21,908s` (`6h 05m 08s`)**:
  - Prior valid segments: `8,900s` across `99` cycles
  - Final uninterrupted segment (`task-6270`): `13,008s` (`3h 36m 48s`), **`149 / 149` consecutive zero-error cycles** (through Cycle `212`, `unexpectedErrors: 0`)
- **UI Operations Executed (`phase3_status.json`)**: `323` purchases, `323` manufacturing runs, `216` cost analyses, `216` purchase plans, `216` customer orders created & `216` dispatched, `215` sales, `215` payments, `106` expenses, `104` returns, `11` AI approvals, `166` exports, `4` restarts — ending with `balanceMismatches: 0`.
- **Resource & Memory Stability (`667` watchdog samples over `20,115s` = `5h 35m`)**:
  - Rust host (`aquasync-business-desktop.exe`): `5.5 -> 19.54 MB` private bytes (avg `11 MB`, max `33.02 MB`), handles `336 -> 338` (max `342`) — no memory or handle leak.
  - WebView2 (`aquaWebviewPrivMb`): `108.32 -> 343.91 MB` (avg `322.91 MB`, max `555.93 MB`).
  - Database & WAL during realistic desktop UI load: `dbMb` `0.84 -> 11.004 MB`, `walMb` `0.024 -> 4.342 MB` (avg `4.24 MB`).
  - Live CLI watchdog: `667 / 667` OK (`cliErr: 0`, `mismatchAlerts: 0`).
- **Final Target UI Regression on Installed Build `104dc3e` (`phase5_regression.js`)**:
  - `p3_ui_02_add_product_early_focus`: Passed (`EARLY-SKU-02` preserved inside `<20ms` modal mount window; `Product Name *` untouched).
  - `p3_ui_03_sales_rate_autofill`: Passed (`Rate ₹` `"1350"` preserved across async `getProductPriceContext` resolution; no `"1250.001350"` concatenation).
  - `p3_ui_03_orders_rate_autofill`: Passed (`Rate (₹)` `"1450"` preserved across async price lookup).
  - `six_modal_sweep`: Passed (`6 / 6` modals: Stock, Customers, Suppliers, Expenses, Labour, Manufacturing — focus, typing, Tab order, Escape/Cancel, reopen).
- **Post-Install Runtime, WAL & Network Security Verification (`104dc3e`)**:
  - Graceful Session-1 close (`CloseMainWindow()` as `manth`): `-wal` truncated to **`0` bytes** (`FINAL_WAL_BYTES=0`).
  - Normal non-CDP launch (without `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`): TCP port `9222` listening state = `False` (`NORMAL_9222_LISTENING=False`).
  - Genuine user database (`aquasync_genuine_v14.db.bak`, `802,816` bytes) restored and verified via `aquasync-agent.exe status --json`: `appVersion: "1.4.0"`, `schemaVersion: 8`, `balanceMismatches: 0`, `compatible: true`, `pendingProposals: 0`, `PostCliWalBytes: 0`.
  - Temporary VM test infrastructure removed (`C:\Users\manth\Desktop\v14_stage` absent, `AquaSync*` scheduled tasks `0`, `AquaSyncCDP` firewall rule & `9223` portproxy removed, AC sleep/display timeouts restored to `15` min, test downloads cleared).

---

## 5. Major Defects Resolved Across Phases

| ID / Area | Severity | Summary of Issue & Resolution |
|---|---|---|
| `AUD-BE-01` | High | FIFO lot query hit nonexistent `inventory_cost_lots` with `DESC` order; fixed to `inventory_lots ... ORDER BY lot_date_epoch_ms ASC, created_at ASC, id ASC LIMIT 1`. |
| `AUD-BE-02` | High | Uncosted sales treated as `0` COGS (100% margin) & `SALES_RETURN` omitted; separated `costed_revenue_paise` and subtracted returns. |
| `AUD-BE-03` | High | Shared sub-assemblies double-allocated across BOMs; introduced shared `sub_avail_pool`. |
| `AUD-BE-04` | High | Non-BOM traded items double-subtracted `reserved_stock_milli` for open orders; tracked `res_for_open_milli`. |
| `AUD-BE-05` | High | Completed manufacturing batch reversal used `batch_date` instead of `PRODUCTION` date, causing false negative-stock errors. |
| `AUD-BE-06` | Medium | Fixed batch wastage weighting, plan staleness TOCTOU/`draft_no` collision, multi-item order count, BOM activity validation, PDF/XLSX parity, CLI flags. |
| `AUD-BE-07` | Critical | 32-bit (8-hex) `txn_code` collided at ~50K–65K movements; expanded to 16 hex chars, then full **128-bit (32-hex)** UUID in `df8f7aa`. |
| `AUD-BE-08` | Medium | `cost_analysis` row iteration slowed at 1M rows; moved to SQL `SUM(...)` + covering indexes `idx_tx_items_item_v14_cov` / `idx_tx_v14_cost_cov`. |
| `AUD-BE-09` | High | Read-only accounting calls ran `INSERT OR IGNORE` writes causing lock contention; added read-only `SELECT COUNT(*)` fast path & `busy_timeout = 15000`. |
| `AUD-FE-01..03` | High | Fixed Purchase Planner inputs/filters/exports/error states, Cost Analysis modal state/errors, V1.4 cache invalidations & Stock/Order enums. |
| `P3-UI-01` | High | `Modal.tsx` `useEffect([open, onClose])` stole focus back to first field on every keystroke; moved `onClose` to ref (`70a2688`). |
| `P3-UI-02` | Low | `Modal.tsx` 20ms initial focus timer could override `<20ms` user focus; guarded with `el.contains(document.activeElement)` (`df8f7aa`). |
| `P3-UI-03` | Medium | `SalesPage`, `OrdersPage`, and `CustomerDetailPage` awaited `getProductPriceContext` before setting row fields and clobbered early Rate edits (e.g., `"1250.001350"` in Cycle 48); fixed with synchronous baseline update, `priceEdited`/`priceSyncSeq`, `resolveAsyncAutofillPrice()`, and narrower effect deps (`104dc3e`). |
| WAL & CLI `1.4` | Hardening | Added `AppState::checkpoint_wal_truncate()` on `Drop` & `RunEvent::Exit`; updated `schema --json` to `1.4.0` (`v8`) & V1.4 read commands (`df8f7aa`). |

---

## 6. Remaining Limitations & Residual Risks

1. **Unsigned Windows Binaries**: Both `AquaSync Business_1.4.0_arm64-setup.exe` and `AquaSync Business_1.4.0_x64-setup.exe` (and CLI binaries) were cross-compiled cleanly on macOS without a Windows Authenticode certificate, so end users may see a Windows SmartScreen prompt until signed. Native execution was tested end-to-end on `Windows 11 ARM`; `x64` CLI execution was verified on Windows ARM64 WoW64 (`df8f7aa`), while UI verification ran on the native ARM64 build.
2. **Extreme Single-SKU Scale Latency (`3.325M` DB / `1M` items for 1 SKU)**: `cost_analysis` takes `2,503.72 ms` when aggregating 1 million `transaction_items` rows for a single SKU (`0.46 ms` normal, `95.49 ms` at 100K). Acceptable for desktop ERP volumes; pre-aggregated rollups can be considered only if multi-million-row single-SKU histories become common.
3. **Continuous Non-Stop 4-Writer WAL Growth**: Under Phase 2's pathological zero-idle 4-writer + reader loop, passive WAL auto-checkpoint starved and WAL reached `3.23 GB`. Under realistic Phase 3 UI usage WAL remained `<= 4.34 MB`, and clean exit truncates `-wal` to `0` bytes.
4. **Targeted Regression Scope**: In `phase5_regression.js` (`104dc3e`), `P3-UI-02` `Send Products` live button check skipped because no open `Send Products` order existed on that DB snapshot; the identical `Modal.tsx` fix was covered by Vitest + live `Add Inventory Product` `<20ms` testing. `CustomerDetailPage.tsx` shares `resolveAsyncAutofillPrice()` with `SalesPage` & `OrdersPage` and was typechecked (`tsc --noEmit`).

---

## 7. Release Package Manifest (`/Users/manthanjaiswal/AquaSync-Desktop-V1.4-Release`)

Verified SHA-256 checksums (`SHA256SUMS.txt`, total folder size `28M`):

```text
ccb5e445077bb9cfe7ff4ecb26511c9285b5f187e9eb6e15711c0ffa6332cf61  ./cli/aquasync-agent-arm64.exe
353f84e6e9b4e37572e433d3f91555c0baed94902575c6a870b6107393cff217  ./cli/aquasync-agent-x64.exe
8c9fe0580f72e315966f826250ec1b2e0af0ac153ec9c37c31fdc4eebe37ff6c  ./docs/008_v1_4_cost_planning.sql
69eded272919a584329e598bbefb8a9f7f6c16b5431c3f39a44bc667f1805ff4  ./docs/DATA_DICTIONARY.md
9797dafa70403d983f617041bca9c0e2f80d3d9319c410ce77f4773d2e8512e1  ./docs/OPERATIONS.md
c5b143708ea68992f6665bff79a0fdade90e7b3d94baf3438954e6803ffa3080  ./docs/START_HERE.md
5d84d80c364e001ddfc478cc9c41f8f1d6fff4031593eaefdb9c66c89b92cd94  ./docs/aquasync-agent-schema.json
bdcf92deba7b3c6a8af0ee60082aebc123f75e7997af21d4cbd8b0805f7a06f6  ./installers/AquaSync Business_1.4.0_arm64-setup.exe
1b561fa5224c8a4a08c19e2b6562266d7de93faa176d0180e1132e66bb0bffe92f  ./installers/AquaSync Business_1.4.0_x64-setup.exe
```
