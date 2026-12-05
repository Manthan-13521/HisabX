# HisabX (Hisab Desktop)

**Hisab — Business Made Simple** (`v1.0.0`)

An independent, lightweight, offline-first desktop accounting and business management application built with **Tauri v2**, **React 19**, **TypeScript**, **Tailwind CSS v4**, and **Rust + SQLite**.

---

## Key Features

- **Offline SQLite Storage**: Local-first encrypted/authenticated database with WAL durability and startup integrity checks.
- **Parties & Ledgers**: Customer & party management, running receivable balances, and multi-item transaction history.
- **Sales, Payments & Expenses**: Fast billing, partial/full payments (`Cash`, `UPI`, `Bank`), expense tracking, and receipt attachments.
- **GST & Non-GST Invoices**: Professional printable/exportable invoice generation.
- **Payroll & Labour**: Worker records, attendance, and wage tracking.
- **PDF & Excel Reports**: Native Rust-generated PDF (`pdf-writer`) and Excel (`rust_xlsxwriter`) financial statements and registers.
- **Backups & Recovery**: Verified local archive backups and optional cloud backup integration (see [Cloud Backup Setup](docs/CLOUD_BACKUP_SETUP.md)).

---

## Installation & Build Guide

### 1. Prerequisites

Ensure the following tools are installed on your machine:

1. **Node.js** (v20 LTS or newer)
2. **pnpm** (`corepack enable` or `npm install -g pnpm`)
3. **Rust & Cargo** (stable toolchain via [rustup.rs](https://rustup.rs))
4. **Platform Native Dependencies**:
   - **Windows 10 / 11**:
     - [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (Desktop development with C++ workload)
     - **WebView2 Runtime** (pre-installed on Windows 10/11)
     - **NSIS** (used automatically by Tauri for Windows `.exe` installer bundling)
   - **macOS**:
     - Xcode Command Line Tools:
       ```bash
       xcode-select --install
       ```
   - **Linux (Ubuntu / Debian)**:
     ```bash
     sudo apt update
     sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
     ```

---

### 2. Clone the Repository & Install Packages

```bash
git clone https://github.com/Manthan-13521/HisabX.git
cd HisabX
pnpm install
```

---

### 3. Run in Development Mode

Launch the Vite frontend (`http://localhost:1420`) together with the Tauri desktop window:

```bash
pnpm tauri dev
```

*(To run only the frontend dev server in a browser without the Rust shell, use `pnpm run dev`.)*

---

### 4. Build Production App & Installer

#### Build Frontend Bundle
```bash
pnpm run build
```
This runs `tsc -b && vite build` and outputs static assets to `dist/`.

#### Build Desktop Executable & Installer (Tauri)
```bash
pnpm tauri build
```
- **Windows**: Produces the standalone binary and NSIS installer (`currentUser` install mode) under:
  `src-tauri/target/release/bundle/nsis/`
- **macOS / Linux**: If you only want the compiled desktop binary without Windows NSIS bundling (since `tauri.conf.json` configures `"targets": ["nsis"]`), run:
  ```bash
  pnpm tauri build --no-bundle
  ```

---

### 5. Running Tests & Verification

```bash
# TypeScript type-checking
pnpm run typecheck

# Frontend unit & UI tests (Vitest)
pnpm test

# Rust backend & export tests
cargo test --manifest-path src-tauri/Cargo.toml
```

---

## Project Structure

- `src/` — React + TypeScript frontend (`pages/`, `components/`, `lib/`)
- `src-tauri/` — Rust Tauri backend (`src/services/`, `src/db.rs`, `tests/`)
- `docs/` — Architecture, schema, cloud backup, and verification documentation:
  - [Architecture Overview](docs/ARCHITECTURE.md)
  - [Database Schema](docs/DATABASE_SCHEMA.md)
  - [Cloud Backup Setup](docs/CLOUD_BACKUP_SETUP.md)
  - [Verification & Release Report](docs/VERIFICATION_AND_RELEASE_REPORT.md)
- `tests/` — Frontend Vitest suites
