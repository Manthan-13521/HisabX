---
name: hisab-qa
description: Validate Hisab Desktop business workflows, accounting, retention and recovery using the real Windows UI and isolated evidence.
---

# Hisab QA

Use for Hisab Desktop acceptance or regression campaigns. Read the current request, repository status and existing acceptance report first; do not repeat completed tests without a reason. Keep a persistent coverage checklist with revision, environment, evidence, and passed, failed, blocked or untested status.

Run real Windows Tauri UI workflows with existing Playwright harnesses where feasible; use computer control for discovery, native dialogs, visual review and failure diagnosis. Reuse the existing harness under the current campaign evidence directory when available; verify its assumptions and executable hash before running it. Mocked frontend tests and direct backend calls do not establish real UI acceptance. An ARM guest running x64 emulation is not native x64 evidence.

Only use verified disposable synthetic datasets. Before launching a test app, explicitly set `HISAB_DATA_DIR` to a fresh or known synthetic directory, `HISAB_FAIL_CLOSED_ISOLATION=1`, and `HISAB_SECRET_BACKEND=memory`, and confirm the process and data path. Never alter actual business data or prior backups. Isolate concurrent scenarios, ports, profiles, outputs and SQLite databases. Do not bypass security or retention safeguards.

Calculate expected amounts independently in integer paise. After UI operations compare party balances, transaction and item records, journals and reports through read-only SQLite connections; compare exports with the same oracle. Before destructive operations, make independent consistent snapshots and record eligible and protected IDs; verify each affected table, accounting parity, foreign keys and integrity afterward. Test backup restore in a separate workspace. Treat cloud credentials, signing, native Windows and unavailable features as blocked when not verified.

Use `scripts/sqlite_snapshot.py DATABASE OUTPUT` for read-only, consistent table counts and content digests and financial aggregates; compare two outputs with `scripts/sqlite_snapshot.py --compare BEFORE AFTER`. The output helps locate changes but does not prove deletion eligibility or financial correctness: assert expected IDs and independent totals separately. Store snapshots, traces and screenshots outside production data.

Batch related workflows and emit concise results, opening detailed traces only for failures. After a confirmed defect, reproduce it, make the smallest safe fix, rerun affected real-UI checks and targeted tests, then run the requested full regression. Update the requested consolidated report and checkpoint; do not mark untested cases passed or claim completion without evidence.

## Windows batch runner

`scripts/windows_workflows.cjs` reuses the established 27-case Tauri/WebView2 campaign. On the Windows interactive session, set `HISAB_QA_ROOT` to the staged QA tools directory containing `node.exe`, `playwright-core`, and `release-acceptance/hisab-desktop.exe`; set a unique `HISAB_QA_RUN_ID` and the independently verified `HISAB_QA_EXPECTED_SHA256`. Run with the staged Node version supporting `node:sqlite`. Port 9564 must be free. Existing data/artifact directories cause a refusal rather than overwrite.

The runner creates its own synthetic data and profile, captures consistent read-only table digests and integrity checks around scenarios, samples process memory/handles, records console errors, failed requests and browser exceptions, and writes progress after each scenario. Synthetic authentication bootstrap is the only direct database write in fixture setup; business operations use the UI. It deliberately tests process interruption and recovery. Export checks currently verify file signatures plus invoice database totals; full rendered export contents remain a separate check. Snapshot differences require review against the operation; they do not automatically prove absence of unintended changes. Resource samples do not prove absence of memory leaks. Release builds do not expose every internal IPC response, SQL query or filesystem operation through Playwright; document those gaps instead of claiming complete tracing.

After a successful full phase, `HISAB_QA_PHASE=supplier` reopens that same synthetic `HISAB_QA_RUN_ID` and tests supplier creation, goods received and partial payment with exact payable assertions. Run it once per fixture; the scenario intentionally refuses no duplicate names, so repeated execution against the same fixture is not a clean replay. Phase-specific results preserve earlier evidence.

Additional follow-up phases reuse the same synthetic dataset:
- `HISAB_QA_PHASE=monitoring`: cancelled/invalid payment actions and 100 alternating dashboard/analysis navigations, comparing business table digests after each action. Captures finite resource samples and attempts a non-invasive IPC hook; a read-only invoke property is reported as unavailable. It does not bypass that protection.
- `HISAB_QA_PHASE=holds`: legal-hold and outstanding-balance deletion guards, plus managed attachment/backup hashes and Windows filesystem event notifications. Notifications do not establish a complete kernel-level operation trace.

Set `HISAB_QA_ATTEMPT` to preserve a corrected replay separately from a failed attempt. Before running, confirm no other phase holds the same dataset lock or port. `scripts/verify_exports.py DIRECTORY` checks the exact saved full-phase fixture PDFs and Excel ledger using PyMuPDF and openpyxl (read only). It checks expected rows, totals, labels and page bounds; manually inspect the rendered pages too. These checks do not cover all export formats, templates, pagination or locales.

`HISAB_QA_PHASE=smoke` checks selected routes and preserved data against `HISAB_QA_EXECUTABLE`, always requiring its expected hash. `HISAB_QA_PHASE=eligible` creates/resumes the exact synthetic settled historical payment fixture, makes a consistent SQLite backup, resets it through the UI and compares exact eligible/protected transaction rows, gross journal totals, balances, receipts and invoices. Explicit duplicate review is expected for the opposing same-date/amount payments. This phase deletes synthetic records; run only in the authorized disposable dataset and retain the pre-delete backup. Do not replay it after successful cleanup as an idempotency test without a separate oracle.
