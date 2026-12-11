# Hisab Desktop — Developer Build & Test Guide

This guide is for developers building **Hisab Desktop** from source or running automated tests. Business users who simply want to use Hisab on Windows should download the ready-to-install `.exe` from the [GitHub Release page](https://github.com/Manthan-13521/HisabX/releases/tag/v1.0.0) — no developer tools are required.

---

## Tech Stack

- **Desktop Shell & Backend:** Tauri v2, Rust, SQLite (`rusqlite` with WAL durability)
- **Frontend:** React 19, TypeScript, Vite, Tailwind CSS v4, TanStack Query
- **Exports & Crypto:** `pdf-writer`, `rust_xlsxwriter`, `aes-gcm`, `argon2`, AWS SigV4 (R2), Google Drive API (`drive.file`)

---

## 1. Prerequisites

1. **Node.js** (v20 LTS or newer)
2. **pnpm** (`corepack enable` or `npm install -g pnpm`)
3. **Rust & Cargo** (stable toolchain via [rustup.rs](https://rustup.rs))
4. **Platform Native Dependencies:**
   - **Windows 10 / 11:**
     - [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (*Desktop development with C++* workload)
     - **WebView2 Runtime** (pre-installed on Windows 10/11)
     - **NSIS** (used by Tauri for Windows `.exe` installer bundling)
   - **macOS:** Xcode Command Line Tools (`xcode-select --install`); cross-compiling Windows MSVC installers uses `cargo-xwin` + `makensis`.
   - **Linux (Ubuntu / Debian):**
     ```bash
     sudo apt update
     sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
     ```

---

## 2. Clone & Install Dependencies

```bash
git clone https://github.com/Manthan-13521/HisabX.git
cd HisabX
pnpm install
```

---

## 3. Run in Development Mode

```bash
# Full Tauri desktop app + Vite HMR
pnpm tauri dev

# Frontend-only UI dev server (browser)
pnpm run dev
```

---

## 4. Build Production App & Windows Installer

```bash
# Build frontend bundle (dist/)
pnpm run build

# Native Windows NSIS installer -> src-tauri/target/release/bundle/nsis/
pnpm tauri build

# Cross-compile Windows x64 MSVC NSIS installer from macOS
pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc
```

---

## 5. Run Automated Tests

```bash
# TypeScript type-checking
pnpm run typecheck

# Frontend unit & UI regression tests (Vitest)
pnpm test

# Standard Rust backend, accounting, cloud & security tests
cargo test --manifest-path src-tauri/Cargo.toml
```

---

## 6. Project Structure & Documentation

- `src/` — React + TypeScript frontend (`pages/`, `components/{analytics,backup,common,customers,layout,payroll,transactions}/`, `hooks/`, `lib/`)
- `src-tauri/` — Rust backend (`src/services/`, `src/cloud/`, `src/db.rs`, `migrations/`, `tests/`)
- `tests/` — Vitest frontend test suites & PDF reference fixtures
- `docs/` — guides, GitHub Pages site, and reports (`docs/reports/`)
- [Architecture Overview](ARCHITECTURE.md)
- [Database Schema](DATABASE_SCHEMA.md)
- [Cloud Backup Setup](CLOUD_BACKUP_SETUP.md)
- [Reuse & Exclusion Inventory](REUSE_AND_EXCLUSION_INVENTORY.md)
- [Verification & Release Report](VERIFICATION_AND_RELEASE_REPORT.md)
- [Accounting Logic Audit Report](reports/ACCOUNTING_AUDIT_REPORT.md)
- [Smart Data Management & Cloud DR Report](reports/SMART_DATA_MANAGEMENT_REPORT.md)
