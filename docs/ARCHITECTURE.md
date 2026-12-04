# AquaSync Business Desktop V1 — Architecture Specification

## 1. High-Level Architecture

AquaSync Business Desktop V1 is a fully offline, single-business Windows desktop application built on **Tauri 2 + Rust + SQLite + React + TypeScript + Vite**.

```text
+-----------------------------------------------------------------------+
|                       React 19 + TypeScript UI                        |
|   Pages: Login, Dashboard, Customers, CustomerDetail, Sales,          |
|          Payments, Labour, Stock, Analytics, Invoice, Settings        |
|   State: React Query (@tanstack/react-query), HashRouter, Theme       |
+-----------------------------------+-----------------------------------+
                                    | Typed IPC (Tauri invoke)
                                    | Session token required on all
                                    | protected commands
+-----------------------------------v-----------------------------------+
|                     Rust Core Backend (src-tauri)                     |
|  - Auth & Session Guard (Argon2id, rate limit, lockout, session TTL)  |
|  - Financial & Ledger Engine (integer paise, ACID SQLite txns)        |
|  - Analytics Engine (IST Asia/Kolkata day/month/year aggregations)    |
|  - Inventory Engine (optimistic concurrency, non-negative stock)      |
|  - Workforce Engine (attendance, wages, advances, 3-month summary)    |
|  - Attachment Manager (staging, SHA-256, magic bytes, thumbnails)     |
|  - Export & Invoice Engine (offline PDF via printpdf, XLSX via        |
|    rust_xlsxwriter, streaming chunked reads)                          |
|  - Backup & Restore Engine (consistent online SQLite backup +         |
|    attachments snapshot + SHA-256 manifest + staged restore verify)   |
+-----------------------------------+-----------------------------------+
                                    |
          +-------------------------+-------------------------+
          v                                                   v
+-----------------------------+               +-----------------------------+
|  SQLite Database (WAL)      |               | Managed Attachment Store    |
|  %LOCALAPPDATA%\AquaSync\   |               | %LOCALAPPDATA%\AquaSync\    |
|  data\aquasync.db           |               | attachments\objects\<sha>   |
|  PRAGMA synchronous = FULL  |               | attachments\thumbs\<sha>    |
|  PRAGMA foreign_keys = ON   |               | attachments\staging\        |
+-----------------------------+               +-----------------------------+
```

## 2. Persistent Data Layout (Outside Installation Directory)

All user data lives outside the installation directory under the OS standard local app data directory (overrideable via `AQUASYNC_DATA_DIR` for isolated testing/verification):

- Windows: `%LOCALAPPDATA%\com.aquasync.business\` (or `%APPDATA%\AquaSyncBusiness` — mapped cleanly via Tauri `app_local_data_dir`)
  - `data/aquasync.db` (+ `-wal`, `-shm`)
  - `attachments/objects/<first2>/<sha256>.<ext>` (immutable content-addressed originals)
  - `attachments/thumbs/<first2>/<sha256>.png` (bounded-size previews)
  - `attachments/staging/` (temporary staging cleaned/reconciled on startup)
  - `attachments/quarantine/` (orphaned files recovered safely, never silently deleted)
  - `backups/<backup-id>/` (timestamped snapshot packages with `manifest.json`)
  - `logs/aquasync.log` (rotating structured logs with sensitive fields redacted)

## 3. Financial & Concurrency Integrity Rules

1. **Integer Fixed-Point Arithmetic**:
   - All money is persisted and computed as `i64` **paise** (100 paise = ₹1.00).
   - Quantities are persisted and computed as `i64` **milli-units** (1000 = 1.000).
   - Tax percentages are persisted as `i64` **basis points** (100 = 1.00%).
2. **Authoritative Backend**:
   - The frontend never computes authoritative balances or commits raw SQL.
   - All writes go through Rust `IMMEDIATE` SQLite transactions (`BEGIN IMMEDIATE ... COMMIT`).
3. **Accounting Rules (100% Parity with AquaSync Web)**:
   - `SALE` (`sent`): increases customer `total_purchase_paise` by `amount`, `total_paid_paise` by `paid_amount`, `current_due_paise` by `amount - paid_amount`. Revenue metric includes `SALE + sent`.
   - `SALE` (`received`): purchase/expense from supplier/customer. `total_purchase_paise += 0`, `total_paid_paise += 0`, `current_due_paise -= (amount - paid_amount)`. Expense metric includes `SALE + received`.
   - `PAYMENT` (`received`): `total_paid_paise += amount`, `current_due_paise -= amount`. Cash-in includes `PAYMENT(received).amount + SALE(sent).paid_amount`.
   - `PAYMENT` (`paid` / `sent`): `total_paid_paise -= amount`, `current_due_paise += amount`. Cash-out includes `PAYMENT(paid|sent).amount + SALE(received).paid_amount`.
   - **Invariant**: For every customer, `current_due_paise == (product_sent - product_received) - (payment_received - payment_given)`.
4. **Idempotency**:
   - Financial write commands require a client-generated `idempotency_key`. Duplicate keys inside `transactions` return the existing committed record without re-applying balance deltas.
5. **Single-Account Offline Security**:
   - First-run provisioning generates a random salt and hashes initial password `6250` for username `business` using Argon2id (`m=19456, t=2, p=1`), storing only the PHC hash string in SQLite (`auth_account`). Plaintext `6250` never appears in binaries, config, Git, or logs.
   - Rate limiting & progressive lockout after 5 consecutive failures (60s lockout, escalating up to 15m).
   - Every protected Tauri command validates the active `session_token` against `auth_sessions` before reading or writing data.
   - Strict Tauri capabilities (no shell execution, no arbitrary FS access from frontend, strict CSP).

## 4. Attachment & Backup Durability

- **Two-Phase Attachment Commit**:
  1. Validate MIME + magic bytes + max size (10 MB default, preserving original quality).
  2. Write bytes to `attachments/staging/<uuid>.tmp`, fsync, compute SHA-256, move atomically to `attachments/objects/<prefix>/<sha256>.<ext>`.
  3. Generate PNG/JPEG thumbnail (max 320px) into `attachments/thumbs/`.
  4. Insert `attachments` row (`STAGING`) -> attach to transaction -> mark `COMMITTED` inside ACID transaction.
  5. Startup reconciler scans `STAGING` files and dangling DB references; quarantines unreferenced blobs rather than deleting; flags missing blobs in diagnostics without crashing.
- **Backup & Staged Restore**:
  - Uses SQLite Online Backup API (`rusqlite::backup::Backup`) inside a consistent snapshot so backups never copy torn WAL frames.
  - Copies all committed attachment objects into the backup bundle and writes `manifest.json` with SHA-256 checksums for the DB snapshot and every attachment file.
  - **Restore**: Extracts/validates backup in a temporary directory, verifies every SHA-256 checksum, runs `PRAGMA integrity_check` and `PRAGMA foreign_key_check` on the staged DB, preserves the current dataset as `pre_restore_<timestamp>` before swapping, and requires clean re-open.
  - **Limitations documented**: Protection covers software crashes, power loss with OS/disk write barriers, and single-file corruption recovery via backup; physical drive failure or backups stored solely on the same physical disk remain vulnerable unless an external drive destination is used.
