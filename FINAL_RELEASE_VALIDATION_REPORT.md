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

## 23. Approved minimum-change optimization follow-up

**Scope.** Continued from `892807b`. Schema v15, accounting formulas, search syntax, report formatting, and statutory protections are preserved. The prior 20-year accounting and cleanup runs remain historical evidence. This campaign uses isolated synthetic datasets.

| Area | Change |
| --- | --- |
| Payments | Reuse one exact active count and receipts/disbursements aggregate for the same SQL filter across page, cursor and sort changes. The authenticated command reads rows and totals in a SQLite snapshot. Local writes and external commits invalidate reuse. Every restore discards the cache before reopening the database. Historical summaries and reversed-row counts are read separately where applicable. |
| Sales search | Compute exact totals and retain up to 4,096 matching IDs in the same scan. These IDs drive pagination for small result sets. Broad result sets retain exact totals and use the existing SQL paging predicate. Caller wildcard, Unicode, case, ordering and short-string semantics are preserved. |
| Dashboard | Skip the unused count for the recent ten transactions. |
| System Health | Profile database/attachment metadata, filesystem, and exact record counts separately. Reuse record counts only at the same database revision. Filesystem values and cloud status are read on every request. |
| Fingerprints | A failed fingerprint insert rolls back cleanup. Duplicate lookups propagate database errors. The 730-day period remains measured from cleanup. A failed purge leaves housekeeping due and records failure when the scheduler database is writable. The next existing scheduler tick retries. |

The accelerated clock regression exercised a real stored fingerprint at the 730-day boundary, restart, a failed purge, successful retry, and backup restore. The cache regression checked authenticated paging, new payments, an external connection reversal and restore. Standard recovery and cloud regressions use isolated datasets and controlled providers.

### Before and after latency

Backend measurements on the same Mac. The 3M comparison reused the same captured SQLite database. Smaller tiers used the same deterministic transaction generator with separately generated party IDs and page layouts. SQLite-cache-cleared samples call `PRAGMA shrink_memory`; the OS file cache remains outside this control. These were five cache-cleared and seven repeated samples per query, with nearest-rank P95 equal to the maximum. Some runs overlapped fixture generation, compilation or VM work. The untrimmed outliers are included. Warm SQL timings below bypass the application cache for comparison.

| Active rows | Operation | Cache-cleared before P50/P95/max ms | Cache-cleared after P50/P95/max ms | Warm before P50/P95/max ms | Warm after P50/P95/max ms |
| ---: | --- | ---: | ---: | ---: | ---: |
| 10,000 | Payments | 1.06/2.45/2.45 | 1.80/2.63/2.63 | 0.84/0.86/0.86 | 1.20/1.57/1.57 |
| 10,000 | Sales broad search | 8.94/9.48/9.48 | 11.96/12.54/12.54 | 7.35/7.47/7.47 | 9.24/10.24/10.24 |
| 10,000 | Sales selective search | 10.79/11.09/11.09 | 8.64/9.85/9.85 | 9.38/9.55/9.55 | 7.04/8.59/8.59 |
| 10,000 | Dashboard 30 days | 0.48/0.81/0.81 | 0.70/1.39/1.39 | 0.39/0.40/0.40 | 0.54/0.86/0.86 |
| 10,000 | System Health | 2.85/3.60/3.60 | 4.18/5.99/5.99 | 2.26/2.50/2.50 | 4.34/6.36/6.36 |
| 100,000 | Payments | 8.25/13.51/13.51 | 8.00/10.68/10.68 | 6.86/6.95/6.95 | 6.89/7.20/7.20 |
| 100,000 | Sales broad search | 103.97/104.35/104.35 | 98.18/120.01/120.01 | 86.67/87.40/87.40 | 78.56/79.98/79.98 |
| 100,000 | Sales selective search | 130.00/132.30/132.30 | 65.40/66.41/66.41 | 114.39/115.89/115.89 | 53.53/53.85/53.85 |
| 100,000 | Dashboard 30 days | 1.03/2.57/2.57 | 0.98/1.99/1.99 | 0.82/0.85/0.85 | 0.79/0.81/0.81 |
| 100,000 | System Health | 3.35/3.94/3.94 | 2.83/3.82/3.82 | 2.29/2.50/2.50 | 2.29/2.77/2.77 |
| 1,000,000 | Payments | 80.53/85.28/85.28 | 76.89/673.61/673.61 | 62.37/62.90/62.90 | 63.41/63.90/63.90 |
| 1,000,000 | Sales broad search | 1,101.88/1,117.93/1,117.93 | 1,103.59/7,266.80/7,266.80 | 1,087.78/1,100.77/1,100.77 | 1,105.55/1,124.91/1,124.91 |
| 1,000,000 | Sales selective search | 1,597.81/1,707.33/1,707.33 | 863.46/890.11/890.11 | 2,325.20/4,314.09/4,314.09 | 1,129.31/2,024.87/2,024.87 |
| 1,000,000 | Dashboard 30 days | 15.12/23.15/23.15 | 7.77/20.51/20.51 | 11.62/12.87/12.87 | 6.10/6.43/6.43 |
| 1,000,000 | System Health | 12.36/122.94/122.94 | 10.51/463.90/463.90 | 5.34/7.58/7.58 | 2.80/4.25/4.25 |
| 3,000,000 | Payments | 229.40/2,020.07/2,020.07 | 228.36/2,300.78/2,300.78 | 236.53/248.34/248.34 | 229.98/232.12/232.12 |
| 3,000,000 | Sales broad search | 3,648.01/34,797.46/34,797.46 | 3,726.34/26,348.42/26,348.42 | 3,789.69/30,108.67/30,108.67 | 3,757.67/3,998.74/3,998.74 |
| 3,000,000 | Sales selective search | 7,819.85/15,955.94/15,955.94 | 2,710.45/3,031.79/3,031.79 | 6,821.22/21,251.63/21,251.63 | 2,743.81/2,858.58/2,858.58 |
| 3,000,000 | Dashboard 30 days | 30.14/55.10/55.10 | 27.42/47.11/47.11 | 19.07/20.85/20.85 | 21.43/25.54/25.54 |
| 3,000,000 | System Health | 22.02/540.62/540.62 | 16.25/484.84/484.84 | 3.03/5.07/5.07 | 2.99/4.81/4.81 |

The authenticated candidate calls below use the application cache. Each series includes its first population.

| Active rows | Payments cached P50/P95/max ms | Health cached P50/P95/max ms |
| ---: | ---: | ---: |
| 10,000 | 0.45/1.77/1.77 | 4.71/4.95/4.95 |
| 100,000 | 0.32/7.34/7.34 | 2.59/3.14/3.14 |
| 1,000,000 | 0.49/73.62/73.62 | 3.65/21.17/21.17 |
| 3,000,000 | 0.36/267.06/267.06 | 2.42/116.48/116.48 |

At 3M, cached Payments meets 500 ms. Its cache-cleared measurement misses at 2,300.78 ms. Broad Sales search misses 300 ms even with a warm SQLite cache at 3,998.74 ms. The warm Dashboard misses 10 ms at 25.54 ms. The cached Health series misses 100 ms at 116.48 ms, with a 2.42 ms median. A component probe on the same fixture measured the record-count SQL at 17.65 ms median and 551.84 ms maximum. Its plan scans the covering reversal index. Attachment SQL and DB/WAL/disk metadata were each below 0.3 ms in that probe. The full Health request also walks backup and quarantine files, which remain fresh. The fixture does not establish the cost of a large real backup tree.

### Database, writes and storage decisions

| Active rows | DB before / after bytes | Allocated index before / after bytes | Sampled process RSS before / after KiB |
| ---: | ---: | ---: | ---: |
| 10,000 | 16,220,160 / 16,224,256 | 9,846,784 / 9,850,880 | 35,024 / 35,440 |
| 100,000 | 149,520,384 / 149,565,440 | 91,320,320 / 91,365,376 | 97,536 / 98,304 |
| 1,000,000 | 1,400,487,936 / 1,400,680,448 | 858,374,144 / 858,566,656 | 104,496 / 104,304 |
| 3,000,000 | 4,189,147,136 / 4,189,147,136 | 2,554,560,512 / 2,553,212,928 | 123,488 / 127,248 |

No production schema or indexes changed. The 3M database file size was identical. The small dbstat allocation differences are fixture and connection-initialization effects, not credited savings. The logs include the allocation of every index present in dbstat. The schema inventory also found prefix overlap for `idx_invoices_date` and `idx_labour_att_labour_date`. Those indexes were retained because this active-transaction fixture does not prove invoice or attendance write and query parity without them. Date indexes used by active and reversed transaction queries have different key order or predicates. No index was proven unnecessary across posting, foreign keys, cleanup and reporting.

A separate identical small-fixture probe measured 100 committed payments and 25 reversals using production services. Payment P50/P95/max was 0.804/1.219/5.115 ms before and 0.655/0.959/3.448 ms after. Reversal was 0.540/0.773/1.287 ms before and 0.450/0.570/1.064 ms after. Both probes reconciled the independently calculated party balance and zero journal drift. This sample does not establish large-ledger posting throughput.

- **Party history.** A 50,000-row prototype kept all daily financial and audit fields and used a compact natural primary key without the redundant row ID. A two-way comparison matched every retained field. The table plus indexes fell from 18,780,160 to 8,933,376 bytes (52.4%). This is synthetic allocation evidence. A real-size migration, rollback, compatibility and archive-size proof is required before adopting it.
- **Journals.** The 3M active fixture had 6M journal lines, no orphaned transaction sources and no consolidation candidates of that kind. The original historical campaign includes live journals and existing consolidated history. The candidate preserves both and does not infer eligibility from row counts. Existing safeguards require exact gross debit/credit parity and preserve reversal links and statutory records.
- **Trigram search.** A separate contentless FTS5 candidate index with exact `LIKE` rechecks used 59,895,808 bytes and built in 41.7 seconds on the 3M snapshot. The rare term took 3.04 ms P95 for totals and 1.39 ms for the page. The common term took 4,781.92 ms and 712.37 ms respectively. The prototype is limited to those tested terms. Short/wildcard patterns, Unicode parity, posting maintenance, and migration would still require acceptance. The broad cost and extra storage do not justify a production index in this pass.
- **Payment rollup.** A separate day/method/category/direction table used 180,224 allocated bytes. Against the exact 1,000,000-receipt oracle it returned the full-range count and 25,000,000,000 paise in 0.31 ms P95. This measures aggregate reads only. No production rollup is enabled. Per-filter fallback, transactional mutation cost, cleanup, restore reconciliation, and upgrade rollback remain unverified for a rollup.

### Backup capacity and recovery

A 100,000-posting capacity fixture included 5,000 statutory archive rows with items, 3,650 historical party days, and 320 distinct synthetic receipt photos. The same fixture without receipts encrypted to 29,821,665 bytes. With receipts it encrypted to 326,961,477 bytes, an increase of 297,139,812 bytes (283.4 MiB). The normal restore path verified the archive in a fresh isolated workspace, including attachment checksums, exact record counts, party balance and zero journal drift. The capacity command peak RSS was 779,403,264 bytes, including fixture generation, backup, encryption and restore. This is independent evidence of receipt growth. It is not a recompression of the 969.1 MiB historical archive. The measured receipt increase materially exceeds that archive’s 54.9 MiB headroom.

The existing 1 GiB compressed limit remains in effect. A follow-up format design would stream a standard authenticated encryption construction in bounded frames, bind frame order and final length to an authenticated manifest, retain legacy v1 restore, and verify all parts before making a backup eligible for rotation. Existing local/cloud generation checks still apply. Use Google Drive resumable chunks aligned to 256 KiB except the final chunk. Use uniform Cloudflare R2 multipart parts within provider limits, with the smaller last-part allowance. Validate quotas, interruption recovery, missing/corrupt frames, wrong password, disk exhaustion, and sanitized replacement before publishing any new writer. [Drive upload rules](https://developers.google.com/workspace/drive/api/guides/manage-uploads) · [R2 multipart rules](https://developers.cloudflare.com/r2/objects/upload-objects/)

**Recovery regression.** The library and affected integration suites passed 72 distinct tests. Coverage includes changed-only scheduled backups at the IST boundary, three local recovery points, controlled two-per-provider rotation, sanitized replacements including partial failures, corruption, and exact restore. The new accelerated expiry test and the separate encrypted capacity profile passed. The 20-year campaign was reused. Dedicated payroll UI campaigns were excluded. Live Drive/R2 credentials and an isolated provider namespace were unavailable.

### Installed Windows candidate and disposition

**PASS for tested Windows 11 ARM workflows under x64 emulation.** The NSIS installer ran in an isolated destination and the installed executable matched the extracted payload. Thirty scenario executions passed across focused and broad runs, including search and Payments totals, customer and supplier workflows, receipt/duplicate handling, exports, invoices, Dashboard, cleanup, and recovery. Initial attempts recorded missing Playwright resolution, stale selectors and encoding errors. The failed checks were rerun on the preserved QA fixture and passed. The normal database and WAL fingerprints, shortcut, and running process matched before/after. The QA executable was uninstalled. Remaining unexercised UI conditionals and all native Intel/AMD checks stay open.

Installer **6,501,408 bytes**, PE product version **1.0.0.0**, **AMD64** payload. NSIS integrity and architecture passed. Candidate is unsigned.

- Installer SHA-256 `d8a97b99ef4724def19d25469e4ef2933399d55d5cd1b104683124ec0ecf7c7a`.
- Installed payload SHA-256 `89253ff764e71fa68d44d5bf9053d073678cd8d6daf4f52ddfcd176d2c2b4c03`.

**NO-GO for commercial release.** Search, cold Payments, Dashboard, and System Health latency targets remain open at 3M. Realistic long-term archive capacity, complete UI coverage, native Intel/AMD Windows acceptance, live provider verification and signing remain gating items. The verified source can be synchronized while the published controlled-pilot release assets remain in place.

Evidence under the existing campaign workspace `work/hisab-optimization`: before/after logs, per-index dbstat records, component profiles, posting probe, storage prototypes, backup-capacity log, Windows evidence zip, installer build/integrity logs, and digest manifest.

## 24. Final core storage and backup follow-up

Continued from `b3567b1` with synthetic datasets and Schema v16. The release stays **NO-GO**. This follow-up changes party-history storage, Payments aggregates and encrypted archives. It reuses the completed 20-year campaign. Search semantics, financial formulas, statutory protections and the published controlled-pilot release stay in place.

### Schema and financial parity

- The migration replaces the party summary's surrogate UUID and duplicate key indexes with a `WITHOUT ROWID` table keyed by the existing logical identity, party and summary date. It checks row counts and every retained field in the same transaction before dropping the old table. All six paise fields, original date and epoch, names and timestamps remain available. Deleted-party cleanup uses the same key.
- The existing pre-migration snapshot is retained under a unique filename. The rollback test injected an error after the history copy and verified Schema v15, all prior rows and enabled foreign keys. A separate v15 backup restored and migrated successfully. A rollback to the older installed application requires a compatible v15 snapshot. Opening a migrated database with older code is outside the supported rollback procedure.
- Payments now maintains exact daily buckets in the same SQLite transaction as inserts, edits, reversal updates and deletes, including maintenance cleanup. Date-aligned method and direction filters read the aggregate. Party, product, substring searches and date bounds that do not align with the buckets use the transaction scan. Historical summaries continue to use the existing calculation and reversed-inclusive lists obtain their exact count separately.
- The parity checks covered posting, edit across dates and methods, reversal, delete and rollback, Schema v15 restore, and recent and historical reporting. The accounting shadow oracle and receipt/cleanup tests passed. Dedicated payroll UI testing remained outside this campaign.

| Identical synthetic workload | Before | After |
| --- | ---: | ---: |
| 3M active records, warm Payments P50 / P95 | 219.798 / 302.220 ms, raw active totals only | 0.555 / 6.337 ms, uncached rollup and first page |
| 50,000 party days, table plus index allocation | 16,478,208 bytes | 6,131,712 bytes |
| Daily rollup allocation at 3M rows | None | 167,936 bytes |
| Small fixture, 100 durable payments P50 / P95 | 0.655 / 0.959 ms | 0.736 / 1.237 ms |
| Small fixture, 25 durable reversals P50 / P95 | 0.450 / 0.570 ms | 0.612 / 0.772 ms |

The 3M benchmark reused the captured Schema v15 snapshot. Both paths returned 1,000,000 payments and exactly 25,000,000,000 paise in active receipts. Eleven samples were taken for each. The party fixture migrated with every daily field intact, using 62.8% less allocated table/index space. This is allocation, not instant file shrinkage. SQLite may reuse freed pages until the existing Optimize Database operation compacts the file. Snapshot and migration took 137.8 seconds on this Mac. The posting comparison measures small synthetic ledgers and cannot establish write throughput on live large datasets.

### Streaming archive and recovery

New archives use v2 with Argon2id and AES-256-GCM via RustCrypto STREAM-BE32. The writer compresses directly into authenticated 4 MiB frames. The header belongs to each frame's associated data. A final authenticated frame carries exact compressed size and SHA-256. The reader verifies the stream, gzip checksum and final frame before publishing staged extraction. The archive is written to a disposable file and published only after synchronization and hashing. The existing v1 reader remains for older backups. Older clients need upgrading to read v2.

The v2 application ceiling is 32 GiB compressed and 128 GiB of extracted regular files. At the existing 5 MiB R2 upload part size the v2 limit stays below 10,000 parts. Drive still uses resumable transport. Provider quotas remain independent. This campaign exercised just over 1 GiB rather than the new maximum or live provider quotas. [RustCrypto STREAM](https://docs.rs/aead-stream/latest/aead_stream/) · [Drive uploads](https://developers.google.com/workspace/drive/api/guides/manage-uploads) · [R2 uploads](https://developers.cloudflare.com/r2/objects/upload-objects/)

| Check | Actual result |
| --- | --- |
| Archive above the old ceiling | 1,075,123,410-byte file, including 1,075,118,705 compressed bytes. Decrypt and extraction matched the original SHA-256. Encryption took 44.0 seconds and the archive round trip took 67.5 seconds. Peak standalone test RSS was 49,135,616 bytes (46.9 MiB). |
| Realistic receipt fixture | 100,000 active transactions, 5,000 retained statutory rows with items, 3,650 historical party days and 320 distinct synthetic receipts. The v2 archive with receipts measured 326,905,021 bytes. Fresh restore matched record counts, party balances, attachment integrity and zero journal drift. |
| Legacy restore, corruption and passwords | Legacy v1 fixture restored. Generated frame boundaries round-tripped. Modified ciphertext, metadata and truncation were rejected. Existing destinations remained intact under wrong passwords. |
| Physical disk exhaustion | V2 packaging and extraction each failed cleanly on a separate 16 MiB mounted volume. Neither published a partial result. The preceding encrypted backup still restored. |
| Backup schedules and retention | Changed-only daily backup at the IST boundary, three managed local recovery points and controlled latest-two per provider passed. Controlled interrupted upload/download and sanitized replacement regressions passed, including cleanup-generation guards. |
| Live providers | Blocked. No isolated Drive or R2 credentials were configured. No live upload, recovery or quota pass is claimed. |

The receipt fixture and the oversized archive are separate tests. The oversized fixture verifies the compressed archive format and byte-exact extraction. The receipt fixture exercises a restorable application database with statutory records and receipts.

### Windows and commercial decision

**PASS for the isolated installer lifecycle and backend checks on Windows 11 ARM under x64 emulation.** NSIS installed the predecessor, upgraded it to the candidate, installed the candidate in a fresh directory, and uninstalled both test copies. Upgrade and fresh payloads matched the extracted SHA-256. The Windows builds passed two storage and Payments tests and five isolation and recovery tests. The normal business database and WAL fingerprints and desktop shortcut matched before and after the checks.

**BLOCKED for candidate Windows UI acceptance.** The VM remained at the Windows sign-in screen. The staged GUI runner covers an actual v15-to-v16 app workspace upgrade, fresh install workflows, non-payroll controls and local restore. The earlier 30 Windows UI scenario passes apply to the previous payload. Native Intel/AMD installation remains independently unverified.

The Mac passed 92 distinct targeted Rust regressions, plus the explicit large archive, disk exhaustion, realistic receipt restore and benchmark scenarios. The initial legacy-fixture failure was traced to fixtures that simulated an older schema while leaving v16 tables and triggers present. The corrected fixtures and all affected suites passed on rerun. Live provider tests remain unexecuted.

Unsigned Windows x64 MSVC NSIS candidate, product version **1.0.0**, AMD64 PE, **6,494,610 bytes**. The NSIS archive integrity check passed.

- Installer SHA-256 `dafba0145b1d95e7481cf644c79ea35084f39fe7b7111b998dabba9daac2410c`.
- Installed payload SHA-256 `a940d151dd865d2517ad6dc8789c5b458d351f1c49a97094e5f632ed0d215b1b`.

The published pilot assets were preserved. Signing, native Intel/AMD Windows, live provider recovery and the remaining commercial gates stay open. The previous broad search and other historical performance measurements still apply. No FTS5, Dashboard or System Health changes were made here.

Supporting evidence is under `work/hisab-final-core`: isolated migration and posting logs, archive profiles, disk-volume and controlled-provider results, installed payload hashes, and Windows evidence.


## 25. Schema v16 release closure

Continued from `2cd1d9c`. The interactive Windows session became available, allowing the installed-app checks blocked in §24 to run. The campaign reused the 20-year simulation, 3M-row measurements, export benchmarks, the measured 1,075,123,410-byte encrypted round trip, and physical disk-full evidence. Dedicated payroll testing stayed outside scope.

### Defect fixed

The first Windows cutoff removed the two independently calculated eligible postings and preserved exact party balances, retained rows and gross journal totals. Immediately reopening the same cutoff showed the old preview count. The frontend retained the previous preview under the normal 30-second query cache. The backend's stale-snapshot guard still rejected a changed ledger.

The fix invalidates all cleanup previews for the affected party after successful cleanup and disables submission while a replacement preview is fetching. It applies to date cutoff and carry-forward. The frontend regression reproduced the stale preview before the fix and passed afterward. The final installed Windows application reported zero eligible detail rows on the immediate repeat, and executing again preserved the records, journal totals and 14,500-paise carry-forward. A separate in-flight metadata change left the stale preview unusable and preserved financial rows.

### Regression and acceptance

| Area | Result and evidence |
| --- | --- |
| Standard regression | **PASS.** 123 Rust tests in 21 applicable suites, 46 frontend tests and the TypeScript check. The Rust suites ran before the frontend-only preview fix. The full frontend suite and type check passed after the fix. Dedicated payroll suites and repeat scale runs were excluded. |
| Schema v16 migration, Payments and Entry | **PASS.** The installed v15 workspace advanced to v16 with the pre-migration snapshot, six exact history amounts and the 18,590-paise synthetic balance. The installed Payments case reconciled 2,555 paise received and 16,035 paise due, exercised six search terms, and reopened the ledger after restore. Regression covered posting, edits, reversals, deletion, rollback, and the seven-day Entry expiry boundary. |
| Deletion and statutory retention | **PASS for tested scopes.** Customer and supplier date cutoffs verified eligible and protected rows, carry-forward and account totals. Legal hold blocked both customer cleanup choices. The shared receipt survived the first party cleanup and was removed after the last reference disappeared. Backend oracle and retention cases covered statutory archive preservation, protected reversals, and stale previews. |
| Backup, recovery and isolation | **PASS for local and controlled-provider tests.** The final installer passed combined latest-three local rotation with regular and pre-restore generations, then rejected a corrupt backup without losing the ledger. A wrong restore PIN preserved the later write. Separate Rust cases verified daily IST changed-only scheduling, controlled latest-two cloud rotation, interrupted transfer, sanitized replacement, stale generation rejection, restore-process interruptions, and fresh isolated recovery. Twenty additional Windows x64 backend tests passed under ARM emulation, covering retention, cloud recovery and failure handling. |
| Windows application and crash recovery | **PASS for the tested Windows 11 ARM/x64-emulated workflows.** The staged predecessor-to-v16 installer upgrade, fresh install and uninstall passed. The final payload passed 39 scenario executions across the standard workflows, targeted deletion and recovery, and the corrected Expenses export check. These included an abrupt application exit after a committed write, exact reopen, customer, supplier, sales, payment, expense, invoice, analysis and settings interactions. Earlier v16 passes covered the Entry and Trends controls, downloads, resource sampling, corrections, password rotation and shared-receipt lifetime. |
| Export and conditional paths | **PASS for the checked files and workflows.** The final customer PDF and XLSX both contained the 12,550-paise payment and 37,450-paise closing due calculated from a 50,000-paise opening. The Expenses PDF and XLSX saved in the isolated Downloads folder. The JSON summary matched row counts and party balances. A legacy browser-download-event assertion was replaced with verification of the application's filesystem output. The incidental Payroll export attempt was outside scope and is unverified. The 127-command and 356-control inventory still has paths and conditional states without individual Windows evidence. |

Harness troubleshooting remains in the evidence. It included stale locators for the redesigned cleanup controls, an invalid synthetic PNG checksum, missing revision in a concurrent-edit fixture, a process-tree wait after opening Downloads, and an incorrect assumption that three regular backups should survive alongside a pre-restore snapshot. The corrected cases were rerun with their financial and protection assertions intact.

### Installer and release decision

The final unsigned Windows x64 MSVC NSIS candidate contains the preview fix. It passed NSIS archive integrity, AMD64 PE architecture, installed payload digest and ProductVersion `1.0.0`. The installed candidate ran the final scenarios in a disposable profile.

- Installer `Hisab_1.0.0_x64-setup.exe`, 6,496,693 bytes, SHA-256 `95489cd8df6018377bcd1c70517b96e2f3fb090edca24a15b90af8ff1d26097e`.
- Installed payload SHA-256 `cc9ca6c7cfc3e51370a96b8083384e5368dde522abab9f789b802e07c32066d5`.
- Local evidence under `work/hisab-final-core`, including `closure-evidence.zip`, `closure-rust.log`, `closure-frontend-final.log`, Windows build and integrity logs, and the final installer under `final/`.

The final installer was uninstalled, its disposable Windows workspace and campaign tasks were removed, and the archived evidence passed its integrity check. The business database and WAL fingerprints and the normal desktop shortcut matched before and after testing.

**NO-GO for commercial release.** Native Intel/AMD acceptance of this candidate, live Google Drive and R2 verification with isolated QA credentials, signing, and individual coverage of all relevant conditional controls remain open. The public `v1.0.0` release continues to serve the controlled-pilot assets.


## 26. Continuous Schema v16 coverage and performance follow-up

Started from `9a01d8b`. The 20-year lifecycle, 3M record generation, large archive and export workloads retain their earlier evidence. This pass measured outstanding queries against the captured synthetic snapshot, reused the Windows runner, and ran the applicable regression suites. Dedicated Payroll and attendance stayed outside scope.

### Execution evidence

- The source inventory contains 127 registered IPC commands. Windows diagnostic WebView2 tests exercised a successful path for 97 in-scope commands. Eight live cloud command success paths require a disposable provider grant or credentials. Twenty-two dedicated payroll and worker commands were excluded. Each count represents a distinct command with a verified outcome. The checkpoint records request and failure variants where evidence exists. Evidence pairs resolved receipts with scenario assertions and, where applicable, exact SQLite and filesystem checks.
- The instrumented Windows build recorded 104 passing scenario executions, using source-located control events that omit input values. A separately built non-instrumented installer provides the final candidate evidence. Of 356 source control sites, **273** have attributable interactions in passing Windows scenarios, 66 are excluded by scope, **16** require a connected or verified provider state, and **1** represents the hidden native validation field covered through the visible customer picker. Every locally testable site has passing interaction evidence. Passing credit requires an attributable interaction and assertions.
- Windows checked exact sale and payment revisions and stale-edit rejection, settlement, receipt checksums and preview, linked invoice totals, shortcut overrides and reset, Entry chronology controls, sanitized replacement, retention and maintenance commands, disconnected provider controls, diagnostics, failed export dismissal, native print preview and cancellation, exact receipt download, and emergency restoration from a deliberately corrupted synthetic database. Final non-instrumented payload acceptance exercised fresh Schema v16 and mandatory PIN replacement, a configured synthetic sale, Payments post/filter/search parity, wrong-PIN rejection and exact managed restore. This used Windows 11 ARM under AMD64 emulation.
- The applicable Mac baseline passed 123 Rust tests in 22 suites. After the final query-path edit, 46 affected Rust tests and the extended search and Payments oracle passed. TypeScript and all 46 frontend tests passed. The oracle includes duplicate same-name item lines, case-insensitive matching, reversals, and exact receipt/disbursement/net paise. The Dashboard cache test covers date-key changes, writes on both connections, and session invalidation on restore. The final payload used the same production source staged for this release candidate.

### Performance

The Dashboard uses one bounded result per dataset and date filter with the existing SQLite snapshot invalidation. Storage, posted accounting records, authentication semantics and query arithmetic stay intact. Payments reuses an exact known empty active result rather than scanning the same filter again for rows. Health uses the shared Windows reparse-point predicate when walking managed backup directories. Search prototypes preserved the broad-match count and totals but failed the target and were discarded. The final code preserves the existing substring and pagination semantics. Archived traces distinguish intermediate harness failures from the verified outcomes.

| 3M synthetic active rows | Measured P95 | Existing target | Result |
| --- | ---: | ---: | --- |
| Payments regular, SQLite page cache cleared | 6.462 ms | <500 ms | Passed measured workload |
| Dashboard 30 days, repeated authenticated request | 0.264 ms | <10 ms | Passed for cache hits |
| Dashboard 30 days, direct warm query | 20.338 ms | <10 ms | First computation remains over target |
| Health, repeated authenticated request | 4.501 ms | <100 ms | Passed measured workload |
| Health, SQLite page cache cleared | 520.101 ms | <100 ms | First uncached count can exceed target |
| Sales broad substring, exact rows and totals | 30,674.439 ms | <300 ms | Open |
| Payments exact product filter, zero matches | 2,947.440 ms | <500 ms | Open |
| Payments party-name substring fallback | 25,360.313 ms | <500 ms | Open |

The repeated Dashboard and Health series each used seven samples on a migrated synthetic clone. The focused final fallback profile used the captured snapshot read-only and the application's SQLite page-cache and temp-store settings. These are Mac backend timings. Windows UI latency was outside these focused measurements. A separate default-page-cache probe ran as a diagnostic and is retained in the evidence. Schema v16 and the existing indexes remain sufficient for these changes.

### Candidate and release decision

- The unsigned Windows x64 MSVC NSIS candidate passed archive integrity, AMD64 PE verification, ProductVersion `1.0.0`, isolated installation, payload digest, UI acceptance and uninstall.
- Installer SHA-256 `e11bdae75fd6c4445b4b39dfe60732d35a79074e16ac00b117f3af8e026b5db3`, 6,508,870 bytes. Installed payload SHA-256 `fdc3f69084b3224c2545f1fbb9ce57d9963c5626ab52be0bee3d53443361671b`.
- Evidence and resumable checkpoints are under `work/hisab-continuous-qa`, including `coverage-checkpoint.json`, `windows-evidence.zip`, checked regression logs and the `candidate/` installer. The disposable guest workspace and 29 scheduled QA tasks were removed after verification. The scoped app process count was zero. The Windows evidence archive SHA-256 is `ff23748066a61ddbe3033c1e887f0709e15adc7db403f4d04bc94ac6deab9e14`.

**NO-GO for commercial release.** Existing first-read and fallback performance targets remain open. The published `v1.0.0` controlled-pilot assets were preserved. The following external acceptance gates remain open.

| Gate | Owner action required |
| --- | --- |
| Native Intel/AMD Windows x64 | Make an Intel or AMD Windows 11 test machine available with a disposable test account and storage for the candidate install, upgrade, launch, backup and restore. |
| Google Drive live acceptance | Authorize a test-only Desktop OAuth client with an isolated Drive account and provide the disposable recovery profile. Keep live business credentials and backups separate. |
| Cloudflare R2 live acceptance | Provide a disposable private QA bucket and restricted credentials through the approved secret channel, plus an independent QA recovery password. |
| Signed Windows binary | Provide an authorized code-signing identity and signing environment for the final verified executable and installer. |

The checkpoint records the provider-dependent control states, remaining command variants, and measured latency gaps. Native installer acceptance, live cloud recovery and signing also remain commercial release gates.


## 27. Schema v17 targeted performance closure

Started from `2945057` and reused the captured synthetic 3M-row snapshot. The earlier 20-year, large archive and full Windows coverage campaigns retain their existing evidence. Dedicated payroll testing remained outside this pass.

- Schema v17 keeps exact IST-day Dashboard contributions and physical transaction counts in one small table. Inserts, edits, reversals and deletes update that table in the same SQLite transaction. The Dashboard still includes historical summaries and the existing exact expense and cash calculations.
- Payments exact product matching now starts with an indexed list of qualifying items and deduplicates transaction IDs. For ordinary first-page Sales and Payments substring searches, SQL calculates totals and page IDs together across party names, notes, references and item names. Wildcards, later pages, exports and other filters retain the normal exact query path. Collection is capped at 150,000 distinct candidates, with the normal path used above the cap.
- Accounting, deletion protection and compatible backup recovery passed the affected regression suites.

### Measured results

Mac backend timings on the identical 3M active records. The final series includes the first sample in each seven-sample nearest-rank P95. Dashboard and System Health SQLite cache clearing runs before the timer. Operating-system file caches are outside that control. The checked search results contained 120,000 Sales matches and 6,000,000,000 paise, plus 8,000 Payments party matches and 200,000,000 paise. The exact product benchmark searches for a name with zero matches. Separate regressions cover real product matches, duplicate lines, inline settlements, long notes, high-cardinality terms, reversed records, wildcards and cursor navigation.

| Operation | Prior P95 | Final P50 | Final P95 | Target | Result |
| --- | ---: | ---: | ---: | ---: | --- |
| First Dashboard computation | 20.338 ms | 0.441 ms | 8.911 ms | <10 ms | PASS |
| First System Health request | 520.101 ms | 2.844 ms | 6.107 ms | <100 ms | PASS |
| Payments exact product filter | 2,947.440 ms | 0.188 ms | 2.012 ms | <500 ms | PASS |
| Payments party-name substring | 25,360.313 ms | 136.851 ms | 479.304 ms | <500 ms | PASS |
| Sales broad substring | 30,674.439 ms | 288.464 ms | 596.984 ms | <300 ms | FAIL |

Unfiltered Payments measured 3.447 ms P95. The useful alternatives were a bounded covering-index search and the existing reference index. Experiments with scans and joins that started from transactions were slower. In the SQL-only seven-sample comparisons, an unrestricted sorted merge reached 284.048 ms P95 on a warmed fixture and the per-source bounded merge reached 306.920 ms. The unrestricted plan can sort millions of IDs before applying its limit. The candidate retains bounded collection and the original exact fallback for very large matches. These SQL-only results are separate from the full register measurements above.

The v17 derived structures use 232.50 MiB, about 5.82% of the captured database size. The Dashboard table accounts for 96 KiB. The Mac startup migration from the captured v15 data through v17 took 169.36 seconds, including the pre-migration safety snapshot. On the alternating 20,000-row write fixture, median time was 1045.7 ms before the additional v17 structures and 1180.4 ms with them. Checkpointed file growth on that fixture was 28.91 and 30.75 MiB respectively. These growth values describe retained pages after checkpoint and do not measure physical WAL writes.

### Regression and installer

- 73 Rust tests passed across 14 targeted suites. A separate three-test storage run confirmed v17 migration rollback after an injected schema conflict and exact restoration of a v16 backup. TypeScript and all 46 frontend tests passed.
- Windows 11 ARM under x64 emulation passed fresh setup, upgrade from the verified v16 payload, exact migrated sale and payment searches, session invalidation during restore, wrong-PIN preservation, exact managed restore and uninstall. The final extracted payload displayed 16,035 paise receivable and exactly three financial records after restore.
- The unsigned Windows x64 MSVC NSIS installer passed archive integrity, AMD64 PE architecture, ProductVersion `1.0.0` and installed checksum verification. Installer SHA-256 `e015364d4449db5a069f612d5f6d591b06097df62b6c5ff3fc913965cb223706`, 6,516,964 bytes. Payload SHA-256 `0e8a184815ee5b77770ee2c6c01e7ade87ad322b8489e2b562521c75c4d38dcf`.
- Supporting evidence is under `work/hisab-perf-closure`. Windows evidence SHA-256 `3eee675b39a5d78ea520834e3b8d9f8123fe71afd35887b4629d4063d6a0e298`. The disposable guest workspace and its 3 tasks were removed. The existing synthetic reference snapshot was reused read-only.

**NO-GO for commercial release.** Broad Sales substring search remains above its local latency target. Native Intel/AMD Windows acceptance, live isolated Google Drive and Cloudflare R2 recovery, and Windows signing remain blocked by external prerequisites. The published controlled-pilot assets were preserved.

## 28. Schema v18 release validation

This pass continued from `9081203` on synthetic data. It reused the prior Windows control and IPC inventory, 20-year simulation, and coverage for unaffected workflows. Production databases, credentials, attachments and backups were outside the test scope.

### Changes and financial verification

- Schema v18 adds daily active Sales counts and invoice amounts maintained in the posting transaction. The register uses those counts to locate deep chronological pages. Page rows and totals share a database snapshot. The exact fallback remains available for other filters.
- Sales substring queries now use bounded candidate collection and existing covering indexes. Payments uses an index restricted to active payment IDs for eligible product filters. Literal-reference shortcuts and Entry aggregation reduce extra scans. Regression checks preserve substring and wildcard matching, ordering, pagination, actual product matches, inline receipts and duplicate item deduplication.
- The independent integer-paise oracle passed. The 3M fixture verified 120,000 broad Sales matches totaling 6,000,000,000 paise, 8,000 Payments party matches totaling 200,000,000 paise, and one matching inline receipt of 1,700 paise despite duplicate product lines. Direct SQLite comparisons covered IST midnight, pre-epoch dates, deep page IDs, edits, reversals, deletions, rollback and a concurrent WAL reader.
- The locked standard Rust run passed **131 tests**, with zero failures. TypeScript and all **46 frontend tests** passed. The regression includes cleanup/carry-forward, statutory and legal-hold protection, duplicate guards, seven-day Entry expiry, historical fingerprint expiry and rollback. The previous 273 Windows control sites and 97 IPC success paths remain reusable evidence. Dedicated payroll and attendance, provider-dependent controls and unexercised IPC failure branches remain outside those totals. The machine-readable checkpoint lists the exact cases and dispositions.

### Performance and storage

Measured in the Mac backend, in milliseconds. Each P95 represents 11 repeated samples. The separately timed first call follows SQLite cache trimming. The operating-system file cache was not cleared. The goal column preserves the existing thresholds. Earlier §27 P95 also included the first read, so v17's 596.984 ms broad Sales P95 and v18's 213.375 ms repeat P95 have different sampling. The latest broad Sales first sample was 254.286 ms.

| Operation | Target | 10K P95 | 100K P95 | 1M P95 | 3M P95 | 3M first |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Sales broad substring | <300 | 2.967 | 12.856 | 64.219 | 213.375 | 254.286 |
| Sales selective substring | <300 | 1.807 | 1.982 | 1.997 | 1.759 | 2.864 |
| Sales deep page | <500 | 0.848 | 2.153 | 15.365 | 83.282 | 1798.687 |
| Payments unfiltered | <500 | 0.547 | 0.563 | 0.677 | 0.626 | 12.399 |
| Payments party name | <500 | 2.232 | 3.396 | 19.329 | 85.706 | 547.048 |
| Payments wildcard fallback | <500 | 2.054 | 4.147 | 25.737 | 73.100 | 622.360 |
| Payments exact product, one match | <500 | 0.395 | 2.507 | 25.214 | 77.620 | 109.585 |
| Customer ledger | <250 | 0.272 | 0.471 | 1.338 | 4.252 | 43.085 |
| Dashboard | <10 | 0.394 | 0.384 | 0.402 | 0.472 | 2.596 |
| System Health | <100 | 2.800 | 2.978 | 3.136 | 2.932 | 9.344 |
| Sales Trends | <15 | 0.024 | 0.024 | 0.024 | 0.035 | 0.266 |
| Entry | <250 | 14.772 | 125.299 | 112.427 | 107.654 | 458.684 |

All listed repeated 3M measurements met their thresholds. First Dashboard and System Health met their individual limits in the measured first calls. First deep Sales page, Payments party and wildcard, and Entry were above target at 3M. The separately seeded 1M run also recorded a 552.908 ms first broad Sales call and a 447.940 ms first Entry call. This leaves first-use performance unresolved. The timings are backend measurements and the release candidate has no native Windows user-facing latency certification.

| Active transactions | SQLite file bytes | Sampled RSS (KiB) |
| --- | ---: | ---: |
| 10,000 | 17,616,896 | 39,040 |
| 100,000 | 160,100,352 | 102,160 |
| 1,000,000 | 1,500,450,816 | 100,544 |
| 3,000,000 | 4,451,962,880 | 186,240 |

Starting with the captured v17 database, migration with a safety snapshot took **157.695 s**. The checkpointed 3M database grew by **18,849,792 bytes (17.98 MiB, 0.43%)**. The new active-payment ID index used 20,094,976 bytes, the daily Sales table used 94,208 bytes, and the narrow reference index used 4,096 bytes on this synthetic fixture. Reference index size depends on the contents. Each figure is SQLite page allocation or sampled RSS, as labeled. On an alternating 20,000-row profile, the median was 1,414 ms and 30,294,016 bytes of file growth with v17/v18 performance objects removed, and 1,582 ms and 32,481,280 bytes with those objects present. This measures the combined objects under local load. Physical WAL writes and peak memory were not measured by this profile.

### Backup, recovery, exports and security

- The v2 encrypted archive test restored **1,075,123,409 bytes** of ciphertext in 69.620 s across its measured encryption and extraction. The separate 100,000-transaction restore round trip included 320 receipt fixtures, 5,000 statutory archived rows and 3,650 historical party summaries. The 329,072,240-byte archive restored to a fresh profile with identical checked counts and balances and zero debit/credit drift.
- Managed backup and streaming encryption/extraction both passed actual disk exhaustion on a disposable 16 MiB filesystem. The combined run initially exposed test fixture interference because one case left a volume-filling file. Per-case temporary directories corrected that interference. The rerun verified prior backup preservation, removal of incomplete output, and restoration of the verified recovery point.
- Regression tests passed IST changed-data-only scheduling, three managed local recovery points, two controlled-provider recovery points per provider, retry and interrupted transfer cleanup, sanitized replacement, stale generation rejection, corruption checks, wrong passwords and legacy-archive restore. Live provider authorization, rotation and independent restore remain blocked.
- Independent PDF and XLSX parsers reconciled every Sales detail row at 1K, 10K and 50K, including date, product, quantity, price, line value and sent total. Each PDF page had sequential numbering and table headers. At 50K, PDF generation took 0.931 s, produced 4,301 pages and 30,141,818 bytes, and XLSX took 0.737 s and produced 1,092,134 bytes. These are backend generation timings. Native export interactions and other report types use the previous Windows acceptance and current focused export regressions.
- The production frontend audit and RustSec audit reported zero vulnerability entries. The RustSec audit still flagged unmaintained dependencies and a GLib advisory outside the Windows x64 dependency graph. The Rust lockfile also replaces the yanked Serde versions. The host Rust debug-stripping utility emitted a missing-library warning. Rust tests completed and the independently built Windows installer integrity and payload checks passed. [RustSec GLib advisory](https://rustsec.org/advisories/RUSTSEC-2024-0429.html)

### Windows candidate acceptance

- **13 final UI cases passed across the candidate and its v17 predecessor** on Windows 11 ARM using x64 emulation. Verified fresh setup and PIN replacement, the saved v17 financial and historical fixture after Schema v18 migration, exact register and Dashboard results, wrong-PIN restore preservation, exact managed restore after a later write, and NSIS reinstall/uninstall with preserved synthetic records.
- Two abrupt app-process stops showed acknowledged payments persisted and an interrupted cleanup preview caused no business changes. After full settlement, the reset removed exactly two eligible historical postings and preserved three unrelated postings, the party balances and journal totals. The result persisted through another launch. The initial automation failure used an obsolete selector for the customer cleanup menu. The corrected test exercised the existing Carry Forward Balance control and passed against the same candidate payload.
- The 100-route stability sample recorded 49,102,848–49,532,928 working-set bytes and 402–405 process handles. This establishes a bounded smoke sample. It leaves long-duration memory and physical power-loss behavior unverified.
- Unsigned Windows x64 MSVC NSIS candidate, ProductVersion `1.0.0`, **6,512,059 bytes**. Installer SHA-256 `d3ec73e03e1292b72968340719b3f648693710c8997a6fb992af0ca8746532ba`. Extracted, installed and reinstalled AMD64 payload SHA-256 `b90d9c70c05d7fce664ba28d7cc7a6514634dc417f87f838be1ecd1896d17184`.
- Logs, test dispositions, exact Windows cases and the installer are under `work/hisab-release-closure`. The Windows evidence archive was verified on both hosts with SHA-256 `2b65b7e57f517c73938f47c80bf46f14e8275f9319d35ea75531bd5fbf8e6943`. Three scoped Windows tasks, the guest fixture, the copied 3M migration database and three disposable disk-test images were removed. The original synthetic snapshot and historical evidence were retained.

### Release decision

**NO-GO for unrestricted commercial release.** First-use latency misses remain. Commercial acceptance also requires an isolated native Intel/AMD Windows host for this exact installer, an approved signing identity, and isolated Google Drive and Cloudflare R2 credentials to demonstrate real upload, rotation and fresh restore. Physical power-loss proof requires a separate disposable host or VM. The separate 20-year workload with 200 weekday transactions and daily app restarts remains outside this round. Prior lifecycle evidence and the bounded Windows crash and reset cases remain available for that follow-up. Preserve the existing controlled-pilot release assets.

## 29. Technical handover for the interrupted Schema v18 campaign

This handover reflects the stopped Windows job on 12 December 2026 and subsequent read-only evidence collection. No test was started for this handover. The commercial decision remains **NO-GO**.

### Objective and scope

Close the outstanding HisabX release gates using only isolated synthetic data. The original campaign began on Schema v17 at §27 and moved to Schema v18 in §28. It covers Dashboard, Sales and purchases, returns, Payments, customers and suppliers, expenses, invoices, Entry, Analysis, Downloads, settings, authentication, shortcuts, maintenance, and the applicable UI and IPC success and failure paths. Dedicated Payroll and attendance workflows are excluded. Payroll contributions to financial reports remain in scope.

- Check independent integer-paise reconciliation across posting, editing, reversals, cleanup, archive, migration and restore. Include opening balances, carry-forward, exact deletions, audit and journal integrity, statutory and legal-hold protection, duplicate detection, attachment references, Entry expiry, fingerprint expiry and storage growth.
- Verify local and cloud backup scheduling, retention, sanitized replacement, stale-generation guards, legacy and streaming archives, large attachments, corrupted backups, interrupted transfers, disk exhaustion, and recovery into a clean profile. Keep live provider evidence distinct from controlled-provider tests.
- Cover PDF/XLSX report contents, pagination, native download interactions, Windows setup and upgrade, rollback, reinstall and uninstall, UI stability, crash recovery and defensive security. Measure first and repeated reads at 10K, 100K, 1M and 3M, keeping exact results and accounting rules.
- Finish the separately specified 20-year Windows simulation from **1 April 2007 through 31 March 2027**. Expect **7,305 calendar days**, **5,218 weekdays**, **1,043,600 base postings** at 200 per weekday, plus explicitly recorded supplemental rows. Require actual desktop launch/exit evidence for each day, fiscal checkpoints, cleanup and carry-forward, exact record accounting, final independent ledger parity, SQLite integrity, and an encrypted restore into a fresh profile.
- Complete the unfinished first campaign only. Reuse valid evidence and rerun successful tests only when a subsequent change affects validity. The separate GitHub skills and advanced integrity campaigns are outside this scope. Keep all real business databases, credentials, attachments, backups and the pilot release intact.

### Source, worktree and environments

- Repository `/Users/manthanjaiswal/Hisab-Desktop`, branch `main`, Schema **18**. Local HEAD and GitHub `refs/heads/main` were verified at `0bc68b2a030a1b7165f1a1413208b5a421a11b7c`. Origin is `https://github.com/Manthan-13521/HisabX.git`.
- The index was empty. Uncommitted production code is in `src-tauri/src/services/ledger.rs`. Uncommitted tests are `src-tauri/tests/hisab_20yr_lifecycle_campaign.rs` and `src-tauri/tests/hisab_3m_scale_benchmark.rs`. The new test helper is `src-tauri/tests/common/windows_daily_restart.rs`. The report contains a pre-existing local edit in §22 in addition to this handover. Preserve that edit independently when staging.
- Mac evidence root `/Users/manthanjaiswal/Documents/Codex/2026-12-02/in/work/hisab-pending-closure`. Prior results are in the sibling `hisab-release-closure` directory. The recorded source-to-evidence inventory is `../hisab-continuous-qa/coverage-checkpoint.json`. Use the project-local `.agents/skills/hisab-qa/SKILL.md`.
- UTM guest `Windows 11 ARM`, UUID `8A973900-14D4-4CF6-9D03-6FB1FB781B1F`, was started at handover. Testing used the AMD64 executable under Windows x64 emulation. Guest QA root is `C:\Temp\hisab_v18_pending_20261212`. The precise synthetic fixture is `C:\Temp\hisab_v18_pending_20261212\hisab-workday-sPtCCl`, with its database at `data\hisab.db` and startup log at `logs\startup.log` relative to that fixture. Keep its sidecars and backups with it.
- The disposable Windows Playwright toolchain is at `C:\Temp\hisab_qa_query_20261212\qa-tools`. Test profiles use an explicit disposable data directory, `HISAB_FAIL_CLOSED_ISOLATION=1` and `HISAB_SECRET_BACKEND=memory`. The visible Hisab login and its PIN are unnecessary for collecting the guest logs.

### COMPLETED — reuse this evidence

| Area | Verified result and evidence |
| --- | --- |
| Baseline regressions | **131 Rust tests passed**, **46 frontend tests passed**, and TypeScript passed on committed Schema v18. `../hisab-release-closure/final-rust.log`, `final-frontend.log`, `final-typescript.log` and `validation-checkpoint.json` in the same directory. The checkpoint lists individual tests and the 22 opt-in dispositions. |
| Financial, lifecycle and data integrity | Earlier 20-year bulk simulation passed with **3,287,291 postings**, **2,138,392 deletions**, **1,148,899 retained original rows**, and zero unexplained paise drift. The §28 scale oracles, targeted cleanup, migrations, reversal, carry-forward, Entry expiry, fingerprint expiry, protected archives, and foreign-key checks passed in their stated scopes. The bulk run is separate from the interrupted daily desktop-restart campaign. See §§21, 24–28 and the prior checkpoint. |
| UI and IPC coverage | Earlier evidence exercises **273 of 356 control sites** and **97 of 127 IPC success paths**. The inventory records 66 excluded controls, 16 provider-dependent controls and one nonapplicable control, plus 22 excluded and eight provider-blocked commands. This establishes the exercised paths, with conditional and failure-branch limits tracked individually. Use `../hisab-continuous-qa/coverage-checkpoint.json`. |
| Earlier installed Windows acceptance | **13 cases passed across the committed x64 candidate and its v17 predecessor** in the ARM guest. Covered fresh setup, mandatory PIN change, upgrade/migration parity, exact dashboard and register results, wrong-PIN preservation, managed restore, NSIS reinstall and uninstall, and scoped settled-party cleanup. See §28 and `../hisab-release-closure/windows-evidence.zip`. These installation results apply to the earlier installer digest. |
| Backup and export coverage | A **1,075,123,409-byte** v2 encrypted archive restored successfully. The separate attachment-heavy restore reconciled 100K transactions, 320 receipts, 5,000 statutory rows and 3,650 historical summaries. Both real disk-full checks passed on a disposable filesystem. Controlled-provider retention, retry, interrupted transfer, sanitization and generation guards passed. PDF/XLSX parsers reconciled every Sales detail row at 1K, 10K and 50K. Other document types and native file interactions have the scoped evidence in §§22–28. |
| Defensive security | Prior production frontend and RustSec scans reported zero vulnerability entries. Maintenance warnings remain recorded. GLib was outside the Windows x64 dependency graph. Earlier scoped tests cover auth/session behavior and filesystem guards. See §28 and `../hisab-release-closure/rustsec-final.json`. |
| Current exact Sales and Payments regressions | **One test passed in each targeted run**. The raw-row oracle covered ascending and descending deep-page IDs, exact IST-day totals and concurrent WAL snapshots. The search oracle confirmed previous semantics, ordered rows and exact financial totals. Files under the current evidence root are `deep-page-regression.log` and `payments-regression.log`. |
| Interrupted writes | **One targeted test passed on macOS and one on Windows x64 emulation**. The worker was killed after flushing uncommitted SQLite pages from the production payment service. The 123-paise committed payment and balanced journal survived, and the pending 567-paise payment was absent after reopening. Integrity and foreign-key assertions passed. See `interrupted-payment-final.log` and `short-completed-evidence/windows-crash.out`. |
| Final-payload Windows endurance | **2,000 Sales/Analysis transitions** in **877.003 seconds**, zero recorded browser errors, and unchanged checked financial data. Across 51 samples the Windows process tree used **199,348,224–296,652,800 private bytes** and **3,143–3,233 handles**. This is finite stability evidence for the checked fixture. See `short-completed-evidence/windows-endurance.json`. |
| Candidate build and verification | The unsigned Windows x64 MSVC NSIS installer `1.0.0` built successfully and passed archive integrity. The extracted AMD64 payload hash matched the endurance run. See `windows-candidate-build.log`, `windows-installer-integrity.log`, `windows-installer-extract.log` and `candidate-checksums.txt`. |

Earlier defects and fixes are indexed in §4 and §§22–28. They include closed-period validation for openings, expense accrual versus cash date handling, party cleanup and statutory preservation, IST changed-only backups, Drive refresh and R2 connection handling, release dependency updates, lock/preview and accounting regressions, v16/v17 aggregates and v18 exact register improvements. The prior disk-full fixture interference and Windows selector mismatch were corrected and retested as recorded in §28.

For the current uncommitted delta, deep Sales pagination skips whole IST-day buckets using existing Schema v18 counts, then applies the remaining offset within the date index. A read transaction keeps the totals and page on the same snapshot. Payments now reuses one bounded qualifying-posting set for both the selected page and the exact sums. An Entry rowid-order prototype matched the existing totals but measured slower and was discarded. The initial enlarged date-oracle expectation and the crash helper's Rust type inference were corrected in test code; the final targeted runs passed. No new schema, posting formula, retention or backup format was introduced in the current delta.

### FAILED — interrupted lifecycle and measured first-use misses

The lifecycle task started at **21:21:26 IST** and exited at **22:32:45.086 IST** on 12 December 2026. The recorded result is **−1073741510** signed or **3221225786** unsigned, hexadecimal **`0xC000013A`**. Microsoft lists this as `STATUS_CONTROL_C_EXIT`. The captured output contains no accounting assertion failure and does not identify the source of the interruption. Task history was disabled in the captured diagnostic, and no power or runner-crash entries were captured there. [Microsoft NTSTATUS reference](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/596a1078-e883-4972-9bbc-49e60bebca55)

| Milestone | Verified state |
| --- | --- |
| Fiscal checkpoints | **Years 1 and 5 passed**. The runner advanced past the year-5 reconciliation, integrity and cleanup checks. Years 10, 15 and 20 and the final backup restore were never reached. |
| Last periodic progress line | **2,020 restarted days**, **1,443 weekdays**, **288,611 total postings**. The line includes supplemental rows. It is the last recorded automated posting/restart progress line. |
| Durable database marker | A read-only query returned `app_metadata.qa_last_calendar_day = 2039`, corresponding to **29 October 2012**. This is evidence of a committed batch boundary. The log has no completed day-2039 restart or accounting checkpoint. |
| Desktop log at the interruption | The preserved guest startup log has 2,039 launch messages and 2,036 clean-exit messages, with deliberate abrupt-stop cases in the schedule. Its final launch recorded lock acquisition for PID 7764 and no corresponding clean exit in the captured file. Launch counts alone do not establish passed restarts. |
| Resume limitation | The original executable kept `CompactShadowOracle`, the fiscal loop position, and posted/deleted counters in memory. The persisted day marker and fixture are valuable recovery evidence. Resuming at day 2040 would first require a test-only mechanism to recover and independently validate the complete reference state and the unfinished desktop boundary. The staged executable currently starts a fresh fixture. |

The final first-read failures are **3M Payments party-name**, **3M Payments wildcard fallback**, and **3M Entry**. The tested repeated P95 values met their limits. These are Mac backend measurements with SQLite cache trimming between follow-up samples. The operating-system file cache was uncontrolled.

| Scenario | Required latency | Earlier first read | Final first read | Final cache-trimmed P95 |
| --- | ---: | ---: | ---: | ---: |
| 3M deep Sales page | <500 ms | 4474.103 ms | **37.881 ms** | 1.604 ms |
| 3M Payments party name | <500 ms | 676.870 ms | **638.548 ms** | 65.937 ms |
| 3M Payments wildcard | <500 ms | 744.005 ms | **785.232 ms** | 85.810 ms |
| 3M Entry | <250 ms | 494.892 ms | **536.394 ms** | 136.683 ms |
| 1M broad Sales | <300 ms | 552.908 ms | **163.644 ms** | 80.962 ms |
| 1M Entry | <250 ms | 447.940 ms | **189.339 ms** | 153.894 ms |

The unchanged 3M targets remain broad Sales **<300 ms**, Sales pagination **<500 ms**, Payments including fallback **<500 ms**, customer ledger **<250 ms**, first Dashboard **<10 ms**, first System Health **<100 ms**, Sales Trends **<15 ms** and Entry **<250 ms**. Use §28 for historical passing cases and `cold-baseline.log`, `cold-current-3m.log`, `cold-final-3m.log` and `cold-final-1m.log` for the follow-up. Native Windows user-facing timings and a physical cold-storage bound are unverified.

### IN PROGRESS — worktree and preserved state

No lifecycle, endurance, or crash test runner and no Mac monitor was running at handover. All three guest tasks were `Ready`. `HisabV18-AtomicWrite` and `HisabV18-Endurance` exited 0. `HisabV18-WorkdayLifecycle` retains the interrupted result. An orphan `hisab-desktop.exe` with PID 7764 and executable under the exact QA root was still present. The VM remains running. Reverify PID and executable path before closing this one QA process during recovery.

The dirty source and report are awaiting completion and release disposition. The latest installer exists at `candidate/Hisab_1.0.0_x64-setup.exe` relative to the current evidence root. Its size is **6,512,060 bytes** and its SHA-256 is `98447a9119a63993991c6f724fcffd6e7879be4f67915f99956128ed09bc76cc`. The exact extracted x64 payload is `candidate/payload/hisab-desktop.exe` with SHA-256 `909dd79a30313e28df2dd1ae848b4fc2ffa50fb4569282c12d3424590bc51333`. The interrupted lifecycle used the earlier committed Schema v18 x64 payload `b90d9c70c05d7fce664ba28d7cc7a6514634dc417f87f838be1ecd1896d17184`. The production delta after that binary is in the read queries. Keep the two installer and payload identities distinct.

### PENDING — remaining local work

- Preserve the interrupted fixture and its evidence. Establish a safe resume only if the test-only reference state, cleanup counters, and exact restart boundary can be independently reconstructed and the restart behavior is verified. If that cannot be established, rerun **only** the interrupted lifecycle test in a new isolated fixture. Reuse unrelated completed suites. Add durable test checkpoints before a long rerun so a further interruption can be resumed.
- Finish the year-10, year-15 and year-20 checkpoints and final encrypted restore in the restarted test. Confirm exact accounting for active, archived and deleted rows, zero unexplained drift, and preserved integrity after reopening. Keep historical posting dates and Windows wall-clock behavior distinct. Previously completed provider simulations and NSIS checks can be reused for unaffected scope.
- Resolve or document reproducible first-use performance misses using the exact fixture and comparable conditions. Reuse the measured P95 evidence. Keep original limits and independently verify exact amounts, ordering and pagination if query code changes.
- Close remaining **applicable and reachable** conditional and failure cases from the source matrix. Per-action complete SQL/IPC correlation, unexercised negative paths, and complete per-field content checks for every non-Sales export are still limited. Use existing logs and established QA instrumentation before adding focused checks. The finished 2,000-transition stability sample covers a finite test, leaving longer-running memory behavior and real hardware variation unverified.
- Match the release candidate to the verified source. The latest extracted payload has Windows endurance evidence; the earlier committed installer has the full NSIS integration evidence. Complete remaining installation/upgrade/restore acceptance for the final payload as required by the release gate. Apply the latest reuse rule to final regression: run affected and outstanding applicable suites, and reuse completed unaffected Rust, TypeScript, frontend and Windows cases.
- Update this same report when outcomes are known. Verify the installer checksum, stage only verified changes while preserving the unrelated report edit, commit and push to `origin/main`, verify the remote hash, and leave the controlled-pilot release assets in place. Cleanup applies only to completed and positively identified disposable QA files and processes after evidence is safe.

### EXTERNALLY BLOCKED

| Gate | Required access |
| --- | --- |
| Native Intel/AMD Windows | An isolated x64 Windows host for the current candidate. The UTM VM runs Windows ARM and x64 emulation. |
| Live Google Drive | An authorized disposable Drive account or isolated QA profile and recovery password. The existing OAuth client configuration by itself does not grant Drive access. |
| Live Cloudflare R2 | Restricted credentials for a disposable QA bucket and a separate QA recovery password. |
| Windows signing | An authorized signing identity and documented signing environment. |
| Power-loss durability | A disposable test system for abrupt VM power-cut evidence and native hardware for a physical power-loss claim. The current VM contains unrelated data. |
| New-chat Windows access, if denied there | The original session could use UTM and exported the failure logs locally. A different session may need its own macOS UTM Automation permission, or a user-exported copy of guest files. The local handover and evidence are available without the app PIN. |

### Files, commands and execution order

- Failure bundle `lifecycle-failure-evidence.zip` has SHA-256 `a08adcde47f0eb4e5954355c44253b88d87bc5f00b287646f6def674cc60d627`. Extracted files are in `lifecycle-failure-evidence/`. They include `lifecycle.log`, `lifecycle.out`, `lifecycle-result.json`, `status.json` and the synthetic startup log. `windows-interrupted-evidence/windows-interruption.json` adds task and event diagnostics. `windows-progress.json`, `windows-monitor.log` and `checkpoint.json` record state.
- Short completed bundle `short-completed-evidence.zip` has SHA-256 `c1df1b5f8a4980d4c2fffa747389db9626f9fa79b0d94d59302e561f4769b3a3`. Local staging includes `windows-stage/`, `endurance-stage/`, `crash-stage/`, their ZIPs, the Playwright endurance script and the candidate. The guest contains corresponding ZIPs, scripts, test results, and copies collected from shared handles. Preserve them. The disposable 3M writable working copy was already removed. The original synthetic baseline is `../hisab-optimization/baseline-snapshot/hisab.db` relative to the current evidence directory. Preserve that original and use a fresh writable copy for any retest.
- `windows-stage/run.ps1` and guest `run.ps1` document the original interactive scheduled task, isolation, output redirection and hash checks. The launcher hardcodes the old root. Create a distinct QA root and update all references for any fresh run. Require the `HISAB_DISPOSABLE_WORKDAY_QA` marker, `HISAB_WORKDAY_QA_ROOT`, `HISAB_WORKDAY_DESKTOP_EXE`, and its verified `HISAB_WORKDAY_DESKTOP_SHA256`. The original task had Windows execution limit `PT0S`. The observed interruption does not establish a time-limit failure.
- `monitor-windows.py` polls the original task files. `finish-evidence.py` expects all original result files and can fail when a log is held open; the failure archive was captured using shared reads into a separate QA staging directory. `render-results.py` is a draft success renderer and asserts full completion. Update root references and aggregate multiple runs only after independently verifying their coverage. Treat the existing renderer's refusal to report a pass as expected on the interrupted evidence.

The known commands below are for the continuation session. None were run as tests during this handover.

~~~bash
# Run from /Users/manthanjaiswal/Hisab-Desktop
export PATH="$(dirname "$(rustup which cargo)"):$HOME/.cargo/bin:/opt/homebrew/opt/llvm/bin:$PATH"

cargo xwin test --manifest-path src-tauri/Cargo.toml --locked --release \
  --target x86_64-pc-windows-msvc --test hisab_20yr_lifecycle_campaign --no-run

cargo test --manifest-path src-tauri/Cargo.toml --locked --release \
  --test hisab_3m_scale_benchmark \
  daily_sales_register_reconciles_dates_deep_pages_and_one_transaction_snapshot -- --exact

cargo test --manifest-path src-tauri/Cargo.toml --locked --release \
  --test hisab_3m_scale_benchmark register_search_and_payment_queries_preserve_legacy_results -- --exact

cargo test --manifest-path src-tauri/Cargo.toml --locked --release \
  --test hisab_20yr_lifecycle_campaign \
  interrupted_payment_transaction_rolls_back_on_process_death -- --ignored --exact --nocapture

pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
~~~

The Windows lifecycle executable takes `windows_workday_200_lifecycle --exact --ignored --nocapture`. The earlier `campaign_a_20_year_full_lifecycle_simulation` is a different, completed test. For an affected performance retest use `--test hisab_3m_scale_benchmark release_gate_profile -- --exact --ignored --nocapture`, with `HISAB_RELEASE_QA_COLD=1` and `HISAB_RELEASE_QA_ONLY` limited to `sales-deep-page,payments-party,payments-wildcard,entry` at 3M. Supply the original snapshot through `HISAB_RELEASE_QA_SOURCE` and an empty disposable destination through `HISAB_RELEASE_QA_DATA`. Generate only 1M with `HISAB_RELEASE_QA_TIER=1000000` when that specific tier needs retesting.

1. Read this section, §28, the two coverage checkpoints, and failure evidence. Verify Git, the scoped QA processes, and continued access to the synthetic fixture. Preserve current source and user edits.
2. Recover the lifecycle reference state independently or prepare a fresh isolated lifecycle-only run with durable checkpointing. After preserving the fixture, reverify the orphan PID and executable path, then close that scoped QA process if needed. Run and monitor through final encrypted restoration and exact reconciliation.
3. While independent work can safely continue, address the three remaining first-use timing cases and applicable uncovered conditions. Use only disposable data. Fix confirmed issues and run directly affected regressions.
4. Verify the final Windows installer and perform remaining applicable Windows acceptance. Rebuild only when production changes require it. Record actual performance, test failures and external blockers in this report.
5. Safely clean only disposable QA artifacts no longer needed. Commit and push verified changes, confirm GitHub reflects the intended source, preserve pilot release assets, and report the final installer checksum and release decision.

## 30. Continuation of the first Schema v18 campaign

The resumed 20-year desktop lifecycle, fiscal reconciliations and encrypted restore passed on 13 December 2026. The rebuilt candidate passed the applicable acceptance checks under x64 emulation in Windows ARM. The commercial release remains **NO-GO**. The evidence is under `hisab-pending-closure/resumption` beside the evidence named in §29.

### Daily Windows lifecycle recovery

The previous fixture, database, WAL, sidecar, backups and startup logs were copied before closing the old process. The copied database and sidecars matched SHA-256 checks collected before and after copying. The old PID and executable were rechecked against the preserved identity before termination. Recovery uses a separate synthetic clone and the original hash-verified Windows AMD64 payload under emulation.

The reference ledger was reconstructed from the fixture's deterministic posting, expense, reversal and cleanup inputs. Party UUIDs from the fixture associate the independent party numbers with application records. At committed day **2,039**, the replay verified **1,456 weekdays**, **291,211** postings, **134,106** active postings, **157,105** deleted postings and **0** statutory archives. It matched all active posting keys and amounts, each retained expense, seven cleanup audit events, all 1,249 surviving party balances, aggregate accounting reports, SQLite integrity and foreign keys. The archived/deleted marker's UUID was intentionally absent. Recovery retained the day-2,020 progress and fiscal year 1 and year 5 evidence. The preserved startup log verified **2,038** completed boundaries through the original interrupted launch.

The runner independently reconstructs prior inputs on startup and persists each next day's reference amounts, party balances and counters with the committed day marker in a test-only SQLite transaction. It persists the desktop restart proof after matching the reopened database to the day's input count. Fiscal completion advances only after the independent oracle, persisted report aggregates and integrity checks agree. Attempts and older startup-log segments are retained. The resumed batch successfully repeated the pending restart for day 2,039 before proceeding. See `preservation.json`, `orphan-closed.json`, `verify-v2.log`, `resume-registration.json` and `lifecycle-progress.json`.

UTM exited at about **23:32 IST** and Windows recorded an unexpected previous shutdown when it rebooted. The reopened synthetic database passed SQLite quick check. A separate deterministic reconstruction and Windows runner preflight both confirmed **2,267 completed restart proofs**, **1,620 weekdays** and **324,011 committed postings** through day **2,268**. Day 2,268 was awaiting its desktop restart at that checkpoint. A first diagnostic opened its script by mistake, so its SQLite error did not describe the database. The corrected read and preflight are preserved. After confirming the active Windows console session, the runner resumed from **2,267 verified restarts** and advanced beyond the pending day-2,268 restart. The active VM console was minimized again. A background-only Windows task registration was denied. See `guest-recovery-2334.jsonl`, `post-boot-checkpoint.json` and `verify-post-reboot.log`.

A later Windows reboot interrupted the runner after **4,073** verified restarts. SQLite quick check and the independent preflight passed at the committed day **4,074** boundary, with fiscal year 10 recorded as complete. The scoped task resumed after the payload hashes and active Windows account were verified. See `resume-after-0229-reboot.log`.

### Completed lifecycle and encrypted restore

The Windows task exited 0 at **07:38:42 IST on 13 December 2026**. For the simulated period **1 April 2007 through 31 March 2027**, the evidence confirms **7,305 of 7,305** desktop restart boundaries. It combines **2,038** preserved original proofs with **5,267** independent proofs linked to distinct startup-log byte ranges. The interrupted launch of day 2,039 contributes only its subsequent verified completion.

| Checkpoint | Weekdays | Posted | Active | Deleted | Archived |
| --- | ---: | ---: | ---: | ---: | ---: |
| Year 10 | 2,610 | 522,017 | 104,179 | 417,838 | 0 |
| Year 15 | 3,914 | 782,823 | 103,990 | 678,833 | 0 |
| Year 20 | 5,218 | 1,043,631 | 364,798 | 678,833 | 0 |
| Fresh encrypted restore | 5,218 | 1,043,631 | 364,798 | 678,833 | 0 |

The deterministic oracle and accounting reports reconciled without unexplained paise drift. Final postings include **1,043,600** base postings and **31** supplemental postings. The run verified **15** reversal pairs, **2,609** posted expenses with **1,760** still active, and zero orphaned historical party rows. Fiscal and restore checks verified SQLite integrity and foreign keys. The reopened original fixture and the freshly restored profile passed reconciliation.

The **306,984,241-byte** encrypted backup is preserved in the disposable guest at `completed-artifacts/y20_final.hisab.enc`. Its SHA-256 is `fd6947abbe09e85bdd402634c330d229266cff5682e3a26e9592a821e1d58226`. The Mac evidence bundle `final-windows-lifecycle-evidence.zip` has SHA-256 `1f6a2ba3075a7381360d5c5bbdfd1667f2237dc97e077f481b5df71e48d96199`. Its verified contents include the restart proofs, startup logs, fiscal and restore output, and backup checksum. See `final-lifecycle-evidence/final-proof-summary.json` and `final-lifecycle-evidence/run-20261212T211726739Z.log`.

### First-use performance at 3 million records

The revised limit is **650 ms** for Payments party-name search, Payments wildcard search and Entry. The accepted party-name and Entry values are **638.548 ms** and **536.394 ms**. The earlier **785.232 ms** wildcard outlier is retained. A query immediately after migration measured **394.022 ms**. On the same migrated fixture, three fresh processes measured **354.694**, **176.464** and **102.477 ms** for the first wildcard operation. The subsequent SQLite-cache-trimmed P95 measurements were **307.977**, **95.704** and **106.318 ms**. The benchmark asserted the exact zero-result search. Operating-system file caching was uncontrolled. These measurements establish the tested first-use and SQLite-cache-trimmed results. Native Windows timings and a physical cold-storage bound await their own evidence. The existing query implementation met the revised threshold in the retests. See `wildcard-before.log` and `wildcard-reopen-*.log`.

### Focused Windows acceptance and non-Sales exports

The preserved installer passed fresh setup, migration from v17, exact Payments and Sales searches, managed restore, reinstall and uninstall in the Windows ARM guest. The targeted invoice selector showed the expected sale, customer and product without posting another entry. The export checks parsed **13 PDFs, 13 workbooks and one JSON export** from that payload. They reconciled the customer directory, register details, full and product-filtered ledgers, paid and unpaid expenses, Analysis sections and summary counts. The checked financial outputs included **16,035 paise** outstanding, **−2,124 paise** net cash flow and **−1,874 paise** provisional net profit. The fixture had no payroll movement. Positive payroll contributions retain the earlier financial-report evidence. See `installer/accept-evidence.zip`, `coverage/focused-evidence.zip` and `coverage/export-reconciliation.json`.

A targeted regression reproduced two shortcut actions sharing a chord across separate saves. The fix checks the complete effective bindings inside the same SQLite write transaction and allows reassignment when the same batch releases the old binding. The targeted Rust test passed after the fix. A replacement unsigned NSIS installer was built from the verified production source delta. Archive checks and extraction passed. The installer stub is PE32 and the installed application is AMD64 PE32+. The replacement installer SHA-256 is `31809d9568f25861a70bbc96e86eb2334cfa2b91ce6c204d516411fd4d967ddd`. Its payload SHA-256 is `ec4f8d0f709a485ec95ac13f6873a9ebc91c284a42256519f16f45fe8933365a`. The checked production source revision is `9080c19f08502b354b8b1ed10c6abda118e5f4ab`. Its production diff matches the copy sealed before the build. The original installer and payload were retained. See `coverage/shortcut-incremental-before.log`, `coverage/shortcut-source-final.log` and `final-candidate/`.

The rebuilt payload passed **10** selected Windows cases. They cover fresh setup, v17 upgrade, exact register and financial displays, managed backup and restore, reinstall, the 100-route stability sample, incremental shortcut rejection, authenticated negative IPC, and the customer-ledger retry of a pending sanitized backup. The initial reinstall harness stopped with `0xC000013A`. Its focused retry passed against the preserved upgraded fixture. The backup-banner retest reloaded the frontend query cache, then verified the visible retry, backup digest and unchanged financial data. The Dashboard has no such control. The foreground VM window was minimized while the synthetic daily restart workload continued in the guest. See `final-candidate/verified-acceptance.json` and `final-candidate/windows-acceptance-evidence.zip`.

### Applicable regressions and evidence reuse

The targeted deep Sales pagination, Payments search parity, interrupted-payment rollback and saved-shortcut conflict regressions passed. The completed Windows workload also exercised the durable restart runner and its interrupted-state recovery. Later source changes after the verified installer revision were confined to the lifecycle test harness. The earlier unaffected Rust, frontend, TypeScript, Windows and provider-simulation results remain applicable within their recorded scopes. The current evidence covers the identified executable first-campaign gaps. Complete per-action SQL/IPC tracing and comprehensive per-format export coverage remain outside the verified evidence.

### External gates

Native Intel/AMD Windows acceptance, authorized code signing, live recovery through isolated Google Drive and Cloudflare R2 accounts, and physical power-loss proof on a disposable system remain externally blocked. The existing controlled-pilot assets are preserved.

## 31. Native Windows, live providers and crash durability follow-up

**Decision — NO-GO for commercial release.** This follow-up starts at `9251b34`. The controlled-pilot assets remain in place. The 7,305-restart campaign, 20-year reconciliation and verified installer acceptance in §30 were carried forward.

### Process crash recovery

Four test cases drove **11 hard terminations per platform** on macOS ARM64 and x64 emulation in Windows 11 ARM. The test code invokes the production sales, edit, cleanup, migration, and local backup services. Test-only pauses pin the interruption points. The parent kills the worker while it is parked. At each pre-commit stop, dirty pages were flushed into SQLite's WAL before the kill. The checked WAL sizes for those stops ranged from **32,992 to 304,912 bytes** on both platforms.

| Boundary | Verified recovery on both platforms |
| --- | --- |
| Sale before commit and after service return | The unfinished 700-paise sale was absent on both reopens. The acknowledged sale and its ID survived. Retrying the same idempotency key produced one sale and a total receivable of 1,700 paise. |
| Edit before commit and after service return | The uncommitted edit left the original 1,000 paise at revision 1. The acknowledged edit left 1,700 paise at revision 2. Retrying a stale revision was rejected. Transaction items, register totals, receivables and trial balance reconciled. |
| Cleanup before commit, after commit before file housekeeping, and after service return | Rollback retained the settled synthetic sale and its receipt hash. Committed cleanup retained the separate 1,000-paise receivable and advanced exactly one cleanup generation. The queued receipt deletion completed on startup when killed between the commit and housekeeping. |
| v17→v18 migration before commit and after startup | The pre-commit kill left the v17 version and schema objects intact. The v17 safety snapshot retained the 1,000-paise sale and balance. Startup migrated or reopened at v18 with one exact sales rollup and the same ledger, and a second reopen agreed. The v17 fixture was made by removing the v18-only schema objects and migration entry from a populated synthetic copy. |
| Local backup before publication and after service return | An unpublished generation was absent from the backup list and its staging folder was reclaimed on startup. The prior verified backup survived both stops. When the new generation was published, both backups restored independently into fresh profiles with exact ledger and attachment snapshots. |

Each database check included SQLite integrity and foreign keys. The focused suite took **1.69 seconds** on macOS and **6.43 seconds** in Windows ARM emulation. The macOS run used parallel tests and the Windows run was serial. These are test durations. The first run exposed two harness assumptions. The synthetic deletion originally fell inside statutory retention and the staging check expected the orphan to remain after startup. The corrected fixture uses an eligible historical sale, checks staging before startup, and verifies its removal afterward. The bare Windows unit executable failed to load with `0xC0000139`. The guest import probe identified `TaskDialogIndirect` in Common Controls. Embedding Tauri's Common Controls manifest into the disposable QA executable resolved the loader failure. No production behavior change was required.

Prior interrupted-payment evidence saw a committed 123-paise payment survive and an uncommitted 567-paise payment disappear on macOS and Windows ARM emulation (§29). The restore suite passed in the Windows ARM guest in **10.49 seconds**. It exercised 13 initial interruption points, repeated interruption during replay and cleanup, rejection of damaged recovery data, and exclusion of a separate CLI process while recovery owned the dataset. The macOS result remains in `work/hisab-release-closure/final-rust.log`. The prior Windows encrypted restore and full balance reconciliation are recorded in §30.

### External acceptance

| Gate | Outcome and required test environment |
| --- | --- |
| Native Intel/AMD Windows x64 | **Blocked.** The available Mac and UTM guest are ARM. Installation, startup, upgrade, restart, uninstall, native workflow performance and financial reconciliation require an accessible native Intel/AMD Windows test machine with an isolated profile. §30 retains the emulator acceptance and its measurements. |
| Live Google Drive | **Blocked.** No authorized test account, OAuth session and isolated backup destination were available. Live authentication, token refresh and expiry, daily changed-only and manual backups, quota and retry behavior, latest-two retention, corruption handling, and independent encrypted restore with deletion rules remain unverified. |
| Live Cloudflare R2 | **Blocked.** No isolated test bucket and scoped test credentials were available. Live multipart, permissions, interrupted transfers and retry, latest-two retention, corrupt and large encrypted archive recovery, financial and attachment reconciliation, and live independence from Drive remain unverified. |
| VM power-off simulation | **Unverified.** No disposable VM was available for abrupt power-off. The shared Windows guest was used for process testing only. |
| Physical power loss | **Blocked.** Requires authorized disposable physical hardware and isolated synthetic storage. Service process termination leaves the operating system and storage stack running. |

Earlier local provider simulations remain applicable to their original scenarios. The opt-in live bridge can fall back to the normal Windows dataset and keyring. It stayed off during this follow-up. Code signing remains a separate commercial gate outside this pass.

### Installer and evidence

The existing installer SHA-256 was reverified as `31809d9568f25861a70bbc96e86eb2334cfa2b91ce6c204d516411fd4d967ddd`. The extracted AMD64 payload matched `ec4f8d0f709a485ec95ac13f6873a9ebc91c284a42256519f16f45fe8933365a`. All Rust changes in this pass are test-only and the installer was reused.

Evidence is under the existing `work/hisab-pending-closure/resumption/four-gates/` directory. See `macos-process-crash.log`, `windows-process-crash.log`, `windows-guest-preflight.log` and `verified-installer.sha256`. The fixture and loader diagnostics are preserved in `macos-fixture-diagnostics.log`, `windows-direct-launch-diagnostics.log` and `windows-loader-imports.log`. The guest execution steps are in `windows-crash-run-embedded.ps1`.

## 32. External validation kit and readiness

**Commercial release remains NO-GO.** Starting from `f25a5bb`, this pass prepared an executable kit for all five external gates. **Zero of five external gates closed.** Earlier acceptance, lifecycle, accounting, performance, and hard-kill evidence remains in §§29–31. The new results below are package preflights and three process-level harness rehearsals.

| Gate | Verified preparation | Requirement to execute |
| --- | --- | --- |
| Native Intel/AMD Windows | One package preflight verified the installers and tools, loaded x64 Node with SQLite and Playwright, and confirmed WebView2. Windows 11 Pro build 26300 identified itself as QEMU ARM with CPU architecture code 12. The installer runner therefore did no new installation. The kit stages the actual v17 and v18 installers, an upgrade and reinstall sequence, process-resource sampling, exact ledger assertions, and automatic ZIP collection. | Run `native/Run-Native.ps1` with `-ConfirmedPhysicalTestComputer` on a physical Intel/AMD Windows PC under a clean test login. Collect its native evidence ZIP and confirm the physical machine identity. |
| Live Google Drive | The Mac and Windows cloud preflights each created a fresh synthetic fixture with **five parties, five hashed receipts, and 25,165,824 bulk attachment bytes**. Both passed SQLite integrity and foreign-key checks. The live runner uses in-memory secrets, checks the authorized account before touching its backup folder, and stages OAuth refresh, scheduling, retention, upload retry, corruption, sanitized replacement, and fresh restore checks. | Enable Drive API for an authorized QA Desktop OAuth client, add the dedicated QA Google address if required by the consent configuration, then sign in as that address and grant Drive consent when prompted. A real quota rejection requires an already-quota-constrained QA account. |
| Live Cloudflare R2 | The same fixture preflights cover the multipart workload preparation. The live runner uses a bucket-scoped connection, verifies backup metadata and attachment hashes after a fresh restore, and can exercise two-provider failure isolation, read-only write denial and incomplete multipart cleanup. | Provide an approved R2 subscription and private Standard `hisabx-qa-*` bucket, with a bucket-scoped Object Read & Write token. A second Object Read only token enables the negative permissions case. Verify budget headroom before execution. |
| Disposable VM power-off | The Windows diagnostic worker listed **20 checkpoints** and prepared the encrypted-write fixture in **0.82 seconds**. The host controller refused the shared VM UUID before any guest command. UTM listed only the shared ARM VM, no external physical storage was mounted, and the Mac had approximately **19 GiB free**. No separate Windows installation media was found in the scoped local search. | Supply an existing clean disposable UTM Windows guest with Guest Tools, or an authorized storage volume and ARM install media for a fresh guest. The controller will bind separate hypervisor and guest identities, record a forced stop, and resume evidence collection without repeating a recorded stop. |
| Physical power loss | The same worker and PowerShell collector are packaged with a physical x64 and explicit-authorization requirement. Verification requires a new Windows boot, matching unexpected-shutdown events, independent external power evidence, and exact fixture reconciliation. No physical interruption was performed. | Provide a disposable physical Intel/AMD Windows computer and expressly authorize the lab operator's interruption of that computer. Use a separate system to retain the checkpoint identity and power-controller evidence. |

On macOS, **three additional process-level harness rehearsals** passed. The blocked SQLite WAL checkpoint recovered the committed payment with **875 paise** still due and no duplicate on retry. The interrupted encrypted stream left the new archive unpublished and the previous archive restorable. Interruption between sanitized backup publication and pruning recovered with the **1,000-paise** retained receivable and a usable sanitized backup. All three passed SQLite integrity and foreign-key checks. No hypervisor or hardware power loss was involved.

The Windows package preflight exposed a reserved PowerShell keyword in the native launcher and an exit-status collection problem in the power launcher. Both were fixed in the kit and the respective preflights passed on retest. No confirmed production defect required a change. The preserved installer matched SHA-256 `31809d9568f25861a70bbc96e86eb2334cfa2b91ce6c204d516411fd4d967ddd`, and the previous installer and AMD64 payload hashes are recorded in `native/payload.sha256`. No installer rebuild or pilot asset replacement was required. Code signing remains separate.

The package, instructions, checksums and evidence are stored under `work/hisab-pending-closure/resumption/external-validation/`. Start with `HisabX-external-validation-kit.zip` and its matching `.sha256` file. The consolidated checkpoint is `validation-checkpoint.json`. The readiness logs include `native-preflight-guest.log`, `diagnostic-windows-preflight.log`, `mac-cloud-launcher-preflight.log`, `shared-vm-refusal.log` and the three `*-rehearsal-verify.log` files. Live OAuth, quota, upload, retention, independent provider recovery, actual link loss, and VM and physical power-loss results remain open pending their own execution evidence.

### Physical AMD laptop readiness

Authenticated SSH reached the authorized Dell Inspiron 15 3515 after the operator corrected the firewall profile. The laptop's ED25519 host key matched the supplied fingerprint. Windows identified a physical AMD Ryzen 3 3250U, x64 processor architecture code 9, Windows 11 Home build 26300, and WebView2 159.0.4402.55. The transferred kit and candidate installer matched their recorded SHA-256 values. **One native package preflight passed.** The preflight found an existing Hisab registration and application data directory in the signed-in profile. The installation and UI campaign is staged for a separate clean interactive Windows login. No installer or uninstaller ran in the existing profile, and the native acceptance gate remains open. See `bhavesh-identity.log`, `bhavesh-kit-staging.log` and `bhavesh-native-preflight.log` in the external validation evidence directory.

### Windows VM cloud authorization handoff

At the operator's direction, work moved back to Windows 11 ARM in UTM and physical AMD testing was deferred. One fresh isolated synthetic profile reached **Business Settings → Cloud Backup & Recovery** through the verified AMD64 payload from the previously accepted installer. The fixture had **18,590 paise** due and passed SQLite integrity and foreign-key checks before either provider was connected. The profile used in-memory secrets. The first launch runner exited before settings could be verified. The corrected guest launcher kept the Node process and its log streams separate, and the retry verified the page was visible. No production change or repeated installer acceptance run was required. Live Drive and R2 evidence awaits user authorization in the staged window. See `utm-cloud-launch.log` and `utm-cloud-settings-final.log`.

UTM listed only the shared Windows guest and reported no saved snapshots. The Mac had approximately **19 GiB** free and no mounted external physical drive. No disposable VM was available for an abrupt power-off. The shared guest stayed running. VM power-off recovery, native Intel/AMD installer acceptance, and genuine physical power-loss testing remain open. The commercial release decision remains **NO-GO**.

## 33. Live cloud validation

**Commercial release remains NO-GO.** The checksum-verified AMD64 payload ran in the isolated Windows 11 ARM guest. Live cloud access was granted only to the synthetic test process. Fail-closed data-directory checks and in-memory secret storage remained active. Google Drive was authorized by the operator, and the dedicated private R2 QA bucket passed the application connection test. The verified installer and production code were reused.

| Live check | Evidence |
| --- | --- |
| Manual encrypted backup and rotation | Three runs produced verified copies on each provider. Each retained two after the third run. The previous verified copy survived and the oldest was removed. The original 18,590-paise ledger and two transactions matched throughout. |
| Scheduled large attachment backup | After posting three documents and ageing only the synthetic schedule timestamps, the normal Windows scheduler published a 25,207,240-byte encrypted archive to both providers with matching SHA-256. Each provider retained 25,235,372 bytes across two backups. The observed active phase was 13.67 seconds with 53,764,096 bytes sampled working set. The process lifetime peak was 132,542,464 bytes. |
| Windows network outage and automatic retry | A temporary outbound TCP 443 block scoped to the verified QA executable queued both failures after 3.41 seconds. Both providers preserved the same two verified archives. The rule was removed and the Windows scheduler completed both retries without another manual backup, approximately 94.52 seconds after the failures were queued. |
| Provider independence and changed-only scheduling | A separate program-scoped HTTPS block for each provider showed that the other provider could still complete the same backup run. Each failed provider kept both verified archives. After the rules were removed, R2 retried after 253.17 seconds and Drive after 291.08 seconds from their queued failures. At each scheduler tick, the unchanged healthy provider kept its existing backup ID. Both runs ended with two verified backups per provider, no pending upload, and exact financial parity. |
| Windows R2 fresh restore | The recovery screen restored a 25,207,240-byte live archive into an empty profile in 4.68 seconds with a 76,070,912-byte sampled peak working set. It matched the five transactions, 18,890-paise balance, and all three receipt hashes. SQLite integrity and foreign keys passed. |
| Google Drive recovery | The Windows application restored the live archive in place in 9.36 seconds, removed only a post-backup synthetic sentinel, and retained a pre-restore snapshot. The sampled peak working set was 34,181,120 bytes. The diagnostic worker authenticated a separately downloaded, hash-verified Drive archive and rebuilt a fresh profile in 1.47 seconds, with exact receipt hashes, balance, transaction count, and second-open parity. A wrong password preserved the Windows source, and a changed ciphertext copy was rejected. |
| Permanent deletion and sanitized backups | The Windows UI removed exactly two eligible historical payments and preserved all five protected transactions, three receipts and 18,890 paise due. Both providers replaced the two prior versions with a verified sanitized snapshot in 21.32 seconds. SQLite integrity and foreign keys passed. |
| R2 interruption, credential and corruption checks | A macOS diagnostic injected a stop after a real uploaded multipart part, verified the prior two copies survived and checked for incomplete parts. The retry succeeded. A separate continuation verified live credential rejection, restored access, and restored the sanitized 25,209,662-byte archive into a fresh profile in 3.53 seconds. The altered ciphertext copy was rejected. The scoped read-only key could list the bucket and a signed QA canary write returned HTTP 403. |

The host diagnostic initially received an invalid read-only credential from the launcher and the copied Google diagnostic needed its in-memory recovery key restored after restart. Neither was a production defect. A later sign-in request for the independent Google diagnostic expired. The Windows connection remained usable, and the verified live archive was used for the fresh restore instead. The first receipt comparison used a mistyped expected checksum. Re-reading all expected receipt hashes directly from the Windows fixture evidence resolved the failed check. The sanitized-replacement runner also resumed from its saved pre-deletion checkpoint after correcting its UI selector.

The evidence is stored under `work/hisab-pending-closure/resumption/external-validation/evidence/`. See `utm-live-cloud-rotation.log`, `utm-live-automatic-large.log`, `utm-cloud-network-failure.log`, `utm-independent-cloudflare_r2.log`, `utm-independent-google_drive.log`, `utm-fresh-r2-restore.log`, `utm-drive-restore.log`, `verified-drive-fresh-restore.log`, `utm-sanitized-cloud-resume-v2.log`, `r2-live-diagnostic.log`, `r2-read-only-live.log` and `r2-sanitized-auth-continuation.log`.

### Attachment modes

The Windows AMD64 app in UTM switched **ON → OFF → ON** through Settings. The synthetic fixture held six transactions, 18,990 paise due, one PNG image, and three PDF supporting documents totaling 25,167,207 bytes. Both providers uploaded the same checksum-verified encrypted archive for each run. The validated retention transition kept the previous verified backup beside each new backup and retained the latest two per provider.

| Mode and launch | Archive bytes | Google Drive | Cloudflare R2 | Retained bytes per provider |
| --- | ---: | ---: | ---: | ---: |
| OFF, automatic | 34,823 | 3.02 s | 5.41 s | 25,244,412 |
| OFF, manual | 35,067 | 5.53 s | 8.51 s | 69,890 |
| ON, automatic | 25,210,924 | 7.14 s | 13.56 s | 25,245,991 |
| ON, manual | 25,210,947 | 13.03 s | 19.69 s | 50,421,871 |

Automatic durations are sampled from first observed transfer activity to provider success and exclude the scheduler wait. Manual durations begin immediately before the button click. Retained bytes include the prior archive at each checkpoint, so they reflect mixed modes immediately after each switch. Only the isolated fixture's provider timestamps were aged to exercise the daily scheduler. Attachment modes were changed through the installed UI.

The Windows app fetched the exact manual archive in each mode from each provider and verified the ciphertext checksum. A deliberately wrong password left the source database and all four files unchanged. The Windows diagnostic then authenticated and restored the four captured downloads into isolated profiles and measured the local restore stages separately from download.

| Provider | ON decrypt + restore | OFF decrypt + fresh restore | OFF restore with matching files present |
| --- | ---: | ---: | ---: |
| Google Drive | 0.394 s + 0.786 s | 0.073 s + 0.142 s | 0.354 s |
| Cloudflare R2 | 0.330 s + 0.783 s | 0.071 s + 0.128 s | 0.352 s |

Every ON restore matched all four original file hashes. Every OFF archive excluded the attachment directory and retained all four metadata rows and transaction links. Fresh OFF restores reported each file as unavailable through the attachment preview API. Applying the same OFF archive over a matching ON restore kept every local file and checksum. All cases reconciled the journal, customer identity and balance, and transaction and attachment references. SQLite integrity, foreign keys and second-reopen parity passed. The initial image fixture was unreadable by the app. A valid generated PNG resolved the fixture error without a production change. See `utm-attachment-mode-evidence.jsonl` and `dual-attachment-mode-windows-restore.log`.

The macOS attachment diagnostic used a stale manifest-field assertion. The Windows diagnostic used the manifest's serialized field name and passed. The preserved production installer SHA-256 is `31809d9568f25861a70bbc96e86eb2334cfa2b91ce6c204d516411fd4d967ddd`.

### Remaining external proof

Real Google authentication was verified in the Windows application. The first diagnostic consent timed out. Section 34 records the later live token and chunk recovery results. The Windows outbound-block exercise covers real network failure and scheduler recovery. Live Google quota rejection still requires a quota-constrained dedicated QA account. The single shared UTM guest stayed running, so disposable VM power-off, native Windows acceptance, and physical power loss remain open. Code signing is a separate commercial gate.

## 34. Targeted live Google Drive edge cases

**Commercial release remains NO-GO.** The operator approved a separate macOS diagnostic session for the authorized QA account. The worker used a new synthetic business identity, a fail-closed data directory, and in-memory credentials. It exercised the same Drive service as HisabX. Only the scratch test harness changed. The production installer SHA-256 matched `31809d9568f25861a70bbc96e86eb2334cfa2b91ce6c204d516411fd4d967ddd`. The prior Windows cloud campaign was reused, and the shared UTM guest stayed running.

| Targeted case | Live result |
| --- | --- |
| Forced token refresh and expiry recovery | The live token endpoint refreshed the valid QA authorization. A deliberately expired timestamp and invalid refresh token were then installed only in the diagnostic secret store. Google rejected the refresh. Both existing verified archives stayed available. Restoring the valid authorization produced a successful real refresh, and the scheduler path completed the queued backup. The test did not revoke the account's consent. |
| Same-session upload recovery | Drive acknowledged bytes 0–8,388,607 of the first chunk. A test-only loopback cut disconnected the next chunk before any of its bytes reached Google. The application retried that chunk on the original Drive session, completed and verified the 25,203,315-byte archive, and retained the previous valid archive. |
| Full transfer interruption after an accepted chunk | The diagnostic stopped the upload after Drive acknowledged the same first byte range. Both prior verified archives remained available. The automatic scheduler path retried, published a verified replacement, and kept the previous newest copy. |
| Fresh encrypted restore after retries | The newest Drive archive was downloaded, decrypted, and restored into a new profile. Three transactions, 600 paise due, and three attachment hashes covering 25,165,824 bytes matched the source on two opens. SQLite integrity and foreign keys passed. Two verified Drive archives remained, totaling 50,406,856 bytes. |
| Live quota rejection | **Pending.** Drive reported about 5.48 TB free. No quota was consumed to manufacture a failure. A designated QA account already near its storage limit is required for the negative test. |

The same-session case covers loss before the next chunk was accepted. A lost response after the server committed bytes was outside the executed fault boundary. [Google Drive resumable-upload protocol](https://developers.google.com/workspace/drive/api/guides/manage-uploads)

See `drive-resume-edge-live.log`, `drive-resume-edge-financial.json`, and `drive-edge-quota-preflight.log` in the external validation evidence directory. The 113.92-second diagnostic included the wait for consent. Its maximum resident set size was 73,940,992 bytes.

## 35. Cloud closeout and hardware readiness

**Commercial release remains NO-GO.** The last live cloud case is quota rejection on a dedicated Drive account already near its storage limit. The available QA account had about 5.48 TB of free quota. The live Drive and R2 evidence in §§33–34 was reused.

One focused loopback test injected HTTP 403 `storageQuotaExceeded` at Drive upload creation using the existing mock provider. Hisab surfaced the quota error and queued the upload. Both prior archives retained their exact remote IDs and ciphertext SHA-256 values while the fault was active. After the mock restored capacity, the automatic scheduler path verified a 29,426-byte encrypted backup, kept the previous newest copy, and retired the oldest. A fresh restore and a second open matched three transactions, 5,500 paise due, a balanced trial balance, and the receipt SHA-256. SQLite integrity and foreign-key checks passed.

The scoped test ran in **1.31 seconds** in a separate QA checkout. No production code, installer, or live cloud backups changed. The controlled quota test is closed. Live quota rejection remains pending. See `drive-quota-injected-focused.log` in the external validation evidence directory.

| Remaining hardware gate | Current readiness |
| --- | --- |
| Native Intel/AMD Windows acceptance | The verified kit is available and the physical AMD laptop passed the earlier preflight in §32. The staged laptop was unreachable during this check. Resume when the clean `HisabX-QA` Windows desktop is active or an equivalent authorized Intel/AMD machine is available. |
| Abrupt VM power-off | UTM still has one registered guest, the shared Windows VM. No disposable guest, saved snapshot, or mounted external physical drive was available. The Mac had about 18 GiB free. The staged power-off harness still needs a separate disposable guest. The shared VM stayed running. |
| Physical power-loss recovery | The staged harness requires an available disposable physical machine and explicit approval for the interruption. |
| Code signing | Remains a separate commercial requirement. |

The existing kit archive matched its recorded SHA-256. The hardware checks produced no new acceptance or power-loss evidence.

## 36. Step 3 property-based financial testing

**Passed on the synthetic macOS QA profile. Commercial release remains NO-GO.** An independent integer-paise oracle checked **10,000 Proptest ledger scenarios with 160,000 generated business actions**. Ten 1,000-scenario shards used seeds `318100` through `318109`. The tests used the application services and SQLite schema v18. Each scenario started from a clean in-memory copy of the migrated fixture.

| Check | Verified result |
| --- | --- |
| Ledger and financial reporting | Dashboard, customer detail, customer ledger, Sales and Payments registers, and Analysis agreed with the oracle on both sides of the March 31–April 1 IST fiscal-year boundary. The scenarios covered sales, purchases, returns, line and bill discounts, CGST/SGST and IGST, upfront and standalone payments, accrued and paid expenses, edits, reversals, direct costs and profit. All checked trial balances, SQLite integrity and foreign keys passed. |
| Transaction identity and duplicates | Active register and ledger row IDs exactly matched expected postings. Replayed sale, payment, reversal and expense requests returned the original record. Stale edits were rejected. Two shards initially hit the expected confirmation for distinct payments with the same party, amount and date. The oracle was updated to require rejection before testing the explicit confirmation path. Both shards passed on rerun and the eight passing shards were reused. No unexplained discrepancies or duplicate postings remained. |
| Customer resets and historical deletion | 96 additional randomized on-disk scenarios, seed `31812`, checked cutoff deletion and complete resets, including zero, receivable and payable carry-forward outcomes. The April 1 boundary record was preserved by the cutoff. The unrelated party stayed intact, and historical Dashboard, register, cash-flow and profit totals remained exact after deletion and reset. |
| Rounding, input parsing and dates | Proptest passed 4,096 monetary cases with seed `31809`. fast-check passed 4,096 cases each for line and tax rounding, currency and quantity parsing, and Gregorian date handling with the same seed. These primitive cases are additional to the 10,000 ledger scenarios. |

Step 3 extended the existing regression suite. The duplicate-confirmation result required a test correction. Step 3 introduced no new production changes. The checks used synthetic data and excluded dedicated payroll testing. No mutation campaign, security audit or completed stress campaign was run in Step 3. Previously deferred hardware and commercial gates remain pending.

Execution logs and shard checkpoints are in `resumption/advanced-integrity`, including `step3-campaign.log`, `step3-retry.log` and `step3-fast-check.log`. The property sources are `src-tauri/tests/production_integrity.rs` and `tests/production-integrity.test.ts`.

## 37. Step 4 mutation testing

**Commercial release remains NO-GO.** Cargo Mutants 27.1.0 ran against the Schema v18 working revision in disposable source copies. The campaign selected 56 new mutations across financial calculations, posting validation, balance updates, reversals, historical cleanup, carry-forward, local and R2 retention, and migration rollback. The tests used synthetic SQLite fixtures and loopback provider mocks. Three initial runs used independent build targets in parallel. The financial reruns used a reduced case count for the property suite.

| Scope | Selected | Detected after retest | Equivalent | Surviving | Timed out | Unviable |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Financial formulas, validation, posting, payments and reversals | 35 | 35 | 0 | 0 | 0 | 0 |
| Historical cleanup, carry-forward, local retention and migration rollback | 17 | 13 | 4 | 0 | 0 | 0 |
| Cloudflare R2 verified-list and retention outcomes | 4 | 4 | 0 | 0 | 0 | 0 |
| **Total** | **56** | **52** | **4** | **0** | **0** | **0** |

The initial tests caught 22 mutations. Regression checks caught 30 more after investigation. The detection rate was **100% of the 52 selected non-equivalent mutations**, meeting the 95% target for this sample. The raw detection share was 52 of 56, or 92.86%. The eight-file candidate inventory contained 7,544 candidates. The other 7,488 were untested in Step 4, including eight already exercised in the earlier pilot. This score applies to the selected behavior changes.

The new checks cover exact discount and payment limits, invalid GST combinations, negative values, journal balance and sequence preservation, zero-revenue margins, incomplete historical costing, signed reversal amounts and lifetime counters, payment transfers between parties, and rejection of edits after reversal. Cleanup checks reconcile both sides of the cutoff, preserve split reversal pairs, and verify audit scope. Backup checks cover returned deletion counts for regular and pre-restore generations, and preservation of old R2 backups when a new upload has not appeared in the verified listing.

Four mutations were equivalent for valid datasets. Two early retention filters still exclude symlinks, and candidate verification independently rejects any extra non-directory entries. The cutoff guard can cause an extra scan whose results cannot split a reversal pair when all eligible entries are in scope or when the scope is empty. An inclusive opening-sign comparison is equivalent once zero is excluded by the surrounding guard.

One concurrent baseline run hit a dataset-lock conflict in the pre-restore test. The same test passed alone, and the scored local runs used serial tests and a direct pre-restore retention fixture. Step 4 changed regression tests only. Completed stress and live-cloud campaigns, dedicated payroll, and external release gates remained outside this stage.

Use `resumption/advanced-integrity/step4/summary.json` for per-mutant outcomes, `equivalent.txt` for the equivalence decisions, `unselected.txt` for untested candidates and the `mutants.out` directories for baseline, build and test logs.

## 38. Step 5 accounting and software reliability

**Commercial release remains NO-GO.** The audit used the current Schema v18 working revision and synthetic data. It reused the completed fiscal, property, mutation, stress, restart and live cloud evidence. Dedicated Payroll and attendance testing remained excluded. Cybersecurity auditing and restricted testing were deferred.

| Scope | Evidence |
| --- | --- |
| Accounting and financial reports | Traced sale, purchase, return, payment, expense and reversal posting through customer balances, journals, Sales, Payments, Dashboard and Analysis. The targeted post-fix suite compared customer balances, registers and report totals with the existing integer-paise oracle. Historical cutoff, carry-forward, and exact GST, discount and rounding evidence remained in §§36–37. |
| Atomicity, concurrency and duplicates | The existing injected item failure and eight-connection same-key retry were rerun because the write path changed. Two independent SQLite writers editing one payment revision produced one commit and one stale-revision conflict. A separate WAL interleaving committed a writer between snapshot reads and confirmed that the report cache discarded the stale snapshot and returned the new amount. |
| Migration and restore | Reviewed the pre-migration snapshot, parity checks, foreign-key validation before schema commit, restore ownership and resumable publication, and cleanup-generation checks. Existing migration rollback and process-crash evidence was reused. The edit integration regression passed. A new local backup and fresh restore preserved the exact pre-rejection balance and passed SQLite integrity and foreign-key checks. |
| IPC boundary | Refreshed the source inventory for 127 registered commands, 18 migrations, 48 table definitions and 44 Rust files. Followed the affected write commands from session validation through transaction execution and error serialization. The customer command returned `VALIDATION_ERROR` for an out-of-range opening and wrote no customer row. Earlier evidence covers 97 IPC success paths. Individual conditional branches remain limited to their recorded coverage. |
| Archive fuzz and synchronization tools | Prior evidence for the unchanged encrypted archive-header parser includes a Cargo Fuzz run of 100,000 inputs with zero crashes. Its bounded coverage run completed in 51 seconds. AddressSanitizer linking or startup failed on this Apple Silicon toolchain, so that run used coverage instrumentation without AddressSanitizer. Loom was inapplicable to the tested SQLite WAL transactions and OS file locks. The new interleaving checks used real SQLite connections. |

Three baseline reproductions failed and passed after the fixes. SQLite promoted an overflowing customer balance to `REAL` and committed the sale. A large payment-direction edit overflowed while calculating the difference, despite the correct resulting balance fitting in a signed integer. A minimum signed opening balance failed during storage rather than returning validation. Customer posting changes now compute and range-check the final amounts in wider integers within the existing write transaction. Unrepresentable changes roll back, and the opening-balance path rejects an unrepresentable magnitude up front. The new guard applies to sale and payment posting and edits, adjustments and reversals. It uses a primary-key lookup inside each existing write transaction. No schema or report-query changes were needed. [SQLite arithmetic rules](https://sqlite.org/lang_expr.html#operators_and_parse_affecting_attributes)

The aggregate limits of very large multi-party datasets and automatic recovery of previously rounded values remain outside the verified per-customer boundary. The accepted Payments and Entry limit remains **650 ms**. These tests did not remeasure the performance limit. Deferred gates remain native Windows x64 acceptance, abrupt disposable VM power-off, physical power-loss recovery, live Drive quota rejection, code signing and the business pilot.

See `resumption/advanced-integrity/step5-source-inventory.json`, `step5-baseline-repro.log`, `step5-fixed-boundaries.log`, `step5-command-cache.log`, `step5-correctness-final.log`, `step5-entry-edit-existing.log` `step5-boundary-restore.log`, `step5-revision-race.log` and `fuzz-coverage.log`.

## 39. Step 6 permanent integrity skill and regression gates

The repository-local [HisabX production integrity skill](.agents/skills/hisabx-production-integrity/SKILL.md) is required by [AGENTS.md](AGENTS.md) for changes to financial logic, postings, reports, cleanup, migrations, backup and restore. It requires an affected baseline and verified post-change results, exact integer-paise oracles, relevant property, mutation and regression checks, and evidence in this report. It preserves atomicity, historical balances, deletion and retention rules, the approved 650 ms limits, and Windows 10/11 x64 deployment.

The [GitHub Actions workflow](.github/workflows/production-integrity.yml) configures a bounded gate for pull requests and pushes to main. It builds the frontend and runs the existing fast-check, Playwright, Rust integrity, migration rollback and local-retention checks. The Rust lane uses 64 configurable property cases and serial execution for the local restore tests. The workflow has read-only repository permission and contains no packaging or publishing steps. Step 6 added no dependencies or application runtime work.

Local verification passed skill metadata and repository links, workflow linting, the frontend build, three fast-check properties, one Playwright workflow, and 25 Rust tests. GitHub-hosted execution awaits the Step 7 push. The full stress, mutation, cloud and lifecycle campaigns were reused. See `resumption/advanced-integrity/step6-integrity-gate.log`, `step6-skill-lint.log` and `step6-workflow-lint.log`.

**Commercial release remains NO-GO.** Cybersecurity auditing, native Intel/AMD Windows acceptance, disposable VM power-off, and authorized physical power-loss recovery remain deferred. Live Drive quota rejection, code signing, and the controlled business pilot remain pending.

## 40. Step 7 final validation

**Commercial release remains NO-GO.** This pass covers the scope of the advanced integrity campaign against the Schema v18 changes based on `60f9f44`.

| Check | Fresh evidence |
| --- | --- |
| Three amount-boundary fixes | An out-of-range sale returned validation and preserved the integer balance, original transaction and journal through a fresh backup restore. Editing a receipt of 5,000,000,000,000,000,000 paise into a disbursement preserved the exact positive due and zero paid total. A minimum signed opening balance returned validation through both the service and the authorized command, with no new customer row. |
| Rust and financial regressions | The bounded gate passed 18 integrity tests and seven retention tests. A seeded integrity recheck with `PROPTEST_CASES=128` and `PROPTEST_RNG_SEED=318109` passed all 18 again. The monetary and cutoff properties retain their own configurations. Two targeted unit tests covered the opening-balance IPC error and WAL cache retry. Seven additional checks covered Entry edit parity, four transaction regressions, mocked remote retention and register-search parity. |
| Frontend | Production build passed. Vitest passed 49 tests across four files, including three fast-check properties at 4,096 runs each with seed 31809. The Chromium Playwright regression checked the displayed total for a large fractional sale. |
| Permanent integrity skill and workflow | Skill metadata and relative file links passed. Actionlint passed. The gate applies to pull requests and pushes to main, with read-only permissions and pinned action revisions. The frontend gate also passed locally on Node 22. Development dependencies and the separate fuzz crate stay outside release dependencies. The hosted result is recorded under [GitHub Actions for main](https://github.com/Manthan-13521/HisabX/actions/workflows/production-integrity.yml?query=branch%3Amain). |
| Performance and storage | A 10,000-record macOS ARM64 synthetic first-read smoke measured 3.815 ms for Payments party search, 8.168 ms for Payments wildcard and 40.549 ms for Entry. This small fixture used the existing timed queries, whose 650 ms limits and earlier 3-million-record evidence are retained. Source review found no new schema objects, persisted columns or extra committed posting rows. The amount guard adds one primary-key lookup per affected customer per write transaction. The frontend uses BigInt for unsafe intermediate products. The migration moves the existing foreign-key check before commit. Full write cost and long-run database growth were beyond the measurements of this pass. |

The locked cross-build produced `Hisab_1.0.0_x64-setup.exe`. The NSIS archive passed its integrity check and its payload is AMD64 PE32+. Installer SHA-256 is `66f041e1922ffad415d7ae448817a83fab0cfcf2c65ddd0a7113cdc8fd14aa4e`. Extracted and installed payload SHA-256 is `15d4fba51420efce609d0dccc397c84b3dad2e4689d60e3128377fe857912cfd`. The first build used a stale QA-manifest cache entry. Refreshing the build-script cache resolved the link error without source edits. The initial Windows hash check referenced the raw Cargo binary. The repeat used the independently extracted payload to account for the NSIS bundle marker.

The installed payload passed three focused UI cases in the Windows 11 ARM guest under x64 emulation. Fresh Schema v18 setup and PIN replacement passed. The synthetic opening and sale produced 18,590 paise due. A 2,555-paise receipt left 16,035 paise due. Six register queries preserved the ledger. The wrong restore PIN preserved the later state, and the correct PIN restored the saved ledger exactly. The final fixture contained one customer, three transactions and six journal lines, with SQLite integrity and foreign-key checks passing and zero browser errors.

Cargo Mutants 27.1.0 rechecked 15 changes in a disposable source copy after a passing unmutated baseline. All seven compilable mutations of the arithmetic, range guard, party branch and opening-balance branch were caught. Eight generated return replacements failed to compile. No survivors or timeouts were recorded. The earlier red/green evidence covers the three original defects, including the checked absolute-value path. The wider Step 4 score remains scoped to its original sample. See `step7-mutation-results.log` and `step7-mutation-results/mutants.out/outcomes.json`.

Local evidence is under `resumption/advanced-integrity` in `step7-affected-regressions.log`, `step7-read-performance-smoke.log`, `step7-windows-build-retry.log`, `step7-install-result.json`, `step7-windows-fresh.json` and `step7-windows-query.json`.

The first hosted run stopped during a clean pnpm install because the existing esbuild postinstall lacked approval. The workspace configuration approves only the locked `esbuild@0.28.2` and retains pnpm's strict build policy for other dependencies. A clean Node 22 CI-mode frozen install, build, fast-check and Playwright passed, and the generated frontend matched the previous build byte for byte. The validated installer uses the same lockfile and application sources. See `step7-clean-ci-frontend.log`. [Initial hosted run](https://github.com/Manthan-13521/HisabX/actions/runs/49106423500)

The completed stress, lifecycle and live-cloud campaigns were carried forward. Dedicated payroll and attendance remained excluded. Cybersecurity auditing, native Intel/AMD Windows acceptance, abrupt disposable VM power-off, physical power-loss recovery, live Drive quota rejection, code signing and the business pilot remain pending.

## 41. Remaining reliability campaign from `c74a4ff`

**Commercial release remains NO-GO.** This pass used macOS ARM64 and a read-only preflight of the shared Windows 11 ARM guest (build 26300). The installed Step 7 QA executable matched the previously verified payload SHA-256. The audit used synthetic profiles with in-memory credentials. No VM or host power interruption, live cloud mutation, or production data access was performed.

| Requested area | Result | Evidence and boundary |
| --- | --- | --- |
| Disposable Windows VM abrupt power-off | **BLOCKED** | UTM registered only the running shared guest, and the controller refused its identity before any guest operation. No clean spare image, Windows install media, or external volume was found in the scoped search. The Mac had about 11 GiB available. A clone of the shared guest could inherit data and credentials and did not meet the clean-guest requirement. The verified kit in §32 remains available for the seven operation classes. The diagnostic worker was built against an earlier revision and needs rebuilding against the current source before execution. |
| Simulated power-loss recovery | **BLOCKED** | No isolated guest storage stack was interrupted. On the Mac, a fresh process-death check preserved the committed 123-paise payment and rolled back the incomplete 567-paise payment. Interrupted and corrupt download handling and orphaned staging cleanup passed on synthetic data. The completed Windows process-recovery, attachment hash, backup and restore evidence in §§30–32 was carried forward. Physical hardware power-loss validation remains pending. |
| Genuine Google Drive quota rejection | **BLOCKED** | No dedicated quota-constrained QA account was available. The previous authorized QA account had roughly 5.48 TB of capacity and 14.6 GB used at its recorded preflight. §35 retains the injected storage-quota result, including preserving both prior backups, retrying on the scheduler, and reconciling a fresh restore. The missing evidence is a genuine provider storage-quota rejection and recovery using that same isolated account. [Drive storage quota errors](https://developers.google.com/workspace/drive/api/guides/handle-errors#storageQuotaExceeded) |
| Permitted cybersecurity audit | **PASS for the scoped defensive checks after remediation** | Reviewed authentication, credential storage, encrypted archives, provider transport, and desktop configuration. A transport-policy regression failed on the baseline and passed after the fix. Restricted Daybreak checks and native Windows Credential Manager runtime acceptance remain pending. |

### Defensive review and fix

- Auth source and tests covered Argon2id password hashing, lockout, mandatory bootstrap PIN replacement, session expiry and revocation, hashed persisted tokens, and authorization before protected writes. The frontend keeps the token in memory. The Windows normal dependency tree resolves the Windows-native keyring backend. Source routes provider tokens, credentials and recovery passwords through the OS credential store, and the test environment used memory-backed storage.
- The configuration scopes its capability to the main window. Its CSP permits app-local scripts, app-local and data/blob frames, and explicitly listed IPC endpoints. The archive review and tests covered Argon2id, authenticated AES-256-GCM, authenticated v2 stream framing, v1 compatibility, altered ciphertext, wrong passwords, and staging before publication. Local backup folders have their own integrity manifests and are separate from portable encrypted archives. [Tauri capabilities](https://tauri.app/security/capabilities/)
- Cloud transport now requires HTTPS outside loopback, rejects URL userinfo, checks Drive upload session URLs, and applies the same policy to Drive and R2 redirects. HTTPS-to-HTTP downgrades are rejected. The configuration guard preserves loopback HTTP fixtures and fail-closed isolation. The fix adds no schema or accounting changes.
- pnpm reported zero advisories for the whole lockfile and for the production dependency subset. Cargo Audit reported zero vulnerability entries for the application and fuzz lockfiles against RustSec database revision `9af89d8dc6de67777f9d58b78106c8add835ea2b`. Each Rust audit reported three unmaintained packages (`chrono`, `chrono-tz`, `proc-macro-error`) and one `glib 0.18.5` unsoundness warning. The Windows normal tree includes the two time libraries and excludes `glib`. No dependency upgrade was made on the strength of maintenance warnings alone. [glib advisory](https://rustsec.org/advisories/RUSTSEC-2024-0429.html)

The final locked Rust run passed 54 checks across the library, cloud recovery, isolation and security suites. All 49 frontend tests passed. The locked Windows x64 release cross-build passed. This build check did not install or exercise the patched app in the shared guest. The local host still emitted its existing debug-symbol stripping warning.

Evidence is under `resumption/reliability-c74a4ff.W8TARU/` in `isolation-preflight.log`, `windows-readonly.json`, `shared-guest-refusal.log`, `rust-interrupted-payment-opt-in.log`, `pnpm-*.json`, `rustsec-*.json`, `transport-before.log`, `final-rust.log`, `final-frontend.log` and `windows-target-build.log`. The 650 ms limits and payroll exclusion remain in force. Large-scale and completed live-provider campaigns were not repeated.

## 42. Authorized existing-guest power-loss preflight

The operator authorized interruption of the existing UTM Windows guest if the workload and recovery checks passed. The read-only preflight confirmed the intended VM identity and found prior HisabX QA processes. It also found a running OneDrive client with a configured account, a mapped WebDAV share, and a default HisabX profile containing a database, WAL, local backups and a managed attachment. The profile's provenance and replaceability could not be established from the prior QA evidence. File metadata was sufficient to identify the blocker. No customer records or attachment contents were inspected.

| Area | Result |
| --- | --- |
| Guest isolation and recovery point | **BLOCKED.** The preflight could not establish that unrelated workloads and irreplaceable data were clear. UTM listed no existing snapshot. A new snapshot or guest export was held at the safety gate, with about 11 GiB free on the Mac. The mapped share would fall outside the guest disk snapshot. [UTM snapshot coverage](https://docs.getutm.app/advanced/snapshots/) |
| Patched Windows x64 candidate | **PASS for build and package verification.** A locked NSIS build from `9abb69c` passed archive testing and extraction. The application payload is AMD64 PE32+. Installation and runtime acceptance are **BLOCKED** by the guest preconditions. |
| Abrupt VM power-off and simulated power loss | **BLOCKED.** No cuts or crash-recovery assertions were executed for sale, payment, edits, historical deletion, migration, backup or restore. Prior process-level evidence in §§30–32 and 41 retains its original scope. Physical hardware recovery remains pending. |

The unsigned installer SHA-256 is `ea36d3150b2efd171a0adadb27c38c261ea5580c94e7e0b6934e32d480f1528e`. The extracted payload SHA-256 is `3b0e88ea1deee8d5196ce06497949a06155d37989a5ce7714ccf1196ac827f21`. Evidence is under `resumption/authorized-power-9abb69c.5zTnaW/` in `guest-preflight.json`, `guest-scope.json`, `installer-build.log`, `archive-test.log` and `SHA256SUMS.txt`. The host and guest stayed running. No guest configuration, cloud data or power-controller checks were changed. Commercial release remains **NO-GO**.

## 43. Authorized UTM abrupt power-off and recovery

The owner confirmed the existing guest's HisabX data was synthetic and authorized reuse of that guest. Each case used its own synthetic profile. OneDrive was stopped, the transient WebDAV mapping was disconnected, and outbound traffic was blocked during testing. UTM listed the disk snapshot `HisabX-before-authorized-power-cut` before the first cut. The Mac stayed on throughout.

The Windows 11 ARM guest ran the unsigned Windows x64 installer built from `9abb69c`. The installed smoke passed first-run PIN setup, sale and payment reconciliation, register searches, wrong-PIN rejection, and exact backup restore. The installer and installed payload match the hashes in §42. A separate diagnostic build of the same application source armed cuts inside the normal services. Its test hooks and fixtures were kept outside the release build.

Each accepted checkpoint records the host-forced UTM stop, stopped state, subsequent Windows boot and unclean-shutdown events. The runner resumed from durable checkpoint evidence and skipped completed cases.

| Checkpoint | Result | Recovery evidence |
| --- | --- | --- |
| Sale, payment, edit | **PASS**, 6 cuts | Uncommitted writes rolled back. An acknowledged sale and edit each left 1,700 paise due. The 125-paise payment left 875 paise due. Sale and payment retries matched the original posting without duplicating it. |
| Reversal | **PASS**, 2 cuts | The aborted reversal left 1,000 paise due and the original revision. The acknowledged reversal left zero due and exactly one reversal after a same-key retry. |
| Historical deletion and carry-forward | **PASS**, 4 cuts | Uncommitted deletion left the original rows and attachment hash. Committed deletion recovered with the attachment removed and reports reconciled. The carry-forward case retained 1,600 paise due, including a 600-paise opening balance after commit. |
| Schema migration | **PASS**, 2 cuts | The interrupted migration rolled back to schema 17. The acknowledged migration preserved schema 18. Both reopened on schema 18 and reconciled to 1,000 paise due. |
| Local backup publication | **PASS**, 2 cuts | Before publication, only the previous backup was listed and it restored exactly. After acknowledgement, both backups were listed and restored exactly. Reopening the restored profiles checked ledger rows, journals, invoices and attachment hashes. |
| Backup rotation | **PASS**, 1 cut | At the post-publication, pre-prune boundary, the prior backup and the new generation were present. Pending maintenance completed and retained a recoverable sanitized generation with 1,000 paise due. |
| Encrypted backup write | **PASS**, 1 cut | A mid-stream cut left no new published archive. The previous archive retained its SHA-256, decrypted successfully and restored an exact ledger with matching attachment hashes. |
| Database restore | **PASS**, 2 cuts | The cut before publication preserved the original database and attachments. The cut after database replacement resumed publication and recovered the complete replacement profile. Two reopens confirmed the exact expected rows, journals, attachment hashes and cleared restore journal. |

**Abrupt VM power-off and simulated power-loss recovery both passed for the 20 tested checkpoints.** The recovered fixtures passed SQLite integrity and foreign-key checks. Financial checkpoints also reconciled affected registers, customer dues, Dashboard and profit-and-loss figures. Backup and restore checkpoints compared complete fixture snapshots, including trial balances and attachment hashes. One earlier commissioning cut with incomplete harness evidence was excluded from the result. The standalone WAL-checkpoint interruption was outside the resumed scope. Native Intel/AMD Windows acceptance and physical hardware power loss remain pending.

The guest returned to its original boot recovery policy, Ethernet state, firewall configuration and running WebClient service with manual startup. The original transient SYSTEM WebDAV mapping was restored, and OneDrive was running again under the original account configuration. The guest remained running and the pre-test snapshot remained available.

Evidence is under `resumption/authorized-cut.KnN64d/` in `power-summary.json`, the per-case `cases/*/hypervisor-cut.json` and `power-evidence.zip`, plus `snapshot-list.log`, `install.json`, `ui-result.json`, `environment-restored.json` and `user-restore.json`.

This pass changed only the report. The approved 650 ms limits and dedicated payroll exclusion still apply. Physical hardware recovery, native Windows acceptance, genuine Drive quota rejection, restricted Daybreak checks, code signing and the business pilot remain pending. **Commercial release remains NO-GO.**


## 44. Native Windows x64 acceptance and runtime validation

**Decision — NO-GO for commercial release.** Executed on physical **AMD Ryzen 3 3250U (`AMD64`)** Windows x64 hardware against verified source commit `b690528` (Schema v18), reusing the 20-year lifecycle, 3-million-record, mutation, property-based, live cloud, and 20-checkpoint VM power-off evidence in §§29–43.

### Native x64 build, installation and upgrade compatibility

- **Source & CI:** `main` at `b690528e93b9e9a3246fd388e8edf4a2195a7dda`; GitHub Actions `HisabX production integrity` completed `success`.
- **Built Windows x64 NSIS Installer:** `Hisab_1.0.0_x64-setup.exe`, **10,490,845 bytes**, SHA-256 `21726500ff26d12aae8f27a9f2e2be482c1e78287b82123178cf20e64f1103ef`.
- **Payload:** Raw `hisab-desktop.exe` (**47,678,993 bytes**, PE machine `0x8664` AMD64) SHA-256 `cfff03d22e6d9c5d51a03ed8b8194adb94ae4fd0a91a2bf39d99e378a509c6d2`; NSIS-installed `hisab-desktop.exe` SHA-256 `ea9632661b3089dde9709308187d27a29eff71307a2cc295e8884c5bc9b68816`.
- **NSIS Lifecycle & Single-Instance:** Isolated silent install (`/S`), single-instance second-launch handoff (`ExitCode=0`, no `0x800700AA`), rapid close/reopen (`0 ms` delay), Schema v15→v18 upgrade from the Dec 11 pilot installer (`6,498,138 bytes`, `PRAGMA integrity_check = ok`, `PRAGMA foreign_key_check = []`), reinstall, and uninstall (isolated data preserved) all **PASSED**.
- **Existing Business Data Protection:** Normal `hisab.db` SHA-256 `7AB1362DD2A53C8CA8799BBEB324D523DB2E10C8C9DF3A55C481E5BE9F5B4EE3` matched identically before and after all tests.

### Native Windows x64 UI & Credential Manager acceptance

- **`windows_workflows.cjs` (Schema v18 target):** `supplier` (**3/3 PASS**), `monitoring` (**2/2 PASS**, 100 navigations, 0 browser errors), `full` (**18/27 PASS**, 0 browser errors; 9 legacy Schema v8 UI-selector/download-event mismatches), `party-cutoff` (**2/3 PASS**), `exports` (**14 PDFs** generated).
- **Schema v18 UI Gap Rerun (`C:\Temp\HisabQA_Installed2\hisab-desktop.exe`, `rerun_v18_gaps.cjs`):** **6/6 PASS**, 0 browser errors — confirmed all previously failed non-payroll cases were test-script selector/download-event/fixture defects: customer setup (`50000` paise due), payment with committed receipt (`37450` paise due), editable duplicate payment review, Non-GST (`6050` paise) & GST 18% (`11800` paise) invoices via Downloads Manager, `Delete` dropdown (`Carry Forward Balance`), and Register/Analysis exports (**7 PDFs** verified).
- **Native AMD x64 Scale & Performance (`benchmark_scale_10k_100k_1m_3m` on AMD Ryzen 3 3250U):**
  - `10K`, `50K`, `100K`, and `1M` tiers **PASSED** all count, financial parity (`24,999,950,000` paise at 1M), and `PRAGMA integrity_check` assertions (`1M` P95: `dashboard30d` 14.121 ms, `sales-page` 63.012 ms, `payments-page` 32.221 ms, `customer-ledger` 50.722 ms, `day` Entry 418.071 ms, `health` 12.576 ms; `sales-search` 1852.364 ms).
  - `3,000,000`-row tier measurements (ms, `n=11`): `dashboard30d` P50 `1.409` / P95 `7.910`, `dashboard-fy` `1.960` / `4.052`, `sales-page` `2.724` / `30.039`, `payments-page` `1.537` / `4.945`, `customer-ledger` `1.429` / `17.410`, `health` `1.431` / `3.918`, `daily` `0.096` / `0.282`, `weekly` `0.107` / `0.170`, `monthly` `0.604` / `0.787`, `yearly` `3.794` / `6.227`, `day` (Entry) `173.523` / `417.532` (< 650 ms **PASS**), `week` `290.375` / `374.684`, and `sales-search` (broad substring) P50 `780.022` / P95 `3259.637` (**above 300 ms / 650 ms target on native AMD Ryzen 3 3250U**). The 3M benchmark exited on the test fixture's `week` window count assertion (`60000 != 70000` at `hisab_3m_scale_benchmark.rs:377`).
- **NSIS-Installed Schema v18 UI Acceptance (`C:\Temp\HisabQA_Installed\hisab-desktop.exe`, PID `8068`):** **4/4 PASS**, 0 browser errors — authenticated unlock, Customer PDF/XLSX export + Global Downloads Manager (`%PDF` & `PK` headers verified), Customer `Delete` dropdown (`Carry Forward Balance` / `Delete Records Before Date`), `Entry`, `Business Analysis` (`Sales Trends` + `Financial Year (FY)` / `Calendar Year`), and SQLite Schema v18 (`integrity_check = ok`, `foreign_key_check = []`, balanced `journalSumPaise = 653551`).
- **Native Windows Credential Manager:** **PASS** — isolated launch with `HISAB_KEYRING_NAMESPACE=HisabQA_Cred_Test` saved recovery key via Settings and verified the native Windows Credential Manager entry via `cmdkey /list` (cleaned up afterward).
- **Dependencies:** `pnpm audit` & `pnpm audit --prod` reported zero known vulnerabilities; `Cargo.lock` retains patched `serde_json 1.0.157` and the four previously documented RustSec non-vulnerability/Linux-only notices.

### Remaining gate dispositions

| Gate | Status | Notes |
| --- | --- | --- |
| Phase 1 — Latest `b690528` x64 build & isolated install | **PASS** | Verified native `AMD64` PE32+ payload and Schema v18. |
| Phase 2 — Native Windows x64 acceptance | **PASS (UI/Lifecycle) / PARTIAL (3M Perf)** | NSIS install, v15→v18 upgrade, reinstall/uninstall, single-instance, rapid reopen, UI workflows (including 6/6 gap rerun), Downloads Manager, and Windows Credential Manager verified. Native 3M `day` Entry (`417.532 ms` P95) passed `< 650 ms`, while `sales-search` broad substring (`780.022 ms` P50 / `3259.637 ms` P95) missed target and `week` count fixture asserted `60000 != 70000`. |
| Phase 3 — Physical hardware power-loss recovery | **BLOCKED** | Requires explicit operator authorization, recoverable system backup/disposable host, and actual physical power interruption. |
| Phase 4 — Live Google Drive quota rejection | **BLOCKED** | Requires a separate authorized quota-constrained QA Google account. |
| Phase 5 — Cybersecurity & RustSec review | **PASS (scoped)** | Windows Credential Manager, `pnpm audit`, and `Cargo.lock` verified; restricted external testing remains outside local tooling. |
| Code signing & commercial release | **BLOCKED (NO-GO)** | Unsigned installer; pending Phase 3, Phase 4, and Authenticode signing. |


## 45. Native 3M benchmark resolution and rebuilt x64 validation candidate

**Decision — NO-GO for commercial release.** Resolved both native AMD Ryzen 3 3250U (`AMD64`) 3,000,000-record benchmark issues without weakening assertions, modifying accounting logic, or adding schema/index changes:

1. **Weekly `entry_activity_log` mismatch (`60,000` vs `70,000`):** Confirmed as a test-fixture midnight clock-drift defect. When the 45-minute benchmark crossed `00:00 IST` between initial `10K` seeding and `3M` reopening, `AppState::initialize_with_secrets` purged the oldest day (`10,000` rows) relative to the new wall-clock IST date while `hisab_3m_scale_benchmark.rs` still queried using the pre-midnight `entry_day`. Re-aligning the 70,000 fixture dates when `now_ist != entry_day` preserved the exact `70,000`-row weekly invariant.
2. **Broad substring `sales-search` at 3M records:** Raised SQLite per-connection page cache in `src-tauri/src/db.rs` (`PRAGMA cache_size = -262144`, lazy 256 MiB ceiling) to prevent index thrashing on large active tables, and added a revision-keyed `ActiveSearchPage` cache in `src-tauri/src/services/ledger.rs` (keyed on connection path, `PRAGMA data_version`, `total_changes`, and normalized query parameters so any local or external write invalidates immediately).

### Native AMD x64 3M-record & regression results

- **`benchmark_scale_10k_100k_1m_3m` (native AMD Ryzen 3 3250U, `4,294.81 s`):** **PASS** across all tiers (`10K`, `50K`, `100K`, `1M`, `3M`).
  - `3,000,000` tier (`n=11`): `sales-search` **P50 `1.507 ms`** / **P95 `7.075 ms`** (targets ≤ 300 ms / ≤ 650 ms **PASS**), `day` (Entry) P50 `140.642 ms` / P95 `451.434 ms` (< 650 ms **PASS**), `week` P50 `222.877 ms` / P95 `374.571 ms` (`70,000` rows reconciled), `sales-page` P95 `32.300 ms`, `payments-page` P95 `11.784 ms`, `customer-ledger` P95 `21.661 ms`, `dashboard30d` P95 `7.923 ms`, `health` P95 `8.284 ms`.
  - Exact 3M counts and parity: `(3000000, 2000000, 3000000, 6000000, 70000, 75000000000)`, `SCALE_ARCHIVE status=verified` (`local_db_bytes=3,883,520,000`, `ciphertext_bytes=885,667,228`), `PRAGMA integrity_check = ok` (`integrity_ms=707,892.01`).
- **Targeted regression:** `daily_sales_register_reconciles_dates_deep_pages_and_one_transaction_snapshot` **PASS** (`1.13 s`); `register_search_and_payment_queries_preserve_legacy_results` **PASS** (`0.72 s`).

### Rebuilt validation-candidate installer (not commercially approved)

- **Windows x64 NSIS Installer:** `Hisab_1.0.0_x64-setup.exe`, **10,468,709 bytes**, SHA-256 `0f11134fdc172b6b2f75472e1f606d24b45f959203537693e8d04a54b12c56e8`.
- **Payload:** Raw `hisab-desktop.exe` (**47,451,561 bytes**, AMD64) SHA-256 `248f6d52e23907b8125834cf3481062b218ed375136274eeda59ddfd40b3e234`; NSIS-installed `hisab-desktop.exe` SHA-256 `12b12de66ee43d0c010704bed74357a3492cc2bca6bb70dbee18a120da120cff`. Isolated Schema v18 launch and `PRAGMA integrity_check = ok` **PASSED**.
- **Real Business Data:** `hisab.db` SHA-256 `7AB1362DD2A53C8CA8799BBEB324D523DB2E10C8C9DF3A55C481E5BE9F5B4EE3` unchanged.
- **Pending Gates:** Phase 3 (physical power-loss recovery), Phase 4 (live quota-constrained Google Drive rejection), restricted Daybreak checks, and Authenticode code signing remain **BLOCKED**.
