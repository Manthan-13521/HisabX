# Hisab Desktop (`HisabX`) — Consolidated Verification & Native Windows x64 Acceptance Report

## 1. Environment & Build Metadata

| Field | Value |
| :--- | :--- |
| **Application** | Hisab (`Hisab — Business Made Simple`, `com.hisab.business`, `v1.0.0`) |
| **Repository** | `https://github.com/Manthan-13521/HisabX` |
| **Baseline / Latest Main** | `3e826f5` (parent `c08d51b`) → Native Windows closure from `1e4d94b` |
| **Operating System** | Microsoft Windows 11 Home Single Language `10.0.26300` Build `26300` (64-bit) |
| **CPU / Architecture** | AMD Ryzen 3 3250U with Radeon Graphics (`AMD64` native x64, no ARM emulation) |
| **WebView2 Runtime** | `158.0.4370.61` |
| **Node.js / pnpm / Python** | `v22.23.2` / `12.11.2` / `3.14` |
| **Rust Toolchain (Native Windows Build)** | `rustc 1.100.1` (`stable-x86_64-pc-windows-gnu` + WinLibs MinGW-w64 `16.2.0`) |
| **Toolchain & Crate-Type Review** | `src-tauri/Cargo.toml` uses `crate-type = ["rlib"]` (removing unused `staticlib`/`cdylib` mobile targets). Desktop `hisab-desktop.exe` links `hisab_desktop_lib` as `rlib` on both `x86_64-pc-windows-msvc` and `x86_64-pc-windows-gnu`, avoiding the MinGW PE DLL 65,535 export ordinal limit (`169818 > 65535`). However, because this build used GNU/MinGW rather than MSVC, the original `x86_64-pc-windows-msvc` release installer still requires native Windows verification when available. |

---

## 2. Final Verified Installer Checksums & Authenticode Status

| Artifact | Path | Size | SHA-256 | Authenticode |
| :--- | :--- | :--- | :--- | :--- |
| **NSIS Setup Installer (Final)** | `src-tauri/target/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe` | `9.50 MiB` | `272910B2A8E3237A5A74E7A35D08091FBC785EDB2ADA3F1F900B1CED3C7566AC` | `NotSigned` (unsigned) |
| **Installed Binary (`%LOCALAPPDATA%\Hisab`)** | `C:\Users\MANTH\AppData\Local\Hisab\hisab-desktop.exe` | — | `FB4E1AA693EDC17D501307B093FD6E37A9ED6183A1EA918D8880299F985FC9E9` | `NotSigned` (unsigned) |
| *(Prior pre-junction-fix build `1e4d94b`)* | `Hisab_1.0.0_x64-setup.exe` / installed exe | `9.50 MiB` | `20D45ED2...165EC55B` / `A4CFE7BA...31A3E77` | `NotSigned` |

---

## 3. Consolidated Validation Evidence (Merged Prior + Native Windows)

### A. Rust Backend & Integration Suite (74 Tests Inventoried across Source & `src-tauri/tests/`)
Reusing prior consolidated validation evidence (superseding the earlier 16-test snapshot in `docs/VERIFICATION_AND_RELEASE_REPORT.md` with the expanded 74-test suite across `af41705`, `b91622a`, `ce91fec`, `c08d51b`, `3e826f5`):
- **67 integration tests** across 14 test suites in `src-tauri/tests/`:
  - `hisab_backup_disk_full.rs`, `hisab_backup_retention.rs`, `hisab_cloud_archive_ceiling.rs`, `hisab_cloud_backup_recovery.rs`, `hisab_exports_and_pdf_parity.rs`, `hisab_isolation_and_recovery.rs`, `hisab_isolation_and_security.rs`, `hisab_payroll_attendance_upgrade.rs`, `hisab_prelaunch_campaign.rs`, `hisab_prelaunch_payroll_history.rs`, `hisab_scale_stress_benchmark.rs`, `hisab_smart_data_management.rs`, `hisab_transactions_and_reconciliation.rs`, `hisab_unified_lifecycle_validation.rs`.
- **7 unit tests** in `src-tauri/src/` (`qa_trace.rs`, `pdf.rs`, `restore_fault_tests`, etc.).
- **Native Windows GNU Note**: `cargo check` and `cargo build --release` succeed with `0` errors on `x86_64-pc-windows-gnu`; `cargo test` test-runner binaries under MinGW UCRT hit `0xc0000139` (`STATUS_ENTRYPOINT_NOT_FOUND`), so Rust test execution relies on the prior verified 74-test suite plus real-UI native Windows execution of `hisab-desktop.exe`.

### B. Frontend Typecheck, Vitest & Build
- `pnpm run typecheck` (`tsc --noEmit`): **PASS** (`0` errors).
- `pnpm test` (`vitest run`): **PASS** (`3` test files: `qa-ipc.test.ts`, `auth.test.tsx`, `frontend.test.tsx`; `24/24` tests passed).
- `pnpm run build` (`tsc -b && vite build`): **PASS** (`1,837` modules transformed cleanly).
- `coverage_matrix.py` (`PYTHONUTF8=1`): `110` registered backend commands and `377` source control sites inventoried.

### C. Native Windows x64 Real-UI Playwright + SQLite Campaign (`windows_workflows.cjs`, `nativewin02`)
Executed against the installed native x64 binary (`HISAB_DATA_DIR` isolated, `HISAB_FAIL_CLOSED_ISOLATION=1`, `HISAB_SECRET_BACKEND=memory`):

| Phase | Cases | Passed | Failed | Browser Errors | Scope Verified |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `full` | 27 | 27 | 0 | 0 | Schema, PIN replacement, customers, sales, payments, expenses, GST/Non-GST invoices, payroll, backups, restore, kill & restart recovery |
| `supplier` | 3 | 3 | 0 | 0 | Supplier creation, goods received (`-375150` paise), partial payment (`-225125` paise), GL balance parity |
| `monitoring` | 2 | 2 | 0 | 0 | Cancelled/empty payment side-effects + 100 alternating Dashboard/Analysis navigations with DB digest parity |
| `holds` | 2 | 2 | 0 | 0 | Legal-hold & outstanding-balance deletion guards, attachment/backup SHA-256 & filesystem checks |
| `payroll` | 3 | 3 | 0 | 0 | Advance creation, advance reversal (`LABOUR_ADVANCE_REV`), future wage history |
| `exports` | 13 | 13 | 0 | 0 | Register & Analysis PDF/XLSX exports via UI controls |
| `eligible` | 2 | 2 | 0 | 0 | Settled historical cleanup reset & protected/eligible row verification |
| `smoke` (initial + post-fix) | 1 | 1 | 0 | 0 | Route smoke & persisted data verification (re-verified `PASS` after final rebuild `fb4e1aa6...`) |
| `recovery-guards` | 2 | 2 | 0 | 0 | Backup/restore guardrails & failure recovery |
| **Total** | **55** | **55** | **0** | **0** | **100% PASS** |

### D. Export & Financial Reconciliation
- `verify_exports.py`: **PASS** (full-phase GST invoice, Bill of Supply, Customer Ledger PDF & 2-sheet XLSX reconciled in integer paise; zero formula errors; all text within A4 bounds).
- `verify_register_exports.py` (post-`eligible` re-export): **PASS** (`14` PDF pages checked, `PRAGMA integrity_check = ok`, `PRAGMA foreign_key_check = []`, exact party dues `{'Campaign Electricals': 51499, 'QA Fan Supplier': -225125, 'QA Settled Cleanup Party': 0}`, Net Profit `-34575` paise, Net Cash Flow `-187150` paise).

---

## 4. Native Windows-Specific & Security Closure Results

| Check | Status | Evidence |
| :--- | :---: | :--- |
| **NTFS Junction / Reparse-Point Protection** | **PASS (Fixed & Verified)** | Added shared `is_symlink_or_reparse`, `reject_reparse_point`, and `ensure_real_dir` (checking `is_symlink()` + Windows `FILE_ATTRIBUTE_REPARSE_POINT` `0x400`) across `db.rs`, `dataset_lock.rs`, `storage.rs`, `backup.rs`, `services/housekeeping.rs`, and `qa_trace.rs`. Verified with `mklink /J` on `data`, `attachments`, `attachments\thumbs`, `backups`, and `logs`: **0 external files/dirs created** (`TargetEntries=0`). |
| **Windows Credential Manager (`keyring`)** | **PASS** | Tested with isolated `HISAB_KEYRING_NAMESPACE=hisab-qa-cred-test` via Settings → Cloud Backup (`Save Key`): verified write (`hisab-qa-cred-test:cloud_recovery_password.com.hisab.business.cloud` in `cmdkey /list`), in-session read (`Configured`), persistence across full app restart, and clean deletion (`cmdkey /delete` → `0` remaining test credentials). |
| **NSIS Install / Upgrade / Uninstall / Reinstall** | **PASS** | `Hisab_1.0.0_x64-setup.exe /S` (`currentUser`) installed cleanly to `%LOCALAPPDATA%\Hisab` (`ExitCode: 0`); upgrade/reinstall over existing install exited `0`; `uninstall.exe /S` removed install dir & `HKCU` Uninstall key; final reinstall exited `0`. |
| **WebView2 (`158.0.4370.61`) & Dataset Lock** | **PASS** | Zero console/page/request errors across all 55 UI cases; `.hisab-dataset.lock` initialized on startup; `HISAB_FAIL_CLOSED_ISOLATION=1` enforced. |
| **Authenticode Code Signing** | **NOT APPLICABLE / UNSIGNED** | `Get-AuthenticodeSignature` reports `NotSigned` (no signing certificate provided). |

---

## 5. Fixes Committed

1. **NTFS Junction / Reparse-Point Hardening** (`src-tauri/src/db.rs`, `dataset_lock.rs`, `storage.rs`, `backup.rs`, `services/housekeeping.rs`, `qa_trace.rs`): Replaced raw `fs::create_dir_all` and `is_symlink()`-only checks on managed data, attachments, thumbnails, backup, restore, and cleanup paths with `ensure_real_dir` / `reject_reparse_point` / `is_symlink_or_reparse` (`FILE_ATTRIBUTE_REPARSE_POINT`).
2. **Cargo Desktop Crate-Type** (`src-tauri/Cargo.toml`): `crate-type = ["rlib"]` for desktop Windows MSVC & GNU compatibility without MinGW PE DLL export ordinal overflow.
3. **QA Runner WebView2 Close & Timeout** (`.agents/skills/hisab-qa/scripts/windows_workflows.cjs`): Targeted visible `"Hisab*"` window with `WM_CLOSE` (avoiding untitled WebView2 `158.0.4370.61` windows) and increased PowerShell helper timeout to `30s`.

---

## 6. Genuine External Blockers & Final Decision

- **External Blockers**:
  1. **Original MSVC Release Installer**: No `x86_64-pc-windows-msvc` installer on GitHub Releases and no MSVC Build Tools installed locally (requires UAC). Must be smoke-tested on native Windows before MSVC distribution.
  2. **Authenticode Code Signing**: No code-signing certificate available (`NotSigned`).
  3. **Live Cloud Backup / Recovery (Google Drive & Cloudflare R2)**: Requires authorized isolated test credentials.
  4. **GNU `cargo test` Runner (`0xc0000139`)**: MinGW UCRT test harness entrypoint quirk (mitigated by 74-test prior suite + 55/55 native UI execution).

- **Final Decision**: **CONDITIONAL GO (Native Windows x64 GNU Build Verified)**

## 7. Merged MSVC release closure — 6 December 2026 IST

The Mac working tree was preserved before a fast-forward to `04a26c6cd456dbf0b77e3bf01b516cb12a347dea`. The merged source retains the native Windows junction guards and the Mac payment draft and analysis export fixes. Sections 1–6 remain the historical native AMD GNU acceptance record. Its 55 real UI cases, NSIS lifecycle, NTFS junction checks and Credential Manager results apply to that build.

| Check | Result and evidence |
|---|---|
| Fresh party cutoff, production services | **PASS.** The prior replay reused a dataset whose eligible payment had already been deleted. Its first assertion also expected the old opening entry to survive a cleanup that consolidates opening entries. The new test generates fresh sales, payments and opening balances. It removes exactly the two eligible IDs, preserves the cutoff-day sale and other party's historical payment, and verifies the remaining item rows, per-account trial balance, and all-time and date-bounded P&L and cash flow. |
| Cutoff oracle in paise | **PASS.** Opening 5,000 + old sale 12,000 − old receipt 2,500 = 14,500 carried forward. The cutoff-day sale adds 3,000 for due of 17,500. The other party remains at 1,500 due. Revenue is 15,000, direct cost is 8,800, and net cash flow is 2,700. Repeat cleanup removes zero detail rows and preserves these values. Cleanup audit metadata and the target opening row identity can change on repeat. |
| Standard regression | **PASS.** Rust release workspace suite **77 passed, 0 failed, 4 ignored**. The four opt-in checks are disk exhaustion, archive ceiling, million-record scale, and fourteen-year payroll history. TypeScript passed, and Vitest passed **25/25**. |
| Targeted Windows Playwright | **PASS, 6/6** on Windows 11 ARM with the exact x64 payload extracted from this installer. Fresh PIN rotation, UI fixture creation, exact cutoff/repeat, failed-payment draft protection, Expenses export and Payroll export passed. No browser errors were captured. The four exported files were checked for the expected detail labels and values. |
| Previous Mac VM evidence | Preserved in the existing campaign report and checkpoint. It includes nonzero export reconciliation, duplicate payment and sale checks, shared receipt lifetime, worker cleanup and wage reversal, password rotation, backup rotation and corrupt restore rejection. Those runs used earlier payloads. The million-record run remains historical evidence. |
| Coverage boundary | Complete command/control permutations, exhaustive SQL/IPC tracing and long-duration leak testing remain unverified. The 110 registered commands and 377 source control sites are an inventory. The finite 1,000-navigation process sample and diagnostic traces are retained as scoped evidence. |
| External acceptance | **PENDING.** Native Intel/AMD smoke on this exact MSVC installer, Authenticode signing, live Google Drive/R2 recovery with authorized credentials and any owner-specific statutory clearance. |

**MSVC NSIS installer**
`src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe`

- Installer size **6,055,490 bytes**. SHA-256 `8cdf10ebcfa83d2d02170c60c35f8f2cc95af37ad4b70458cb44ffb29f7e4c70`.
- SevenZip NSIS archive integrity passed. The extracted application is Windows PE32+ x86-64 GUI with file and product version **1.0.0**. Payload SHA-256 `446a9049dbd4a457e87a1911113dc2d7383fe36d33a24d7647e084489bf6960b`. The three-byte difference from the raw build executable is Tauri's `UNK` to `NSS` bundle marker.
- Local checkpoint evidence includes `final-cutoff-rust-retest.log`, `final-rust-regression.log`, `final-frontend.log`, `final-typecheck.log`, `final-msvc-build.log`, `final-installer-integrity.log`, `final-msvc-playwright.json` and `final-msvc-export-verification.log`.

**Release decision: Conditional GO for native MSVC acceptance.** Hold unrestricted distribution until the applicable external release gates above are satisfied.

## 8. Final master verification and freeze — 6 December 2026 IST

**Decision: CONDITIONAL GO for native acceptance of the exact MSVC installer.** Freeze development at release source `170ac4891d93a8a52e355ee6e46c9ebb59efd5d4`. The local audit found no unresolved release-critical defect in the verified scope. The application source and verified installer were preserved. The hardware, provider, signing and owner checks listed below remain release gates.

**Evidence and applicability.** The audit matched local HEAD to GitHub `main`, rehashed the installer and extracted executable, compared the native Windows revision with the release source, and checked the underlying regression logs and result files. The native AMD evidence remains scoped to the GNU build. The Mac Rust suite covers the merged production services, while the ten exact-payload Playwright scenarios ran in Windows ARM with x64 emulation. The historical `million-release.log` records a completed one-million-post Schema 7 run. Other interrupted scale logs are not counted as passes. Earlier nonzero export, payroll, compaction and recovery results are used for the tested scenarios. New runtime evidence was collected for batch settled cleanup, exact housekeeping eligibility and disk exhaustion after the storage hardening.

The following statuses apply to the specific behavior and evidence stated in each row. **NOT TESTED** records an evidence gap. **BLOCKED** requires an external prerequisite.

| Area | Status | Verification and evidence |
|---|---|---|
| Customers and opening balances | PASS | Native/VM create, search, edit, cancel, receipt ledger and exact opening receivable. Rust opening, adjustment and reversal reconciliation. |
| Suppliers and purchases | PASS | Native/VM goods received and partial payment produced the expected payable. Supplier reset preserved that payable and unrelated rows. Rust confirms goods received are kept separate from cost of sales. |
| Product catalogue | PASS | Settings persisted catalogue price and cost. Native/VM sales and invoice item selection exercised supported item workflows. Historical scale fixture checked catalogue lookup. |
| Sales and line items | PASS | Independent decimal quantities, custom units, discount, freight, GST and due assertions in `multi-sale-persisted.json` and the transaction suite. |
| Payments, receipts and duplicates | PASS | Independent due impacts, explicit duplicate confirmation, exact one-post double click, concurrency and historical fingerprint tests. Receipt bytes and hashes verified. |
| Expenses and payment status | PASS | Native/VM expense posting and expense register. Production-service tests verify unpaid versus paid, marked paid, expense reversal and effects on accrual and cash flow. |
| Adjustments, corrections and failed saves | PASS | Compensation restores exact due and keeps original history. Invalid and cancelled operations preserve business rows. Failed payment submission retains its draft until explicit discard on exact MSVC. |
| GST/non-GST and linked invoices | PASS | Native/VM GST and bill-of-supply totals and PDF. Direct production-service linked invoice, duplicate linkage and retained invoice protections passed. |
| Payroll, worker profile and wages | PASS | Native/VM worker creation, edit/archive, half-day rounding, wage posting/reversal and date-effective rates. Test logs include exact due, journal and monthly history. |
| Attendance, advances and retention | PASS | Four attendance states, adjustment after wages, idempotency and advance reversal. Rust verified monthly summary parity, legal hold and statutory retention, including migration and restore. The 168-month fixture is historical evidence. |
| Dashboard, filters and analysis | PASS | Native/VM filters and seven tabs. Dashboard totals, individual balances, trial balance by account, P&L and cash flow checked against paise fixtures, including historical and cutoff windows. |
| PDF and Excel | PASS | Latest export suite covers contents and filtered rows beyond screen pagination. Native/VM reconciled register, ledger, invoice, analysis and worker results. Exact MSVC Expenses/Payroll outputs verified, with earlier nonzero fixture reconciliation. |
| Settings, navigation and calculator | PASS | Profile/catalogue save, summary JSON scope, sign-out, shortcuts reference/quick navigation and calculator decimal/error behavior checked. JSON summary is not a transaction backup. |
| Secondary settings and document controls | NOT TESTED | Evidence is incomplete for theme/shortcut customization, all logo and receipt viewer/print controls, invoice history re-download branches and all document layout variants. |
| Authentication, authorization and dataset isolation | PASS | Argon2 lockout, initial PIN replacement, competing-session revocation, invalid-token rejection, session exclusion on backup, dataset lock and denied unauthorized cleanup. Diagnostic probes are scoped evidence. |
| Injection and managed file paths | PASS | Reviewed parameter binding in the audited ledger, cutoff and housekeeping queries. Existing tests cover safe path resolution, attachment type, linked managed storage and native GNU junction guards. |
| Exhaustive security and resource leak coverage | NOT TESTED | No complete security proof, all-query/IPC trace, filesystem race coverage or uninterrupted long-duration leak test. A bounded 1,000-navigation VM run preserved business state and collected process samples. |
| Customer and supplier cleanup modes | PASS | Balance carry-forward, fresh-zero guard, eligible party deletion, protected retained invoice, legal hold, same-day cutoff and exact record preservation. |
| Batch settled-party cleanup | PASS | Exact MSVC fixture held two eligible parties, one held party, a cutoff-day party and one with balance. Cancellation preserved business state. Execution deleted exactly two parties and four payments, preserved five other transaction rows and gross account totals, and recorded two 2,468-paise daily amounts. Repeat removed zero. The profile digest change was only the journal sequence, 10 → 12. |
| Global date cleanup and financial period close | PASS | Prior million-record and current standard tests cover eligible and protected detail, expense and transaction summaries, locked dates, stale preview/rollback and exact report parity. |
| Worker reset, cutoff and permanent deletion | PASS | Exact historic advance carry, repeat reset and zero-balance empty-worker deletion. Outstanding, legal hold and retained payroll guard evidence. |
| Shared receipts, orphan files and technical expiry | PASS | Shared receipt retained until final reference. New housekeeping fixture verified old unreferenced object/thumbnail removal, fresh and referenced file protection, pending/staging deletion, session/preview expiry and technical versus operational audit retention. |
| Optimization and integrity | PASS | Historical verified compaction reduced SQLite from 28,565,504 to 18,210,816 bytes with SQLite and financial checks. Latest cutoff/batch verified integrity and foreign keys, rollback guards and exact rows. |
| Local backups and restore | PASS | Current retention tests cover combined latest three completed backups and independent pre-restore rotation. Restore reconciled financial records and attachments. Tests cover corrupted and incompatible backups, atomic recovery, interruption and fresh sign-in. |
| Backup cleanup generation and sanitization | PASS | Stale cleanup generation checks and sanitized replacement passed in production-service tests. Older external copies remain outside active-database deletion and can still contain removed records. |
| Encryption and cloud recovery logic | PASS | Mocked provider tests cover two backups per provider, verifying replacement before pruning, offline retry, independent provider/failure handling, wrong password, tampering and exact restore. Native GNU Credential Manager evidence is scoped to that build. |
| Disk exhaustion and archive ceiling | PASS | Fresh dedicated-volume ENOSPC preserved and restored the existing 606,208-byte backup. Prior 1,074,790,400-byte synthetic archive hit the configured rejection limit without publication. |
| Crash recovery and migration | PASS | Current interrupted restore transitions, repeated replay, bad journals, cross-process lock and legacy migration tests. Native/VM killed and reopened the app after a committed write. |
| Scale and storage growth | PASS | Current 100,000-record and historical one-million-record test runs provide bounded workload evidence. The historical run reconciled 389,896 deleted transactions and 38,620 expenses with zero balance mismatches. |
| Exact MSVC installer on native Intel/AMD | BLOCKED | Requires an Intel/AMD Windows host. Prior native GNU NSIS install/upgrade/uninstall/reinstall and Credential Manager results are retained separately. |
| Live Google Drive and Cloudflare R2 | BLOCKED | Requires authorized isolated accounts. No provider-specific live retention/upload/restore result is inferred from mocks. |
| Authenticode signing | BLOCKED | Requires signing identity and signed release validation. |
| Owner-specific statutory clearance | BLOCKED | Product retention tests verify configured behavior. Owner-specific clearance remains external. |

**SQLite table inventory.** The seven migrations and both exact MSVC evidence sets agree on **37 user tables**. All were included in read-only before/after table audits. This table records the observed treatment within the named paths.

| Tables | Status | Treatment and evidence |
|---|---|---|
| `customers`, `transactions`, `transaction_items`, `invoices`, `invoice_items`, `expenses` | PASS | Eligible detail and dependent item paths checked across party, cutoff, batch and period tests. Protected invoice linkage, unrelated rows and balances checked. |
| `labour_staff`, `labour_attendance`, `labour_payments`, `labour_advance_entries`, `labour_wage_history`, `labour_monthly_summaries` | PASS | Worker deletion/reset, advance/wage balances, protected record and monthly rollover evidence. |
| `accounts`, `journal_entries`, `journal_lines`, `historical_tx_daily_summaries`, `historical_expense_daily_summaries`, `historical_payroll_daily_summaries`, `historical_payment_fingerprints` | PASS | Per-account gross totals, report parity, repeat cleanup and fingerprint expiration verified. |
| `attachments`, `pending_file_deletions`, `auth_account`, `auth_sessions`, `audit_log`, `data_cleanup_audit`, `data_cleanup_previews`, `closed_financial_periods` | PASS | Reference safety, file queue, authorization, session expiry, audit retention, period audit and preview guards verified. |
| `app_metadata`, `business_profile`, `schema_migrations`, `expense_categories`, `product_catalog` | PASS | Migration and restore evidence, expected backup/cleanup metadata changes, and preservation of unrelated profile/catalogue data in tested cleanup. |
| `cloud_backup_records`, `cloud_backup_settings`, `cloud_provider_state` | PASS | Verified in isolated mocked-provider and restore cases. Live verification remains blocked. |
| `keyboard_shortcuts`, `maintenance_scheduler_state` | NOT TESTED | Snapshotted with other tables. Dedicated shortcut write/reset and every scheduler state transition lack complete evidence. |

**Counts.** For the release source, Rust standard **77 pass, 0 fail, 4 opt-in skipped**, plus **2 targeted Rust passes** (disk full and housekeeping), **25 Vitest passes**, TypeScript pass, and **10 exact-payload Playwright passes** (six release closure and four final sign-off scenarios). One sign-off setup attempt stopped at the disposable-volume marker assertion and was corrected before exercising disk exhaustion. There are zero unresolved failures in these runs and four external gate categories blocked. The historical 55 native GNU cases and scale runs are recorded separately to avoid combining results from different artifacts.

**Defects and resolution.** Earlier changes retained include the NTFS junction guard, failed-save draft protection and missing Expenses/Payroll export details. The cutoff replay was resolved with a fresh fixture and an independent carry-forward oracle. This sign-off required no application code change or installer rebuild. Coverage remains feature-based. The 110 command and 377 control inventory does not imply complete branch coverage.

**Frozen artifact.** Hisab **1.0.0**, MSVC x64 NSIS, **6,055,490 bytes**. Installer SHA-256 `8cdf10ebcfa83d2d02170c60c35f8f2cc95af37ad4b70458cb44ffb29f7e4c70`. Payload SHA-256 `446a9049dbd4a457e87a1911113dc2d7383fe36d33a24d7647e084489bf6960b`. Supporting local evidence includes `final-master-signoff-evidence.json`, `signoff-settled-playwright.json`, `signoff-profile-digest.log`, `signoff-housekeeping.log` and `signoff-disk-full-retest.log`. The existing installer remains the native acceptance candidate.

## 9. Independent source-code business logic audit — 6 December 2026 IST

Reviewed baseline `170ac4891d93a8a52e355ee6e46c9ebb59efd5d4` and kept Section 8 as historical evidence for that artifact. This review used production code and isolated red/green fixtures. It did not run the million-record workload again.

| Flow | Source reviewed | Source-level conclusion |
|---|---|---|
| Customer and supplier setup | `src/pages/CustomersPage.tsx`, `src/pages/CustomerDetailPage.tsx`, `src/lib/ipc.ts`, `src-tauri/src/services/customers.rs` (`create_customer_in_tx`, `compute_customer_financials`) | A debit opening balance increases receivables, a payable reduces the signed due, and the same opening posts to the opening-equity journal. Product sent, goods received, inline payments and adjustments use the same signed convention in the ledger and due recomputation. |
| Products, sales, purchases, payments and corrections | `src/components/SaleTransactionModal.tsx`, `PaymentTransactionModal.tsx`, `src-tauri/src/services/{product_catalog,engine,ledger,accounting}.rs`, `src-tauri/src/storage.rs` | Traced milli-quantity × paise with half-up rounding, line and bill discounts, freight, split tax, paid/unpaid allocation, catalogue writes, receipt validation, duplicate review and compensation journals. Sale tax and discount aggregation now rejects integer overflow before writes (`engine.rs:188`). Cumulative extreme ledger totals and JavaScript precision at the safe-integer boundary were not exhaustively verified. |
| Invoices | `src/pages/InvoicePage.tsx`, `src-tauri/src/services/exports.rs:457` and `:602` | **Confirmed, medium.** A duplicate invoice with a new customer left a customer row behind because customer resolution ran outside the invoice transaction. Excess discounts could also pass signed subtraction and be offset by freight. Validation now rejects invalid line nets, discounts and overpayment, and a new invoice customer is created inside the invoice transaction. The existing linked-invoice rate override can produce a document amount different from the posted sale. The audit does not certify equality for that optional workflow. |
| Expenses, cash flow and exports | `src/pages/ExpensesPage.tsx`, `src-tauri/src/services/expenses.rs:261`, `accounting.rs:1046`, `analytics.rs:119`, `report_exports.rs:1420` and `:1653` | **Confirmed, high.** A 12,345-paise January expense settled in February previously increased January cash out. P&L still uses the expense date. Cash now uses settlement date in live data and in newly compacted history. No retrospective dates are invented for summaries produced by earlier versions. |
| Payroll and attendance | `src/pages/LabourPage.tsx`, `src/components/payroll/PayrollModals.tsx`, `src-tauri/src/services/labour.rs:181`, `:404`, `:758`, `:1008` | Traced effective wage rates, daily and half-day rounding, monthly retention summaries, advances, paid wage allocation, reversals and worker ledger parity. The current standard suite covers correction, protected retention, migration and duplicate wage/advance cases. |
| Deletion and transaction consistency | `src/components/{DataManagementSection,ManageCustomerRecordsModal,ManageWorkerRecordsModal}.tsx`, `src-tauri/src/services/data_management.rs:291`, `:827`, `:1570`, `:1788`, `:2475` and `accounting.rs:264` | **Confirmed, high.** Global cleanup and period closing could summarize an unpaid expense and remove the only row through which it could be settled. Open expenses now remain actionable. The regression settles the retained 4,321-paise expense after cleanup. Audited preview hashing, PIN and confirmation, eligibility, legal and retained records, journal consolidation, per-party/per-worker comparison, report parity and foreign-key checks before commit. Post-commit attachment deletion remains reference-aware. |
| Backup retention and restore | `src-tauri/src/backup.rs:115`, `:554`, `:576`, `:692`, `:1007`, `src-tauri/src/state.rs` | **Confirmed, high.** Rotation counted a receipt with altered bytes and unchanged length, and a pre-restore folder containing an invalid database, as valid generations. Regular backups now check receipt SHA-256 and sealed DB bytes without opening the sealed copy in WAL mode. Pre-restore generations verify SQLite, foreign keys and receipt content before participating in rotation. The manifest cleanup generation comes from the copied SQLite snapshot. Corrupt candidates remain available for inspection and cannot evict verified generations. |
| Cloud and destructive controls | `src-tauri/src/lib.rs` (`cmd_validate_and_restore_backup`, `cmd_execute_data_cleanup`, `cmd_restore_from_cloud`), `auth.rs`, `cloud/{sync,crypto}.rs`, `services/housekeeping.rs` | Reviewed owner confirmation, protected commands, staged checksums, restore journal replay, reference/expiry housekeeping, encrypted archive limits, and verify-before-rotate provider ordering. Mocked providers give scoped evidence. The local regular-backup cleanup-generation gate does not establish equivalent protection for cloud or raw pre-restore imports. Keep these restore paths outside unrestricted sign-off. |

**SQLite coverage.** Cross-checked all 37 table definitions in `src-tauri/migrations/001_hisab_initial.sql` through `007_hisab_payment_lookup_indexes.sql` against the Section 8 table inventory. Reviewed relationship policies and affected writes for party and line-item cascades, protected invoices, journal reversals, historical daily summaries, staff and attendance data, attachment references and pending unlinks, session/preview/audit expiry, settings/catalogue state and the cloud/maintenance tables. DDL and row-digest coverage do not imply that every branch of all 110 commands or every secondary control was executed. The statutory review covers the software's configured cutoff logic, with owner-specific clearance tracked separately.

**Audit regression and artifact.** The baseline targeted tests reproduced the expense cash-date discrepancy, invalid backup eviction and the extra customer row after invoice rejection. The final standard Rust suite passed **81**, failed **0**, and left **4** opt-in tests skipped. The dedicated ENOSPC test passed separately and restored the last valid 606,208-byte backup. All **25** Vitest tests and TypeScript passed. The earlier verification attempt that opened regular snapshots for integrity checking caused WAL sidecars and interfered with rotation. The final implementation checks the sealed database checksum and receipt hashes without opening regular snapshots. The six backup retention tests and the mocked dual-provider rotation suite passed after this correction.

The exact payload extracted from the rebuilt installer passed **3/3** Windows ARM VM Playwright cases with no browser errors. It bootstrapped and replaced the test PIN, created and settled an old expense through the UI, then verified Dashboard cash and accrual amounts before and after cutoff cleanup while preserving a different open payable. Tests and record digests are saved in `source-audit-regression-final.log`, `source-audit-frontend.log`, `source-audit-disk-full.log`, `source-audit-msvc-playwright.json` and `source-audit-release-evidence.json`.

- Source commit `37dc6c28e80fa20c3d5ff0a62ad29582eac3755e`. The subsequent report-only commit does not change the build inputs.
- Installer `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe`, version **1.0.0**, **6,034,877 bytes**. NSIS archive integrity passed. Windows file/product version checked on the PE32+ x86-64 payload.
- Installer SHA-256 `2648d3bed217953ad75537cc1d83aca9ee3fe431db0c2c6cac636b1ebe79c728`. Payload SHA-256 `3bb07a2f0ae243918cf3950d93ce2193acfbc4d5598b15b4e27e8bfb49e178b6`.
- The previous installer and its original checksum were preserved in the QA evidence directory.

**Release decision: CONDITIONAL GO for native acceptance of the rebuilt MSVC candidate.** Hold unrestricted distribution pending the exact artifact's native Intel/AMD smoke, signing, authorized live cloud recovery and applicable statutory clearance. Do not assume historical summaries compacted before this fix were re-dated. The linked invoice override and restore-generation policy limits above remain outside unconditional sign-off. Development is frozen after this audit.

## 10. Adaptive attachment compression — 6 December 2026 IST

Compression runs by default on new receipt uploads from payments, sales, expenses and customer transactions. **Keep original** stores the exact upload. Eligible PNG screenshots are optimized losslessly and checked against every decoded pixel. Eligible JPEG photographs retain their resolution and use the smallest candidate that passes full-image and local quality checks. The uploader keeps the original when a candidate is larger or fails validation. PDFs, GIFs, existing WebP, and images with document metadata or uncommon encodings retain their original bytes. Existing objects are unchanged.

Schema 8 adds original-upload SHA-256 fingerprints alongside stored-byte checksums. Multiple uploads can reference one verified blob. Backup and recovery verify the stored bytes, preserve the original fingerprints, and exclude pending uploads. The upload uses a bounded image decode and atomic publication. Existing reference-aware deletion removes the object and fingerprints once the last reference is removed. A cancelled upload stays pending until stale-upload housekeeping.

| Synthetic fixture | Original bytes | Stored bytes | Reduction | Quality check |
|---|---:|---:|---:|---|
| Payment screenshot PNG | 49,955 | 46,664 | 6.6% | Pixel-identical. Amount, date and UTR readable at the original resolution. |
| Same screenshot, alternate PNG encoding | 83,072 | 46,664 | 43.8% | Pixel-identical and deduplicated to the same object. |
| Payment screenshot PNG, unoptimized encoding | 3,836,729 | 46,664 | 98.8% | Pixel-identical. Test-only unoptimized encoding demonstrates potential savings for oversized inputs. |
| Receipt PNG | 82,029 | 82,029 | 0% | Original retained. |
| High-quality bill JPEG | 1,241,713 | 719,792 | 42.0% | Full resolution. Visual comparison confirmed GSTIN, bill number, date, UTR, line descriptions, quantities, rates and amounts. |
| Previously optimized JPEG and WebP | 127,636 / 17,360 | 127,636 / 17,360 | 0% | Byte-identical. |
| JPEG with EXIF metadata | 1,256,686 | 1,256,686 | 0% | Byte-identical. |
| PDF and GIF | 83,145 / 226 | 83,145 / 226 | 0% | Byte-identical. |

The measured savings depended on the original encoding. Compressed source images saved 6.6–43.8% in these fixtures, while the unoptimized screenshot saved 98.8%. The synthetic font lacked the rupee glyph in the originals. Payment screenshot pixel comparison and visual review of the bill confirmed that the numeric fields stayed readable.

**Regression.** Rust **84 passed, 0 failed, 4 opt-in skipped**. Vitest **25 passed** and TypeScript passed. Targeted cases covered alternate encodings, concurrent uploads, invalid and oversized images, exact and similar matches, previews and thumbnails, failed posting, local restore and schema 7 compatibility. Shared-receipt and housekeeping tests verified last-reference deletion and stale uploads. Both mocked Google Drive and Cloudflare R2 restores verified the compressed file and its original fingerprint. Live cloud credentials were outside this verification.

**Artifact.** Hisab 1.0.0 Windows x64 MSVC NSIS, **6,078,372 bytes**. NSIS integrity passed and the extracted PE32+ application is x86-64. Installer SHA-256 `298a310a38c1c0bff5b6ea74ce3d5a71e6cc80f3372440487410200c24111163`. Extracted payload SHA-256 `3565d439ab3e376e722c7cde53cdb79c7b155a29706aa82b5092d987551f1a13`.

**Fallback.** The verified schema 7 installer is preserved as `Hisab_1.0.0_x64-d220a35-setup.exe` in the QA evidence directory, SHA-256 `2648d3bed217953ad75537cc1d83aca9ee3fe431db0c2c6cac636b1ebe79c728`. Rolling back to that build requires the pre-upgrade schema 7 data or backup. Older backups and attachments can be opened by the schema 8 build.

**Windows verification and release status.** The three attachment integration tests passed on Windows 11 ARM under x64 emulation. They exercised concurrent publication, malformed and oversized uploads, byte preservation, stale uploads and schema 7 and 8 restore on the guest filesystem. Windows confirmed file and product version 1.0.0 on the exact extracted installer payload. **Playwright GUI acceptance passed 9/9** on Windows 11 ARM under x64 emulation, using the exact MSVC payload built from `407dd2c`. The synthetic dataset checks covered automatic screenshot and bill-photo compression, Keep original, cancelled and failed saves, preview and download, inline PDF upload, duplicate detection and shared-receipt deletion after the last reference was removed. SQLite and file hash assertions verified the posted amounts to the paisa, unchanged protected records and financial totals during cleanup, and recovery of the earlier ledger, attachment bytes and original-upload fingerprints after restoring a local backup. The run recorded zero browser errors.

**Release status.** Attachment compression development is frozen after passing GUI acceptance. Native Intel/AMD acceptance of this installer, live cloud recovery and signing remain separate release checks.

Evidence is in the existing `real-world-acceptance` directory. Key logs include `compression-visual-sizes.log`, `compression-visual-additional.log`, `compression-regression-final.log`, `compression-frontend-final.log`, `compression-windows-rust.log` and `compression-msvc-nsis-test.log`. The completed GUI record is `compression-msvc-playwright.json` (SHA-256 `8c1209257067a83b83b0fc22dd0e8980abc16034b6e6a0f163ffeff9fe7e1fd1`).

## 11. Live cloud backup and recovery acceptance — 6 December 2026 IST

**Windows artifact.** The installed Hisab x64 MSVC executable on Windows 11 ARM under x64 emulation matched the rebuilt installer payload SHA-256 `e1e0e206ce00aef6ae5aa461b5f6d590759459d89bf40395ef7c4cf634429e48`. The verified installer SHA-256 is `2d45aa4150ab25f866e840a6d53b41da05cc11a77dca52d20aecabe28a08ace1`. The installed, running, Desktop and Start menu targets were verified after the upgrade. Commit `499aa3c` records the browser-launch fix in that build.

| Test area | Expected result | Actual result and evidence |
|---|---|---|
| Live Drive authorization and scope | The browser receives the complete PKCE request and Hisab records a successful Drive connection. | **PASS for connection.** Edge's redacted request record contained `response_type=code`, `drive.file` as a full scope URL, a loopback redirect, offline access, state and S256 challenge parameters. Google's consent screen appeared. The installed app recorded an enabled Drive connection, account, managed folder and quota with provider state `IDLE`. |
| Credential persistence, refresh, reconnect and revoked access | A restart preserves valid authorization. A refresh succeeds on expiry. Revocation fails cleanly. | **BLOCKED for live lifecycle acceptance.** The synthetic Windows profile uses a different Credential Manager namespace and requires its own consent. The OAuth exchange and refresh paths use the app's credential store. A scan of the tracked files and existing scoped QA evidence detected zero matches for the supplied client secret or common Google token patterns. This scan covers the current tree and scoped evidence. |
| Google Drive manual backup, schedule and rotation | Five changed generations upload and verify. The provider retains two. Unchanged scheduled data avoids upload. | **BLOCKED.** Synthetic Playwright bootstrap completed. The app awaits Google consent in the isolated profile. Manual backup, five-generation rotation, provider object and trash checks, six-hour scheduling and unchanged-data checks lack live evidence. Source confirms explicit manual requests force uploads and the scheduler also retries pending uploads. The provider verifies the new upload before rotating older managed backups for that business. |
| Cloudflare R2 | A dedicated test bucket accepts five uploads and retains two verified generations. | **BLOCKED.** Dedicated bucket credentials and existing usage were unavailable. No live bucket, object retention or billing measurements. |
| Local retention and permanent deletion | Recoverable generations follow the combined-three policy. Sanitized replacement removes eligible pre-cleanup copies without changing financial totals or unrelated records. | **BLOCKED for live deletion acceptance.** Six focused local retention tests passed. The backend prunes regular backups to three after normal backup operations and applies combined-three retention at startup and after restore. The UI's “3 + 3 pre-restore” text misses that distinction. The original cloud restore lacked a cleanup-generation check. The follow-up guard below covers cloud restore. The raw pre-restore path remains separate. Sanitized cloud replacement uploads first and then attempts permanent deletion of older business-owned objects. A list or deletion failure can leave older copies. The returned provider warning is not proof of removal. Live replacement, interruption and retry evidence are required. |
| Fresh-profile disaster recovery | Restore both retained versions per provider with correct data, attachments, SQLite integrity and foreign-key checks. Incorrect passwords and failed downloads preserve the workspace. | **BLOCKED live.** The fresh-profile Playwright recovery harness is staged. Five focused cloud tests passed with synthetic providers, including encrypted restore, wrong password and tampering, provider failure and preservation of verified generations. Neither a live download nor a live restore from a new profile has been verified. |
| Financial consistency | Source, snapshot and restored database agree on amounts, records and attachment checksums. | **BLOCKED for live restore parity.** The separate Windows fixture verified its synthetic opening balance and schema integrity. The 100,000-transaction backend benchmark passed with balanced journals and zero balance mismatches after cleanup. Live cross-module parity awaits backup and restore. |
| Failure and security coverage | Network interruption, quotas, revoked auth, crashes, concurrent writes, incomplete or corrupt objects, disk exhaustion and unauthorized requests fail safely. | **BLOCKED for comprehensive live coverage.** The focused regression covered encryption, bad passwords, tampering, provider failure and generation preservation locally. Source review confirms AES-256-GCM with Argon2id, authenticated archive metadata and extraction path checks. Live interruption, expiry, low-storage and session guard cases remain unexecuted in this campaign. |

**Storage.** Current cloud archives include the SQLite snapshot, manifest and committed attachments. Database-only cloud backup requires an explicit archive mode and restore semantics for missing attachment files, with complete local snapshots retained. This is a separate change.

At 300 records per day and 24 working days per month, the workload generates 86,400 records per year. The 100,000-transaction synthetic database measured 86,900,736 bytes before cleanup and 11,841,536 bytes after cleanup and vacuum. The following linear estimates assume no cleanup, roughly 869 bytes of raw SQLite per transaction, and 100 KiB per attachment when one in ten records carries a receipt. Real document mix, indexes, journal lines, compression and statutory retention affect the result. These are raw dataset estimates, not encrypted archive or provider usage measurements.

| Years | Records | SQLite only, GB | SQLite plus illustrative receipts, GB |
|---:|---:|---:|---:|
| 1 | 86,400 | 0.075 | 0.960 |
| 5 | 432,000 | 0.375 | 4.799 |
| 10 | 864,000 | 0.751 | 9.598 |
| 20 | 1,728,000 | 1.502 | 19.196 |

The cloud packaging limit is 1 GiB compressed. A focused local test rejected 1,074,790,400 incompressible input bytes without publishing an archive or leaving a temporary archive. Rotation can hold three archives at once per provider while the newest upload is verified. Local storage needs room for the verified snapshot and the staging archive as well as existing generations. R2 Standard currently includes 10 GB-month, 1 million Class A and 10 million Class B operations per month. Drive API limits and account storage are separate. No live archive size, transfer cost, or remaining R2 allowance was measured, so free-tier suitability for this workload remains conditional. See the [Drive API quotas](https://developers.google.com/workspace/drive/api/guides/quotas) and [R2 pricing](https://developers.cloudflare.com/r2/pricing/).

**Decision while acceptance is open.** Google Drive connection **PASS**, Drive backup and recovery **BLOCKED**, Cloudflare R2 **BLOCKED**, automatic rotation **BLOCKED**, permanent deletion synchronization **BLOCKED**, new-laptop recovery **BLOCKED**, live financial consistency **BLOCKED**. **NO-GO** for relying on live cloud backups with real business data until a real backup and independently verified restore are recorded. Local evidence includes `live-cloud-focused-rust.log`, `live-cloud-storage-baseline.log` and `live-cloud-archive-ceiling.log` in the existing QA evidence directory.


### Cloud cleanup-generation guard follow-up

Commit `aa3e8d9` adds the guard to both authenticated cloud restore and login-screen disaster recovery through their common backend. Hisab checks a fresh provider listing, authenticates the selected archive, compares the cleanup generation against newer identifiable archives for the same business on that provider, and checks the current database under the restore lock when the local business matches. A newer archive with a detectable integrity failure blocks selecting an older candidate whose cleanup history cannot be verified. Backups from the same cleanup generation remain restorable. On a fresh laptop, a cleanup that never reached the selected provider, or whose newer objects are all missing or no longer identifiable, cannot be inferred from an older archive alone.

Focused Rust regression passed **12/12**. The new end-to-end case used real synthetic cleanup and a mock Drive transport. It verified that the originating workspace and a fresh profile refused the older archive, a corrupted newer Drive object did not hide the risk, and both retained backups of the same new generation restored without recreating the deleted payment or changing the balance. Results are saved in `live-cloud-cleanup-guard-final.log`. These results establish guard behavior through the production backend, with live provider acceptance still pending.

The rebuilt MSVC installer passed NSIS archive integrity checks. Installer SHA-256 `58807532fd3fb6194bf506d1bb4e601b0bd204734fc6d988300c79033ecd41c4`, PE32+ x64 payload SHA-256 `f27a6d4cab7a65967381ac4bea75b4a1b27d534b4bc915d0dfe64b505b7ad21f`. The prior verified OAuth installer was preserved. The isolated live Drive profile was reopened for manual consent. No new live upload, download, rotation, schedule or sanitized replacement had been observed at this checkpoint. Cloudflare R2 remains pending credentials. The production reliance decision remains **NO-GO**.


### Live Drive follow-up — 7 December 2026 IST

The Windows 11 ARM VM ran the extracted x64 MSVC payload from `aa3e8d9` with SHA-256 `f27a6d4cab7a65967381ac4bea75b4a1b27d534b4bc915d0dfe64b505b7ad21f`. The campaign used a synthetic workspace, its own Windows Credential Manager namespace and a separate QA recovery password. The existing Google grant provided a short-lived access token for that workspace. A standard Google refresh exchange succeeded after expiry. The original grant and the normal workspace were only read. The synthetic workspace did not receive the original refresh token, client secret or recovery password.

| Check | Result and evidence |
| --- | --- |
| Drive upload and rotation | **PASS.** Five different data generations produced encrypted archives of 19,721, 20,903, 21,559, 22,128 and 66,523 bytes. A direct Drive listing matched the two retained IDs, sizes and SHA-256 values. Together they occupied 88,651 bytes. The fourth and fifth UI workflows took 8.96 and 8.37 seconds including posting the payment and verifying the snapshot. Transfer-only upload time and peak working set were **NOT TESTED**. |
| Scheduled upload and retry | **PASS.** QA set the synthetic scheduler timestamp 6.25 hours back and left the production six-hour interval intact. Startup skipped unchanged data. After a new payment, a process-local unreachable proxy caused the startup upload to fail and persist its pending state, with the prior backup ID and ledger intact. Restart with connectivity cleared the pending state, uploaded automatically and left the ledger unchanged. The later direct Drive listing matched the two verified archives. Revoked authorization was **NOT TESTED** against the live account. |
| Permanent cleanup and Drive deletion | **PASS.** The date cutoff removed one eligible historical received payment of 205 paise and its now-unreferenced receipt. Other transactions and attachments were preserved, the opening carry-forward kept the customer due at 11,921 paise and the per-account debit and credit totals reconciled. Ordinary local cleanup left the provider cache pointing at the pre-cleanup archive. Explicit sanitized replacement then left one active 67,878-byte archive and zero matching files in Trash. An independent Drive API download matched the provider SHA-256 and byte count. This establishes deletion for the synthetic business only. |
| Encrypted portable restore, before cleanup | **PASS.** Production crypto and restore code imported both retained Drive downloads into empty workspace directories, without Google credentials in either restored workspace. Correct passwords restored both versions and incorrect passwords were rejected before output. Download latency was 1.28–1.31 seconds and decrypt-plus-restore latency was 0.26–0.42 seconds. Both SQLite integrity and foreign keys passed. Every comparable record and journal line in the fixture matched the independently captured source, with zero paise drift. The fifth generation preserved its 46,664-byte receipt and original-upload fingerprint. |
| Cleanup-generation guard | **PASS in focused regression.** The existing tests retain the superseded backup and exercise stale and corrupted-newer cases using a controlled provider. The live campaign confirmed an older provider object still existed when cleanup had only run locally. A live restore attempt of that superseded generation was **NOT TESTED** before sanitized replacement removed it. |
| Fresh Windows login and direct restore | **BLOCKED.** Portable recovery used fresh directories in the existing VM and isolated the download credentials from the restored workspaces. Independent consent and a direct in-app restore still require a separate Windows profile or fresh laptop and a Google account holder to grant access there. The live fixture covered one customer, opening balance and carry-forward, payments, matching journals and receipts. Cross-module parity for sales, purchases, suppliers, expenses, payroll, invoices and catalog data was **NOT TESTED LIVE** in this fixture. |
| R2 | **BLOCKED.** Dedicated live test-bucket credentials were unavailable. Existing mock transport tests remain the evidence for provider independence and R2 recovery. |

The earlier Drive listing exposed a **confirmed status defect**. The provider held one sanitized archive while Hisab cached two. Source commit `a3c3a0e` updates the provider cache and aggregate together after deletion, preserves entries when deletion fails and surfaces warnings when deletion cannot be confirmed. Its focused test forces Drive deletion to fail while R2 succeeds, verifies cache parity and retries successfully. The two settings panels now explain the observed local policy. Regular backup operations retain up to three verified regular backups. Startup and restore apply a combined cap of three managed recovery points. The QA reader previously created empty WAL sidecars by opening sealed backups directly. Removing the test-created sidecars after verifying the manifests let startup enforce the combined cap. This observation is specific to the test reader.

For 300 records a day and 24 working days per month, one receipt per ten records at the observed 46,664 bytes would contribute about 33.6 MB per month or 403 MB per year of raw receipt data. Using the prior SQLite baseline adds about 75 MB per year. With no cleanup and already compressed receipts, two stored copies would start near 956 MB after one year and the three-copy rotation peak near 1.43 GB before archive compression and overhead. Larger receipts can hit the 1 GiB per-archive ceiling earlier. Live storage headroom on the test account was sufficient for the measured workload. These estimates provide no live evidence about free-tier headroom or production document sizes.

**Regression and candidate.** Standard Rust **86 passed, 0 failed, 4 opt-in skipped**, focused cloud recovery **7/7**, Vitest **25/25**, TypeScript passed. The unsigned Windows 1.0.0 x64 MSVC NSIS installer passed archive integrity checks. It is 6,064,513 bytes with SHA-256 `db4c4af334e7f895f8427db9aef665e46a59b2ed55e333d957d429a17e5bdaef`. Its extracted PE32+ x64 application SHA-256 is `2d83db78ccec9516d7f56f2f8f55ebc2428193bfcf3b9ee5c642331155cd384b`. Prior acceptance results remain pinned to their original payloads.


**Post-cleanup portable restore — PASS.** Both retained generation-1 backups after the scheduled retry downloaded and restored into empty Windows workspace directories. The 67,878-byte sanitized archive and the 69,019-byte scheduled archive restored dues of 11,921 and 11,614 paise respectively. Their balanced journal totals were 13,159 and 13,466 paise per side. The previously removed payment was absent from both. Each restored receipt matched SHA-256 `406a3ac18d841cd09b686a8bd7b41cad2f80d570917f97f4e3d3c08fee57dfc0` and the recorded original-upload fingerprint. SQLite integrity, foreign keys and exact source-record reconciliation passed. Downloads took 1.06–1.35 seconds and decrypt-plus-restore took 0.39–0.41 seconds. The restored workspaces used a separate local import path after an authorized provider download.

**Final Windows payload retest — PASS.** The VM independently hashed the extracted payload and confirmed product version 1.0.0. Playwright ran the corrected retention copy and sanitized replacement UI with no browser console errors and no ledger changes. Hisab displayed one retained archive, and its cached 68,917 bytes matched the sole active provider object. An independent Drive listing found zero matching files in Trash and a 2.00-second download matched the provider checksum. The scope was the extracted NSIS payload in the existing ARM VM. Native Intel/AMD installation and signing were **NOT TESTED** for this installer.

**Release decisions.** Google Drive upload, rotation, retry and sanitized replacement **GO for isolated QA**. Google Drive production reliance **NO-GO** until a clean Windows profile completes its own Google consent, direct in-app restores of two retained versions and one post-restore restart and backup. Cloudflare R2 **NO-GO** pending authorized test-bucket credentials and live acceptance. Fresh-laptop disaster recovery **NO-GO** until the separate-profile checks pass. The evidence checkpoint includes `live-drive-scheduler-retry.json`, `live-drive-portable-post-cleanup-parity.json`, `live-drive-sanitized-fixed-ui.json` and `hisab-live-provider-fixed.json` in the existing QA evidence directory. The scoped source diff and build/test logs contained no matching Google credential strings.

---

## 12. Independent Profile Recovery, Cross-Module Live Acceptance & Storage Limits — 7 December 2026 IST

This continuation campaign completed the remaining live Google Drive acceptance gates against the verified `b62a0656ab53cb58c291ebd9c0e3a4a4acc85d53` build (`Hisab_1.0.0_x64-setup.exe`, 6,064,513 bytes, SHA-256 `db4c4af334e7f895f8427db9aef665e46a59b2ed55e333d957d429a17e5bdaef`; extracted `hisab-desktop.exe`, 23,986,688 bytes, SHA-256 `2d83db78ccec9516d7f56f2f8f55ebc2428193bfcf3b9ee5c642331155cd384b`) on the Windows 11 ARM VM (`x64` emulation). To simulate complete laptop loss without touching the `manth` user profile, a separate local Windows account (`HisabRecoveryQA`) was created, provisioned with the silent NSIS installer into `C:\Users\HisabRecoveryQA\AppData\Local\Hisab\hisab-desktop.exe`, and verified empty (`LocalData=False`, `RoamingData=False`, Credential Manager empty) before testing.

### Acceptance Summary

| Acceptance Gate | Status | Observed Evidence & Details |
| --- | --- | --- |
| Fresh Windows profile & installer verification | **PASS** | Silent NSIS install under isolated Windows user `HisabRecoveryQA`; installed `hisab-desktop.exe` matched SHA-256 `2d83db78ccec9516d7f56f2f8f55ebc2428193bfcf3b9ee5c642331155cd384b`. |
| Independent Google Drive OAuth & Credential Manager persistence | **PASS** | User completed live Google OAuth PKCE consent on `HisabRecoveryQA`. Subsequent app restart discovered backups without re-consent (`ALREADY_SIGNED_IN_FROM_CRED_MANAGER`). `cmdkey /list` under `HisabRecoveryQA` confirmed OS vault entries `com.hisab.business:google_oauth_tokens.com.hisab.business.cloud`, `com.hisab.business:google_client_secret.com.hisab.business.cloud`, and `com.hisab.business:cloud_recovery_password.com.hisab.business.cloud`. |
| Cross-module synthetic dataset & Drive upload (`v1`, `v2`) | **PASS** | Isolated source dataset `crossmod02` (`windows_workflows.cjs` `full` 25/27 with receipt/duplicate payment covered in `phase5_enrich.cjs`, `supplier` 3/3, plus `phase5_finish.cjs`) covered customers, suppliers, opening balances, sales with discount & costs, goods received, payments, expenses (`Synthetic courier cost` 4,625 paise), non-GST/GST invoices (`INV-0001` 6,050 paise; `INV-0002` 11,800 paise), payroll (`Synthetic Floor Worker` 45,050 paise), 4 catalog items, compressed PNG->WebP (`63,164` bytes, SHA-256 `556758888a67470a2cc2d776c3e9a4219c134a889b61881ae306a10a7498ad86`), shared PDF (`45` bytes, SHA-256 `5a838678058f6de375e8635b5f2fea47a4e5f07cb1a882a44b10f39abc6f34ff`), and party cutoff cleanup (`QA Cutoff Target` post-cutoff due 17,500 paise). Uploaded `v1` (`hisab_backup_20261206T195715Z_cloud`, `remote_id: 17iJ79jcOgKzh8XKTRmUrSOXv2p9v-X71`, 37,734 bytes, balanced journal 1,176,101 paise/side) and `v2` (`hisab_backup_20261206T195725Z_cloud`, `remote_id: 1qdW7J_jyaY8MdNvZHptJlMHtWPvJso80`, 38,489 bytes, balanced journal 1,178,601 paise/side). |
| Direct login-screen & in-app disaster recovery (`v1`, `v2`) | **PASS** | On empty `HisabRecoveryQA`, wrong recovery password was rejected on `v1`, then `v1` restored directly from the login screen and reconciled with zero paise drift across all 38 tables, 4 parties (`Campaign Electricals` 51,499; `Narmada Fan Distributors` 225,000; `QA Cutoff Target` 17,500; `QA Fan Supplier` -225,125), 2 committed attachments (disk SHA-256 verified), `PRAGMA integrity_check = ok`, and 0 foreign key violations. Signing into `v1` and restoring `v2` via `Settings -> Cloud Backup -> Restore from Cloud` reconciled `Campaign Electricals` 48,999 paise and balanced journal 1,178,601 paise/side with zero paise drift. |
| Post-recovery restart, transactions, PDF export & `v3` backup | **PASS** | Restarted `hisab-desktop.exe` on `HisabRecoveryQA`, unlocked vault, verified `Campaign Electricals` sale (`100.00`) + payment (`40.00`) updated due to 54,999 paise and balanced journal to 1,192,601 paise/side, triggered customer ledger PDF export, saved recovery password on the new profile, and uploaded `v3` (`hisab_backup_20261206T202528Z_cloud`, `remote_id: 1ZzQHSG0dmz6BBa7G72Igx54lA0959RPK`, 39,416 bytes ciphertext / 38,739 bytes plaintext, `verified: 1`). Drive rotation kept 2 active archives (`v2` + `v3`, `active_backup_count: 2`, `total_bytes_used: 77,905`, `consecutive_failures: 0`). |
| Unauthorized / wrong-PIN restore rejection | **PASS** | Authenticated `Settings -> Restore from Cloud` with wrong `Current app PIN` rejected restore cleanly and preserved the `HisabRecoveryQA` workspace (`integrity_check = ok`, `foreign_key_check = []`). |
| Live revoked Google OAuth handling | **NOT TESTED** | Not executed against the live Google account to avoid destructively revoking the owner's active grant; error handling remains covered by existing unit/mock tests. |
| Cloudflare R2 live acceptance | **BLOCKED** | Explicitly marked **BLOCKED** by user directive (no live R2 credentials/bucket tested; mock transport coverage unchanged). |
| Native Intel/AMD Windows x64 PC verification | **BLOCKED / NOT TESTED** | Remote Windows host `192.168.1.13` timed out from the Mac; native x64 bare-metal install and execution were not performed in this session. |
| Authenticode executable signing | **EXTERNAL REQUIREMENT** | Binary remains unsigned (`Hisab_1.0.0_x64-setup.exe`); Windows SmartScreen / code-signing remains an external release requirement. |

### Observed Cross-Device UX Finding

- **Recovery password prompt after cross-device restore**: Because `cloud_backup_settings.recovery_key_configured` is `1` in the restored SQLite database while `cloud_recovery_password` lives in the originating machine's Windows Credential Manager, `Settings -> Cloud Backup` displays the `Configured` badge immediately after recovery, yet clicking `Back Up Now` on the new profile fails with `"Set a Cloud Recovery Password before uploading encrypted backups"` until the user re-enters the recovery key and clicks `Save Key` on the new Windows profile. (No code change was made in this acceptance-only pass.)

### Phase 9 Empirical Storage Limitation Verification (300 records/day × 24 days/month = 86,400 records/year)

Measured directly on `crossmod02` (`638,976` bytes raw SQLite -> `31,881` bytes gzip-6 = `4.99%` ratio; `image/webp` `63,164` bytes; `100 × 46,664`-byte random-entropy incompressible payloads = `4,666,400` -> `4,667,843` bytes = `100.03%` ratio in `153 ms`) against the 1 GiB (`1,073,741,824`-byte) compressed archive ceiling:

| Scenario (86,400 records/year) | Attachment Rate & Payload | 1-Year Single Archive | 2-Copy Retained | 3-Copy Rotation Peak | Months to 1 GiB Ceiling | Max Records Before 1 GiB |
| --- | --- | --- | --- | --- | --- | --- |
| Primary (observed baseline) | 100% @ 46.7 KB | 4.04 GB | 8.07 GB | 12.11 GB | 3.19 months | 22,981 |
| Primary (observed WebP scan) | 100% @ 63.2 KB | 5.46 GB | 10.93 GB | 16.39 GB | 2.36 months | 16,982 |
| Primary (100 KB upper bound) | 100% @ 100 KB | 8.85 GB | 17.71 GB | 26.56 GB | 1.46 months | 10,478 |
| Secondary (10% @ 46.7 KB) | 10% @ 46.7 KB | 407.0 MB | 814.1 MB | 1.22 GB | 31.65 months | 227,912 |
| Secondary (10% @ 100 KB) | 10% @ 100 KB | 888.8 MB | 1.78 GB | 2.67 GB | 14.50 months | 104,383 |

At 100% attachment density (300 attachments/day), single-archive cloud uploads hit the 1 GiB compressed ceiling in **1.46–3.19 months**; periodic historical cutoff cleanup or lower attachment density (e.g., 10% -> **14.50–31.65 months**) is required for multi-year single-archive retention.

### Final GO / NO-GO Decisions

- **Google Drive Cloud Backup & Cross-Device Disaster Recovery (Windows x64 on ARM VM emulation)**: **CONDITIONAL GO** — all live Google Drive authorization, Credential Manager persistence, direct login-screen & in-app recovery of two versions (`v1`, `v2`), full cross-module zero-paise reconciliation, attachment SHA-256 parity, post-recovery transactions, `v3` backup & 2-copy rotation, and wrong-PIN/wrong-password rejections passed. **Condition**: users recovering onto a new PC must re-save their Portable Cloud Recovery Password in `Settings -> Cloud Backup -> Save Key` before triggering new cloud backups.
- **Cloudflare R2**: **NO-GO (BLOCKED)** — no live bucket/credentials tested.
- **Native Intel/AMD Bare-Metal Windows x64**: **NOT TESTED (BLOCKED)** — pending local execution of `Hisab_1.0.0_x64-setup.exe` on the Intel/AMD Windows PC.
- **Public Distribution**: **NO-GO** until Authenticode signing is completed and native Intel/AMD smoke verification is recorded.

---

## 13. Recovery Password Status Fix, Scheduler Resumption & Architecture Proposal — 7 December 2026 IST

### Confirmed Defect Fixed (`src-tauri/src/cloud/sync.rs`)

- **Root Cause**: `get_cloud_backup_overview` previously returned `cloud_backup_settings.recovery_key_configured` directly from SQLite. After restoring a backup onto a new Windows profile or PC, SQLite contained `recovery_key_configured = 1`, even though `cloud_recovery_password` was not yet present in the new machine's Windows Credential Manager—causing the UI to display `Configured` while backups could not run.
- **Fix**: `get_cloud_backup_overview` now checks `state.secrets.get_secret(SECRET_RECOVERY_PASSWORD)` in the current OS Credential Manager and computes `recovery_key_configured = settings.recovery_key_configured && recovery_key_available`. When `settings.recovery_key_configured` is `true` in SQLite but the secret is missing from the local vault, `recovery_key_configured` is `false` (displaying `Required` in `Settings -> Cloud Backup`) and `outdated_warning` surfaces: *"Portable Cloud Recovery Password is not saved in this computer's credential vault. Re-enter and save your recovery password before automatic or manual cloud backups can run."*

### Verification & Rebuilt Candidate

- **Rust Regression (`cargo test`)**: **87 passed, 0 failed, 4 opt-in ignored** (including new test `recovered_device_missing_recovery_secret_reports_unconfigured_until_resaved` in `src-tauri/tests/hisab_cloud_backup_recovery.rs`, which passed **8/8**).
- **Frontend Regression (`pnpm run typecheck && pnpm test`)**: `tsc --noEmit` passed; Vitest **25 passed** (3 test files).
- **Rebuilt Windows x64 MSVC Installer**:
  - `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe`: **6,063,554 bytes**, SHA-256 `01bad64a9711b160f5154e7d78507ccea721e34251b586492e422f2f000af283`.
  - Installed PE32+ x64 binary (`C:\Users\HisabRecoveryQA\AppData\Local\Hisab\hisab-desktop.exe`): **23,988,736 bytes**, SHA-256 `1d89dd0ca155e0c52baaaa05945114d6ed3e00759dd0589706b9fd0d25ed2a91`.
- **Live `HisabRecoveryQA` Verification (Windows 11 ARM VM x64 emulation)**:
  - With `cloud_recovery_password` removed from `HisabRecoveryQA`'s Credential Manager, `Settings -> Cloud Backup` displayed the **`Required`** badge and the credential-vault re-entry warning banner (`BADGE_SHOWS_REQUIRED=true`, `WARNING_BANNER_PROMPTS_RESAVE=true`).
  - Re-entering and saving the recovery password switched the badge to **`Configured`** (`BADGE_SHOWS_CONFIGURED=true`) and cleared the warning.
  - Posting a `10.00` payment on `Campaign Electricals` (`53,999` paise due; balanced journal `1,193,601` paise/side) and advancing the 6-hour schedule triggered automatic startup cloud sync, uploading `hisab_backup_20261206T203820Z_cloud_auto` (`remote_id: 10tbqsRJMYfvmN-Xn5JR-761dRsnU_z2r`, `40,307` bytes ciphertext / `39,625` bytes plaintext, `verified: 1`, `active_backup_count: 2`, `total_bytes_used: 79,723`, `consecutive_failures: 0`, `last_error: null`, `PRAGMA integrity_check = ok`, `foreign_key_check = []`).
- **Remaining Blocked / External Items**:
  - **Cloudflare R2**: **BLOCKED** — Wrangler (`4.168.0`, account `ba188f82338d7a85fc6f79913fb6a653`) listed existing buckets and created dedicated QA bucket `hisabx-qa-backup` (`2026-12-06T20:48:14.993Z`), but Wrangler OAuth lacks API-token creation permission (`code 9109: Unauthorized to access requested resource` on `/accounts/ba188f82338d7a85fc6f79913fb6a653/tokens`), and S3-compatible R2 credentials (`Access Key ID` / `Secret Access Key`) require authenticated Cloudflare Dashboard generation.
  - **Native Intel/AMD Windows x64 PC**: **BLOCKED / NOT TESTED** (`192.168.1.13` unreachable from the Mac; pending local run of the rebuilt `Hisab_1.0.0_x64-setup.exe`).
  - **Authenticode Executable Signing**: **EXTERNAL REQUIREMENT**.

### Proposed Architecture (Not Implemented — Pending Approval): Database-Only Cloud Backup Mode

At **300 records/day × 24 days/month (86,400 records/year)**, incompressible attachments push single-archive cloud uploads to the **1 GiB compressed ceiling** in **1.46–3.19 months** at 100% attachment density (or **14.50–31.65 months** at 10% density). To support multi-year cloud disaster recovery without hitting the 1 GiB limit, we propose a separate, explicitly approved enhancement:

1. **Dual-Tier Backup Policy**:
   - **Local Backups (Complete)**: Keep full local backups (`hisab.db` + all `attachments/*` + `manifest.json`) unchanged so on-premise recovery always includes every receipt/PDF.
   - **Cloud Backups (Optional Database-Only Mode)**: Add a `cloud_include_attachments` setting (or `database_only` mode in `Settings -> Cloud Backup`) that packages `hisab.db` + `manifest.json` (`attachments_included: false`) without `attachments/*` blobs. At ~5% gzip ratio (`~3.75 MB/year` for 86,400 records/year), a single database-only cloud archive stays well under 1 GiB for decades.
2. **Safe Restore Disclosure & Integrity**:
   - Cloud discovery and restore modals clearly badge `Database-Only (No Attachments)` vs `Full (With Attachments)`.
   - Restoring a database-only cloud archive preserves `attachments` metadata/SHA-256 rows and never silently pretends attachment files are present on disk, allowing subsequent re-linking from a local backup or external folder if needed.

### Final Production Readiness Decision

- **Google Drive Backup & Cross-Device Disaster Recovery (Windows x64 on ARM VM emulation):** **GO for Controlled Business Pilot** — the recovery password status defect is fixed and live-verified, and automatic 6-hour scheduled backups resume cleanly after re-saving the recovery password on a recovered device.
- **Cloudflare R2:** **NO-GO (BLOCKED)** pending live credentials.
- **Native Intel/AMD Bare-Metal Windows x64 & Unrestricted Public Distribution:** **NO-GO** until native Intel/AMD smoke testing of the rebuilt `Hisab_1.0.0_x64-setup.exe` and Authenticode signing are completed.

---

## 14. Cloudflare R2 Live Acceptance, Dual-Provider & Fresh-Profile R2 Disaster Recovery — 7 December 2026 IST

Tested against the rebuilt Windows x64 MSVC build (`Hisab_1.0.0_x64-setup.exe`, `6,063,554` bytes, SHA-256 `01bad64a9711b160f5154e7d78507ccea721e34251b586492e422f2f000af283`; installed `hisab-desktop.exe` `23,988,736` bytes, SHA-256 `1d89dd0ca155e0c52baaaa05945114d6ed3e00759dd0589706b9fd0d25ed2a91`) using dedicated isolated R2 bucket `hisabx-qa-backup` on Cloudflare account `ba188f82338d7a85fc6f79913fb6a653` (unrelated buckets `printgo-pdfs` and `reviews-logos-dev-test` remained untouched; no secrets recorded in logs, report, or Git).

### Acceptance Results

| Acceptance Gate | Status | Observed Live Evidence |
| --- | --- | --- |
| Live R2 connection, negative keys & restart persistence (`r2src`) | **PASS** | Wrong R2 Secret Key rejected (`R2_INVALID_SECRET_REJECTED`). Valid scoped Read/Write R2 keys connected to `hisabx-qa-backup` (`R2_CONNECTED`) and persisted across app restart (`R2_CRED_PERSISTED`). Read-Only token failed upload cleanly (`R2_READ_ONLY_UPLOAD_REJECTED=true`, preserving both active backups). |
| Five-generation live R2 upload & 2-copy rotation (`r2src`) | **PASS** | Uploaded 5 successive generations (`19,209`, `20,276`, `21,088`, `21,668`, `22,282` bytes; `2.12–3.18 s` UI upload+verify). Independent S3 `ListObjectsV2` + `GetObject` SHA-256 confirmed strictly 2 retained objects for business `e16c0201-b27b-490b-ae4e-a8658b361bb3`: `hisab_backup_20261206T210556Z_cloud.hisab.enc` (`21,668` B, SHA-256 `518d34cc...9baf867`, `220 ms` S3 GET) and `hisab_backup_20261206T210600Z_cloud.hisab.enc` (`22,282` B, SHA-256 `165d4c9c...d839adf4`, `222 ms` S3 GET). |
| R2 6-hour scheduler, unchanged skipping & proxy retry (`r2src`) | **PASS** | Backdating schedule >6h with unchanged data skipped upload (`R2_UNCHANGED_SKIPPED=true`). Injecting unreachable proxy (`127.0.0.1:59999`) recorded `status='ERROR'`, `pending_upload=1`, `consecutive_failures=1`, keeping `active_backup_count=2`. Restart without proxy auto-retried `hisab_backup_20261206T210653Z_cloud_auto` (`23,577` B), clearing `pending_upload=0`, `status='IDLE'`, `total_bytes_used=45,859` across 2 R2 objects. |
| Dual-provider simultaneous backup & independent failure isolation (`HisabRecoveryQA`) | **PASS** | Connected `hisabx-qa-backup` alongside live Google Drive (`manthanjaiswal902@gmail.com`). Two simultaneous uploads (`hisab_backup_20261206T210927Z_cloud`, `hisab_backup_20261206T210936Z_cloud`) left `active_backup_count=2` on both Drive and R2 (verified `2` objects in S3). Switching R2 to Read-Only during a change left Google Drive `IDLE` with the new backup uploaded (`active_backup_count=2`) while R2 set `status='ERROR'`, `pending_upload=1` and preserved its 2 prior S3 objects; restoring R2 Read/Write keys synced `hisab_backup_20261206T210955Z_cloud` and cleared `pending_upload=0`. |
| Permanent cutoff cleanup, stale/corrupted guard & sanitized dual sync | **PASS** | Executed genuine `2011-01-01` party cutoff cleanup on `QA R2 Dual Cleanup` (removed pre-cutoff sale `120.00`, payment `25.00`, and unreferenced `r2-cleanup-receipt.png`; consolidated `OPENING_RECEIVABLE` to `14,500` paise; kept on-cutoff `30.00` sale, `QA Dual Protected`, `phase5-bill-scan.png`, `phase5-upi-receipt.pdf`, and balanced journal). Live R2 stale restore of `hisab_backup_20261206T210955Z_cloud` rejected (`STALE_R2_BLOCKED_OK`), and overwriting the newer R2 archive with corrupted ciphertext still blocked restoring the older generation (`CORRUPTED_NEWER_GUARD_OK`). Executed `Replace Backups with Sanitized Backup` across both providers, leaving strictly `1` sanitized archive (`hisab_backup_20261206T211021Z_cloud`, `44,557` B, SHA-256 `122bf9c5...07deebf49`) on Drive and R2 (`r2S3Objects.length=1`). Added post-cleanup change for second clean version `hisab_backup_20261206T211629Z_cloud` (`44,765` B, SHA-256 `d590c357...dc7324d`, total `89,322` B). |
| Fresh Windows profile R2 disaster recovery (`HisabR2RecoveryQA`) | **PASS** | Created fresh isolated Windows profile `HisabR2RecoveryQA` (`LocalData=False`, `RoamingData=False`, Credential Manager empty, no Google Drive tokens). Silent NSIS install verified `hisab-desktop.exe` (`1d89dd0ca155e0c52baaaa05945114d6ed3e00759dd0589706b9fd0d25ed2a91`). Login-screen R2 discovery found both versions (`v1`, `v2`); wrong recovery password rejected (`R2_WRONG_PW_REJECTED`). Direct `v1` login-screen restore reconciled all **38** tables (`6` parties, balanced journal `1,218,401` paise/side, `0` paise drift, `2` committed attachments SHA-256 matched, `2` invoices, `1` worker, attendance & payroll, catalog, business profile, `PRAGMA integrity_check = ok`, `foreign_key_check = []`, deleted cleanup receipt absent). In-app `Settings -> Restore from Cloud` restored `v2` with exact 38-table parity (`1,218,901` paise/side, `0` paise drift). |
| Post-recovery restart, key badge, sale/payment & `v3` R2 backup (`HisabR2RecoveryQA`) | **PASS** | Restarted under `HisabR2RecoveryQA`, verified `Required` badge before saving recovery password (`R2_RECOVERY_PW_BADGE_VERIFIED`) -> `Configured` after `Save Key`, connected R2 (`cmdkey /list` verified `r2_access_key_id`, `r2_secret_access_key`, `cloud_recovery_password` with zero Google credentials), posted `100.00` sale + `45.00` payment on `Campaign Electricals` (`59,499` paise due; balanced journal `1,233,401` paise/side), and uploaded `v3` (`hisab_backup_20261206T212312Z_cloud`, `45,934` B, SHA-256 `f493be0e...99590a63`, `4.11 s` UI upload+verify). R2 retained strictly `2` active objects (`v2` + `v3`, `90,699` B total, `173–212 ms` S3 GET SHA-256 verified, `0.00084%` of `10 GiB` R2 free tier). Bucket test objects cleaned after verification (`bucketCleanedAfterQA=true`). |
| Native Intel/AMD bare-metal Windows x64 PC | **BLOCKED / NOT TESTED** | `192.168.1.13` unreachable (`100.0% packet loss`). Native bare-metal install of `Hisab_1.0.0_x64-setup.exe` pending local execution on Intel/AMD PC. |
| Authenticode executable signing & DB-only cloud mode | **EXTERNAL / PENDING APPROVAL** | NSIS installer remains unsigned; database-only cloud backup mode remains documented in Section 13 pending approval. |

### Minor Non-Blocking Observations (No Code Changes Required)

1. **`Test & Connect R2` checks list/read access rather than write access**: Connecting a Read-Only R2 token (`ListObjectsV2`) succeeds on `Test & Connect R2` and only rejects on upload (`403 AccessDenied`), cleanly preserving prior verified backups. A lightweight S3 write/delete probe during `Test & Connect R2` is recommended in a future polish pass.
2. **Authenticated `CloudRecoveryModal` state initialization**: Because `CloudRecoveryModal` mounts inside `CloudBackupSection` before `overview` finishes loading, `defaultR2AccountId` / `defaultR2BucketName` can initialize empty until synced on open if `r2Connected` is `false` on a freshly recovered device. Entering the Account ID and Bucket Name in the modal works cleanly.

### Final Per-Area GO / NO-GO Decisions (After Section 14)

- **Google Drive Backup & Recovery (ARM VM x64 emulation):** **GO** (for Controlled Business Pilot)
- **Cloudflare R2 Live Backup, Rotation, Scheduler & Retry (ARM VM x64 emulation):** **GO** (for Controlled Business Pilot)
- **Dual-Provider Automatic Backup & Failure Isolation (ARM VM x64 emulation):** **GO** (for Controlled Business Pilot)
- **Permanent Deletion Synchronization & Stale/Corrupted Guard (Drive + R2):** **GO**
- **Fresh-Device Disaster Recovery (Drive & R2, ARM VM x64 emulation):** **GO** (with `0` paise drift across 38 tables and `173–222 ms` R2 object downloads)
- **Controlled Real-Business Pilot:** **CONDITIONAL GO** — ready for a controlled pilot under regular cutoff cleanup or 10% attachment density; approve & implement the proposed **Database-Only Cloud Backup Mode** (Section 13) before heavy daily attachment workloads (100% attachments @ 300/day hits the 1 GiB ceiling in 1.46–3.19 months).
- **Unrestricted Public Production Distribution:** **NO-GO** — **BLOCKED** on (1) Authenticode code signing and (2) bare-metal smoke verification of `Hisab_1.0.0_x64-setup.exe` (`01bad64a9711b160f5154e7d78507ccea721e34251b586492e422f2f000af283`) on your native Intel/AMD Windows PC.

---

## 15. Final 10-Year Adaptive Stress Test (2.79M Cumulative / 1.136M Remaining Records, 1,000 Unique Images & Dual-Cloud Recovery) — 7 December 2026 IST

Executed the ten-financial-year (`FY 2009-10` through `FY 2018-19`) adaptive durability campaign (`hisab-10yr-biz` / SQLite `db_instance_id` `c530e545-5c15-492f-92a6-5a8094caaaf4`) via `src-tauri/tests/hisab_10yr_adaptive_campaign.rs` and `src-tauri/tests/hisab_10yr_cloud_bridge.rs` under strict storage controls (`<= 900 MiB` preferred encrypted archive soft ceiling, `< 1 GiB` hard compressed limit, latest **2** active archives retained per provider, combined cloud storage budget `< 10 GB`).

### Pre-Campaign Calibration: 1,000 Unique Synthetic Images & Shared Attachment Durability

- **1,000 Unique Valid Images**: Generated **900 PNG** documents (`640×860` receipts/invoices/expenses) + **100 JPEG** site photos = **1,000** files totaling `103,809,607` raw bytes (`99.00 MiB`); compressed WebP/JPEG vault storage (`attachments/objects`) totaled **`56,406,475` bytes** (`53.79 MiB`, averaging `56,406` bytes/image) with `attachments/thumbs` at **`44,815,747` bytes** (`42.74 MiB`).
- **Shared Attachment & Deduplication Durability (`campaign_03_shared_attachment_durability`)**: **PASS** (`0.63 s`, exit `0`) — verified identical-byte dedup to a single `attachments` row & blob on disk, 4-thread concurrent upload race safety, reference-counted preservation when one referencing transaction is deleted while another remains, expired `STAGING` orphan purging, and final blob+thumbnail cleanup once the last reference is removed.

### Adaptive 10-Year Simulation Results (`0` Paise Drift Across All 10 Years)

Starting from `300,000` new operational records/year (`500` parties + `2` legal-hold parties, `10` products, `24` workers, reusing only the `1,000` unique images), adaptive scaling throttled batch volume (`100% -> 75%` in Year 9 -> `55%` in Year 10) once Year 8 (`648.21 MiB`) indicated steady trajectory growth, preserving the full 10-year timeline while keeping the final Year 10 encrypted archive at **`771.98 MiB`** (`809,474,952` bytes / `809.5 MB`, below both the `900 MiB` soft target and `1 GiB` hard cap).

| Year | FY | Batch Scale | New Ops | Cum. Created | Deleted (Year) | Cleanup Mode | Remaining Ops | DB (`MiB`) | WAL (`MiB`) | Enc. Archive (`MiB`) | VACUUM Reclaimed (`MiB`) | Dash (`ms`) | Tx (`ms`) | P&L (`ms`) | TB (`ms`) | XLSX (`ms`) | PDF (`ms`) |
| :---: | --- | :---: | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | FY 2009-10 | 100% | 300,000 | 300,000 | 140,750 | `DELETE_RECORDS_BEFORE_DATE` | 159,549 | 554.8 | 373.6 | 149.54 | — | 344.9 | 58.3 | 330.3 | 161.8 | 10.0 | 5.5 |
| 2 | FY 2010-11 | 100% | 300,000 | 600,000 | 140,752 | `CLOSE_FINANCIAL_PERIOD` | 304,997 | 559.7 | 0.0 | 228.93 | 761.0 | 569.1 | 23.4 | 417.2 | 401.2 | 17.4 | 11.4 |
| 3 | FY 2011-12 | 100% | 300,000 | 900,000 | 421,412 | `DELETE_RECORDS_BEFORE_DATE` | 183,107 | 1,170.6 | 944.7 | 193.32 | — | 263.5 | 18.1 | 253.6 | 228.5 | 9.2 | 5.4 |
| 4 | FY 2012-13 | 100% | 300,000 | 1,200,000 | 140,738 | `CLOSE_FINANCIAL_PERIOD` | 328,869 | 668.3 | 0.0 | 268.77 | 1,447.0 | 496.7 | 39.3 | 642.9 | 442.8 | 16.5 | 11.3 |
| 5 | FY 2013-14 | 100% | 300,000 | 1,500,000 | 140,724 | `CLOSE_FINANCIAL_PERIOD` | 488,145 | 1,250.7 | 582.6 | 387.40 | — | 2,026.3 | 325.0 | 948.1 | 1,313.8 | 24.0 | 15.2 |
| 6 | FY 2014-15 | 100% | 300,000 | 1,800,000 | 140,761 | `CLOSE_FINANCIAL_PERIOD` | 633,584 | 1,228.2 | 0.0 | 458.32 | 996.1 | 1,586.9 | 83.4 | 1,307.6 | 1,591.4 | 34.9 | 23.1 |
| 7 | FY 2015-16 | 100% | 300,000 | 2,100,000 | 140,743 | `CLOSE_FINANCIAL_PERIOD` | 792,303 | 1,829.2 | 750.2 | 580.25 | — | 2,308.0 | 432.7 | 1,944.0 | 2,394.8 | 41.7 | 27.8 |
| 8 | FY 2016-17 | 100% | 300,000 | 2,400,000 | 140,703 | `CLOSE_FINANCIAL_PERIOD` | 938,100 | 1,788.3 | 0.0 | 648.21 | 1,179.7 | 2,481.8 | 95.2 | 2,126.9 | 2,419.1 | 50.3 | 34.1 |
| 9 | FY 2017-18 | 75% | 225,000 | 2,625,000 | 105,630 | `CLOSE_FINANCIAL_PERIOD` | 1,057,470 | 2,269.5 | 816.3 | 742.19 | — | 6,118.6 | 668.4 | 4,279.1 | 4,008.0 | 119.9 | 76.2 |
| 10 | FY 2018-19 | 55% | 165,000 | 2,790,000 | 77,523 | `CLOSE_FINANCIAL_PERIOD` | 1,135,977 | 2,154.2 | 0.0 | 771.98 | 1,048.1 | 3,151.0 | 110.7 | 2,631.5 | 2,896.6 | 61.2 | 41.6 |

- **Totals Verified**: `2,790,000` cumulative operational records created (`2,723,041` op sequences), `1,589,736` records cleanly deleted (plus Y3 & Y7 `PERMANENT_DELETE_CUSTOMER`, `RESET_CUSTOMER_WITH_BALANCE`, `RESET_WORKER_LEDGER`, `DELETE_WORKER_BEFORE_DATE`), **`1,135,977`** remaining operational records, `1,000` unique committed attachments preserved, `0` paise ledger/trial-balance drift (`₹0.00`), `GST_STATUTORY_RETENTION_2025_11_15_VERIFIED` (`protected_skipped=9148`), legal-hold party & worker protections intact, and `2,258,870,272` B (`2.10 GiB`) compacted SQLite DB with `0` B residual WAL at Year 10.
- **Confirmed Production Defect Found & Fixed During Campaign (`src-tauri/src/cloud/google_drive.rs`, `src-tauri/src/cloud/r2.rs`)**:
  - **Root Cause**: During live Windows VM upload of the Year 7 backup (`608,432,752` B), Google Drive failed around ~120s because `google_drive.rs` used a hardcoded `120s` request timeout and uploaded the entire archive via `fs::read` in a single `PUT`; `r2.rs` likewise used a `120s` timeout on large `download_verified_backup` GETs and read whole archives into RAM.
  - **Fix & Regression**: Added `transfer_http_client()` (`connect_timeout(30s)`, `timeout(1800s)`), implemented streaming `8 MiB` `Content-Range` resumable chunked uploads (`308 Resume Incomplete`, up to `3` retries per chunk) in `google_drive.rs`, streamed `5 MiB` multipart disk reads (`File::open`) in `r2.rs`, added regression test `large_backup_streams_in_8mib_resumable_chunks_and_verifies_sha256`, and rebuilt `Hisab_1.0.0_x64-setup.exe` (`6,073,672` bytes / `5.79 MiB` / `6.07 MB`, SHA-256 `648e098258961433d2dc72d56cc3c2c36081710fee62165d055660fd1fe5b4ba`; installed PE `hisab-desktop.exe` `24,077,824` bytes, SHA-256 `f31da7ed07383ab54c96b3345da0cca3eaa0c059408a9b2500de39be428c4b5e`).

### Live Dual-Cloud Uploads, Rotation & Year-10 Storage Budget (Windows VM)

| Year | Enc. Archive (`B`) | Google Drive Upload (`s`) | Cloudflare R2 Upload (`s`) | Retained per Provider (Latest 2) | Total Combined (Drive + R2) |
| :---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 156,799,967 | 19.71 | 84.31 | 156,799,967 B (1) | 0.31 GB |
| 2 | 240,051,045 | 28.27 | 57.57 | 396,851,012 B (2) | 0.79 GB |
| 3 | 202,713,721 | 27.67 | 44.53 | 442,764,766 B (2) | 0.89 GB |
| 4 | 281,823,033 | 49.13 | 78.60 | 484,536,754 B (2) | 0.97 GB |
| 5 | 406,220,025 | 77.11 | 77.55 | 688,043,058 B (2) | 1.38 GB |
| 6 | 480,584,892 | 124.24 | 120.59 | 886,804,917 B (2) | 1.77 GB |
| 7 | 608,432,752 | 101.75 *(post-fix)* | 155.04 | 1,089,017,644 B (2) | 2.18 GB |
| 8 | 679,697,926 | 198.25 | 169.39 | 1,288,130,678 B (2) | 2.58 GB |
| 9 | 778,243,622 | 229.23 | 205.33 | 1,457,941,548 B (2) | 2.92 GB |
| 10 | 809,474,952 | 232.49 | 206.56 | **1,587,718,574 B** (**1.48 GiB / 1.59 GB**) | **3.18 GB / 10 GB** (Peak 3-archive rotation ~`2.27 GB` / provider) |

### Live Cloud Recovery, Windows GUI Acceptance & Crash Audit (`HisabRecoveryQA` VM)

| Verification Gate | Status | Observed Live Evidence |
| --- | :---: | --- |
| Live Failure Isolation & Wrong Passphrase (`cloud_03`) | **PASS** | Broken R2 config left Google Drive listing operational; `WrongPassphrase99!` rejected cleanly on `809,474,952` B Year-10 archive (`35.09 s`). |
| Google Drive Y9+Y10 Recovery (`dr_y10_drv`) | **PASS** | `gdrive_v0` (`yr10`, DL `83.58 s`, `906,545` tx, `1,000` att, TB DR `758,684,300,460` paise) & `gdrive_v1` (`yr09`, DL `36.48 s`, `838,461` tx, `1,000` att, TB DR `713,932,368,740` paise) verified with `0` drift (`3,491.16 s`). |
| Cloudflare R2 Y9+Y10 Recovery (`dr_y10_r2`) | **PASS** | `r2_v0` (`yr10`, DL `52.91 s`, `906,545` tx, `1,000` att, TB DR `758,684,300,460` paise) & `r2_v1` (`yr09`, DL `56.57 s`, `838,461` tx, `1,000` att, TB DR `713,932,368,740` paise) verified with `0` drift (`3,651.03 s`). |
| Fresh-Profile Login UI Disaster Recovery (`HisabRecoveryQA`) | **PASS** | Uploaded `year_10_ui.hisab.enc` (`809,474,965` B, `69.98 s`), discovered generations in Login Modal, rejected wrong recovery password, and restored `2,258,870,272` B `hisab.db` (`502` customers, `906,545` tx, `1,000` attachments) cleanly via UI. *(Also caught `db_instance_id` guard working as designed.)* |
| Recovery Password Badge, Post-Recovery Transactions & `Back Up Now` | **PASS** | Verified `Required` badge -> `Save Key` (`recovery_key_configured=1`) -> `Configured`; posted Sale + unique Payment (`906,550` tx) + `.xlsx` export + GST Invoice PDF (`9,302` invoices); connected Cloudflare R2 (`r2_enabled=1`, `hisabx-qa-backup`); uploaded post-recovery `hisab_backup_20261207T131928Z_cloud` (`809,487,322` B, `status=IDLE`, `verified=1`), then removed temporary test objects leaving `hisabx-qa-backup` with strictly `yr09` + `yr10` (`1,587,718,574` B). |
| Windows GUI Benchmarks, Attachment Preview & Crash Relaunch (`1.136M` DB) | **PASS** | Force-killed `hisab-desktop.exe` with `4,099,432` B WAL pending; relaunched & unlocked in `51,265 ms`; route timings (`Dashboard` `19 ms`, `Customers` `2,331 ms`, `Sales` `6,406 ms`, `Payments` `11,665 ms`, `Expenses` `98 ms`, `Labour` `525 ms`, `Analysis` `3,716 ms`); `View Receipt` opened compressed receipt in `226 ms` (`640` px width); post-crash audit confirmed `PRAGMA integrity_check = ok`, `foreign_key_check = 0`, `balance_mismatches = 0`, balanced journal `1,138,569,682,560` paise/side. |

### Final 12-Gate Production Readiness Decision (After Section 15)

| # | Gate | Decision | Notes |
| :---: | --- | :---: | --- |
| 1 | 10-Year Scale & Zero Financial Drift (`2.79M` created / `1.136M` remaining) | **GO** | `₹0.00` ledger & Trial Balance drift across all 10 FYs |
| 2 | 1,000 Unique Images, Compression, Dedup & Refcounting | **GO** | `53.79 MiB` stored objects, shared-ref safe cleanup |
| 3 | Safe Historical Cleanup & GST Statutory/Legal Hold Protection | **GO** | `protected_skipped=9148`, `VACUUM` space reclamation verified |
| 4 | Local Recovery Points & Retention (`3` backups / pre-restore) | **GO** | Local restore verified across all checkpoint years |
| 5 | Google Drive Live 10-Year Upload, 2-Copy Rotation & Both-Version Recovery | **GO** | Fixed 120s timeout via `8 MiB` resumable chunks (`1800s` transfer client) |
| 6 | Cloudflare R2 Live 10-Year Upload, 2-Copy Rotation & Both-Version Recovery | **GO** | `1,587,718,574` B retained (`< 10 GB` combined Drive + R2 budget) |
| 7 | Failure Isolation, Stale Cleanup Guard & Wrong/Corrupt Rejection | **GO** | Independent provider failure isolation verified at Year 10 |
| 8 | Fresh-Profile Windows GUI Disaster Recovery & Post-Recovery Backup | **GO** | Verified on `HisabRecoveryQA` with `1.136M`-record DB |
| 9 | Real Windows GUI Usability & Unclean Crash WAL Integrity | **GO** | `PRAGMA integrity_check = ok`, `0` drift post-crash |
| 10 | Controlled Real-Business Pilot (`<= 1 GiB` compressed archive profile) | **CONDITIONAL GO** | Ready under regular cleanup or 10% attachment density; DB-only cloud mode now implemented and verified in Section 16 |
| 11 | Native Intel/AMD Bare-Metal Windows x64 Verification | **NO-GO (BLOCKED)** | Rebuilt `Hisab_1.0.0_x64-setup.exe` (`5bfb71f7...`) pending local bare-metal smoke verification (`192.168.1.13` unreachable) |
| 12 | Unrestricted Public Distribution & Authenticode Signing | **NO-GO (EXTERNAL)** | NSIS installer remains unsigned (external certificate step) |

---

## 16. Cloud Backup Attachment Toggle, Once-Daily Sync & Live Storage Usage (`Schema v9`)

Following user approval, three targeted updates were added to the verified Hisab codebase without modifying unrelated accounting, billing, inventory, payroll, or report modules:

1. **Cloud Backup Attachment Toggle (`Include Attachments in Cloud Backups`)**
   - Added SQLite Migration `009` (`009_hisab_cloud_attachment_toggle.sql`, idempotent column check in `src-tauri/src/db.rs`) adding `include_attachments` (default `1` / ON) to `cloud_backup_settings`.
   - Added `attachments_included: bool` metadata across backup manifests (`backup.rs`), AES-256-GCM archive headers (`cloud/crypto.rs`), Google Drive `appProperties` (`hisabAttachmentsIncluded`), and Cloudflare R2 S3 metadata (`x-amz-meta-hisab-attachments-included`), while maintaining backward compatibility for older archives without the header field (defaulting `true`).
   - Switching the toggle **OFF** displays a UI warning in `CloudBackupSection.tsx`, skips copying attachment objects and thumbnails for staged cloud backups while leaving local attachments and full local backups (`paths.backups_dir`) completely untouched. Switching **ON** after accumulation (tested across a 2-year simulation) includes **all** existing committed attachments and thumbnails in the next backup.
   - Restoring either full or database-only backups preserves all accounting records, balances, and `attachments` metadata rows; `storage::get_attachment_preview` and `AttachmentViewer.tsx` safely display *"Attachment file not available on this device"* when local files are absent, while keeping any matching SHA-256 verified local attachments intact.

2. **Once-Daily Change-Aware Automatic Backup**
   - Replaced the legacy 6-hour default cadence with **Once daily** (`interval_hours = 24`, normalized by Migration `009` and `cloud/sync.rs`).
   - Automatic scheduler compares local calendar day (`last_local_day < today_local_day` or elapsed `>= 24h`) and dataset + config fingerprint (`compute_dataset_fingerprint` including `include_attachments`), runs catch-up automatically on next launch if the app was closed across the day boundary, prevents duplicate auto-backups on the same day across restarts, preserves per-provider pending-retry backoff, retains manual **Back Up Now**, and strictly enforces latest-`2` verified retention per provider before deleting older backups.

3. **Live Asynchronous Storage Usage in Settings**
   - Added `cmd_get_cloud_storage_usage` (`cloud::sync::get_cloud_storage_usage`) computing live non-blocking sizes in `Settings -> Business Settings -> Cloud Backup -> Storage Usage`, with automatic refresh on sales/payments/expenses/backups and a manual **Refresh** button querying remote Drive/R2 usage:
     - Database (`hisab.db` + `-wal`)
     - Attachments (`attachments/objects/` physical bytes, deduplicated so duplicate references are never double-counted)
     - Thumbnails (`attachments/thumbs/`)
     - Total active data with attachments (before compression) vs. total active data without attachments
     - Latest compressed & encrypted backup archive size (`Full` vs. `DB-only` badge)
     - Total Google Drive usage, total Cloudflare R2 usage, and last successful backup timestamp

### 16.1 Verification Results & Measured Windows x64 Smoke Figures

- **Automated Backend & Frontend Suite:**
  - `cargo test --release --manifest-path src-tauri/Cargo.toml -- --test-threads=1`: **91 passed, 0 failed** (`12` opt-in long-stress/live suites ignored), including:
    - `cloud_attachment_toggle_two_year_accumulation_and_dual_recovery_modes`
    - `once_daily_schedule_missed_catchup_no_same_day_duplicate_and_provider_retry`
    - `live_storage_usage_avoids_dedup_double_counting_and_refreshes_remote`
  - `pnpm run typecheck && pnpm test`: **0 TypeScript errors**, **26/26** Vitest frontend tests passed across 3 test suites.
- **Installed Windows x64 MSVC Application Smoke Verification (`Hisab_1.0.0_x64-setup.exe`):**
  - Cross-compiled `Hisab_1.0.0_x64-setup.exe` (`6,107,932` bytes / `5.82 MiB`, SHA-256 `5bfb71f7dad5c0bc4e36651c455252ec68313b0cd7dd225df11b0f2d1f268deb`; extracted `hisab-desktop.exe`: `24,165,888` bytes, SHA-256 `7a40e8b0e55865da7e885e597f4966579d14b6c1dac02c28404a69e5297c17c3`).
  - Silently installed (`/S`) onto clean Windows 11 ARM VM (`HisabRecoveryQA` & `manth`), initialized fresh Schema v9 database (`schema_migrations = 9`), and verified end-to-end via WebView2 DevTools CDP + local loopback R2 server:
    - Default UI verified: `Include Attachments in Cloud Backups` checked (`true`), `Once daily` schedule, `2 backups` retention per provider, `Storage Usage` card active.
    - Deduplicated attachment check: two payments referencing identical `128x128` PNG bytes (`932` bytes compressed `.webp`, `3,886` bytes thumbnail) mapped to the same physical `attachmentId` (`attIdDedup: true`), measuring `databaseBytes = 1,269,464`, `attachmentsBytes = 932`, `thumbnailsBytes = 3,886`, `totalWithAttachmentsBytes = 1,274,282`, `totalWithoutAttachmentsBytes = 1,269,464`.
    - Toggle **ON** loopback R2 backup: `21,908` bytes (`hisabAttachmentsIncluded = true`).
    - Toggle switched **OFF** (warning verified), app restarted cleanly (`toggleAfterRestart = false`), subsequent loopback R2 backup (`hisab_backup_..._cloud_db.hisab.enc`): **`21,429` bytes** (`x-amz-meta-hisab-attachments-included = false`), combined R2 storage `43,337` bytes across `2` backups.
    - Restored DB-only backup via `cmd_restore_from_cloud`, removed local `attachments\objects` & `thumbs`, relaunched app: customer net balance preserved at **`₹120.00`** (`150 - 20 - 10`), and opening receipt safely rendered **`Attachment file not available on this device`** without error.
  - All temporary VM smoke data, loopback R2 mock state, and test Credential Manager entries were cleaned after verification.

---

## 17. Simplified Ledger Reset, Cutoff Deletion, FY/Calendar Analysis & Automatic Maintenance (Schema v10)

Executed end-to-end simplification of customer/supplier ledger cleanup, permanent historical summary preservation, and crash-resumable automatic post-deletion maintenance without altering other tested modules.

### 17.1 Key Architectural Changes Implemented

1. **Settings Simplification (`SettingsPage.tsx`, `src/lib/ipc.ts`)**
   - Removed the six manual data-management action buttons (*Delete Records Before Date*, *Close Financial Year / Period*, *Clean Settled Parties*, *Clean Unnecessary Files*, *Optimize Database (VACUUM)*, *Replace Backups with Sanitized Backup*) along with `DataManagementSection.tsx` and `ManageCustomerRecordsModal.tsx`.
   - Kept **Storage Usage**, **Include Attachments in Cloud Backups** ON/OFF toggle, cloud provider configuration, once-daily schedule settings, local backups/restore, and diagnostics unchanged while preserving all backend safety/accounting/cleanup infrastructure.

2. **Individual Customer & Supplier Ledger Actions (`PartyLedgerCleanupModal.tsx`, `CustomerDetailPage.tsx`, `services/customers.rs`, `services/data_management.rs`, `services/customer_export.rs`, `lib/ledgerDisplay.ts`)**
   - Added **Reset Ledger & Carry Forward Balance** (`RESET_CUSTOMER_WITH_BALANCE`) and **Delete Records Before Date** (`DELETE_CUSTOMER_BEFORE_DATE`) alongside **Add Sale** and **Add Payment**, dynamically adapting labels/balance semantics between **Customer** (`Outstanding Receivable`, `Customer Advance / Credit`) and **Supplier** (`Supplier Payable`, `Supplier Advance / Receivable`).
   - Added Schema v10 (`src-tauri/migrations/010_hisab_simplified_ledger_maintenance.sql`):
     - `retained_product_sent_paise`, `retained_product_received_paise`, `retained_payment_received_paise`, `retained_payment_given_paise` on `customers`: zeroed on full **Reset Ledger & Carry Forward Balance** (`OPENING_*` labeled `"Balance Carried Forward"`), and accumulated on **Delete Records Before Date** so customer-page sales/payment counters remain unchanged after cutoff deletion.
     - `historical_party_daily_summaries`: date-wise and party-wise permanent summaries so customer/supplier-wise analysis in `get_analysis` (`analytics.rs`) combines active transactions and historical summaries within any date range without double-counting or counting carry-forward entries as new sales/payments/income/cash movement.
   - Pre-confirmation disclosure displays selected party, eligible transactions to delete, `protectedRecordsRetained`, before/after outstanding balance, estimated attachment & database storage reduction, statutory/legal hold blockers or partial cleanup notices, and explicit notice that Business Analysis remains unchanged and deleted detailed records/unreferenced attachments cannot be recovered once cleanup and managed backup replacement finish.

3. **Business Analysis Periods & Automatic Rollover (`AnalyticsPage.tsx`, `lib/ledgerDisplay.ts`, `services/analytics.rs`)**
   - Added automatic local-date presets **Financial Year (FY)** (1 April – 31 March) and **This Year (Jan–Dec)** (1 January – 31 December), plus Previous FY, Previous Calendar Year, specific FY/year selectors, and Custom Range without manual financial year closure.

4. **Automatic Asynchronous Post-Deletion Maintenance (`services/maintenance.rs`, `cloud/sync.rs`, `state.rs`, `lib.rs`, `MaintenanceStatusBanner.tsx`)**
   - After `cmd_execute_data_cleanup`, asynchronous maintenance serializes under `maintenance_lock -> cloud_sync_lock -> backup_lock -> conn` and persists stage flags in `maintenance_job_state` & `cloud_provider_state.sanitized_cleanup_pending`:
     1. Unreferenced attachment & thumbnail physical removal + orphan/temp cleanup (preserving shared attachments until their final valid reference is deleted).
     2. WAL checkpoint (`TRUNCATE`) and conditional `VACUUM` (`reclaimable_bytes >= 100 MiB` or `page_count > 256 && reclaimable_pct >= 20%`).
     3. Verified local sanitized backup replacement.
     4. Verified cloud sanitized backup replacement (bypassing the 24h cadence when `sanitized_cleanup_pending` is set, respecting `include_attachments` ON/OFF for cloud while keeping local attachments).
     5. Trial Balance + balance mismatch verification.
   - Interrupted jobs resume safely via `run_pending_maintenance` at startup. Offline cloud failures surface **`Backup cleanup pending`** (never false **`Maintenance completed`**) and retain recovery backups until retried cleanly. Stale pre-cleanup backups remain blocked from silent restoration.

### 17.2 Acceptance Verification & Measured Results

- **Backend Rust Suite (`cargo test --release --manifest-path src-tauri/Cargo.toml -- --test-threads=1`):**
  - **96 passed, 0 failed** (`12` opt-in long-stress/live suites ignored), including 5 dedicated integration suites in `src-tauri/tests/hisab_simplified_ledger_acceptance.rs` covering all 22 mandatory acceptance scenarios (₹5L/₹4L reset + post-reset ₹30k/₹10k -> ₹5.3L/₹4.1L analysis; 7-record `2026-04-01` cutoff -> 4 visible rows, `"Balance Carried Forward"` ₹50,000, preserved customer ₹5L/₹4L/₹1L totals, FY 25-26 ₹3L/₹2.5L, FY 26-27 ₹2L/₹1.5L, CY 26 ₹5L/₹4L; zero/advance/negative/supplier/isolation/repeated operations; shared vs. unreferenced attachments; legal hold & GST protection; automatic `VACUUM` DB shrink; offline R2 `Backup cleanup pending` + retry + restart recovery + toggle ON/OFF + stale backup restore block).
- **Frontend Suite (`pnpm run typecheck && pnpm test`):**
  - **0 TypeScript errors (`tsc --noEmit`)**, **31/31 Vitest tests passed** across 3 files (`tests/frontend.test.tsx`, `tests/auth.test.tsx`, `tests/qa-ipc.test.ts`).
- **Installed Windows x64 MSVC Smoke Verification (`Hisab_1.0.0_x64-setup.exe`):**
  - Cross-compiled `Hisab_1.0.0_x64-setup.exe`: **`6,146,045` bytes (`5.86 MiB`)**, SHA-256 `d6a78d8c1a5cc83f18326bb1276e64cecbf876b8ea6aea9568b8d3b3a3baff89` (`hisab-desktop.exe`: `24,308,736` bytes, SHA-256 `cf8a2f4535858ec949bfcf8cc8297eedb3d519e5ebde2eddac89fae2f8da3422` pre-bundle / `9fde8e3f1e7e98cc9ce863c004e9256f6f9804e9d5156c23bf1b0240b0ba28fe` installed NSIS binary).
  - Silently installed (`/S`, `EXIT=0`) onto the Windows 11 ARM VM, verified clean native initialization to **Schema v10** (`MAX(version)=10, COUNT(*)=10`, `PRAGMA integrity_check=ok`), and verified live via WebView2 DevTools CDP + local loopback R2 server:
    - Simplified **Business Settings** verified (zero removed buttons, **Storage Usage** + checked attachment toggle present).
    - Customer ₹5L/₹4L **Reset Ledger** -> `sales = 0`, `rx = 0`, `due = 10,000,000` paise (`1` `"Balance Carried Forward"` row), post-reset ₹30k/₹10k -> `3,000,000 / 1,000,000 / 12,000,000` paise.
    - 7-record `2026-04-01` **Delete Before Date** -> `sales = 50,000,000`, `rx = 40,000,000`, `due = 10,000,000` (`4` visible rows, row 0 `2026-04-01` `"Balance Carried Forward"` `5,000,000` paise in rendered UI).
    - **Business Analysis** **FY 2025-26** (`82,000,000` sales / `65,000,000` rx across the 3 test parties), **FY 2026-27** (`23,000,000` / `16,000,000`), **CY 2026** (`105,000,000` / `81,000,000`), `trialBalanced = true`.
    - Async maintenance reached **`COMPLETED`**, purged stale pre-cleanup R2 archive (`preR2Gone = true`), verified R2 toggle **ON** (`34,614` bytes, `attachmentsIncluded = true`) vs **OFF** (`29,500` bytes `_cloud_db.hisab.enc`, `attachmentsIncluded = false`) while keeping local sanitized backup with attachments (`localBackupCount = 1`, `localAttCount = 1`).
  - Temporary VM QA directories, loopback state, and scheduled tasks removed after verification.
- **Remaining Constraints / Not Tested Here:**
  - `Hisab_1.0.0_x64-setup.exe` remains unsigned (Authenticode `NotSigned`).
  - Bare-metal Intel/AMD Windows x64 host (`192.168.1.13`) was not reachable over the local network; live Windows testing ran inside the Windows 11 ARM VM under x64 translation, and cloud backup sanitization ran against loopback R2 / mock Drive servers rather than live cloud credentials.

---

## 18. Carry Forward Balance, Statutory Archive Separation & Windows WebView2 Startup Fix (Schema v11)

### 18.1 Implemented Corrections

1. **Simplified UI Naming & Unrestricted Active Ledger Reset (`Carry Forward Balance`):**
   - Renamed `"Reset Ledger & Carry Forward Balance"` across `src/pages/CustomerDetailPage.tsx`, `src/components/PartyLedgerCleanupModal.tsx`, `src/lib/ipc.ts`, and `tests/frontend.test.tsx` to **`"Carry Forward Balance"`** (confirm action **`"Confirm Carry Forward Balance"`**).
   - Removed blanket Financial Year / Calendar Year date restrictions in `src-tauri/src/services/data_management.rs` (`evaluate_party_ledger_scope`), allowing both **Carry Forward Balance** and **Delete Records Before Date** on any date—including current-month, current-CY, and current-FY transactions—whenever no active `customers.legal_hold` lock applies.

2. **Physical Deletion vs. Separate Statutory Archive (`Schema v11`):**
   - Added migration `src-tauri/migrations/011_hisab_statutory_archive_and_carry_forward.sql` (`SCHEMA_VERSION = 11` in `src-tauri/src/db.rs`) introducing `statutory_archived_transactions` and `statutory_archived_transaction_items`.
   - Eligible non-statutory transactions (and unreferenced attachments after reference checks across `transactions`, `statutory_archived_transactions`, `expenses`, and `payroll_payments`) are permanently deleted from SQLite and reclaimed via async `VACUUM`.
   - Statutorily retained transactions (within GST 72-month / Companies Act 8-FY windows or linked to GST invoices) are atomically archived into `statutory_archived_transactions` + `statutory_archived_transaction_items` and removed from the active `transactions` table—leaving active customer ledgers cleanly reset with `"Balance Carried Forward"` while protecting archived attachment references and all Dashboard, P&L, Cash Flow, Trial Balance, FY/CY/Custom Business Analysis, and historical customer/supplier totals (`0` paise drift).
   - Preview and completion messages explicitly separate **`Records to Permanently Delete`** vs. **`Legally Archived Records (Statutory)`**.

3. **Windows Single-Instance, Per-Dataset WebView2 Isolation & `0x800700AA` Startup Hardening:**
   - Added `src-tauri/src/single_instance.rs` and updated `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json` (`"create": false` on `app.windows[0]`), and `src-tauri/Cargo.toml`:
     - Enforces a per-data-directory file lock (`.hisab-instance.lock`) plus authenticated loopback IPC (`.hisab-instance.ipc`) before creating WebView2 so simultaneous/secondary launches on the same `data_dir` focus the existing active window (via Tauri window show/focus + Win32 `EnumWindows`/`SetForegroundWindow`) and exit cleanly with code `0`.
     - Isolates `WEBVIEW2_USER_DATA_FOLDER` per dataset (`<data_dir>\ebwebview`) so distinct `--data-dir` / `HISAB_DATA_DIR` datasets run side by side without `0x800700AA` WebView2 lock collisions.
     - Implements bounded retry recovery (24 attempts) on transient `0x800700AA` / resource-in-use close/reopen locks, plus safe conflicting-tree cleanup scoped strictly via `QueryFullProcessImageNameW` (`hisab-desktop.exe`) and matching child `msedgewebview2.exe` PIDs (`pid != current_pid`).
     - Persists startup lifecycle diagnostics to `<data_dir>\logs\startup.log` and installs a startup panic hook + Win32 `MessageBoxW` error dialog.

### 18.2 Verification Results

- **Focused Backend Rust Suite (`cargo test --release --manifest-path src-tauri/Cargo.toml --lib --test hisab_simplified_ledger_acceptance --test hisab_smart_data_management --test hisab_transactions_and_reconciliation --test hisab_backup_retention --test hisab_attachment_compression --test hisab_isolation_and_security --test hisab_cloud_backup_recovery --test hisab_unified_lifecycle_validation -- --test-threads=1 --skip randomized_100k_lifecycle_stress`):**
  - **75 passed, 0 failed** (`1` pre-existing 100k stress test filtered out by `--skip randomized_100k_lifecycle_stress`):
    - `--lib`: `14 passed` (includes `single_instance` unit tests)
    - `hisab_simplified_ledger_acceptance`: `7 passed` (adds `acceptance_harsith_current_month_and_thousand_november_cutoff_with_statutory_archive` verifying Harsith `₹8,75,560` / `₹5,00,000` -> `₹3,75,560` current-month Carry Forward, `1,000` Nov + `100` Dec -> `101` rows with `2026-12-01` cutoff, statutory archive separation + attachment retention; plus `acceptance_single_instance_focus_isolation_and_rapid_reopen`)
    - `hisab_smart_data_management`: `6 passed`
    - `hisab_transactions_and_reconciliation`: `5 passed`
    - `hisab_backup_retention`: `6 passed`
    - `hisab_attachment_compression`: `3 passed`
    - `hisab_isolation_and_security`: `8 passed`
    - `hisab_cloud_backup_recovery`: `11 passed`
    - `hisab_unified_lifecycle_validation`: `15 passed` (`1` skipped)
- **Frontend Verification (`pnpm run typecheck && pnpm test`):**
  - **0 TypeScript errors**, **31/31 Vitest tests passed** (`tests/frontend.test.tsx`, `tests/auth.test.tsx`, `tests/qa-ipc.test.ts`).
- **Windows x64 NSIS Installer Build (`pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`):**
  - `Hisab_1.0.0_x64-setup.exe`: **`6,164,271` bytes (`5.88 MiB`)**, SHA-256 `ed68647511b0adcfee3c4197e2b08d810be52560d4d95d7c3dc13fdb6029dc94`
  - `hisab-desktop.exe`: **`24,462,336` bytes**, SHA-256 `a79353ea2fd8ce18d44ad939ace738461ff48b4241bbfafda3d4fb76460f050b` (installed NSIS binary SHA-256 `e54f88302426cf66ecfffed34ac2e41f92d51d439369109f3f311be6cd018c6a`)
- **Installed Windows VM Verification (Windows 11 ARM under x64 translation, isolated `HISAB_DATA_DIR`, `HISAB_FORBID_DEFAULT_DATA_DIR=1`, `HISAB_SECRET_BACKEND=memory`):**
  - Silent NSIS install (`/S`, `install_exit=0`), clean Schema **v11** initialization and **v10 -> v11** upgrade verified via `sqlite3` (`011_hisab_statutory_archive_and_carry_forward`, `statutory_archived_transactions`, `statutory_archived_transaction_items`).
  - Simultaneous duplicate launches (`2` concurrent secondary launches -> both exited cleanly with code `0`, `startup.log` recorded `"Secondary launch focused active Hisab instance"`, primary stayed responsive), parallel isolated dataset launch (`ds1` + `ds2` with independent `<data_dir>\ebwebview`), `3` consecutive rapid close + immediate reopen cycles (zero `0x800700AA` crashes), and **317s (>5 min)** continuous runtime stability (`Responding: True`).
  - Live WebView2 CDP UI verification: Business Settings hides all `6` manual maintenance buttons while preserving **Storage Usage**; **Harsith** current-month `₹8,75,560` sale + `₹5,00,000` payment -> **Carry Forward Balance** preview showed `0` permanent deletions / `2` legally archived (`"Reset Ledger"` absent), left `₹0 / ₹0 / ₹0 / ₹0 / ₹3,75,560` with `1` `"Balance Carried Forward"` row, follow-up `₹30,000` / `₹10,000` yielded `₹3,95,560` due and exact `₹9,05,560` net revenue / `₹5,10,000` net cash flow / balanced `₹9,05,560` trial balance on Dashboard & Business Analysis; **CutoffQA** (`2017-01-15`, `2017-01-20`, `2026-12-08` with `2026-12-05` cutoff) permanently deleted `2` non-statutory records, archived `0`, kept `2` active rows (`Balance Carried Forward ₹1,00,000` + `₹40,000` sale), and preserved `₹1,90,000 / ₹50,000 / ₹1,40,000` counters.
- **Remaining Limitations:**
  - Installer remains unsigned (`Authenticode NotSigned`).
  - Hardware x86_64 Windows PC verification by the owner remains external to this VM environment (VM validation ran under Windows 11 ARM x64 emulation).



