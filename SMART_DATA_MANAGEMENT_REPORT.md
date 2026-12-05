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
