# AquaSync Business Desktop V1 — Test & Verification Strategy

## 1. Test Pyramid & Coverage Target

- **Target:** >= 90% coverage of critical Rust financial, auth, inventory, payroll, backup, and validation logic + comprehensive React UI component & workflow tests.
- **Layers:**
  1. **Rust Unit Tests (`cargo test`)**:
     - Integer paise, milli-unit quantity, basis-point GST, Indian number-to-words.
     - Argon2id auth, rate limiting, progressive lockout, session validation, password change.
     - Customer balance invariant reconciliation (`SALE sent/received`, `PAYMENT received/paid/sent`, inline `paidAmount`, idempotency).
     - Inventory optimistic concurrency, negative-stock rejection, stock status thresholds.
     - Workforce wage/attendance/advance calculations across 3-month boundaries.
     - IST (`Asia/Kolkata`) date-preset & day/month/year boundary parity.
     - Input validation (GST regex, invalid dates like Feb 31, SQL injection payloads, path traversal).
  2. **Rust Integration & Durability Tests**:
     - Real SQLite WAL (`synchronous = FULL`) persistence across connection restarts.
     - Attachment two-phase staging, SHA-256 deduplication, magic-byte validation, thumbnail generation, source-file deletion survival, orphan quarantine, missing-file detection.
     - Backup & staged restore verification (valid, tampered manifest checksum rejection, corrupted DB detection, pre-restore preservation).
     - Failure injection (disposable fixtures): simulated crash during staging, duplicate concurrent idempotency keys, concurrent stock deduction race, corrupted DB header detection, disk-full simulation / read-only target failure rollback.
  3. **Frontend Unit & Component Tests (`vitest` + Testing Library)**:
     - Calculator widget, DateRangePickerPopover, Invoice numberToWords & GST totals, form validation, cashflow classification parity.
  4. **Performance & Stress Benchmark Suite (Rust binary `aquasync_bench`)**:
     - Progressive scale: Small (1k) -> Medium (100k) -> Large (1M) -> Extreme Target (**3.325M total rows**: 25,000 customers, 50,000 products, 1,000,000 sales/purchases, 1,000,000 payments, 1,000,000 stock movements, 250,000 labour records) + attachment workload.
     - Storage check before generation against 30 GB macOS free-space floor.
     - Measures p50/p95/p99 latency, throughput, RAM RSS, DB size, cold/warm query latency, exports, backup & restore.
     - Reproducible stability runner (run within session limits and documented for 8-hour continuous endurance).
  5. **Windows VM End-to-End Verification (UTM Windows 11 ARM64)**:
     - Install release EXE/NSIS installer(s) via `/Users/manthanjaiswal/AquaSync-Windows-Test`.
     - Verify offline operation (network disconnected), login (`business` / `6250`), CRUD across all 9 modules, attachments, PDF/Excel exports, invoice printing/PDF, backup & restore, app restart, Windows reboot, and upgrade preservation.
