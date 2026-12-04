# AquaSync Business Desktop V1.2 — Architecture

- **Frontend:** React 19 + TypeScript + Vite (`src/`), HashRouter UI pages (`Dashboard`, `Customers`, `CustomerDetail`, `Sales`, `Purchases`, `Suppliers`, `Returns`, `Expenses`, `Payments`, `Labour`, `Stock`, `Analytics`, `Invoice`, `Approvals`, `Settings`) + `ShortcutsContext` + `AppShell`.
- **Desktop Host / IPC:** Tauri 2 (`src-tauri/src/lib.rs`) with restricted capabilities (`src-tauri/capabilities/default.json`), strict CSP (`src-tauri/tauri.conf.json`), bundled SQLite WAL (`rusqlite 0.34`, `synchronous=FULL`, `foreign_keys=ON`, `busy_timeout=5000ms`).
- **Rust Business Core (`aquasync_business_desktop_lib`):**
  - `src-tauri/src/db.rs` — Connection PRAGMAs, versioned SQLite migrations (`001`–`005`), `db_instance_id` metadata, O(1) quick check + full integrity check.
  - `src-tauri/src/auth.rs` — Argon2id owner auth (`auth_sessions`, 24h) + scoped expiring agent auth (`agent_sessions`, 4h, scopes `'read' | 'propose'`), strict `require_owner_approval_session` barrier.
  - `src-tauri/src/services/` — Shared validated accounting/inventory/workforce modules (`costing.rs`, `engine.rs`, `expenses.rs`, `customers.rs`, `ledger.rs`, `inventory.rs`, `labour.rs`, `analytics.rs`, `business.rs`, `exports.rs`), with atomic `*_in_tx(&Connection, ...)` helpers.
  - `src-tauri/src/proposals.rs` — Strict allowlisted proposal creation, duplicate/attachment/precondition analysis, cryptographic content hashing, owner approval binding, atomic execution, and `ai_audit_events`.
  - `src-tauri/src/storage.rs` & `backup.rs` — SHA-256 deduplicated attachments, NTFS-safe staged atomic restoreswap, daily async backups, retention.
  - `src-tauri/src/shortcuts.rs` — Keyboard shortcut validation & persistence.
- **Companion CLI Binary:** `src-tauri/src/bin/aquasync_agent.rs` (`aquasync-agent`) — on-demand local CLI linked against `aquasync_business_desktop_lib`, coordinating cleanly over SQLite WAL alongside the running desktop app.
- **Data Storage Paths (Outside Install Folder):**
  - Windows: `%LOCALAPPDATA%\com.aquasync.business\` (`data\aquasync.db`, `attachments\`, `backups\`, `logs\`)
  - macOS: `~/Library/Application Support/com.aquasync.business/`
  - Override: `AQUASYNC_DATA_DIR` env var or `--data-dir <PATH>`.
