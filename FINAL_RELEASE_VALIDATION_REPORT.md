# Hisab Desktop final release validation

Campaign baseline `5c01b9d`, Schema v15. This report records the December 11, 2026 IST validation and replaces neither historical evidence nor the controlled-pilot release record.

## 1. Executive decision

**NO-GO for a validated commercial release.** The targeted follow-up below improves Payments and search without new indexes or accounting changes and completes the isolated Windows ARM installer lifecycle. Native Intel/AMD Windows, live isolated providers, complete conditional-control coverage and unresolved performance targets remain release gates. Historical results below are preserved; the follow-up supersedes the earlier installer blocker. The controlled-pilot release assets remain published.

## 2. Functional, UI and IPC coverage

The source inventory enumerates 127 registered commands and 356 interactive control sites. The handoff identifies 19 commands without active first-party UI callers. See the triage below. The inventory is a source map and carries no runtime PASS by itself. The runtime correlation file maps a tested workflow to 17 command paths and preserves the unverified paths and control states.

| Area | Evidence and status |
| --- | --- |
| Dashboard, customer and supplier accounting, sales, payments, expenses, invoice and Analysis logic | Scoped Rust oracle and frontend evidence. Windows path coverage is tracked separately. |
| Entry and Downloads | Scoped Rust evidence covers retention, rollback, history cap, persistence and recovered files. Native Windows clipboard and viewer acceptance require their own runs. |
| Payroll / attendance | Dedicated UI and dedicated integration suites excluded. Accounting contributions remain within the requested regression scope. |
| Local and cloud backup, restore, sanitization and corruption handling | Separate local, isolated-provider and live-provider evidence. |

**IPC triage.** The following remain registered. Internal or automation entry points without an active wrapper are `cmd_get_data_management_overview`, `cmd_clean_unnecessary_files`, `cmd_optimize_database`, `cmd_replace_backups_with_sanitized`, `cmd_get_retention_policy` and `cmd_run_maintenance_scheduler`. Retained diagnostic, recovery and legacy export wrappers are `cmd_health_check`, `cmd_get_labour_list`, `cmd_get_labour_summary`, `cmd_list_labour_payments`, `cmd_list_labour_advance_entries`, `cmd_resolve_attachment_path`, `cmd_get_diagnostics`, `cmd_save_shortcuts`, `cmd_get_db_instance_info`, `cmd_list_invoices`, `cmd_export_transactions_xlsx`, `cmd_export_transactions_pdf` and `cmd_verify_cloud_recovery_password`. Existing authorization requirements remain in force.

## 3. Test execution

The preflight recorded 46 frontend passes, TypeScript success, nine audit regression passes, one independent accounting-oracle pass and three cloud/Entry/Downloads test passes. The post-fix locked standard Rust run recorded 123 passes, zero failures and 14 ignored opt-in tests. Both dedicated Payroll suite exclusions are recorded in the Rust runner. The isolated disk-full test separately passed with a disposable 16 MiB filesystem. Final TypeScript and all 46 frontend tests passed.

## 4. Findings and corrections

| Finding | Correction or evidence |
| --- | --- |
| Product metrics referenced a missing table | Use `product_catalog`. |
| Opening balances could enter a closed period | Apply posting-date validation before writing the opening journal. |
| Expense accrual and settled cash totals diverged at period boundaries | Use settlement dates for cash and compatible historical paid totals and exports. |
| Deleted parties left identifying journal, audit or summary data | Consolidate opening journals, remove scoped transaction audit rows, and anonymize party cleanup records. The targeted oracle checks financial parity after cleanup. |
| The handoff’s nominal statutory expiry triggered physical deletion from automatic maintenance | A regression failed against the handoff code. Housekeeping now preserves statutory archives pending reliable legal-release evidence. The date estimate cannot establish an annual-return extension or case-specific hold. [CGST Act §36](https://www.indiacode.nic.in/bitstream/123456789/15689/5/A2017-12.pdf#page=42), [Companies Act §128(5)](https://www.indiacode.nic.in/bitstream/123456789/15198/1/the_companies_act%2C_2013_no._18_of_2013_date_29.08.2013.pdf#page=80). |
| Local scheduled backups could repeat for unchanged data and used the host timezone | Compare the dataset fingerprint and use the IST calendar day. Clock-controlled regression covers midnight, a same-day business change, rollback and ten idle days. |
| Drive mid-operation authorization expiry and R2 read-only connection checks | One refresh retry on affected Drive operations and temporary write/delete capability check for R2. Evidence uses a controlled provider. |
| Invoice sales selection and export locking, expense duplicate submissions and pagination, shortcuts and quick navigation | Scoped frontend coverage and source changes. Real Windows interactions need separate receipts. |
| Three RustSec reports affected the locked `serde_json` version | Lockfile upgrade to 1.0.157. Windows dependency resolution selects the patched version. [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html), [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html), [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html). |

## 5. Financial reconciliation

The focused independent integer-paise oracle exercised posting, changes, reversals, calendar boundaries, protected cleanup, carry-forward, close-period, restore, trends and parsed exports. It observed zero paise drift in that test fixture. The scale campaigns have independent checks and are accounted for below.

## 6. Twenty-year simulation

The initial heavy run exposed a fixture error when it tried to edit a record on legal hold. The rejection was correct. The retry runs annual edits and reversals on an eligible party, preserves separate legal-hold parties and uses exact FY boundaries. The year-one, year-five, year-ten and year-fifteen checkpoints passed independent financial parity, SQLite integrity and foreign-key checks after 164,702, 822,160, 1,643,871 and 2,465,581 cumulative postings. Counts at years five, ten and fifteen precede their scheduled cleanup checks. Year twenty completed at 7,305 simulated days and 3,287,291 postings. The final integer-paise oracle, deleted-marker checks, record-count reconciliation, integrity, encrypted restore and reopen checks all passed. The unique marker scan covered the named SQL fields. It did not establish forensic erasure from all raw pages or external copies.

## 7. Record lifecycle accounting

Counts distinguish physical reversals, active rows, permanent deletions and statutory archives. The final assertion reconciled 3,287,291 postings with 2,138,392 deleted transactions and 1,148,899 remaining non-opening transaction rows, with zero statutory archived rows in this unregistered-proprietor fixture. The final table contained 1,150,145 physical transaction rows including opening and carry-forward entries. Twenty edit/reversal pairs were generated. Temporary fixtures were removed by their TempDir destructors.

## 8. Table growth and retention

Campaign A records rows and allocated KiB per table using SQLite `dbstat`. The full numerical matrix is in `campaign-a-table-growth.json`. Table allocations exclude separately allocated indexes and WAL.

| Classification | Tables |
| --- | --- |
| Essential active data and controls | `accounts`, `business_profile`, `customers`, `expense_categories`, `expenses`, `invoice_items`, `invoices`, `product_catalog`, `transaction_items`, `transactions`, `closed_financial_periods` |
| Journals and historical aggregates | `journal_entries`, `journal_lines`, `historical_expense_daily_summaries`, `historical_party_daily_summaries`, `historical_payroll_daily_summaries`, `historical_tx_daily_summaries`, `sales_daily_summaries` |
| Statutorily protected archives | `statutory_archived_transactions`, `statutory_archived_transaction_items` |
| Payroll source records and retained summaries | `labour_advance_entries`, `labour_attendance`, `labour_monthly_summaries`, `labour_payments`, `labour_staff`, `labour_wage_history` |
| Security and cleanup evidence | `auth_account`, `audit_log`, `data_cleanup_audit` |
| Attachments and duplicate safeguards | `attachments`, `attachment_upload_fingerprints`, `historical_payment_fingerprints` |
| Temporary work and session state | `auth_sessions`, `data_cleanup_previews`, `entry_activity_log`, `pending_file_deletions` |
| Cloud backup configuration and caches | `cloud_backup_records`, `cloud_backup_settings`, `cloud_provider_state` |
| Application state and configuration | `app_metadata`, `keyboard_shortcuts`, `maintenance_job_state`, `maintenance_scheduler_state`, `schema_migrations` |

## 9. Data surviving cleanup

Operational snapshots of transactions removed by a verified cleanup are scoped to the removed records. Statutory archives, intentionally retained audit events, protected transactions and compact financial summaries are distinct from unintended personal data. The focused marker checks cover live rows and related audit and journal fields. SSD history, external exports and unmanaged providers remain outside permanent-deletion claims.

## 10. Storage by checkpoint

Year one measured 391.02 MiB of database pages, 117.54 MiB of WAL and 107.3 MiB of process RSS. Year five measured 2,234.62 MiB of database pages, 1,655.16 MiB of WAL and 187.6 MiB of process RSS. Year ten measured 3,457.59 MiB of database pages, 2,726.31 MiB of WAL and 138.9 MiB of process RSS. Year fifteen measured 3,848.68 MiB of database pages, 2,795.50 MiB of WAL and 154.3 MiB of process RSS. File sizes taken while SQLite is live reflect that checkpoint, including reusable space. The report distinguishes them from encrypted archive sizes.

## 11. Active-data performance

Campaign B is a separate cumulative SQL-seeded load at 10K, 50K, 100K, 1M and 3M active rows. Direct fixture insertion is a benchmark setup technique. It provides transaction items, balanced journals, aggregate rows and up to 70,000 recent Entry records and checks counts against independent integer expectations. It does not validate production transaction posting speed. Backend timings and native-UI timings are separate.

## 12. PDF and Excel benchmarks

The standalone Sales Register benchmark completed all six combinations of format and row count. Existing representative parsing evidence comes from the independent financial fixture. At 1,000 rows, the PDF contained 87 pages. The parser independently counted all products in both formats and confirmed the workbook total was 50,000,000 paise. The first, middle and last PDF pages passed text bounds checks, with the first and last visually inspected.

## 13. Backup cadence, retention and sanitization

The IST scheduling regression generates real local archives in an isolated dataset. Controlled-provider tests cover retry, retention, chunking and restore behavior. Managed manual, daily and cloud-staging backups use the existing combined three-recovery-point rule. The same-second regression initially discarded the wrong snapshot because the directory timestamp truncated fractional seconds. New snapshots retain fractional timestamps and legacy snapshots remain readable. The scoped backup-retention and cloud-recovery integrations passed 6/6 and 11/11.

## 14. Live versus controlled providers

**BLOCKED** for live Google Drive and R2 on this revision. The acceptance plan requires a disposable test grant and namespace for each provider. The attached desktop OAuth client JSON remains unused. Desktop client configuration alone gives no access to a Drive account. The prior cloud campaign used a different revision and remains historical evidence.

## 15. Reliability and security

SQLite integrity and foreign-key checks passed at completed scale checkpoints. The Rust advisory scan found three known `serde_json` vulnerabilities before the update and zero entries in its vulnerability list after. The Linux-only `glib` warning has no dependency path for the Windows release target. Maintenance and yanked-package notices remain separate from the vulnerability count. The pnpm lockfile audit returned zero known advisories. The repository uses `pnpm-lock.yaml`; npm's lockfile audit could not run against it.

## 16. Installed Windows verification

**BLOCKED for completed fresh install, upgrade and native Intel/AMD acceptance.** The Windows ARM VM reported an unexpected reboot during isolated predecessor installer setup. No fresh or upgrade pass was recorded from that install attempt.

**PASS for the extracted candidate payload.** Playwright ran the checksum-matched x64 executable in the Windows WebView2 session with an isolated data directory, Downloads folder, WebView profile and memory credential backend. The published predecessor created a Schema v15 fixture. The candidate reopened the fixture in Schema v15 and verified 18,590 paise due with exact accounting-record parity. Clean candidate setup and mandatory PIN rotation passed on a separate empty profile. Six candidate UI checks and two setup checks passed, including Entry, Sales Trends, shortcuts, themes, backup, native file-drop clipboard and 100 alternating navigations. The application process sampled 89.96–90.01 MB working set with 538 handles throughout. WebView2 child memory and long-running leak behavior were not measured by this sample.

The Windows-generated Sales Register PDF and workbook each included the expected sale. The workbook verified two units at 3,025 paise, 6,050 paise per row and 6,050 paise total. The test invoked the native file-open and Explorer commands. The external viewers were outside the visual assertions. Windows ARM emulation remains distinct from native Intel/AMD acceptance.

The broader extracted-payload run passed 20 of 24 scenarios initially. All four remaining scenarios passed in focused follow-ups on the same synthetic dataset after correcting obsolete menu and receipt selectors or fixtures. The supplier phase passed 3/3 with recorded balance, payable and settlement assertions. Windows receipts cover customer records, sales, receipts, duplicate review and cancellation, expenses, GST and non-GST invoices, dashboard totals, manual backup and restore, acknowledged-write interruption and exact dated cleanup. The 35 passing scenario executions include repeated setup. The source coverage inventory remains incomplete for individual controls and command branches.

## 17. Workspace preservation

Read-only Windows fingerprints matched for the normal SQLite database, its WAL and the user's desktop shortcut before and after the reboot. The transient SQLite shared-memory sidecar differed. PID 7732 was gone after the VM restarted unexpectedly. The normal application was left closed and its credentials and backup settings were untouched. The disposable Windows files, scheduled tasks and test accounts were removed after the runs.

## 18. Timing and resources

Scale workloads are serialized. Host resource and runtime measurements refer to synthetic test processes only. The installed Windows campaign and its extracted-payload retest are classified separately.

## 19. Candidate and publication

Candidate source and QA code commit `6dbcc11`. The published tag and controlled-pilot assets are release-gated. Windows x64 MSVC NSIS candidate: 6,495,331 bytes, SHA-256 `7f495f2ae5e044fe351baba23cbe38d58c8b758460e11e529833c250f0745819`. Extracted PE32+ AMD64 payload SHA-256 `28940978119b5ad2ab6d1b04fce485e7c3cbade31d3439e478539bae9f306998`. NSIS archive integrity passed. The cross-build is unsigned.

## 20. Open release gates

Required open gates include whole-application Windows control coverage, the failed NSIS lifecycle attempt, native Intel/AMD installation and upgrade, live isolated Google Drive and R2, and the measured performance misses described below. Statutory automatic removal requires reliable legal-release evidence. Reported simulated failures and existing historical passes do not close those gates.

Local machine-readable evidence is under `Documents/Codex/2026-12-02/in/work/hisab-schema15-release-qa`.


### Final workload results

Campaign A completed with 3,287,291 postings in 6,291.9 seconds reported by the test. The command wrapper measured 8,427.36 seconds of wall time, which includes host scheduling or suspension effects and test-launch overhead. The figures describe different timing boundaries. The wrapper's reported peak RSS was 4,395,597,824 bytes. This capture includes the cargo wrapper and differs from the sampled test-process RSS. It is a measured high-water value, with no claim that it represents normal app usage.

The final snapshot shrank from 3,849.0 to 3,181.5 MiB after optimization. Its encrypted archive measured about 969.1 MiB, approaching the 1 GiB ceiling even though the final fixture contained no retained receipts. The archive was decrypted and restored into a separate empty workspace and passed the same financial oracle. Dedicated payroll, statutory archive, invoice and realistic unique-attachment histories were absent from this scale fixture. Their focused regression evidence is recorded independently. Daily backup checks at 7,305 separate dates were not executed. This run used production business services in 15-day database transactions and a compact independent oracle.

Campaign B completed 3,000,000 active transactions, 2,000,000 item rows, 3,000,000 journal entries, 6,000,000 journal lines, 1,250 parties and 70,000 recent Entry rows. These are SQL-seeded benchmark fixtures. The tier assertions checked physical counts and the independent aggregate balance. It completed in 1,354.55 seconds with 942,211,072 bytes process peak RSS. The final local database snapshot was 3,586,535,424 bytes. Creating the backup took 177.6 seconds, and compression and encryption took 59.6 seconds. Compressed plaintext was 818,232,186 bytes and ciphertext was 818,232,821 bytes. The archive fit the enforced ceiling. This scale backup was packaged and checked for output size. It did not receive an independent scale restore test. Startup at the final tier reopened the dataset in 6.4 ms with a warm OS cache. The benchmark did not flush the filesystem cache or measure a physical cold Windows launch.

The 20-year process was launched before the later legal-retention, fractional pre-restore timestamp and dependency patches. It retains its original executable evidence. The accounting service changes it exercised match the release candidate, and the final locked standard suite plus targeted retention tests cover the later patches. The 3M workload and isolated Windows payload tested the final source candidate.

### Complete table allocation matrix

Each cell shows physical row count / allocated KiB. Index allocations are recorded separately from table allocations.

| Table | Y1 | Y5 | Y10 | Y15 | Y20 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `accounts` | 25 / 4.0 | 25 / 4.0 | 25 / 4.0 | 25 / 4.0 | 25 / 4.0 |
| `app_metadata` | 9 / 4.0 | 10 / 4.0 | 10 / 4.0 | 10 / 4.0 | 10 / 4.0 |
| `attachment_upload_fingerprints` | 1 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `attachments` | 1 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `audit_log` | 1 / 4.0 | 2 / 4.0 | 2 / 4.0 | 2 / 4.0 | 7 / 12.0 |
| `auth_account` | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 |
| `auth_sessions` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `business_profile` | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 |
| `closed_financial_periods` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `cloud_backup_records` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `cloud_backup_settings` | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 |
| `cloud_provider_state` | 2 / 4.0 | 2 / 4.0 | 2 / 4.0 | 2 / 4.0 | 2 / 4.0 |
| `customers` | 1,250 / 244.0 | 1,249 / 272.0 | 1,249 / 272.0 | 1,249 / 272.0 | 1,249 / 272.0 |
| `data_cleanup_audit` | 0 / 4.0 | 7 / 4.0 | 13 / 4.0 | 19 / 12.0 | 19 / 12.0 |
| `data_cleanup_previews` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `entry_activity_log` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `expense_categories` | 9 / 4.0 | 9 / 4.0 | 9 / 4.0 | 9 / 4.0 | 9 / 4.0 |
| `expenses` | 183 / 48.0 | 640 / 208.0 | 1,096 / 412.0 | 1,552 / 616.0 | 2,465 / 816.0 |
| `historical_expense_daily_summaries` | 0 / 4.0 | 274 / 44.0 | 731 / 112.0 | 1,188 / 176.0 | 1,188 / 176.0 |
| `historical_party_daily_summaries` | 0 / 4.0 | 494,123 / 90,072.0 | 1,315,169 / 239,732.0 | 2,136,659 / 389,820.0 | 2,136,659 / 389,820.0 |
| `historical_payment_fingerprints` | 0 / 4.0 | 145,145 / 27,720.0 | 386,097 / 73,732.0 | 627,259 / 119,784.0 | 627,259 / 119,784.0 |
| `historical_payroll_daily_summaries` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `historical_tx_daily_summaries` | 0 / 4.0 | 3,966 / 680.0 | 9,390 / 1,600.0 | 14,869 / 2,540.0 | 14,869 / 2,540.0 |
| `invoice_items` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `invoices` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `journal_entries` | 165,013 / 36,604.0 | 333,324 / 74,620.0 | 341,640 / 76,560.0 | 349,417 / 78,444.0 | 1,172,050 / 261,556.0 |
| `journal_lines` | 368,090 / 43,796.0 | 747,121 / 89,116.0 | 771,070 / 92,064.0 | 793,828 / 94,404.0 | 2,628,998 / 314,144.0 |
| `keyboard_shortcuts` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_advance_entries` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_attendance` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_monthly_summaries` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_payments` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_staff` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `labour_wage_history` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `maintenance_job_state` | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 | 1 / 4.0 |
| `maintenance_scheduler_state` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `pending_file_deletions` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `product_catalog` | 3 / 4.0 | 3 / 4.0 | 3 / 4.0 | 3 / 4.0 | 3 / 4.0 |
| `sales_daily_summaries` | 366 / 28.0 | 1,827 / 124.0 | 3,653 / 244.0 | 5,479 / 364.0 | 7,305 / 484.0 |
| `schema_migrations` | 15 / 4.0 | 15 / 4.0 | 15 / 4.0 | 15 / 4.0 | 15 / 4.0 |
| `statutory_archived_transaction_items` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `statutory_archived_transactions` | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 | 0 / 4.0 |
| `transaction_items` | 108,337 / 12,076.0 | 215,347 / 24,116.0 | 215,517 / 24,112.0 | 215,221 / 24,080.0 | 755,722 / 84,500.0 |
| `transactions` | 164,828 / 41,084.0 | 328,620 / 82,484.0 | 328,881 / 82,480.0 | 328,435 / 82,600.0 | 1,150,145 / 288,208.0 |


Historical party daily summaries grew to 2,136,659 rows at year twenty and remained there after year fifteen because later postings had not yet been cleaned. Historical payment fingerprints reached 627,259 rows. Those measurements show substantial retained summary growth. The test clock advanced transaction dates while housekeeping used wall time. Consequently it does not prove simulated future fingerprint expiration or a constant long-term storage bound. Daily business totals remained intact, and deleting the marker party removed its identifying party summary. Statutory automatic purge remains disabled pending reliable release eligibility.

### Backend latency at each active tier

Every measurement has 11 samples. Each cell gives P50 / P95 / maximum milliseconds. P95 equals the maximum for this small sample count.

| Operation | 10K | 50K | 100K | 1M | 3M |
| --- | ---: | ---: | ---: | ---: | ---: |
| customer-ledger | 0.137 / 0.209 / 0.209 | 0.218 / 0.489 / 0.489 | 0.238 / 0.578 / 0.578 | 0.279 / 0.796 / 0.796 | 0.346 / 3.064 / 3.064 |
| daily | 0.017 / 0.062 / 0.062 | 0.023 / 0.079 / 0.079 | 0.016 / 0.067 / 0.067 | 0.015 / 0.067 / 0.067 | 0.016 / 0.074 / 0.074 |
| dashboard-fy | 0.717 / 0.821 / 0.821 | 2.264 / 2.723 / 2.723 | 4.313 / 5.533 / 5.533 | 51.941 / 63.307 / 63.307 | 174.782 / 197.675 / 197.675 |
| dashboard30d | 0.404 / 0.750 / 0.750 | 0.583 / 1.081 / 1.081 | 0.819 / 1.403 / 1.403 | 5.930 / 9.393 / 9.393 | 18.311 / 29.602 / 29.602 |
| day | 7.518 / 9.703 / 9.703 | 50.539 / 70.473 / 70.473 | 69.719 / 80.292 / 80.292 | 62.869 / 83.769 / 83.769 | 62.758 / 149.528 / 149.528 |
| health | 2.586 / 4.175 / 4.175 | 4.192 / 5.169 / 5.169 | 2.387 / 4.425 / 4.425 | 2.574 / 10.639 / 10.639 | 2.933 / 245.947 / 245.947 |
| monthly | 0.174 / 0.230 / 0.230 | 0.288 / 0.374 / 0.374 | 0.164 / 0.206 / 0.206 | 0.165 / 0.216 / 0.216 | 0.165 / 0.224 / 0.224 |
| payments-page | 9.198 / 10.365 / 10.365 | 52.136 / 60.722 / 60.722 | 121.076 / 142.268 / 142.268 | 2012.936 / 2060.924 / 2060.924 | 6807.079 / 6868.788 / 6868.788 |
| sales-deep-keyset | 1.479 / 1.545 / 1.545 | 6.738 / 7.143 / 7.143 | 11.561 / 11.731 / 11.731 | 129.569 / 155.842 / 155.842 | 477.645 / 483.019 / 483.019 |
| sales-deep-offset | 2.604 / 2.642 / 2.642 | 14.302 / 14.836 / 14.836 | 27.753 / 32.309 / 32.309 | 442.999 / 461.296 / 461.296 | 1498.600 / 1518.913 / 1518.913 |
| sales-page | 1.495 / 1.900 / 1.900 | 6.097 / 7.783 / 7.783 | 12.809 / 17.149 / 17.149 | 107.294 / 156.242 / 156.242 | 434.651 / 480.054 / 480.054 |
| sales-search | 11.209 / 11.806 / 11.806 | 64.753 / 665.349 / 665.349 | 145.322 / 149.710 / 149.710 | 1908.370 / 1949.996 / 1949.996 | 6545.251 / 6880.170 / 6880.170 |
| week | 16.001 / 16.484 / 16.484 | 96.058 / 161.658 / 161.658 | 143.764 / 149.568 / 149.568 | 134.812 / 138.206 / 138.206 | 139.332 / 148.121 / 148.121 |
| weekly | 0.029 / 0.044 / 0.044 | 0.041 / 0.133 / 0.133 | 0.025 / 0.038 / 0.038 | 0.023 / 0.040 / 0.040 | 0.023 / 0.063 / 0.063 |
| yearly | 1.655 / 1.921 / 1.921 | 2.426 / 2.840 / 2.840 | 1.519 / 1.682 / 1.682 | 1.540 / 1.745 / 1.745 | 1.575 / 1.779 / 1.779 |


At 3M active records, customer ledger pagination, the Sales first page, Sales Trends and Entry met their stated P95 budgets. Payments, filtered Sales search, the 30-day Dashboard and System Health missed them. Deep offset paging took 1.52 seconds at P95, compared with 0.48 seconds using the keyset path. The captured Sales query plan uses `idx_tx_active_cat_sort`. Source inspection shows Payments calculates full-range COUNT/SUM totals before fetching each page and filtered Sales combines text predicates with aggregate work. These paths need targeted query profiling and product-level decisions about totals before another optimization. No speculative indexes or reduced correctness assertions were introduced to force a target pass. Full integrity validation took about 139 seconds at the largest tier.

### Export measurements

| Rows | Format | Generation seconds | File bytes | Process peak RSS bytes | Parsed PDF pages |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | pdf | 0.014 | 604,316 | 21,118,976 | 87 |
| 1,000 | xlsx | 0.016 | 30,755 | 21,446,656 | N/A |
| 10,000 | pdf | 0.162 | 6,029,622 | 71,204,864 | 862 |
| 10,000 | xlsx | 0.097 | 236,028 | 69,140,480 | N/A |
| 50,000 | pdf | 0.688 | 30,141,818 | 271,515,648 | 4301 |
| 50,000 | xlsx | 0.527 | 1,092,135 | 241,287,168 | N/A |


Every PDF product occurrence and every Excel detail row matched the generated dataset. Excel quantities, unit prices, row values and final totals matched independently. The 50K workbook total was 2,500,000,000 paise. First, middle and last pages at each size passed extraction bounds checks. The first and last pages of the 1K and 50K PDFs were visually inspected. Actual Windows view and clipboard checks used the smaller isolated UI fixture.

### Evidence and release disposition

The source inventory maps 17 command workflows to attributable UI results. It leaves other command branches and the 356 individual conditional control sites unverified at that granularity. This is a coverage gap despite 35 passing UI scenario executions. Dedicated Payroll UI and attendance campaigns remain excluded.

The final standard locked Rust run passed 123 tests with 14 opt-in ignores. The explicit scale tests and physical ENOSPC test ran separately. TypeScript and 46 frontend tests passed. RustSec reports zero entries in the known-vulnerability list after the serde_json update, while maintenance, yanked-package and Linux-target notices remain documented.

The candidate remains local because mandatory acceptance gates failed or remain blocked. GitHub's existing controlled-pilot `v1.0.0` release is preserved. Source and report may be synchronized to main without representing the candidate as a validated commercial release.

The final measured host free space recovered after both large temporary datasets were released. Persistent logs, JSON matrices, smaller synthetic exports and verified candidate artifacts remain under the existing evidence directory. The Windows staging directory and test tasks were removed. Normal database and WAL hashes matched the initial fingerprints after all isolated Windows tests.

### Storage and startup by active tier

| Active rows | Database MiB | Index bytes | WAL bytes | Reopen ms | Sampled RSS MiB |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10,000 | 13.7 | 8,589,312 | 12,392 | 3.1 | 33.5 |
| 50,000 | 64.0 | 40,562,688 | 12,392 | 3.3 | 97.9 |
| 100,000 | 123.5 | 78,614,528 | 12,392 | 3.5 | 100.6 |
| 1,000,000 | 1147.8 | 736,092,160 | 12,392 | 3.6 | 148.2 |
| 3,000,000 | 3420.4 | 2,190,266,368 | 12,392 | 6.4 | 175.3 |


The three-million-row index allocation is about 2.19 GB within a 3.59 GB database file. Added indexing requires measured write and storage trade-offs. The test source sets synchronous writes OFF during direct benchmark fixture seeding and restores FULL plus WAL checkpoints afterward. It provides no application posting-durability claim for the fixture setup step. Real business posting and failure-safety evidence comes from the production-service and interruption tests.

Fourteen ignored opt-in cases in the standard run comprised four adaptive/history workloads, four live-provider cases, the 20-year workload, the two scale/export workloads, physical ENOSPC, the over-1-GiB archive test and the old million-record workload. This campaign explicitly ran the 20-year, scale, export and physical ENOSPC workloads. Other expensive historical workloads were reused as specified. Live-provider cases remain blocked. A comprehensive SQL/IPC event trace, malicious archive coverage beyond the focused suites, cross-platform power loss and every 356-control conditional state were not verified.

### Protected Windows fingerprints

| File | SHA-256 before and after |
| --- | --- |
| hisab.db | `3a33d4209bffea12da9722838b36c61c7ca5f40ca641ae14435dcb4d7ff92816` |
| hisab.db-wal | `fe7276bbcb42886887217df6d0e291728687b64a0ecf77c73c72d9292061bf74` |

The SQLite shared-memory sidecar changed across the VM reboot. Normal data files and modification timestamps matched. The original app session ended during the unexpected VM reboot. That interruption is recorded as an environment failure. No proof establishes the installer as its root cause.

**Final disposition.** All locally executed passing workloads are recorded with their limits. The commercial verdict remains **NO-GO**. Source synchronization does not authorize final-release promotion while the installer lifecycle, complete Windows coverage, live provider tests and performance gates remain open. The prior release is available at [controlled-pilot v1.0.0](https://github.com/Manthan-13521/HisabX/releases/tag/v1.0.0).

## 22. Targeted Payments/search and installed Windows follow-up

**Scope and source.** Continues from committed campaign `77fb31ab8370749498faf2cf503b6c608e5d28db`. Only production changes are read-query planning in `services/ledger.rs`. Payments now selects the existing Schema v15 covering index for its active global register; party-specific queries retain their own planner choice. Search builds uncorrelated party/item match sets rather than joining customers and probing transaction items for every outer row. Existing substring, wildcard, case, reverse-record, pagination and integer-paise summary semantics remain in force. No schema, index, accounting, backup, retention or UI changes were made. No persistent search cache or additional database allocation was introduced. The prior statutory automatic-purge restriction is preserved.

### Targeted regression and performance evidence

- **PASS: 22 distinct targeted Rust tests.** The register legacy-result oracle, transactions/reconciliation, accounting audit, v15 acceptance, release accounting and export/parity suites passed. The strengthened oracle covers two parties, receipts/disbursements, inline payments in both directions, reversed rows, duplicate item names, nine search inputs including wildcards and mixed case, and cursor/offset parity. Its final focused rerun passed. The query-only fixtures use direct synthetic SQL setup; production posting correctness remains covered by the accounting suites.
- The prior **123 standard Rust tests, 46 frontend tests and TypeScript** results remain historical evidence. The standard suite and frontend tests were not unnecessarily rerun for this backend query-only change. The installer build's TypeScript/build step passed.
- A separate export compilation initially crashed after a temporary host LLVM library-path override. Removing that override resolved the toolchain problem; all six export tests then passed. The failed attempt is retained in its log and is not classified as a test pass.
- The matched 300,000-row diagnostic changed Payments P95 from **607.249 ms to 23.707 ms** and Sales search from **443.188 ms to 298.288 ms** (five samples; P95 is the maximum). The initial baseline produced valid timing observations but then failed an incomplete test oracle: the expected search count omitted note matches. The oracle was corrected to include both notes and products and subsequently passed. Do not treat that initial run as a complete passing test.
- An experimental UNION search was slower (**352.945 ms P95**) and was not used in production. Detailed investigation logs remain supporting evidence.

The targeted **3,000,000-row query-only follow-up completed**, with correct independently expected payment/search counts and integer-paise totals. Performance gates did **not** pass:

| Query | P50 ms | P95 / maximum ms | Existing P95 target | Result |
| --- | ---: | ---: | ---: | --- |
| Payments | 246.302 | 897.187 | < 500 ms | **FAIL** |
| Sales substring search | 4770.045 | 14611.217 | < 300 ms | **FAIL** |

Five samples were taken per query. The same fixture's diagnostic UNION alternative was slower at median 7855.843 ms and P95 12440.111 ms, so it was not adopted. The follow-up fixture uses one party rather than the historical multi-party distribution; cache state and sample variability were not controlled. No like-for-like 3M speedup or native Windows latency is claimed. Global summaries and arbitrary substring matches still scan substantial active data; the small rewrite does not meet the largest-data release target. Introducing cached financial totals or a new text index without a separately verified design was deliberately avoided. The profile passed correctness assertions, **not latency acceptance**. It ran in 1,358.45 seconds including synthetic setup, with 132,841,472-byte peak process RSS. The temporary large database was automatically released. The already completed 20-year and full multi-tier campaigns were not repeated.

### Installed Windows application and recovery

**PASS in Windows 11 ARM running the x64 payload under emulation.** Eleven scenario executions passed, including one predecessor setup and ten candidate scenarios. Silent NSIS setup was actually executed; these are installed-executable results, distinct from the earlier extracted-payload tests.

| Gate | Actual follow-up result |
| --- | --- |
| Published predecessor installation | Installer exited 0; isolated setup and opening/sale fixture passed. |
| Candidate upgrade | Installer exited 0; installed payload hash matched. Schema v15, 18,590 paise due and exact customer/transaction/journal/expense/payroll/receipt/invoice snapshot parity passed. |
| Candidate fresh install | Installer exited 0; empty Schema v15 profile and required PIN replacement passed. |
| Payments and search | UI posted a 2,555-paise receipt; independently verified 16,035-paise party due, exactly one new transaction and balanced journals. Reference, notes, party-name, missing-term and product-name searches, receipt summaries and no unintended read-query writes passed. |
| Managed local backup and recovery | Actual UI backup, later synthetic write, wrong-PIN rejection with exact unchanged business snapshot, correct restore, reauthentication and exact earlier financial snapshot passed. |
| Uninstall and reinstall | Silent uninstall and reinstall preserved hashes of the isolated database, attachments and backups. Reinstalled app reopened those records and showed the correct Payments summary. Final uninstall again preserved the dataset. |
| Entry, Trends, shortcuts, themes, System Health and Downloads | Scoped controls, PDF/Excel generation, native CF_HDROP clipboard, file-open/Explorer invocation and 100 navigation parity checks passed. The ten app-only samples ranged from 79,749,120 to 79,900,672 working-set bytes with 536 handles throughout. External viewer rendering, WebView2 child memory and long-duration leak freedom are not established by this sample. |
| Existing real installation and data | Before/after normal database and WAL hashes, sizes and modification times matched. Desktop shortcut hash and normal app PID/path matched. VM boot time remained unchanged during this follow-up. |

Installers ran under the isolated SYSTEM profile with explicit disposable `C:\Temp\hisab_qa_query_20261212` destinations. A stale SYSTEM-only registration pointing to an absent old QA directory initially blocked setup. It was exported, temporarily removed for the isolated run and restored afterward. The normal user's installation registration was never changed. The test task script execution policy was scoped to those helper processes; no system execution-policy setting changed. Follow-up scheduled tasks were removed and all QA app processes were closed. Disposable fixtures and supporting evidence remain available for reproduction.

### Candidate integrity and publication gate

- Candidate: `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Hisab_1.0.0_x64-setup.exe`; preserved evidence copy: `work/hisab-schema15-release-qa/query-setup.exe` under the existing campaign workspace.
- Installer size: **6,496,388 bytes (6.20 MiB)**. SHA-256: `001f812416e91d92f364a2763eff6fc7bc571b0808f1b09b96d13225bf7a39b2`.
- Installed/extracted payload SHA-256: `d5cd43b96d029729044167ded40c88ebd0155eb10dbfe0080656100a389dcc7a`.
- PE machine **AMD64 / 0x8664**; PE file/product version **1.0.0.0**; NSIS archive integrity passed. The PE Authenticode security directory is empty: this remains an unsigned candidate.
- Verified production ledger source SHA-256: `b4a2adedcb46612a2d3cd5a8b9f8553804b51d120157e448d171a895736f85d9`. Later edits in this follow-up were test/report-only and do not change that payload.

### Remaining release gates

| Gate | Status and boundary |
| --- | --- |
| Native Intel/AMD Windows latest-installer acceptance | **BLOCKED:** only the ARM VM is available in this workspace. Historical native tests on older revisions do not certify this payload. |
| Live isolated Google Drive and R2 upload/rotation/recovery | **BLOCKED:** no dedicated provider grant, folder/bucket namespace or corresponding QA credentials are configured. Host provider environment checks returned absent; the fresh Windows test profiles deliberately use memory credentials. Production credentials and the attached desktop client JSON were not reused. No live provider pass is claimed. |
| Every command branch and conditional control state | **UNVERIFIED beyond recorded scope:** the prior 127-command/356-control inventory is not complete acceptance coverage. This follow-up closes the specified installed query/recovery/lifecycle paths, not every unrelated control or previously excluded Payroll/attendance campaign. |
| Latest Payments/search performance | **FAIL:** 897.187 ms and 14,611.217 ms P95 respectively in the focused 3M fixture; see measurement limits above. |
| Prior Dashboard30d/System Health performance misses | **UNRESOLVED historical measurements:** outside these two query changes; no fresh pass is claimed. |
| Signing | **BLOCKED:** candidate remains unsigned; no signing certificate supplied. |
| Statutory deletion eligibility | **NOT ENABLED:** records remain protected until reliable eligibility is established. |

Evidence is stored in the existing `work/hisab-schema15-release-qa` directory: `query-targeted-regression.log`, `query-parity-final.log`, `query-export-regression-retry.log`, `query-profile-before.log`, `query-profile-after-unique.log`, `query-profile-3m.log`, `query-release-integrity.json`, `query-ui-evidence.zip`, the extracted eleven JSON evidence files, the staged helper scripts and `query-windows-before.json` / `query-windows-after.json`. The earlier overlapping `query-profile-after.log` was not used as final evidence.

**Decision: NO-GO for commercial release.** Preserve the current controlled-pilot `v1.0.0` assets. Commit/push the verified source and this evidence update; do not replace release assets or imply that blocked/unverified gates passed.
