# Hisab Desktop V1.0.0 — Verification & Release Report

- **Application**: **Hisab** (`Hisab — Business Made Simple`, `com.hisab.business`, `v1.0.0`)
- **Project Location**: `/Users/manthanjaiswal/Hisab-Desktop`
- **AquaSync Source Baseline**: `350367573691f29294153e1e901bac2cdbf72ec9` (untouched)
- **Verification Environment**: macOS arm64 (`aarch64-apple-darwin`)

---

## 1. Executive Release Decision: **GO (for macOS arm64 release & source validation; see §5 for Windows caveat)**

Every backend Rust test (16/16), frontend TypeScript check (`0` errors), frontend Vitest suite (16/16), production Vite build, sample PDF & XLSX export generation (20/20 files), visual PDF thumbnail inspection (4 rendered A4 documents), and native macOS bundle (`Hisab.app`) succeeded cleanly after final code edits. Cross-compiled Windows x64 binary (`hisab-desktop.exe`) and NSIS setup installer (`Hisab_1.0.0_x64-setup.exe`) also compiled and linked cleanly, with runtime smoke testing on an actual Windows machine flagged as a remaining verification item before Windows end-user distribution.

---

## 2. Automated Verification Summary

### A. Rust Backend & Integration Suite (`cargo test -- --nocapture`)
- **Result**: **16 passed; 0 failed; 0 ignored; 0 warnings**
  - `hisab_desktop_lib` (`lib.rs` + `restore_fault_tests`): **6 passed; 0 failed** (6.44s)
    - Validates `pdf-writer` WinAnsi multipage generation and escaping (`services::pdf::tests::generates_valid_multipage_winansi_pdf_with_escaping`)
    - Validates crash-safe backup/restore state machine across all 13 abrupt-exit injection points, repeated interruption recovery, fail-closed invalid journal/checksum handling, and multi-process dataset lock isolation (`.hisab-dataset.lock`)
  - `tests/hisab_isolation_and_security.rs`: **4 passed; 0 failed** (4.62s)
    - Verifies `data/hisab.db`, `app_metadata` identity (`hisab` / `1.0.0`), and **zero excluded ERP tables**
    - Verifies Argon2id login, 5-attempt lockout, and password rotation
    - Verifies attachment magic-byte enforcement & safe relative storage paths
    - Verifies cross-app (`aquasync`) backup rejection (`fail-closed`) and full roundtrip Hisab restore
  - `tests/hisab_transactions_and_reconciliation.rs`: **3 passed; 0 failed** (0.07s)
    - Verifies Customer Opening Balances (`+` Receivable / `-` Payable), multi-item `Product Sent` & `Product Received` with line/bill discounts, freight, CGST/SGST, inline partial payments, idempotency keys, and full atomic reversals
    - Verifies unpaid vs paid operating expenses, `Mark Paid` settlement without P&L double counting, Daily & Monthly payroll earned vs cash paid + advances
    - Verifies GST linked-to-sale invoices & Non-GST Bill of Supply never duplicate customer balances
    - Verifies `Product Received` is never fabricated as COGS and mixed costed/uncosted sales trigger explicit incomplete-cost disclosure
    - Verifies `TrialBalance.is_balanced == true` and `count_balance_mismatches == 0`
  - `tests/hisab_exports_and_pdf_parity.rs`: **2 passed; 0 failed** (0.17s)
    - Verifies structural & geometry parity with AquaSync reference PDFs (`tests/reference_fixtures/*.pdf`): exact A4 `/MediaBox` (`595.2756 x 841.8898` pt), `Helvetica` / `Helvetica-Bold`, `"Hisab Desktop"` creator tag
    - Verifies Customer Ledger 7-column / 6-export-column layout, Customers balances, Sales Register, Payments Register, Expenses Register, Payroll Register, Worker Statement, all Analysis views, GST Tax Invoice, and Non-GST Bill of Supply (PDF + valid XLSX ZIP containers)
  - `tests/hisab_scale_stress_benchmark.rs`: **1 passed; 0 failed** (2.02s)
    - **Observed Scale Timings** (`120` customers, `1,200` transactions):
      - `seed`: `1892 ms`
      - `get_dashboard_stats`: `11 ms`
      - `get_analysis`: `15 ms`
      - `reconcile_and_check_balances`: `17 ms`
      - PDF/XLSX export pass: `41 ms`

### B. Frontend Typecheck, Vitest Suite & Vite Production Build
- `pnpm typecheck` (`tsc --noEmit`): **0 errors**
- `pnpm test` (`vitest run`): **1 test file passed, 16 tests passed (0 failed)** in `1.72s` (`459ms` test execution)
  - Covers precision paise/milli-unit/bps math, `ledgerDisplay.ts` multi-item non-duplication & payment dashes, strict 9-page navigation scope (`AppShell` excludes Stock/Manufacturing/Orders/Suppliers/Approvals), all 9 primary pages + `CustomerDetailPage` + `LoginPage`, and native `<dialog>` `Modal` dirty-form discard guard + `QuickNavModal` + `ShortcutHelpModal`.
- `pnpm build` (`tsc -b && vite build`): **Built cleanly in `2.34s`** (1,827 modules transformed; production assets in `dist/`).

---

## 3. Sample Output Deliverables & Visual Inspection

Run via `cargo run --example generate_samples`, producing **20 sample deliverables** under `deliverables/samples/`:
- `01_Customer_Ledger_Rajeshwari_Electricals.pdf` & `.xlsx`
- `02_Customers_Balances_Summary.pdf` & `.xlsx`
- `03_Sales_Register.pdf` & `.xlsx`
- `04_Payments_Register.pdf` & `.xlsx`
- `05_Expenses_Register.pdf` & `.xlsx`
- `06_Payroll_Register_2026_04.pdf` & `.xlsx`
- `07_Worker_Statement_Ramesh_Kumar.pdf` & `.xlsx`
- `08_Profit_And_Loss_Statement.pdf` & `.xlsx`
- `09_Cash_Flow_Statement.pdf` & `.xlsx`
- `10_Tax_Invoice_GST_HSB-0101.pdf`
- `11_Bill_Of_Supply_NonGST_HSB-NG-0102.pdf`

Key rendered PDFs (`01_Customer_Ledger_Rajeshwari_Electricals.pdf`, `08_Profit_And_Loss_Statement.pdf`, `10_Tax_Invoice_GST_HSB-0101.pdf`, `11_Bill_Of_Supply_NonGST_HSB-NG-0102.pdf`) were rasterized via `qlmanage` and visually inspected for A4 alignment, column wrapping, multi-item non-duplication, Indian number-to-words formatting, and GST/Bill-discount arithmetic (which identified and immediately resolved a bill-discount deduction bug in linked invoices so `HSB-0101` reflects `-Rs. 50.00` bill discount rather than double-subtracting line discounts).

---

## 4. Release Packages & Build Artifacts

| Target | Artifact Path | Observed Size | Notes |
| :--- | :--- | :--- | :--- |
| macOS arm64 Binary | `src-tauri/target/release/hisab-desktop` | `19M` | Native release binary |
| macOS `.app` Bundle | `src-tauri/target/release/bundle/macos/Hisab.app` | `19.32 MiB` | Built cleanly via `pnpm tauri build --bundles app` |
| Windows x64 Executable | `src-tauri/target/x86_64-pc-windows-msvc/release/hisab-desktop.exe` | `18M` | Cross-compiled via `cargo-xwin` |
| Windows x64 Installer | `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe` | `4.29 MiB` | Built via `makensis` |

---

## 5. Known Caveats & Limitations

1. **Windows Runtime Testing**: `hisab-desktop.exe` and `Hisab_1.0.0_x64-setup.exe` were cross-compiled cleanly on macOS using `cargo-xwin` and `makensis` (unsigned). Interactive launch and WebView2 rendering should be smoke-tested on a live Windows 10/11 host prior to distribution.
2. **macOS GUI Launch**: All Tauri backend commands, SQLite operations, security, exports, and React components were verified programmatically and via JSDOM/Vitest; an interactive GUI window launch via WindowServer was not automated inside this session.
3. **Font Support on PDFs**: `pdf-writer` uses built-in A4 Helvetica (`WinAnsiEncoding`), rendering `Rs.` rather than Unicode `₹` on PDF tables to avoid missing glyph issues, while XLSX and UI render `₹`.
