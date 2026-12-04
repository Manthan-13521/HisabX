# AquaSync Business Desktop V1.4 — Final Security & Clean Reset Verification Report

**Version:** `1.4.0` (SQLite schema v8)  
**Final Remediated Code Commit:** `3b77969` on branch `v1.4-cost-planning`  
**Release Folder:** `/Users/manthanjaiswal/AquaSync-Desktop-V1.4-Release`

---

## 1. Final Built Artifacts & SHA-256 Checksums

Verified in `/Users/manthanjaiswal/AquaSync-Desktop-V1.4-Release/SHA256SUMS.txt`:

| Artifact | SHA-256 | Installer Test Status |
|---|---|---|
| `installers/AquaSync Business_1.4.0_arm64-setup.exe` | `06259764f6790b121276747355bd9c16227422414ebac6a473dd1b32e9446415` | Uninstall (`/S`) + Clean Install (`/S` as `manth`, `EXIT=0`) verified on Windows 11 ARM |
| `installers/AquaSync Business_1.4.0_x64-setup.exe` | `cdeed7532abde3610eec40ac55d3ae7e112f02682b3ff762faae43776d4d6670` | Silent Extract/Install (`/S /D=C:\Temp\x64_test`, `EXIT=0`, `EXE_EXISTS=True`) & Uninstall (`EXIT=0`) verified via x64 emulation on Windows 11 ARM |
| `cli/aquasync-agent-arm64.exe` | `a5b3159ae5b0d21b31a25f6368bf5e697dd2e6ae054659793f54bc9ae0eb8c7e` | Live runtime verified on Windows 11 ARM |
| `cli/aquasync-agent-x64.exe` | `2f8192081c3f41391f64c38027ff0b83e57ead10172c508b52201eb2d1c28760` | Built from `3b77969`, checksummed |

*(Note: Full documentation, `008_v1_4_cost_planning.sql`, screenshots, and phase telemetry in `AquaSync-Desktop-V1.4-Release` were preserved intact.)*

---

## 2. Phase 8 — Clean Business Account Reset Verification

Executed against the production Windows data directory (`C:\Users\manth\AppData\Local\com.aquasync.business`) with zero impact to `/Users/manthanjaiswal/AquaSync`:

1. **Test Data, Backups & Orphans Purged:**
   - Removed all `75` test backup folders from `backups\` (`0` backups remaining).
   - Removed all `5` quarantined orphan attachments (`attachments\quarantine\`), plus emptied `objects\`, `thumbs\`, `staging\`, and `logs\`.
   - Scrubbed temporary verification `audit_log`, `auth_sessions`, `agent_sessions`, and `sqlite_sequence` entries, while retaining `auth_account` (`business` login & Argon2id hash), `business_profile` (`AquaSync Business`, `allow_negative_stock = 0`, `invoice_prefix = 'INV-'`, `invoice_next_seq = 1`), `business_health_rules`, `accounts` (`31`), `schema_migrations` (`8`), and `app_metadata`.
2. **SQLite WAL & Storage Compaction:**
   - Executed `PRAGMA wal_checkpoint(TRUNCATE); VACUUM;` on `aquasync.db` (`888,832` bytes), preserving `journal_mode = wal`.
   - Final offline checks: `PRAGMA integrity_check = ok`, `PRAGMA foreign_key_check = []`.
3. **Clean Fresh Account UI Verification (Playwright):**
   - Verified login (`business`/`6250`), empty business modules (`customers`, `suppliers`, `sales`, `purchases`, `stock`, `orders`, `manufacturing`, `labour`, `approvals`), Dashboard totals all **`₹0.00`**, and Trial Balance (`Debits = Credits ✓`) + Balance Sheet (`Balanced ✓`).
4. **Final NO-CDP Production Launch & Shutdown Verification:**
   - Removed temporary test workspace (`C:\Users\manth\Desktop\v14_sec_test`), temporary `AquaSync*` scheduled tasks (`0` remaining), `AquaSyncCDP` firewall rule (`0` remaining), `9223` portproxy rule (`0` remaining), and restored Windows AC standby/monitor timeouts to `15` minutes.
   - Launched installed `aquasync-business-desktop.exe` normally without CDP flags (`ALIVE_LAUNCH=True`), verified zero active listeners on ports `9222`/`9223`, and performed graceful `CloseMainWindow()` exit: `CLOSED_CLEAN=True`, `C:\Users\manth\AppData\Local\com.aquasync.business\data\aquasync.db-wal` verified at **`0` bytes**.

---

## 3. Residual Limitations / Advisories

1. **OpenAI Daybreak Entitlement:** Official `codex-security` (`0.1.33`) scan was stopped mid-run because the ChatGPT account reported `status: "not_granted"` for Daybreak; full coverage instead relies on local static inspection, REA `6.10.1`, `pnpm audit`, `79/79` Rust/Vitest tests, live Windows Playwright E2E, and CLI/SQLite adversarial tests.
2. **Authenticode & Control Flow Guard:** Release executables are cross-compiled (`cargo-xwin` / `lld-link`) without an EV Authenticode signing certificate (`authenticode_present=disabled`) and without PE `guard_cf` `DllCharacteristics` `0x4000` (`cfg_instrumented=enabled`). Native Windows `cargo build` + `signtool.exe` can enable both prior to wide external distribution.
3. **`cargo audit` CLI:** Not installed in the macOS toolchain (`cargo audit` unavailable; JS `pnpm audit` reported `0` advisories).
