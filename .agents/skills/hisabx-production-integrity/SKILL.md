---
name: hisabx-production-integrity
description: Validate HisabX accounting and data changes affecting customer balances, sales, payments, expenses, reports, historical cleanup, migrations, backups, or Windows release integrity.
---

# HisabX production integrity

## Before and after a change

1. Read the relevant [consolidated validation report](../../../FINAL_RELEASE_VALIDATION_REPORT.md) sections. Use the normal service or UI entry point to establish the affected baseline on synthetic data. Reuse evidence when the revision and behavior still match. For a defect, capture the failing assertion before editing production code.
2. Keep the change focused. Use a fresh synthetic profile and `HISAB_FAIL_CLOSED_ISOLATION=1` for desktop test launches. Keep production profiles, cloud resources and receipts outside the fixture.
3. Rerun the same check against the change and run the affected regressions. Require fresh evidence before closing the work. Record the revision, commands, fixture or seeds, measured results, and unverified paths in the same consolidated report.

## Invariants to verify

- Keep money in exact integer paise. Verify quantity and GST rounding, discounts, edit and reversal deltas, customer due, and accrual versus cash amounts with an independent oracle. Reconcile customer ledgers, Sales and Payments registers, expenses, Dashboard, and reports for the affected scope. Include applicable fiscal-year boundaries.
- Keep postings, journals, derived totals and related writes atomic. Check duplicates and retries, stale edits and partial failure. Verify the resulting rows, balances and SQLite integrity.
- Preserve historical amounts, carry-forward, legal and statutory deletion rules, backup retention and recovery. Compare relevant totals before and after cleanup or restore. Verify legacy data, schema rollback, and a successful retry when migration changes.
- Preserve the established performance thresholds, including **650 ms** for Payments party-name search, Payments wildcard search, and Entry. For changes to those paths, use the [established fixture and measurement conditions](../../../FINAL_RELEASE_VALIDATION_REPORT.md#first-use-performance-at-3-million-records). Record the environment and metric with each result.
- Keep native window callbacks free of blocking SQLite, filesystem, cryptographic and network work. Verify bounded admission, queued work, superseded reads and safe completion across shutdown. Use query-plan or statement-counter regressions to catch scans that scale with the entire ledger.
- Measure process startup, first-use and repeated register requests separately on the existing matched fixture. Exercise navigation with a queued operation, verify exact reconciliation immediately after restore, and keep the native x64 gate separate from emulation.
- Preserve the Windows 10/11 x64 release target, current-user NSIS installer, WebView2 runtime, and Windows Credential Manager integration. Use the [Hisab QA skill](../hisab-qa/SKILL.md) for installed-app checks. Development-host tests and mocked IPC are supporting evidence. Native Windows acceptance remains a separate release gate.

## Regression checks

The [GitHub workflow](../../../.github/workflows/production-integrity.yml) runs the bounded frontend and Rust gates on pull requests and pushes to main. Run the same checks locally from the repository root:

```sh
pnpm install --frozen-lockfile
pnpm exec playwright install chromium
pnpm build
pnpm test:integrity
HISAB_FAIL_CLOSED_ISOLATION=1 HISAB_SECRET_BACKEND=memory PROPTEST_CASES=64 \
  cargo test --manifest-path src-tauri/Cargo.toml --release --locked \
  --lib --test production_integrity --test hisab_backup_retention \
  --test hisab_isolation_and_recovery -- --test-threads=1
```

- Run relevant Proptest or fast-check properties and targeted regressions for changes to financial logic. Cover the changed inputs or state transitions and record the seed for any failure. Use Playwright for changed browser workflows.
- Run targeted Cargo Mutants when changing covered formulas, financial conditions or transaction logic. Use a disposable source copy, verify its unmutated baseline and run the relevant sample. Record detected, surviving, equivalent, timed-out, unviable and untested cases. Close meaningful surviving gaps with focused regressions.
- For backup, cleanup or transaction changes, exercise the affected recovery or rollback path and real concurrent SQLite connections where applicable. Use the separate fuzz target when changing the encrypted archive-header parser.

Keep test tooling out of runtime and installer dependencies. Dedicated payroll and attendance campaigns, cybersecurity auditing, native Windows hardware acceptance, disposable VM power-off and physical power-loss tests remain separately tracked. Preserve the other pending release gates in the report.
