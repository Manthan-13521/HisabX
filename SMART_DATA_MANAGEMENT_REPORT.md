# Hisab Desktop (`HisabX`) — Native Windows x64 Acceptance & Smart Data Management Report

## 1. Environment & Build Metadata

| Field | Value |
| :--- | :--- |
| **Application** | Hisab (`Hisab — Business Made Simple`, `com.hisab.business`, `v1.0.0`) |
| **Repository** | `https://github.com/Manthan-13521/HisabX` |
| **Git Commit (Tested)** | `3e826f5` (parent `c08d51b`, `main` branch) |
| **Operating System** | Microsoft Windows 11 Home Single Language `10.0.26300` Build `26300` (64-bit) |
| **CPU / Architecture** | AMD Ryzen 3 3250U with Radeon Graphics (`AMD64` / native x64, no ARM emulation) |
| **WebView2 Runtime** | `158.0.4370.61` |
| **Node.js / pnpm / Python** | `v22.23.2` / `12.11.2` / `3.14` |
| **Rust Toolchain (This Build)** | `rustc 1.100.1` (`stable-x86_64-pc-windows-gnu` + WinLibs MinGW-w64 `16.2.0`) |
| **Toolchain Note (GNU vs MSVC)** | **Important**: No prebuilt Windows x64 installer was published on GitHub Releases, and Visual Studio C++ Build Tools (MSVC) was not installed (UAC elevation required). This native Windows build was compiled and bundled with `x86_64-pc-windows-gnu`. While it validates native x64 Windows runtime, WebView2, SQLite, NSIS, and UI behavior, the original `x86_64-pc-windows-msvc` release installer must still be smoke-tested on native Windows before final MSVC distribution. |

---

## 2. Installer Checksums & Authenticode Status

| Artifact | Path | Size | SHA-256 | Authenticode |
| :--- | :--- | :--- | :--- | :--- |
| **NSIS Setup Installer** | `src-tauri/target/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe` | `9.50 MiB` | `20D45ED2010A80A8304EA16BEF7B50EAC13CB89396A73A479EF1794D165EC55B` | `NotSigned` (unsigned) |
| **Release Binary (Pre-patch)** | `src-tauri/target/release/hisab-desktop.exe` | — | `28F6979F147A54CF387485116655044335108CFD823B3B210C220F8F3175914C` | `NotSigned` (unsigned) |
| **Installed Binary (`%LOCALAPPDATA%\Hisab`)** | `C:\Users\MANTH\AppData\Local\Hisab\hisab-desktop.exe` | `45,807,288` bytes | `A4CFE7BA7E54EBDB538104F2250110760C0AC0B9F331501BD12856C7231A3E77` | `NotSigned` (unsigned) |

---

## 3. Native Windows Acceptance Results

### A. Frontend & Build Verification
- `pnpm run typecheck` (`tsc --noEmit`): **PASS** (`0` errors).
- `pnpm test` (`vitest run`): **PASS** (`3` test files, `24` tests passed, `0` failed).
- `pnpm run build` (`tsc -b && vite build`): **PASS** (`1,837` modules transformed, clean `dist/`).
- `pnpm tauri build`: **PASS** (compiled `hisab-desktop.exe` and packaged NSIS installer `Hisab_1.0.0_x64-setup.exe`).
- `coverage_matrix.py` inventory (`PYTHONUTF8=1`): `110` registered backend commands, `377` source control sites inventoried.

### B. Real-UI Playwright + SQLite Acceptance (`windows_workflows.cjs`, `HISAB_QA_RUN_ID=nativewin02`)
All tests ran against the **installed** native x64 binary (`C:\Users\MANTH\AppData\Local\Hisab\hisab-desktop.exe`) under isolated synthetic `HISAB_DATA_DIR`, `HISAB_FAIL_CLOSED_ISOLATION=1`, `HISAB_SECRET_BACKEND=memory`:

| Phase | Cases | Passed | Failed | Browser Errors | Scope Verified |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `full` | 27 | 27 | 0 | 0 | Fresh SQLite schema, mandatory PIN replacement, customers, sales, payments, expenses, GST/Non-GST invoices, payroll, backups, restore, process kill & restart recovery |
| `supplier` | 3 | 3 | 0 | 0 | Supplier creation, goods received (`-375150` paise payable), partial supplier payment (`-225125` paise), balanced GL journals |
| `monitoring` | 2 | 2 | 0 | 0 | Cancelled/empty payment side-effect check + 100 alternating Dashboard/Analysis navigations with DB table digest parity |
| `holds` | 2 | 2 | 0 | 0 | Legal-hold & outstanding-balance deletion guards, attachment/backup SHA-256 & Windows filesystem checks |
| `payroll` | 3 | 3 | 0 | 0 | Advance creation, advance reversal (`LABOUR_ADVANCE_REV`), future wage history |
| `exports` | 13 | 13 | 0 | 0 | Register & Analysis PDF/XLSX exports downloaded via real UI controls |
| `eligible` | 2 | 2 | 0 | 0 | Settled historical cleanup reset & protected/eligible row verification |
| `smoke` | 1 | 1 | 0 | 0 | Route smoke & persisted data verification |
| `recovery-guards` | 2 | 2 | 0 | 0 | Backup/restore guardrails & failure recovery |
| **Total** | **55** | **55** | **0** | **0** | **100% PASS across all 9 native Windows UI phases** |

### C. Financial & Export Reconciliation
- `verify_exports.py`: **PASS** — Verified `gst-invoice.pdf`, `hisab_invoice_INV-0001.pdf`, `hisab_customer_ledger_campaign_electricals_20261205.pdf`, and `hisab_customer_ledger_campaign_electricals_20261205.xlsx` (`Summary & Profile` + `Customer Ledger`) in integer paise (`₹374.50` closing balance, `₹118.00` GST invoice, `₹60.50` Bill of Supply, zero formula errors, all text within A4 bounds).
- `verify_register_exports.py` (post-`eligible` re-export): **PASS** (`14` PDF pages checked, `PRAGMA integrity_check = ok`, `PRAGMA foreign_key_check = []`, exact party dues `{'Campaign Electricals': 51499, 'QA Fan Supplier': -225125, 'QA Settled Cleanup Party': 0}`, P&L Net Profit `-34575` paise, Net Cash Flow `-187150` paise).

### D. Native Windows-Specific Checks
| Check | Status | Evidence & Observations |
| :--- | :---: | :--- |
| **NSIS Install (`currentUser`)** | **PASS** | `Hisab_1.0.0_x64-setup.exe /S` exited `0`; installed `hisab-desktop.exe`, `WebView2Loader.dll`, `uninstall.exe` to `%LOCALAPPDATA%\Hisab`; created `HKCU` Uninstall registry entry. |
| **NSIS Upgrade / Reinstall** | **PASS** | Re-running `Hisab_1.0.0_x64-setup.exe /S` over existing installation exited `0` cleanly. |
| **NSIS Uninstall & Clean Reinstall** | **PASS** | `%LOCALAPPDATA%\Hisab\uninstall.exe /S` exited `0`, removed `%LOCALAPPDATA%\Hisab` and `HKCU\...\Uninstall\Hisab`; subsequent reinstall exited `0`. |
| **WebView2 Compatibility (`158.0.4370.61`)** | **PASS** | Rendered all routes, modals, dialogs, and exports with `0` console/page/request errors. |
| **Dataset File Locking (`.hisab-dataset.lock`)** | **PASS** | `.hisab-dataset.lock` created on startup (`DatasetLock::shared` allows concurrent read/normal sessions; `DatasetLock::exclusive` reserved for restore/startup cleanup). |
| **Fail-Closed Isolation & Keyring Namespace** | **PASS** | With `HISAB_FAIL_CLOSED_ISOLATION=1` and no `HISAB_SECRET_BACKEND`, startup refused fail-closed as designed. With `HISAB_KEYRING_NAMESPACE=hisab-qa-nativewin-test`, Windows Credential Manager backend initialized cleanly. |
| **Authenticode Code Signing** | **NOT APPLICABLE / UNSIGNED** | `Get-AuthenticodeSignature` returned `NotSigned` for both setup and executable (no signing certificate provided). |
| **Rust Unit/Integration Harness on GNU** | **BLOCKED (Toolchain)** | `cargo test` test-runner binaries compiled under `x86_64-pc-windows-gnu` + MinGW UCRT exited with `0xc0000139` (`STATUS_ENTRYPOINT_NOT_FOUND`), whereas `hisab-desktop.exe` (debug & release) launched and ran cleanly. Backend Rust suite was previously verified `16/16` PASS in `docs/VERIFICATION_AND_RELEASE_REPORT.md`. |
| **Cloud Backup (Google Drive / Cloudflare R2)** | **BLOCKED (External)** | Requires authorized isolated test credentials (not provided). |

---

## 4. Defects & Fixes Applied During Native Windows Campaign

1. **`src-tauri/Cargo.toml` (`crate-type`)**: Removed unused `staticlib` and `cdylib` from `[lib]` (`crate-type = ["rlib"]`) because `cdylib` DLL export generation on Windows MinGW exceeded the 16-bit PE export ordinal limit (`169818 > 65535`). Desktop Tauri only links `rlib`.
2. **`.agents/skills/hisab-qa/scripts/windows_workflows.cjs` (`close()`)**: With WebView2 `158.0.4370.61`, WebView2 spawns visible untitled top-level windows alongside `"Hisab — Business Made Simple"`, causing `.NET Process.CloseMainWindow()` to target an untitled helper window and time out. Updated `close()` to post `WM_CLOSE` (`0x0010`) specifically to the visible `"Hisab*"` window (with `CloseMainWindow()` fallback).
3. **Observation — NTFS Junctions on `attachments/`**: When `%HISAB_DATA_DIR%\attachments` was pre-created as an NTFS directory junction before startup, `hisab-desktop.exe` followed it during `create_dir_all` (`storage.rs`/`backup.rs` check `is_symlink()` on individual attachment files and backup/restore directories, not pre-existing top-level `attachments/`). Documented for future hardening.

---

## 5. Final Release Decision

**CONDITIONAL GO (Native Windows x64 GNU Build Verified)**

- **Passed**: All `55/55` real-UI Playwright + SQLite acceptance cases across 9 phases, `100%` integer-paise PDF/XLSX export reconciliation, `24/24` frontend Vitest tests, `0` TypeScript errors, NSIS install/upgrade/uninstall/reinstall lifecycle, WebView2 `158.0.4370.61` compatibility, and fail-closed isolation.
- **Remaining External / Release Items before Public Distribution**:
  1. Smoke-test the **MSVC-compiled** (`x86_64-pc-windows-msvc`) release installer on native Windows if distributing the MSVC build.
  2. Apply **Authenticode code signing** to `Hisab_1.0.0_x64-setup.exe` and `hisab-desktop.exe` (currently `NotSigned`).
  3. Execute live **Google Drive / Cloudflare R2** recovery tests with authorized test credentials.
