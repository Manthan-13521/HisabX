# AquaSync V1.4 — Dependency Security Assessment (Phase 2)

**Audit Date:** 2026-12-03 IST  
**Scope:** Rust dependency graph (`src-tauri/Cargo.lock`, `492` crate dependencies) for Windows `aarch64` & `x86_64` release targets + Node/frontend dependency graph (`package.json` / `pnpm-lock.yaml`).

---

## 1. PDF Library Migration (`lopdf` -> `pdf-writer`)

- **Triggering Risk:** Earlier release candidates carried an unpatched `lopdf` dependency advisory path for PDF generation.
- **Remediation:** Replaced `lopdf` with `pdf-writer` across `src-tauri/src/services/pdf.rs`, `src-tauri/src/services/exports.rs`, and the new `src-tauri/src/services/customer_export.rs` module.
- **Verification:**
  - `services::pdf::tests::generates_valid_multipage_winansi_pdf_with_escaping`: Passed (`pdf-writer` WinAnsi multi-page rendering & escaping).
  - `test_customers_pdf_export_and_filters`, `test_business_profile_exports_and_gst_invoice_pdf`, `test_v1_4_customer_complete_history_pdf_and_xlsx`: All passed.
  - Live Windows 11 ARM64 (`p4_rajesh_lifetime.pdf`, `p4_rajesh_nov.pdf`, `p4_tax_invoice.pdf`, `p5_polished_customer.pdf`) and x64 emulation (`%PDF-` header `255044462d`) visually & structurally verified cleanly.

---

## 2. Offline `cargo-audit` Scan Results

Executed via `cargo-audit 0.23.0` against `/tmp/aquasync_rustsec_db` (`1596` advisories loaded, `492` crate dependencies scanned) on both target architectures:

- `cargo audit -f src-tauri/Cargo.lock --db /tmp/aquasync_rustsec_db -n --target-arch aarch64 --target-os windows` -> **Exit 0 (`0` vulnerabilities, `4 allowed warnings`)**
- `cargo audit -f src-tauri/Cargo.lock --db /tmp/aquasync_rustsec_db -n --target-arch x86_64 --target-os windows` -> **Exit 0 (`0` vulnerabilities, `4 allowed warnings`)**

### Allowed / Upstream Unactionable Warnings Breakdown

| Advisory ID | Crate | Version | Severity / Kind | Disposition |
|---|---|---|---|---|
| `RUSTSEC-2026-0543` | `chrono` | `0.4.45` | Warning (`unmaintained`) | Upstream ecosystem notice (`No fixed upgrade is available!`); no exploitable CVE reported. |
| `RUSTSEC-2026-0555` | `chrono-tz` | `0.10.4` | Warning (`unmaintained`) | Upstream ecosystem notice (`No fixed upgrade is available!`); static IANA timezone data (`Asia/Kolkata`). |
| `RUSTSEC-2024-0370` | `proc-macro-error` | `1.0.4` | Warning (`unmaintained`) | Build-time proc-macro transitive dependency only (`No fixed upgrade is available!`); not linked into shipped Windows binaries. |
| `RUSTSEC-2024-0429` | `glib` | `0.18.5` | Warning (`unsound` in `VariantStrIter`) | Transitive Linux/GTK Tauri dependency; not compiled/linked on Windows MSVC targets (`aarch64-pc-windows-msvc` / `x86_64-pc-windows-msvc`). |

---

## 3. Frontend (`pnpm audit --json`) Scan Results

- **Command:** `pnpm audit --json`
- **Result:** `advisories: 0` (`info: 0, low: 0, moderate: 0, high: 0, critical: 0`).
