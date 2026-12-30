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

## 46. Installed Windows real-user acceptance

The UTM Windows 11 ARM guest ran the published x64 NSIS candidate built from `589a05c` under emulation. The release tag points to `cb49caa`. GitHub's asset digest, the downloaded checksum file and the local installer hash matched §45. The installed payload also matched §45.

Guest C: free space increased from **17.5 GiB to 26.8 GiB**. The previous Hisab and AquaSync registered installs, stale registrations, prior packaged binaries and obsolete installers were removed. The operator approved deletion of the old stress workspace. The Recycle Bin contained only Windows metadata. Windows ReTrim completed and the recovery snapshot remained available. The operator approved cleaning the Mac's ignored Cargo build cache. The prior packaged release and application binary were preserved and verified before removal. The Mac then reported **24 GiB** free. The guest reported **6.0 GiB** visible RAM and **2.7 GiB** free at the post-install inventory.

| Installed workflow | Verified result |
| --- | --- |
| Fresh synthetic profile | **PASS.** Schema 18, PIN replacement, 12,540 paise opening receivable and 6,050 paise sale reconciled to 18,590 paise. The harness sets a synthetic bootstrap PIN in the isolated profile before testing PIN replacement in the UI. |
| Payments and searches | **PASS.** A 2,555-paise receipt left 16,035 paise due. Six searches preserved the ledger and the journal balanced. |
| Local backup and restore | **PASS.** Wrong PIN preserved the later state. Correct PIN restored the exact saved financial records. The three focused cases recorded zero browser errors. |
| Supplier flow | **PASS.** Three installed cases covered supplier creation, goods received and partial payment, with exact payable assertions. |
| Payment boundaries and authentication | **PASS.** Negative input and dirty cancellation preserved financial records. Double-save posted once. Wrong and repeated credentials were rejected, and changing the password revoked a second session. |
| Adjustments and exports | **PASS for checked outcomes.** Three correction cases passed on the populated retry. Twelve export scenarios produced 24 native PDF/XLSX files. Independent parsers reconciled both Sales files to 15,100 paise sent and 375,150 paise received, and both Payments files to 13,601 paise received, 150,025 paise given and −136,424 paise net. |

The broad suite's first pass stopped after ten passing cases when a progress-file read collided with the runner's write. The retry handles transient file locks. A correction check in the partial run expected a customer that the interrupted setup had not yet created. The stale-preview test used an outdated locator. Customer cleanup now opens through the Delete menu in `src/pages/CustomerDetailPage.tsx`. The PDF checks waited for a browser download event, while the desktop app wrote the exported files through its native Downloads service. The harness now checks native file publication. These symptoms do not establish an accounting defect.

Scale generation uses accelerated writes to an isolated copy of the fresh profile. The fixture includes synthetic parties, sales, purchases, returns, receipts and disbursements. It exercises Schema v18 constraints and database triggers. It does not measure production posting speed or model every business workflow. The 10K and 100K milestones passed SQLite integrity, foreign keys and exact transaction, journal and party-balance reconciliation. Their fixture balances were 191,880,260 and 1,919,857,492 paise, respectively, with zero debit-credit drift.

The broad fresh-fixture retry passed **21 of 27 scenarios**, including attendance, wage payment and Dashboard payroll totals after correcting the date selector. Nine pages exposed 144 distinct labels counted per page. That inventory covers visible buttons, inputs and selects at collection time. The receipt check did not observe an attachment, so its dependent duplicate check was inconclusive. Customer statement controls, worker-statement export and historical cleanup remain open. Both invoice PDFs existed in native Downloads despite the browser-event timeouts. Independent text checks verified the non-GST bill total of 6,050 paise and the GST invoice total of 11,800 paise, including 900 paise each of CGST and SGST. Complete business logic coverage, a complete control inventory, broader export-content reconciliation and full real-user acceptance at 1M and 3M require additional evidence.

Evidence is under `resumption/real-user-589a05c/`, including the per-phase JSON, `export-reconciliation.log` and `scale-events.jsonl`. **Commercial release remains NO-GO.**

## 47. Resumed installed Windows acceptance

**Commercial release remains NO-GO.** The continuation reused the checksum-verified `589a05c` Windows x64 validation payload, Schema v18, and the isolated UTM Windows 11 ARM guest from §46. The operator reported the requested deletion complete. This continuation did not replay that deletion. Application code, the installer and business data were outside the write scope.

| New evidence | Result |
| --- | --- |
| Customer statement | **PASS.** The customer page's Export menu published PDF and XLSX files to native Downloads. Both reconciled to **51,499 paise** closing due. The spreadsheet's ledger showed the 50,000-paise opening, receipts of 1,051 and 12,550 paise, and a 15,100-paise sale. The action preserved the database snapshot. |
| Payment receipt | **PASS for the posting and receipt.** A 1,983-paise receipt reduced the balance to **49,516 paise** and created exactly one payment. A read-only database check recovered the committed receipt and verified its file against the stored SHA-256. The harness's post-save check referenced a column omitted from its snapshot, so the first result was flagged as a harness failure and the committed payment was verified without reposting it. A separate installed replay prompted for duplicate confirmation, and cancellation preserved the ledger. |
| Worker statement | **PASS.** Native PDF and XLSX exports reconciled to the independently checked 45,050-paise wage payment and preserved the payroll snapshot. |
| 1,000,000 generated records | **PASS for reconciliation.** SQLite integrity, foreign keys, party and A/R totals passed at **19,199,631,866 paise**, with zero journal drift. The database was 1,656,504,320 bytes. |
| 2,000,000 generated records | **PASS for reconciliation.** The independent fixture oracle matched **38,399,470,788 paise**. SQLite integrity and foreign keys passed, with zero journal drift. The database was 3,288,051,712 bytes. |
| 1M installed UI | **Incomplete.** The Dashboard receivables assertion completed before the all-time Sales search timed out after a 9-second assertion window. The screenshot showed the exact search input and the register still loading. Payments and Analysis in that case were not reached. The runner could not close the app gracefully within its configured wait. |

**QA-47-01 (High, open).** The installed all-time Sales search for `Synthetic customer 0` stayed on “Loading sales register…” at 1M. The relevant path runs from `src/pages/SalesPage.tsx` to `src-tauri/src/services/ledger.rs` (`active_search_page`). The harness also fired an earlier nonmatching search with only a fixed delay before changing the input. The timeout proves a user-visible delay in that sequence. It does not isolate first-query latency, cache behavior, queued work or the close failure. At 3M, the revised harness waited for the previous query to clear and then allowed 45 seconds for the exact matching row. The register still showed “Loading sales register…” with the correct input. The screenshot and trace confirm a repeatable timeout on this installed ARM-emulated configuration. The 650 ms gate was exceeded for this sequence. The source builds register search results and aggregate totals through the CTE in `src-tauri/src/services/active_register_search.sql` and `active_search_page` at `src-tauri/src/services/ledger.rs:1109`. No query profile isolates the bottleneck yet. Distinguish slow backend search from routing and process-shutdown symptoms before choosing a correction.

Evidence is in `resumption/real-user-589a05c/`. The persisted scale run and its verdicts follow.

**QA-47-02 (High, confirmed in the `589a05c` Rust service).** A normal filtered Sales read warmed the cache against a disposable SQLite snapshot containing a 359-paise sale. After closing the database and reopening a different valid snapshot at the same path with the same connection counters, the unfiltered register correctly returned the new 492-paise total. The identical filtered request returned the old 359-paise total and no row. The process-global cache in `src-tauri/src/services/ledger.rs` (`active_search_cache`, `active_search_page`) keys on path and connection-scoped counters without a database-generation identity. The counters can repeat after reopening. Affected search results can disagree with underlying rows after replacement or restore while the process remains alive. This reproducer did not alter any financial records, and the installed Windows effect still requires attribution. A future correction should invalidate this cache on database replacement or include a connection or dataset generation in the key. The audit left production code intact. See the scratch `cache-audit-src` test and `resumption/advanced-integrity/step47-cache-audit.log`.

### Scale runner closeout

| Generated transactions | Reconciled due (paise) | SQLite bytes | Tier elapsed | Reconciliation |
| ---: | ---: | ---: | ---: | --- |
| 10,000 | 191,880,260 | 19,501,056 | 4.22 s | PASS |
| 100,000 | 1,919,857,492 | 175,632,384 | 79.44 s | PASS |
| 1,000,000 | 19,199,631,866 | 1,656,504,320 | 1,215.90 s | PASS |
| 2,000,000 | 38,399,470,788 | 3,288,051,712 | 2,044.85 s | PASS |
| 3,000,000 | 57,599,248,979 | 4,934,201,344 | 3,426.19 s | PASS |

**1,000,000 installed WebView2 run**

| Scenario | Outcome | Evidence |
| --- | --- | --- |
| scaled Dashboard exact receivables and Sales/Payments first and repeated UI searches | FAIL | TimeoutError: locator.waitFor: Timeout 9000ms exceeded. Call log: [2m - waiting for getByText('Synthetic customer 0', { exact: true }).first() to be visible[22m |

Harness result included Error: Graceful app close timed out.

**3,000,000 installed WebView2 run**

| Scenario | Outcome | Evidence |
| --- | --- | --- |
| scaled Dashboard exact receivables and Sales/Payments first and repeated UI searches | FAIL | TimeoutError: locator.waitFor: Timeout 45000ms exceeded. Call log: [2m - waiting for getByText('Synthetic customer 0', { exact: true }).first() to be visible[22m |
| Scaled party ledger reconciles to the independent fixture formula | FAIL | TimeoutError: locator.waitFor: Timeout 9000ms exceeded. Call log: [2m - waiting for getByRole('heading', { name: 'Customers', exact: true }) to be visible[22m |
| Installed Entry, Expenses and Settings load at scale | FAIL | TimeoutError: locator.waitFor: Timeout 45000ms exceeded. Call log: [2m - waiting for getByRole('heading', { name: 'Entry', exact: true }) to be visible[22m |
| Create an isolated party with an exact opening balance at 3M | FAIL | TimeoutError: locator.waitFor: Timeout 9000ms exceeded. Call log: [2m - waiting for getByRole('heading', { name: 'Customers', exact: true }) to be visible[22m |

Harness result included Error: Graceful app close timed out.

The synthetic scale fixture tests the stated posting mix and verified tiers. The installed UI results cover the listed workflows and do not establish complete control coverage or native hardware acceptance. **Commercial release remains NO-GO.**

**QA-47-03 (High, open).** On a fresh process at 3M, the isolated follow-up omitted Sales and opened Customers through the actual sidebar. Entering `Synthetic customer 0` left the directory on “Loading customers…” through the 45-second test window. Entry navigation then timed out. The Add Customer form accepted input and Save was clicked, but confirmation did not appear and a read-only check after the app stopped found no matching party row. The run logged no WebView console or page errors and again timed out during graceful close. Sales and Customers commands use the same mutex-protected connection (`src-tauri/src/lib.rs:178`, `src-tauri/src/lib.rs:354`, and `src-tauri/src/state.rs:515`). Customers also fetches last activity for displayed parties (`src-tauri/src/services/customers.rs:182`). Connection contention or long-running queries remain hypotheses. Capture command timing and lock wait separately to locate the bottleneck before changing the code. The follow-up screenshot and traces remain in the acceptance evidence. The planned 3M posting, statement and restore cases did not run through that dependency.

| Independent 3M workflow | Outcome |
| --- | --- |
| Settings and native manual backup | **PASS.** HisabX published the 4,934,201,344-byte database in 1,919.13 seconds. The harness matched its SHA-256 to the manifest and independently confirmed exactly 3,000,000 fixture transactions and 57,599,248,979 paise in receivables. The case captures pre-operation and post-operation memory samples, not peak memory. The post-operation process working set was 160,907,264 bytes and private memory was 331,030,528 bytes. |
| Attachment scope | The published manifest had attachments enabled and zero committed attachments. This result verifies the scale database payload. Existing attachment checksum and recovery evidence applies to the smaller fixtures where attachments were present. |
| Entry, Expenses, Analysis and Payments | **Incomplete.** The backup follow-up clicked each sidebar link, but the target headings were absent at the 12-second deadlines. It logged no WebView console or page errors. Graceful close also timed out. These checks do not isolate the route, selector and backend causes or establish successful 3M report and payment workflows. |

**Business logic verdict.** The tested financial equations and the generated posting mix reconciled exactly, including SQLite integrity and foreign-key checks through 3M. Filtered Sales can return stale totals after replacing a database at the same path, as reproduced in the source test. The broad fresh-account run observed 144 visible labels across nine pages and scored 21 of 27 original scenarios. The focused follow-ups above resolve specific outcomes. The evidence does not establish an exhaustive count of controls or complete financial correctness.

**Installed acceptance verdict.** Incomplete. The 1M and 3M user workflows exceeded test deadlines. Deep historical navigation, scale-specific edits, reversals, exports and complete report and control coverage remain unverified. The operator reported deletion complete, and this run reused that outcome without repeating permanent cleanup.

**Commercial readiness verdict.** NO-GO. The present scale acceptance ran under AMD64 emulation on a Windows 11 ARM guest. The deferred release gates in the earlier sections retain their recorded status, including remaining native x64 hardware acceptance, disposable VM and physical power interruption, live Google Drive quota, restricted security validation and code signing.

**QA-47-04 (High, confirmed).** During the 3M local restore, Windows marked the installed Hisab window “Not Responding.” Two probes from the actual interactive Windows session at 10:37:07 and 10:37:19 IST reported `IsHungAppWindow=true` for the visible Hisab window. Its owning thread (4628) nevertheless used 3.23 seconds of CPU during the 12-second sample. In a separate 13-second process sample, PID 6860 accumulated 3.97 seconds of CPU and read another 364,576,768 bytes. Guest disk read samples were 13.1–14.7 MB/s. The process held about 21.5 MB working set and 25.2 MB private memory, with an 84.8 MB peak working set at that point. A full 4,934,201,344-byte database existed in the isolated restore staging folder. The process was doing work while the window could not service Windows messages. The session-0 process-level `Responding` value had no window title and is excluded from the window verdict. Evidence: `resumption/real-user-589a05c/restore-window-probe.json`.

The source explains the symptoms. The Settings action calls the synchronous Tauri command `cmd_validate_and_restore_backup` (`src-tauri/src/lib.rs:930`). Tauri 2.12.7 and tauri-macros 2.7.6 dispatch the command inline in the IPC callback. The visible-window thread performs that work while `src-tauri/src/state.rs:598` holds the database, dataset, backup and maintenance locks. The restore copies and hashes the database, then performs four full integrity and foreign-key verification passes across staged, pending and installed copies (`src-tauri/src/backup.rs:1110`, `:1143`, `:1186`, `:1232`). Manual backup also uses a synchronous command (`src-tauri/src/lib.rs:857`) and holds the database connection during SQLite copying, full integrity verification and SHA-256 hashing (`src-tauri/src/backup.rs:181`). These operations explain the duration and the sustained I/O. No per-stage timing or stack profile attributes every second to a specific SQLite operation. An eventual correction should move the long work off the window thread and expose phase progress while preserving exclusive restore and all verification safeguards. This audit left the restore running and made no application changes.

At 10:51 IST the same restore process (PID 6860) was still active. Across the 12-second sample it used 2.88 seconds of CPU and read another 293,818,368 bytes. No writes occurred in that interval. The complete 4.93 GB staging copy remained present, with about 25 MB of working set and 25 MB of private memory. This is evidence of active read-side processing during staging. The restore was left unattended without a restart, and the verified backup remains available. The running harness proceeds to sign-in, record count, receivables, journal, SQLite and foreign-key checks if restoration completes. The watchdog archives the terminal outcome in this report. Evidence: `resumption/real-user-589a05c/restore-io-check-latest.json`.

### Separate 3M restore

**INTERRUPTED during staging.** After the operator closed Hisab, the watchdog recorded the WebView closing while the harness waited for the sign-in screen. A read-only guest check confirmed the restore process had exited and the destination database was still 786,432 bytes. The isolated 4,934,201,344-byte staging copy had no manifest, and no published restore checkpoint was present. The previously verified source backup and its manifest were still present. The restore and its post-restore reconciliation remain pending.

Evidence: `resumption/real-user-589a05c/windows-scale-volume-3000000-restore.json`.

## 48. Installed Windows 3M performance investigation

**Scope.** Existing Schema v18 3,000,000-transaction synthetic fixture and installed x64 candidate `589a05c`, executable SHA-256 `12b12de66ee43d0c010704bed74357a3492cc2bca6bb70dbee18a120da120cff`. The matched comparison archive is `hisab_backup_20261213T231519Z_manual`, 4,934,201,344 bytes, manifest database SHA-256 `35c4c59b535ae43e39ed84ccb583d321f9f6ce9d96fe5ff0449baabe4f70e0b6`. No new transactions, app source changes, indexes, migrations or production build changes were part of this investigation. The operator observed more than 20 seconds to login, more than 3 minutes loading Customers and a Windows unresponsive warning on navigation. The controlled run below separates those events.

| Measured layer | Installed Windows 11 ARM result |
| --- | --- |
| Guest and host | UTM QEMU AArch64 with macOS HVF, 4 vCPUs, 6,144 MiB configured RAM and 6,281,984 KiB visible to the guest. Windows build 26300. The guest PowerShell is ARM64 (`0xaa64`) and Hisab is AMD64 (`0x8664`). The host has 16 GiB and 10 cores. |
| Memory and paging | 29 guest samples during startup and Customers showed 2,537–3,028 MB available and 47–59% committed. The host reported 50% system-wide free memory, with 516 MiB of 2,048 MiB swap in use at the observed instant. The guest page file had 65 MiB in use at preflight. The Windows `PagesInputPersec` counter ranged from 1,641 to 88,504 and includes mapped-file faults. Write paging was 0–11 operations/s. Hisab's private bytes stabilized near 329 MB during the stalled request. These measurements establish active read-side paging and do not establish RAM exhaustion. |
| CPU and disk | Guest total CPU ranged from 7% to 84%. The `C:` drive read 9.2–143.2 MB/s and wrote 0–6.6 MB/s, with observed queue depth 0–1. These are instantaneous workload samples. Hisab itself read approximately 4.94 GB by the time the unlock screen appeared and continued reading at about 14–16 MB/s during the Customers interval. The window thread was sampled running and waiting on `PageIn` while other Hisab threads accumulated little CPU. |
| Startup through unlock | **39.8 s** from launching the CDP monitor immediately after spawning Hisab until the Unlock button appeared. This is ready-to-sign-in time. `cmd_login` took **174 ms**, `cmd_auth_status` **5 ms**, profile fetch **4 ms**, and click-to-visible shell **489 ms** in this sample. Login invokes status and profile serially (`src/lib/auth.tsx:107`), but those calls were not the multisecond delay in this run. |
| Renderer and IPC | Customers heading rendered in **165 ms**. The real `cmd_list_customers` request stayed outstanding at the **220 s** test boundary. CDP recorded a duplicate transport/preflight-side event that finished immediately, excluded from the command result. At the shell checkpoint WebView accumulated **73 ms script**, **19 ms layout** and **16 ms style recalculation**, with no recorded long task and a 15.7 ms maximum observed frame gap in that initial sample. A later renderer snapshot was unavailable while the native request remained blocked. |
| Native window response | At 11:13:38 and 11:13:50 IST, interactive-session `IsHungAppWindow` was true. The owning thread 10904 still used **3.766 CPU seconds in 12.02 seconds**, matching the dominant thread during the Customers request. Windows Performance Recorder's CPU profile returned `0x80070032` inside the guest, so no symbolized mutex or SQLite stack timeline was captured. |

**QA-48-01 (High), startup retention in the user-visible critical path.** `AppState::initialize_with_secrets` runs managed-backup retention before window setup (`src-tauri/src/state.rs:249,307`, `src-tauri/src/backup.rs:598,735`). Retention opens every eligible sealed backup and hashes every database byte before retaining or pruning it. On this profile the only sealed archive was 4.934 GB and the startup process read approximately that amount before the unlock screen. An independent SHA-256 read of that same archive took **27.98 s** and matched the recorded digest. The inline startup code, observed byte count and direct hash timing identify retention verification as the leading startup cost. The hash timing used the Windows file-hash implementation, so it does not assign an exact fraction of the measured 39.8 s to the Rust function. Move retention verification after the window becomes responsive, keep validation before any deletion and avoid recomputing unchanged checks when the integrity guarantees can be preserved.

**QA-48-02 (High), synchronous Customers IPC blocks the native window.** `src/pages/CustomersPage.tsx:47` calls `src-tauri/src/lib.rs:178` through authenticated IPC. The synchronous Tauri handler runs inline on the window thread and holds `AppState::with_conn`'s single database mutex (`src-tauri/src/state.rs:515`) while `customers::list_customers` executes its count, page and enrichment statements. That architecture explains the Windows unresponsive state and why native navigation cannot remain usable during the query. The window thread did substantial CPU and page reads, so the wait was not simply a stationary mutex deadlock. The release binary exposed end-to-end IPC timing but no lock-entry instrumentation. Mutex wait, SQLite execution and dispatch-to-handler time cannot be numerically partitioned from these installed-app observations alone. Measure them separately with a QA build or symbols before claiming an exact split. Move expensive read handlers off the window thread, then isolate or shorten read locks while preserving transactional writes and exclusive restore semantics.

**QA-48-03 (High), repeated outer transaction scan in Customers enrichment.** The directory has 1,251 customer rows and paginates 50 at a time. Read-only profiling of the source statements found that the 50-customer base page took **0.17–0.36 ms**, the unfiltered count **0.04–2.39 ms**, and the exact substring count and page together about **3–8 ms** across the measured runs. The leading-wildcard predicate scans the small customer directory in this fixture and is not the dominant delay. `fetch_last_activity_batch` (`src-tauri/src/services/customers.rs:182`) runs two SQL statements with correlated latest-sale and latest-payment lookups. This is not 50 frontend IPC requests or 50 application-level trips per relationship. The measured plans used `idx_tx_cust_date` inside the correlated subquery but scanned outer `transactions t` inside the customer loop. SQLite bytecode placed the outer `Rewind` and correlated subroutine inside that loop, so the existing customer index did not remove repeated traversal of the multi-million-row table. Merely forcing that existing index again left the scan in place, and the page query was stopped after **167 s** without completion. A two-stage read-only diagnostic narrowed this to one transaction scan per type and reproduced the exact 50 sale and payment summaries against independent indexed single-ID reads. That prototype took **1.99 s** for sales and **1.91 s** for payments on ARM64 SQLite in Node and still exceeded 650 ms. The optimization target is to do one indexed latest-ID lookup per visible customer followed by primary-key seeks for only those transaction IDs. Preserve tie-breaking, reversal exclusions and first-item order. Do not add a new index until the existing primary and customer indexes have been tested with the corrected plan.

**QA-48-04 (High), unconditional backup fingerprint scan under the database mutex.** `run_auto_backup_if_due_with_clock` computes the dataset fingerprint before checking whether automatic backup is enabled or due (`src-tauri/src/state.rs:384–426`). `compute_dataset_fingerprint` aggregates `COUNT(*)` and `MAX(updated_at)` in a single statement for `transactions` (`src-tauri/src/cloud/mod.rs:271`). SQLite chose `SCAN transactions`, visiting 3,000,003 total rows including the fixture's opening/setup transactions. A matched ARM64 scan took **39.63 s** on the first archive read and **1.73 s** on the warm read, with **9.11 s** and **1.70 s** of process CPU respectively. The same-VM warm x64 Node scans took **4.66–4.67 s** with **4.63–4.64 s** of process CPU. Both architecture binaries matched the [Node 22.23.1 vendor checksums](https://nodejs.org/dist/v22.23.1/SHASUMS256.txt). This isolates a roughly **2.7×** warm scan CPU penalty for this x64-emulated workload and a much larger first-read storage penalty. These timings do not establish the amount of mutex wait in the observed Customers call. The foreground thread was already doing work during that call. Evaluate enabled/due conditions before fingerprinting and consider a transactionally maintained change revision once the existing change-detection semantics can be verified. The earlier restore and backup findings in §47 still apply.

**Why native benchmark results can coexist with the freeze.** The earlier Ryzen 3 3250U benchmark (§45) timed direct backend methods in one connection and used a different 3M fixture. It covered `customer-ledger` via the transaction list for one customer. It did not time the Customers directory's 50-party enrichment or the Windows UI, IPC queue, contending background tasks or startup hash. The report's **7.075 ms P95** for Sales search was derived from 11 invocations of the same search on a surviving connection (`src-tauri/tests/hisab_3m_scale_benchmark.rs:216,395`). That design gives repeated results access to the revision-keyed cache. It does not establish cold-query UI performance. Native x64 and storage can change the duration. Neither can remove the full-scan query shape or synchronous ownership of the window thread.

### Native AMD x64 comparison prepared

The diagnostic package is `resumption/real-user-589a05c/perf-3m/native-compare-kit.zip`. Its file checksums and both JavaScript entrypoints were checked locally. It requires the same checksum-verified x64 Hisab install, the sealed archive named above, official x64 Node 22.23.1 and the existing Playwright Core tools. It checks processor architecture, binary and archive hashes and requires an unused synthetic data directory. No native execution or file transfer was part of this investigation.

1. Run `Compare-Native.ps1 -Mode exact` with the approved AMD machine's paths for `-NodeTools`, `-HisabExe`, `-SealedBackup` and `-QaProfile`. The exact SQLite CLI captures the ordinary and indexed enrichment plans, statement scan steps, VM instructions, CPU and elapsed time. The reference VM uses the same SQL and read-only archive.
2. Run `-Mode sql` in a separate evidence folder to compare the official Node x64 runs against the VM x64 and ARM64 controls. Run the same first-read and repeated-read order. Report guest and native storage, free disk, memory/paging and CPU conditions with the timing. Call a run storage-cold only if OS-cache state was controlled.
3. Run `-Mode ui` in the interactive desktop session with the separate QA profile and the synthetic vault PIN. Compare process-start to unlock, Unlock action to shell, Customers heading/render to first rows, cold and repeated Customers filters, navigation, pending IPC durations and window response. Use the same WebView2 version where available and record version differences. Keep cloud access disabled and leave the sealed archive untouched. Capture a first connection and a repeated action independently because frontend, SQLite and register caches answer different questions.
4. Use a follow-up QA-instrumented build with timestamps at command receipt, lock attempt, lock acquisition, SQL completion and response only if the exact lock-wait split is required. Such a run must retain the same fixture and compare against the installed candidate. The existing release lacks those timestamps.

Evidence and diagnostic scripts are under `resumption/real-user-589a05c/perf-3m/`, including CDP timings, Windows window/thread samples, resource counters, SQL plans, and matched ARM64/x64 measurements. The isolated profiler's own window did not close during the graceful wait after the 220-second read deadline and was ended before the independent SQL measurements. That stopped a profiling read. The earlier interrupted restore was not resumed. Commercial readiness remains **NO-GO**.

### Exact SQLite confirmation

The diagnostic used the candidate's bundled SQLite **3.54.1** amalgamation and query-planner flags. Native ARM64 and emulated AMD64 binaries ran the same SQL and archive in the same VM. The probes were read-only and added no indexes.

| Query | ARM64 in VM | Emulated AMD64 in VM |
| --- | --- | --- |
| Existing 50-party latest-sale query | Interrupted at **17.98 s**, **11,905,638** full-scan steps, **4/50** rows | Interrupted at **18.00 s**, **8,009,336** full-scan steps, **2/50** rows |
| Existing 50-party latest-payment query | Interrupted at **18.00 s**, **5,450,690** full-scan steps, **1/50** rows | Interrupted at **18.00 s**, **4,237,637** full-scan steps, **1/50** rows |
| Read-only candidate, use existing transaction primary key for latest sale | **13.660 ms**, 50 rows | **10.231 ms**, 50 rows |
| Read-only candidate, use existing transaction primary key for latest payment | **6.087 ms**, 50 rows | **11.351 ms**, 50 rows |
| Warm transaction fingerprint, two samples | **1,693–1,698 ms** wall and about **1,688 ms** CPU | **2,662–2,678 ms** wall and **2,641–2,672 ms** CPU |

Both candidate enrichment queries reduced full-scan steps to **49** across the materialized list of 50 customers. SQLite used `idx_tx_cust_date` to select each latest posting ID and `sqlite_autoindex_transactions_1` to seek the selected posting. The original queries returned only a small fraction of the requested rows before the 18-second instrumentation cutoff, so those times are lower bounds. In the separate Node diagnostic, the unchanged enrichment for just one customer took 32.06 s on first read and 4.72 s on the closely repeated query with the same pre-existing customer index made explicit. No database I/O tuning, larger cache or new index was necessary to establish the plan change. The isolated SQL improvement is not a new application, report, or 650 ms UI acceptance result.

Both fingerprint builds executed **15,000,028 SQLite VM steps** and **3,000,002 full-scan steps**. In this matched SQLite 3.54.1 C workload, emulated x64 used about **1.57×** the warm CPU time of ARM64. The higher Node 3.51.3 ratio above is a separate workload/runtime measurement. The optimizer defect exists on both architectures. Startup maintenance flags for attachments, optimize, local backup and cloud backup were all zero in the diagnostic snapshot. Automatic local backup was enabled and its last-run timestamp was on the same IST date, so restarting that scheduler still incurs the fingerprint scan before taking the not-due branch. No new backup or cloud upload was needed for the UI probe.

## 49. Root-cause engineering for the installed Windows candidate

The implementation retains Rust, Tauri, and SQLite WAL. The command boundary now owns three bounded execution lanes so blocking database and file work cannot occupy the native event loop and accepted writes can drain at shutdown. The Customers directory and Sales and Payments registers use one reusable 32 MiB read-only connection with a WAL snapshot per request. Read authorization checks the live token, expiry and password-rotation flag in that snapshot. Only these read commands skip the unused activity timestamp write. Restore waits for the reader to drain and closes its connection before replacing the database. Latest-wins cancellation applies only to the opted-in Customers, Sales and Payments reads. Financial writes and recovery operations use their existing transactional paths. [Tauri command threading](https://v2.tauri.app/develop/calling-rust/) · [SQLite WAL](https://www.sqlite.org/wal.html) · [SQLite isolation](https://www.sqlite.org/isolation.html)

| Finding | Engineering correction |
| --- | --- |
| QA-48-03 Customers enrichment | Materialize at most one latest posting ID per visible party and perform an explicit primary-key seek. Use the existing customer/date index and retain reversal predicates, tie-breaking, first-item order and exact paise values. Read count, balances and activity in one snapshot. The plan gate rejects an outer transaction table scan. [SQLite optimizer](https://www.sqlite.org/optoverview.html) |
| QA-47-01 and QA-47-03, QA-48-02 UI stalls | Queue blocking command handlers away from the window thread. Customers, Sales and Payments search use the bounded snapshot reader. New opted-in filters cancel superseded SQLite reads. Query latency and UI responsiveness remain separate acceptance checks. |
| QA-47-02 stale Sales and Payments search | Own the bounded search entry on the actual SQLite connection. Replacement, close and restore destroy it. Keep SQLite revision checks for same-connection and cross-connection changes, and keep caller-owned transaction reads out of the shared search entry. The regression reuses the exact same database path and connection counters with distinct postings. |
| QA-48-01 slow startup | Retain necessary initialization, schema migration and pending restore replay before the workspace opens. Defer abandoned restore staging cleanup and backup verification to the existing startup maintenance worker. Keep retention serialized with publication and restore. |
| QA-48-04 fingerprint scans | Check local auto-backup enablement and due date before fingerprinting. Inspect a backup read connection outside the writer mutex when due. Cloud sync checks provider eligibility before scanning and uses a read snapshot for the fingerprint. The disconnected cloud overview skips the full scan. Fingerprint errors no longer count as a successful check. A schema-wide incremental revision remains a separate design decision. |
| QA-47-04 backup and restore unresponsiveness | Put local backup and restoration on the long-operation lane. Report copy, integrity, checksum, publication and restore phases to Settings. The local backup pins its source snapshot only through the copy and releases it before verification. The writer stays available to ordinary postings while destructive cleanup and restore remain serialized. Preserve the restore checks, encrypted cloud path, manifest checks and atomic publication. [SQLite online backup API](https://www.sqlite.org/backup.html) |

The prior cold Sales SQL probe for the term `Synthetic customer 0` completed in 365.557 ms using the exact SQLite version in the VM, while the installed application's synchronous flow had timed out. This pass addresses UI blocking and the stale cache. Complex substring searches still require exact candidate matching and totals. No timeout or SQLite cache ceiling was raised. The schema and accounting algorithms were kept intact. Bulk export streaming and a broader index/keyset review require their own evidence where the retained paths exceed limits. [SQLite keyset pagination](https://www.sqlite.org/rowvalue.html)

The bounded CI gate now runs unit tests for worker admission and the directory query plan alongside the accounting and retention suites. The production integrity skill records mandatory worker, recovery, and cold/warm validation. All evidence below distinguishes host test results, installed emulation and native hardware acceptance.

| Verification | Observed result |
| --- | --- |
| Host release Rust gates | **65 passed, 0 failed.** 33 unit tests, 7 backup retention, 5 isolation and recovery, and 20 production integrity tests. Includes queue admission and drain, the directory query plan, paise and reversal reconciliation, same-path replacement, corrupt and interrupted backups, and process interruption at restore transition points. |
| Frontend build and checks | **PASS.** Production frontend build, 3 Vitest cases and the Playwright entry-precision case passed. |
| Windows x64 package | **Built.** Current-user NSIS installer SHA-256 `3a557751eaef564d54dca10fa8e0efc7f134a8ad7432d3c153962493ca6edb23`. The VM installed payload SHA-256 `0dd73b696d7b668f713946ab98da62e30e94327135394ff29de3695b1d8b21ac` matches the compiled executable after the bundler's single `UNK` to `NSS` PE bundle-marker substitution. The first preflight compared against the unbundled executable and stopped before launch. The corrected check verifies the derived bundled hash without rerunning installation. |
| Native AMD machine | **Blocked.** TCP/22 on the previously authorized test address timed out. The same-fixture native x64 latency, native memory budget and full hardware acceptance therefore remain open. |

### Installed checkpoint and follow-up corrections

The first engineering installer was run over the previous version in the isolated, ARM-emulated Windows 11 guest. On the existing 3M profile, the 50-row Customers page reached a visible matching row in **357 ms** and its IPC completed in **214 ms**. The named customer filter completed in **354 ms** from the UI input with **24 ms** of IPC. Sign-in to usable shell took **414 ms** with **197 ms** of login IPC. Entry rendered its heading in **190 ms** while a Sales filter was outstanding. The timed WebView sample held about **6.32 MB** of JS heap and had a maximum frame gap of **46.9 ms**. These are individual VM timings, not native P95 results.

That checkpoint also caught two remaining critical-path problems. A repeated search still exceeded 10 seconds and was canceled when the next filter arrived. The matched SQLite 3.54.1 probe reproduced a full outer scan during Sales row hydration after the search had already selected the page IDs. The unforced query ran **12 seconds** without returning a row. Forcing the existing posting primary key returned all **50** rows in **31.33 ms**. The query now walks the selected IDs and then seeks postings and customers by primary key. The new plan gate verifies both seeks. Startup remained **36.53 seconds** in that checkpoint. Review found that the original synchronous retention call was still present in addition to the new background call. The synchronous call has been removed, and a new test verifies the pending retention work stays deferred until the startup worker runs.

On the smaller isolated recovery fixture, the first engineering candidate completed a manual backup in **590 ms** and restored in **1.70 s**. The app answered a health request after each operation began. Reopening restored the pre-backup customer and all three transactions, with **16,035 paise** due, zero journal drift, no foreign-key violations and SQLite integrity `ok`. The post-backup sentinel was removed by restore. This validates the small installed workflow and does not replace 3M backup and recovery acceptance.

The desktop reports now distinguish queue delay, writer-lock wait and SQLite statement time when built with the existing opt-in QA instrumentation. The telemetry omits bound values. Batch enrichment with selective indexes follows documented ERP practice. The bounded workers follow Windows guidance for short event callbacks. [Odoo performance engineering](https://www.odoo.com/documentation/19.0/developer/reference/backend/performance.html) · [Microsoft UI responsiveness](https://learn.microsoft.com/en-us/windows/apps/develop/performance/keep-ui-thread-responsive)

The second VM checkpoint showed the unlock screen **10.54 s** after process spawn, compared with the earlier **39.8 s** startup sample. That run used a newly initialized WebView2 profile and did not meet the 3-second target. It rendered a cold Sales customer-0 match in **4.52 s** and a repeated match in **402 ms**. The broader customer-1 substring exceeded **10 s**. The Customers base page took **1.90 s** during that run, while its named result was quicker. Entry rendered in **467 ms**. Payments was still pending at its **15 s** limit. The app continued to take navigation input. The terminal candidate extends the read lane and opt-in cancellation to Payments, and skips opening backup payloads during automatic retention checks when there are too few recovery points to prune. It still verifies every candidate before any eviction. A host regression also caught the original synchronous initialization contract for non-desktop callers. Desktop startup now has a separate entry point, and the existing service initializer still performs retention before returning.

### Current candidate evidence and release gate

The current candidate passed **67 Rust tests** (35 unit, 20 production integrity, 7 backup retention, 5 isolation and recovery), the frontend build, 3 Vitest tests and the Playwright entry check. The prior service-initializer compatibility failure was rerun successfully after preserving its synchronous contract. The opt-in QA instrumentation suite separately passed 68 tests before the final retention and Payments changes. Windows x64 cross-build and NSIS packaging succeeded. The toolchain reported an optional debug-symbol stripping warning. The package remains unsigned.

| Current Windows x64 installer and isolated VM workflow | Evidence |
| --- | --- |
| Package identity | Installer SHA-256 `dd23da943778b44868af509cf1015d3ef60d3a74b8591555084601ea1eb6577c`. Verified installed AMD64 executable SHA-256 `fe2d71d2e156bcf1cb0702623226e3a5d7dc1eb98c7fe059d9991f8df3bc2a08`. The existing per-user application was upgraded in the disposable guest. The 3M test profile was preserved. |
| Startup and sign-in | **2,618 ms** process spawn to visible Unlock using the already initialized WebView2 profile, compared with **39.8 s** in the original VM measurement. Sign-in to visible app shell took **314 ms**. This is process-first reuse of a WebView profile and does not establish storage-cold or native P95 performance. |
| Customers | First page visible in **373 ms**, with **150 ms** IPC. The named filter rendered its one row in **365 ms**, including **22 ms** IPC. The original request stayed pending at 220 s. |
| Sales and Payments | Selective first Sales search **421 ms IPC**, **857 ms** to the visible result including debounce, and **331 ms** for the repeated visible result. The broader Sales substring still had no completed IPC response at the **10 s** boundary. A Payments attempt immediately after that sequence did not show its expected row inside **15 s**. A focused Payments rerun after superseding the earlier Sales read showed the matching row in **477 ms**. These observations leave broad search and contended read latency outside acceptance. |
| Navigation and renderer | Entry heading **203 ms** and Analysis heading **198 ms** while earlier reads remained pending. The renderer reported an **8.18 MB** JavaScript heap and maximum sampled frame gap of **31.3 ms** at the Entry checkpoint. Hisab's process peak working set was **405.7 MB** in the sampled run. These are finite observations. |
| 3M financial check | An independent read after the UI operations reconciled **3,000,000 fixture transactions**, **57,599,248,979 paise** due and **zero journal drift**. The fixture was not regenerated. |
| Fresh profile | On Schema v18, actual installed UI bootstrap and PIN replacement passed. The new opening and sale reconciled to **18,590 paise**. |
| Small backup and restore | Manual backup **368 ms**, restore and reopened exact check **1,584 ms**. Health IPC answered after both operations began. Settings displayed the copy, verification, publication and restore stages. The saved balances, three transactions, foreign keys and integrity matched on reopen. The post-backup sentinel was absent. These timings are for the small fixture. |
| Unfinished acceptance | Native AMD Windows x64 remained unreachable at its authorized SSH address. No separate 1M database remained in the Windows QA workspace. The host had about **8.5 GiB** free and the guest about **13.5 GB** before launch. A fresh 3M restore needs two 4.93 GB copies plus space for the destination safety snapshot, filesystem and host headroom. The verified source was preserved. A new full 3M restore and hardware tests were deferred. Full installed workflow, large export streaming, cold broad-search latency and sustained low-memory behavior remain open. |

**Status:** The window-thread blocking defects, Customers page scans, selected-row hydration scans, reopened search-cache collision, and unnecessary startup retention work have scoped implementation and regression evidence. Broad searches and competing-read latency have not met the scale acceptance target. Keep the existing prerelease and hosted CI state pending until affected acceptance passes. Prior release gates remain open. **Commercial release is NO-GO.**

The current installer, checksum, host verification logs and VM receipts are under `resumption/real-user-589a05c/engineering/`. The 3M and smaller Windows runs wrote separate durable artifacts. The intermediate profiling process was ended after a guarded graceful-close interval confirmed that no backup or restore was active. The current candidate was installed and tested separately.

## 50. Critical-operation performance investigation at 3M records

**Scope.** Tested on 14 December 2026 with the installed Windows x64 candidate from §49, the existing synthetic Schema v18 workspace, and its previously verified sealed 4.93 GB snapshot. The VM has four virtual CPUs and 6 GiB RAM and emulates x64. The SQL probes used read-only SQLite 3.54.1 x64 and recorded query plans, wall time, CPU time and scan steps. They measure statement execution without IPC, Rust mapping, rendering or commit. Interrupted probes report lower bounds. The ordinary-operation review target is **500 ms from action to visible, acknowledged result**. Bulk export and backup need separate completion, responsiveness and integrity measurements. The existing 650 ms release gates elsewhere in this report still apply to their original scope. This pass changed no application code, schema or backup. It did not run test postings, permanent deletion or restoration against either 3M copy.

### Customer Details and the shared command queue

Clicking **Synthetic customer 124** updated the route in **10.9–12.1 ms** on two visits. Its header, balance cards and first page remained missing at **25 s** on both. The renderer continued drawing frames with a maximum observed gap of **15.8 ms**. A first visit to customer 123 showed both real POST requests `cmd_get_customer_detail` and `cmd_list_transactions` outstanding at **16.2 s**. Their preflight requests completed within **10 ms**. A separate Customers directory request completed while Customer Details was pending. The Hisab process accumulated **4.125 CPU seconds in a four-second sample**, and one thread consumed **4.875 CPU seconds in a separate five-second sample**. The application could navigate and render during the delay. The installed binary did not expose per-command queue and writer-lock timings, so the occupied command and its wait split were not attributed from the CPU sample.

**QA-50-01 (High).** `AppState::with_conn` serializes protected work on one SQLite connection. Customer Details uses two IPC reads that share the same single worker and connection as Entry, sales, payments, adjustments, edits and reversal. The dedicated register reader introduced in §49 does not cover the detail queries. The frontend hides the entire page while detail data is unavailable, including after a terminal detail error because it checks `!detail` without rendering an error state. Use a short authenticated WAL snapshot for detail and ledger reads, keep the command worker for writes, and give details, history and errors distinct presentation states. Coalesce and cancel superseded snapshot reads. Measure queue, lock, SQL, mapping, payload and visible completion separately. [Details queries and loading condition](src/pages/CustomerDetailPage.tsx#L131) · [IPC](src-tauri/src/lib.rs#L218) · [Worker assignment](src-tauri/src/command_dispatch.rs#L77) · [Connection](src-tauri/src/state.rs#L599)

**QA-50-02 (High).** The active fixture's SQLite planner statistics still describe one transaction and one party in the main indexes, including `sqlite_stat1` entries of `1 1` for both primary-key indexes. The fixture actually contains more than 3 million transactions and 1,251 parties. Multiple exact queries chose full scans or a scan of the party table after each transaction match. The Entry seven-day summary took **3.522 s** and scanned 3 million transactions to summarize a 291-row indexed activity window. Its day page took **4.198 s** for three entries. Read-only alternatives started with the Entry date index and looked up transaction and party primary keys, bringing these statements to **24.5 ms** and **1.0 ms**. This confirms a source of slow work on the shared lane and a stale-statistics failure mode. The original long-running IPC was not identified by a symbolized stack. Make point lookups and selective joins robust to planner statistics, add plan gates with stale and realistic statistics, and refresh statistics through controlled maintenance after migrations or large imports. [Entry summary and page](src-tauri/src/services/ledger.rs#L1782)

| Customer Details component | Measured cause and durable option |
| --- | --- |
| Identity, latest sale and latest payment | Latest sale and payment were **1.5 ms** and **4.2 ms** on the sealed copy using the customer/date index. The prior 50-party directory enrichment failure (§48) does not describe these single-party statements. |
| Exact all-time cards | The eight conditional sums read every active posting for this party and took **192–244 ms** on the two copies. Read scope was indexed and remains linear in party history. If high-volume parties miss the target after read isolation, maintain a rebuildable integer-paise party projection transactionally, reconcile it with the ledger, and preserve retained totals across cleanup. [Card calculation](src-tauri/src/services/customers.rs#L639) |
| Initial ledger and pagination | Count **1.5 ms** on the sealed copy. The 50-row SQL took **10.5–25.5 ms**, with 61,499 scan steps from repeated party-table scans. Direct primary-key joins took **1.8 ms** on the active copy and returned 50 rows. Batch item lookup for the page took **9.6 ms** for 43 items using the transaction-ID index. Keep date keyset pagination and indexed batch hydration. Review exact totals and non-date sorts separately for large parties. [Ledger page](src-tauri/src/services/ledger.rs#L807) · [Batch hydration](src-tauri/src/services/ledger.rs#L83) |
| Notes, reference or product search | **6.419 s** for a no-match count because the uncorrelated substring subquery scans **2.25M item-index entries**. Correlating the existing item index to candidate customer postings took **457 ms**, with matching counts for four sampled terms. That SQL timing excludes the **280 ms** debounce and the result page. Scope search by party first and evaluate a semantics-preserving searchable index for broader histories. [Search predicate](src-tauri/src/services/ledger.rs#L627) |

### Posting, editing, reversal and cleanup

| Operation | Evidence, root cause and proposed correction |
| --- | --- |
| Add sale, edit sale, create adjustment | **QA-50-03 (High).** The posting engine applies incremental paise, inventory and journal changes in a transaction. The IPC response then calls `get_transaction_by_id` while it still owns the shared connection. The existing point-lookup SQL showed a transaction-table scan and was stopped at **8.496 s** without locating the known row after 1.82M scan steps. Explicit transaction and party primary-key seeks returned it in **1.3 ms**. Sale idempotency lookup used its unique index and took **1.2 ms**. Safeguard the response lookup and preserve idempotency when the commit succeeds before acknowledgement. Keep receipt processing, if any, separately timed. [Mutation handlers](src-tauri/src/lib.rs#L236) · [Posting engine](src-tauri/src/services/engine.rs#L531) · [Response hydration](src-tauri/src/services/ledger.rs#L1738) |
| Receive payment, make payment, edit payment | **QA-50-04 (High).** Duplicate checks for unmatched exact reference, party/date/amount and receipt took **8.468 s**, **3.806 s** and **3.542 s** with a transaction-table scan in each case. The receipt sample used a nonmatching synthetic attachment ID. Equivalent no-match cases using the established reference, party/date/amount and receipt indexes took **1.676 ms**, **0.294 ms** and **0.301 ms**. Payment create and edit also hydrate the response inside the transaction, so this path can extend writer-lock time before commit. Use scoped indexed candidate lookups and an explicitly indexed receipt union if needed for real attachments. Preserve duplicate detection, user override rules and transaction boundaries. [Duplicate guard](src-tauri/src/storage.rs#L732) · [Payment writes](src-tauri/src/services/ledger.rs#L153) |
| Reverse a posting and refresh after writes | A reversal uses a compensating posting inside `BEGIN IMMEDIATE`. Its IPC handler does not use the slow post-commit hydration above. It shares the queue and connection. Sale, payment, adjustment and reversal invalidate broad query families, so immediate post-submit UI can re-run the expensive detail and Entry reads. Bound the refresh to affected parties and visible data using the committed revision, then reconcile other summaries. The full installed write, reversal, commit and refresh times remain unmeasured on this fixture. The earlier scoped interruption evidence remains in §42. [Reversal](src-tauri/src/services/engine.rs#L1018) · [Refresh](src/pages/CustomerDetailPage.tsx#L183) · [Sale refresh](src/components/transactions/SaleTransactionModal.tsx#L479) · [Payment refresh](src/components/transactions/PaymentTransactionModal.tsx#L117) |
| Delete Records Before Date and Carry Forward Balance / customer ledger reset | **QA-50-05 (High).** The raw scope reads stopped at about **8.5 s** with full table scans. Existing customer-index alternatives returned **1,820 cutoff rows in 36.4 ms** and **4,001 whole-scope rows in 62.2 ms** on the active copy. Reversal-pair checks also scanned and exceeded **8.49 s** in read-only probes. Preview fingerprints the entire workspace while holding the shared connection. The transaction JSON scan alone took **5.473 s** for 3,000,004 rows before Rust hashing and other tables. Execute reruns preview and fingerprints inside its write transaction, recalculates the scope and reconciles trial balance, profit and loss, cash flow and party balances. Bound the scope and reversal joins, use a transactional generation or revision that covers every preview dependency, and move immutable preview work to a WAL snapshot. Apply archival, summaries and deletion through set-based statements where equivalence can be proved. Keep legal retention, paired reversals, stale-preview rejection, carry-forward and atomicity. [Fingerprint](src-tauri/src/services/data_management.rs#L304) · [Scope](src-tauri/src/services/data_management.rs#L716) · [Execute](src-tauri/src/services/data_management.rs#L2248) |
| Permanent customer deletion | The other destructive workflow uses a separate `evaluate_tx_scope` branch and shares the preview fingerprint, protected-invoice check, historical summarization and reconciliation. Its commit path was inspected without execution. Keep statutory and attachment eligibility intact and apply the same bounded preview design. Destructive completion requires separate size-scaled acceptance. [Scope](src-tauri/src/services/data_management.rs#L853) · [Permanent branch](src-tauri/src/services/data_management.rs#L2413) |

The duplicate lookup probes establish scan cost but do not measure full posting throughput or confirm an incorrect financial outcome. Fast variants were read-only experiments. Warmth, connection overhead and VM conditions were not held constant between every pair.

### Exports, backup and recovery

| Operation | Evidence, root cause and proposed correction |
| --- | --- |
| Customer statement and register PDF/XLSX; saving to Downloads | **QA-50-06 (High).** The customer export's ordered 4,000-row SQL took **87.2 ms** on the sealed copy. The common builder calculates the same party financials twice, reads the report into memory, and assembles document output and Base64. Export runs on the long-operation worker but holds `with_conn` through report preparation, layout and encoding. Downloads decodes the same bytes, writes the file and registers it while holding that connection on the default lane. These are confirmed lock and allocation paths. Large document rendering, XLSX compression, IPC allocation, file write and peak memory remain unmeasured. Earlier native PDF/XLSX parsing established scoped output parity (§46). Read one consistent report snapshot, reuse its totals, release the writer connection, and render into a validated temporary file with bounded memory. Publish it atomically under a short metadata transaction or recoverable publish protocol. Validate integer-paise totals, chronological order, attachment links and XLSX file limits. [Report builder](src-tauri/src/services/customer_export.rs#L344) · [XLSX encoder](src-tauri/src/services/customer_export.rs#L1811) · [Export lock](src-tauri/src/lib.rs#L1233) · [Download save](src-tauri/src/services/downloads.rs#L236) |
| Local backup creation and listing | **QA-50-07 (High at scale).** The older installed 4.93 GB backup took **1,919.13 s** and matched the manifest SHA-256 (§47). The current candidate's small fixture took **368 ms** (§49). Current creation uses SQLite online backup isolated from the writer, then performs full integrity and checksum passes. Listing a sealed local backup also hashes its database before accepting it. Separate snapshot, integrity, SHA-256, attachment and publication metrics before changing the path. Use bounded I/O concurrency and combine passes only where the checks remain equivalent. Validate user-selected, restored and eviction candidates fully. Keep latest-good protection and atomic publication. [Backup](src-tauri/src/backup.rs#L140) · [Listing](src-tauri/src/backup.rs#L290) |
| Cloud backup, downloading and interrupted transfer | Previous verified manual backups of a **25.21 MB** encrypted archive took **13.03 s** on Drive and **19.69 s** on R2. Their corresponding local decrypt/restore stages took **0.394 + 0.786 s** and **0.330 + 0.783 s**, excluding download. The provider download paths stream into `.part`, sync it, then reread it for SHA-256 and remove it on failure. They start a fresh GET on a subsequent attempt. Drive refreshes expired credentials on HTTP 401. No 3M download or recovery timing was measured. Compute SHA-256 as bytes arrive and retain the durable flush and expected digest. Evaluate restartable authenticated byte ranges pinned to the exact object version. Restoring an older object can also download and decrypt newer archives to establish the cleanup generation. A cryptographically bound manifest may avoid those extra volumes while preserving rollback prevention and legacy recovery. [Drive download](src-tauri/src/cloud/google_drive.rs#L1093) · [R2 download](src-tauri/src/cloud/r2.rs#L850) · [Recovery selection](src-tauri/src/cloud/sync.rs#L1740) |
| Local and encrypted restore | **QA-50-08 (High at scale).** Historical 3M restore was interrupted by the operator during staging after 45+ minutes. It was still reading at **13.1–14.7 MB/s** in a sampled interval and did not publish a restored dataset. The current small-fixture restore took **1.584 s** and preserved exact balances, rows and checksums (§§47, 49). The current code retains maintenance, reader and writer exclusion through validation and swap. It copies and checks staged data, captures a safety snapshot, verifies the recovery snapshot again for replay and verifies the installed copy. New encrypted archives use bounded frames. Legacy decryption can materialize its payload in memory. Stage expensive verification before the exclusive publish interval where safe, with immutable staging, a rechecked dataset revision, explicit progress and a durable recovery marker. Preserve per-artifact hashes, SQLite integrity, attachment reconciliation, full pre-restore recovery and replay after interruption. [Restore exclusion](src-tauri/src/state.rs#L694) · [Restore staging and replay](src-tauri/src/backup.rs#L1120) · [Bounded and legacy decryption](src-tauri/src/cloud/crypto.rs#L517) |

### Acceptance status and priority

The **500 ms** target is open for installed Customer Details, ledger search and Entry. The ordinary write target remains open for all measured preflight failures and unmeasured end-to-end commits. The strongest first changes to review are plan-stable primary-key and party-scoped queries, followed by snapshot reads isolated from the writer and narrowed refreshes. Use the same 3M fixture on native AMD x64 to separate emulation and host storage from these query-shape failures. Prior matched SQL measured about **1.57×** emulation CPU cost (§48), while the observed scan counts show extra work independent of emulation.

Before closing acceptance, measure cold and warm action-to-visible latency under concurrent workloads. Record queue, mutex, SQL, commit, renderer and file-transfer timings, peak memory and I/O. Exercise recovery, integrity and error reporting on an isolated writable copy with deliberate resource pressure, slow storage and interruption. Prior checks cover scoped transactional and recovery boundaries. They do not establish a sustained low-memory, slow-disk or network acceptance result for this 3M candidate. The Mac had **8.3 GiB** free. A complete fresh 3M restore needs the staging and install copies as well as a destination safety snapshot, so a live restore was not launched.

Raw evidence is in `resumption/real-user-589a05c/critical-path-audit/` in the durable QA workspace, including the UI, real IPC and exact SQL plans. The shared Windows VM and sealed recovery point were preserved. No application fixes were made in this investigation.

## 51. Permanent critical-operation corrections

Built on the §49 Windows candidate and the existing §50 measurements. This source change preserves SQLite, exact integer-paise calculations, the Windows x64 package, and the existing recovery formats. The 500 ms target applies to ordinary action-to-visible completion. The established 650 ms gates remain in their prior scope.

| Finding | Correction and scope |
| --- | --- |
| QA-50-01 | Customer Details now authenticates once and loads the header, cards, and chronological first page in one bounded WAL snapshot. Workspace, register and report reads use separate connections and workers. An obsolete ledger or register search can be interrupted after a newer request is accepted. Filtered history keeps keyset paging and batched items. Terminal errors provide retry and return controls. |
| QA-50-02 | Explicit Entry date-index and transaction/party primary-key seeks protect the measured plans from stale statistics. Startup and recurring maintenance call bounded SQLite optimization away from the window and writer queue. Tests exercise actual query text with ordinary and deliberately stale planner statistics. |
| QA-50-03 / QA-50-04 | Posting response hydration uses transaction and party primary keys. Payment duplicate checks use the existing reference, party/date/amount and attachment indexes. Matching receipt IDs use a deduplicated indexed union. Existing payment confirmation, idempotency and financial transactions stay in place. Sale and payment edits invalidate both affected party ledgers if a posting changes party. |
| QA-50-05 | Schema v19 introduces a transactionally updated cleanup revision. Preview computation uses a WAL snapshot and only its approval record requires the writer. Cleanup checks the revision and current statutory cutoff under its write transaction. The party scope, reversal lookups and item totals use indexed scopes and batches. Historical accounting formulas, pre/post report reconciliation, legal holds and atomic deletion remain in place. Restore clears old cleanup approvals. |
| QA-50-06 | Customer statement rendering releases the snapshot before PDF layout or XLSX compression. XLSX writes directly to a temporary file. Customer statements no longer transfer the file over IPC as Base64. Report downloads are flushed and staged outside the writer, then published atomically with a short reauthorization and history update. Other reports use a separate read snapshot and the existing Base64 compatibility path. The PDF library still materializes the output before writing. |
| QA-50-07 / QA-50-08 | Restore verifies the selected database and attachments before taking exclusive publication locks. The incoming local database still gets a size, destination SHA-256 and SQLite check. Recovery replay and installed-copy verification remain in place. Cloud downloads hash incoming segments and on interruption may make one conditional range request for the same strong ETag. A different ETag, offset, content range, final size or expected hash rejects the download. Full archive authentication and manifest validation still gate recovery. |

SQLite recommends bounded automatic planner-statistics maintenance and supports explicit join-order control for demonstrated planner failures. WAL allows independent readers with consistent snapshots and still requires limiting snapshot lifetime. FTS5 trigram indexing has limits for short terms and wildcard patterns. The party ledger uses a scoped item lookup that preserves the original LIKE predicate. Broad global searches and exact totals still require separate scale evidence. [SQLite maintenance](https://sqlite.org/lang_analyze.html) · [SQLite join planning](https://sqlite.org/optoverview.html) · [SQLite WAL](https://sqlite.org/wal.html) · [SQLite trigram search](https://sqlite.org/fts5.html)

Drive supports byte ranges for blob downloads, while R2 documents range and conditional GET. The controlled resume test verifies continuation and changed-object rejection. Provider-specific live recovery on this build needs separate evidence. [Drive partial downloads](https://developers.google.com/workspace/drive/api/guides/manage-downloads#partial_download) · [R2 GetObject compatibility](https://developers.cloudflare.com/r2/api/s3/api/)

### Verified build and local regressions

- The final source passed **70 Rust tests** on the development host. The run covered 37 unit and crash-recovery checks, 21 production integrity checks, 7 backup-retention checks, and 5 isolation and recovery checks. It included the checked byte-range continuation, changed-object rejection, stale-statistics plan checks and transactional cleanup-revision regression. The existing migration crash fixture was updated to reconstruct v17 before simulating an interrupted upgrade to the current schema.
- The frontend build, three Vitest integrity checks and one Playwright Entry precision check passed. The initial Schema v19 Windows x64 cross-build produced an unsigned NSIS candidate with installer SHA-256 `c3b7e1cf404dc0fe7dd27d1dcf013ca8d8652ff9baa38f67492030529e4ab958`.
- Independent extraction of the verified installer identified an AMD64 payload with SHA-256 `1149884e4d99d9429360634aa501c46a8dbcc2229d6165f8514913a99911fa17`. Windows reported the same digest after installation. The earlier raw build executable digest differed from the embedded package payload, so the installation guard was updated to use the independently extracted bytes.
- The previous isolated QA process failed graceful shutdown. A five-second diagnostic observed about **140 MB** of reads, **zero bytes written**, unchanged database and WAL timestamps, and no active backup or restore staging in its workspace. After a second unchanged-observation guard and executable identity check, only that disposable process was stopped. The shared VM stayed running.
- The interrupted 3M restore staging copy was retained because its SHA-256 differed from the sealed source. The sealed source still matched its documented checksum. Only reproducible host compiler outputs were removed to reclaim space. The guest had around **13.48 GB** free before v19 migration. Native AMD acceptance remained blocked at the laptop's authorized endpoint.


### Installed Windows results and release decision

On the initial build, one-time Schema v18 to v19 startup took **393.680 s**, including the 4.93 GB safety copy. A subsequent installed PDF attempt took **84.5 s** and reported `database is locked`. The status poll repeatedly took approximately **16.4 s** while ordinary workspace reads could still finish. The follow-up isolates status as an authenticated read and makes automatic planner analysis yield to pending writer work. The 70 Rust checks passed again after that change. The updated NSIS candidate SHA-256 is `4ab34db2e78dae5c5e1d512ce4e9a836315ecc0a6c166979e7ba810e00595b9b`. Its independently extracted and installed AMD64 payload SHA-256 is `d1976570f834f30c8555d3178edb578c05a96ca01ed23e60b84c8420e19ddac7`.

| Installed Windows x64 on UTM ARM | Observed result |
| --- | --- |
| Repeat startup and login on existing 3M profile | **7,065 ms** process launch to Unlock. **416 ms** unlock to visible shell. Ordinary startup missed 3 seconds. |
| Customer Details | Focused first visit to customer 125 on the initial v19 build **341 ms**, repeated **90 ms**. The follow-up build's first visit to customer 124 took **1,071 ms** with **569 ms** IPC. Revisit **115 ms**. A visit while the broad Sales read was pending took **135 ms**. The first-use 500 ms gate remains open. |
| Searches | Customer Ledger no-match search **877 ms** input to visible result on the follow-up build. A selective Payments party search **322 ms** IPC and **854 ms** to visible rows. Payments wildcard **16 ms** IPC. The broad Sales read was still pending after navigation to a fully usable customer page. A subsequent first-use test with a fresh broad term remained pending after **18.05 s** and was superseded. A cached visit with the prior broad term rendered within **335–360 ms** without a fresh IPC completion. Read isolation passed. Cold global search remains outside acceptance. |
| Post, edit and reverse on a new synthetic party in the 3M workspace | Sale **353 ms**, payment received **356 ms**, payment made **243 ms**, adjustment **265 ms**, payment edit **381 ms**, and reversal **196 ms** through visible completion. The four original postings reached **9,117 paise**, the edit changed the due to **9,017 paise**, and the reversal left **8,916 paise** and zero journal debit-credit drift for the checked postings. No existing customer's postings were changed by this sample. |
| Cleanup | Carry Forward Balance preview and its confirmation controls in **273 ms**. No destructive commit was run on the 3M fixture. Host tests covered stale preview rejection and financial reconciliation during eligible cleanup. |
| PDF and XLSX | The follow-up returned maintenance status in **6 ms**. Customer PDF and XLSX were published in **406 ms** and **367 ms**, respectively. The PDF had **268 pages** and the XLSX had **two sheets**. The independently parsed files matched the expected **97,790,865 paise** balance for the existing **4,001-posting** party and their Windows output checksums. |
| Small installed backup and restore | Initial v19 candidate manual backup **367 ms**, restore **965 ms**. It answered health while the operations ran, restored three postings and **16,035 paise** due, removed the synthetic sentinel, and passed integrity, foreign keys and journal parity. Saved backup checksum matched the manifest. |
| Fresh installed setup | Initial v19 candidate bootstrap, PIN replacement, account creation and sale passed. New opening plus sale reconciled to **18,590 paise**. The executable used for this scope is identified in the Windows fresh-profile evidence. |

The **500 ms** target was met for the sampled writes, edit, reversal and cleanup preview. First-use Customer Details, search latency and ordinary startup still need improvement. Use a verified, transactional, rebuildable party summary for long histories once sufficient storage is available for migration and restore testing. Global search needs separate cold-query verification before adopting any index that changes short-term or wildcard behavior. The new read paths avoid the earlier long lock in the observed scenario. The pressure and long-duration acceptance campaign remains open.

The checksum-verified sealed v18 source and the v19 migration safety copy remain available. The guest had **8.47 GB** free after migration. A fresh 3M restore needs at least **9.87 GB** for the staging and install copies, plus the destination safety copy and any migrations. No separate 1M database was available, and the native AMD laptop's authorized SSH endpoint did not respond. Full 3M backup and restore, 1M UI acceptance, live provider interruption on the new downloader, sustained low-memory/slow-disk testing, and native x64 acceptance remain open. The installer is a local validation candidate. GitHub push, hosted CI and prerelease were held at the requested acceptance gate. **Commercial release remains NO-GO.**

The retained test evidence and extracted installer checksums are in `resumption/real-user-589a05c/permanent-critical-operations/`. The installed application and Windows VM were left running.

## 52. Schema v20 Customer Details and Sales search

### Root cause and implementation

- The first v19 Customer Details visit took 1,071 ms to show all content, including 569 ms in the workspace IPC. The active-ledger aggregate repeated a scan of that customer's full transaction history. Schema v20 maintains the active financial totals and posting count in the same SQLite transaction as each posting, edit, reversal and deletion. Customer Details reads those totals and the first ordered ledger page in one read snapshot. Existing historical carry-forward, archived financial totals and current balance remain the authoritative values where applicable. [Projection](src-tauri/src/search_projection.rs) · [Customer financials](src-tauri/src/services/customers.rs) · [Ledger](src-tauri/src/services/ledger.rs)
- The v19 broad Sales search for `Synthetic customer 2` was still pending after 18.05 s. The old path expanded every matching customer's ledger into individual posting IDs, exceeded the 150,000-ID bounded path and fell back to the general transaction search. The v20 path sums matching customer ledgers from the projection, fetches eligible date-ordered rows per customer, and unions distinct transaction-text matches. SQLite FTS5 trigram indexes distinct normalized notes, references and item names, which are then joined to source postings by existing indexes and a narrow long-notes index. The final LIKE predicate preserves substring and wildcard semantics. Short or wildcard-heavy terms may scan the phrase dictionary. Filtered, later cursor pages and queries with more than 150,000 distinct text-only postings can still use the existing exact path. [Sales query](src-tauri/src/services/indexed_sales_search.sql) · [SQLite trigram behavior](https://www.sqlite.org/fts5.html#the_trigram_tokenizer)
- Sales, Payments and filtered ledgers use separate bounded workers and independent WAL readers. Customer workspace reads and posting commands keep their own lanes. Restore drains and reopens the readers before making the restored database available. The scheduling change removes a shared queue and connection as sources of interference. Concurrent work still competes for the machine's CPU and storage. [Dispatch](src-tauri/src/command_dispatch.rs) · [Connection and restore state](src-tauri/src/state.rs) · [SQLite WAL](https://www.sqlite.org/wal.html)

### Verified development build

- **71 targeted Rust tests passed** on the development host. These comprised 38 unit and recovery checks, 21 production integrity checks, 7 backup-retention checks and 5 isolation and recovery checks. The v20 regression compares exact Sales page IDs, active totals, wildcard and Unicode behavior with the existing query. It exercises edits, reversals, deletion, rollback, projection parity and FTS integrity. The migration crash fixture reconstructs the old schema before retrying migration.
- The unsigned Windows x64 NSIS installer built successfully. Installer SHA-256 is `c4b9ad3054bedfb11be85ac965332d3a5daf6c4498ff161b2e6ca02d52b5eeee`. Independently extracted AMD64 payload SHA-256 is `0d68187830b43fcf670a637f68dbd2710dec8089b256811343557bbc427440a1`. Windows installation and scale checks are tracked separately below.

### Installed Windows x64 measurements on UTM ARM

The installer and installed executable matched the digests above. The existing synthetic business reached Schema v20 and held 3,000,013 postings before the separate edit and reversal checks. Launch through the one-time v19 safety snapshot and v20 migration took **462.226 s**. Vault unlock took **374 ms**. The first detail navigation was measured after the upgrade with no preceding detail visit in that app process. The OS filesystem cache was left in its normal state.

| Check | Observed result |
| --- | --- |
| Customer Details first navigation | **180 ms** from click to all five financial cards and ledger rows in the DOM. The Playwright click-and-visible check was **300 ms** and workspace IPC was **101 ms**. The visible repeat rendered in **28 ms**. |
| Broad Sales search | `Synthetic customer 2` returned **355,200** active results, **14,008,996,684 paise** sent and **444,799,274 paise** received. IPC was **244 ms**. The first matching ledger rows were visible **846 ms** after input, including debounce and rendering. The v19 request for the same term was still pending at the 18.05-second cutoff. |
| Ordinary operations | Sale **283 ms**, received payment **226 ms**, made payment **148 ms**, adjustment **286 ms**, payment edit **392 ms** and reversal **263 ms**. The synthetic party reconciled to **9,117 paise** before edits and **8,916 paise** after reversal, with zero journal drift. The edit exceeded its prior 381 ms sample by 11 ms. All six remained below 500 ms. |
| Read during Sales load | The short-wildcard Sales request was in flight when navigation started. Customer Details rendered in **30 ms** with a **112 ms** Playwright check. Write latency under a sustained competing search remained pending at this checkpoint. |
| Customer exports | XLSX **336 ms** to verified publication. The first PDF took **1,985 ms**, including **1,655 ms** IPC. Its SHA-256 matched the v19 PDF byte for byte. The cold PDF sample exceeded the 500 ms target. |

The verified Mac gzip archives of the old interrupted restore staging database and the v18 migration safety database preserve their original byte lengths and SHA-256 digests. Reclaiming their redundant guest copies brought Windows free space from approximately **6.40 GB to 17.29 GB** before v20 migration. The guest retained one compressed staging duplicate that was still open. The sealed v18 source stayed in place. The 3M campaign uses a separate synthetic backup destination so managed retention cannot evict that source.

The independent legacy LIKE query matched all 50 first-page Sales IDs in order, **310,800 sent postings**, **44,400 received postings** and both paise totals. It ran alongside backup work, so its SQL runtime is excluded from the interactive latency comparison.

### 3M recovery and GitHub checks

The installed v20 app published the manual snapshot in **1,378.701 s**. Copying took about **439 s**, SQLite integrity validation about **895 s**, and the checksum phase about **44 s**. The QA runner separately matched the SHA-256 of the **5,210,767,360-byte** file to the manifest (`6d3634321bd49e1ef9f32aaa7052868567c9ab2516527a4d4c641596c5d50db7`) and recorded independent fiscal-year and transaction totals for **3,000,014 postings**. The source journal reconciled with zero debit-credit drift. There were no committed attachments in this scale fixture. The 3M run exercises local backup and restore. Previous attachment and encrypted-provider results retain their original scope.

The completed v19 migration safety database was archived with byte-for-byte SHA-256 verification before its Windows copy was removed. Reclaimed space brought the guest to **11.51 GB** free before the fresh restore, whose two incoming copies require **10.42 GB** before reserve and the fresh workspace safety snapshot.

The installed source is on the GitHub validation branch at commit `0818ab6`. The hosted integrity job passed on the draft PR. [Draft PR](https://github.com/Manthan-13521/HisabX/pull/1) · [Hosted integrity job](https://github.com/Manthan-13521/HisabX/actions/runs/49291069980/job/151658346483)

The first fresh-profile harness timed out before starting a restore. The follow-up used an existing three-posting synthetic seed in a new directory, authenticated normally, and restored the same verified backup. The installed app published the replacement and returned to the unlock screen in **3,495.384 s**. The app spent about **121 s** copying into staging and **118 s** copying into the installation location. Integrity, foreign-key and checksum checks accounted for most of the remaining time. Heartbeats responded during staging and verification.

The independent reconciliation passed in **4,186.799 s** from restore confirmation, including the installed app's restore and the QA runner's separate SQLite integrity and foreign-key checks. All **3,000,014 postings** matched the source by fiscal year, transaction type, reversal status and financial totals. The restored **6,000,036 journal lines** had debit and credit totals of **115,174,682,534 paise** each with zero drift. The fixture's customer balances and expense totals also matched. SQLite returned `ok` with zero foreign-key errors.

In a separate post-recovery check, an exact Sales search with amount sorting used the general path and stayed in flight for **85.004 s**. A received payment completed visibly in **437 ms**, and a sale completed in **219 ms**, both while the query was still running. The synthetic party finished at **9,816 paise** across seven postings. This measures isolation during the general search path, which still has a long runtime for broad amount-sorted results.

The repeated customer PDF published in **1,075 ms** (**1,038 ms** IPC) and again matched the reference file's SHA-256. The scoped 500 ms PDF gate remained open after this check.

A timed diagnostic build reproduced the PDF difference on the restored fixture. First-use report data preparation took **745 ms**, PDF rendering **121 ms**, and file flushing **7 ms**. The repeat took **66 ms** for report data and **105 ms** for rendering, with the same PDF checksum. The profile localized the delay to the cold report reader. The all-time statement reuses the durable customer summary and derives the excluded-reversal count from the covering customer index and verified active posting count. This removes two scans of the underlying transaction rows. Date-filtered reversal counts still query their exact date window.

The export follow-up used the payload extracted from the rebuilt x64 installer on the restored 3M fixture. Customer 124's first PDF published in **289 ms**, its repeat in **240 ms**, and its XLSX in **280 ms**. The PDFs matched the earlier reference checksum. All **28,053** populated workbook cells matched the independently retained reference. A different customer's first PDF took **679 ms** (**642 ms** IPC). A read-only comparison on the real fixture confirmed row and item order parity for physical-row-order queries, but their timings varied across customers and cache states. The normal indexed statement query remains in use. The cold PDF gate remains open.

Final candidate installer SHA-256 is `6747a3a3b5a551612b1a41a53887ca0e44a1c9f7f5a243271dfb0e21fe112dd1`. The extracted and exercised payload SHA-256 is `d172eef537ed69e77eb297c3858b4c8ab3e48b5251abc60d33d1e0578df3a9d7`. Commit `e924eba` changes only statement queries, their reversal regression and this report after the restore-verified source. [Candidate integrity job](https://github.com/Manthan-13521/HisabX/actions/runs/49357771053/job/151896231084)

**Validation prerelease remains blocked by the cold PDF gate.** The native AMD laptop's authorized SSH endpoint did not respond on a second check, so this revision's native x64 timing is still unverified. The Windows scale evidence and benchmark receipts are retained under `resumption/real-user-589a05c/scale-v20/`.

## 53. Targeted search and cold statement follow-up

- WebView2 instrumentation on the existing 3M profile measured **295–302 ms** from input to IPC, **237–238 ms** in IPC and **9–10 ms** from response completion to matching rows in the DOM. The frame measurement was **566–577 ms**. The 280 ms debounce accounted for nearly all pre-IPC delay. This trace corrected the interpretation of the earlier 846 ms driver measurement. Sales now uses a 100 ms debounce and binds its page cursor to the effective filters so a changed query starts on its first page.
- The 85.004 s amount-sorted search fell outside the chronological first-page optimization. The legacy plan scanned transaction and item indexes with a temporary B-tree for amount ordering. A covering scan without text matching still took **11.399 s**. The term matched 1,250 parties covering **2,250,001** active sales, with only three active sales for other parties. Its four matching dictionary terms represented **3,000,000** field occurrences. Schema v21 adds a partial active-sales amount index. Broad matches can check the small remaining party scope for notes, references and items while retaining exact totals and legacy tie order.
- Cold PDF data retrieval remained concentrated in ledger and item reads. On adjacent test parties, 4,000-row ledger reads took **95–266 ms** and 3,200-item reads took **35–174 ms** on the read-only comparison. Bulk and physical-order query alternatives had variable results under shared filesystem cache conditions.

The migrated 3M QA profile showed matching Sales rows in **370 ms** and **475 ms** on two first-use terms, with frame measurements of **401 ms** and **499 ms**. The repeated term reached the DOM in **121 ms**. The original broad amount-sorted search returned in **75 ms** on first use, **7 ms** on repeat and **71 ms** in ascending order. The narrower amount-sorted search took **43 ms**. An independent SQL oracle matched all first-page IDs in order and reconciled the broad search's **2,250,001** postings, including **78,879,498,812 paise** sent and **13,773,384,148 paise** received.

The statement reader now joins items through their transaction index in the same chronological cursor. It advances the running balance once per posting and retains invoice lookup, item order and filtered totals. The regression covers reversal counts, multiple lines and an item filter. Customer 371's PDF published in **518 ms** on its first run with the new reader, compared with **788 ms** on the separate pre-change run. For two customers whose statements this candidate had yet to export, the measured click-to-publication times were **563 ms** and **289 ms**. The repeated sample took **199 ms**. XLSX took **241 ms** to publication. Customer 371's PDF matched the reference byte for byte, as did both copies of customer 624's PDF. All **28,053** populated workbook cells matched after normalizing the generation timestamp.

On the final payload, a payment and a sale completed in **368 ms** and **243 ms**, respectively. The synthetic account reconciled to **9,816 paise** across seven postings. The app upgraded the existing restored QA copy after preserving a **5,210,767,360-byte** Schema v20 safety snapshot. Section 52 retains the evidence for the completed 3M backup and recovery campaign.

The rebuilt unsigned x64 installer SHA-256 is `2bd3d3263b1919d133c9ea0ddcf4235a309a9a31c0f0ee3544d8f23af11ccda2`. The independently extracted payload exercised on Windows has SHA-256 `7646b620ba82856df554b67ac0b6bff9938cc44928b6f20413e20038e0b94748`. Hosted integrity passed for the code revision `3dd646a`. [Draft PR](https://github.com/Manthan-13521/HisabX/pull/1) · [Candidate CI](https://github.com/Manthan-13521/HisabX/actions/runs/49371309931)

### Approved performance threshold and release status

On 15 December 2026, the owner approved **600 ms** as the cold PDF export limit. The final candidate's **563 ms** first-use click-to-publication result **passes** on the existing 3M Windows VM fixture. The **500 ms** target applies to ordinary operations. Performance work is closed on the current implementation, and the verified measurements above serve as the acceptance evidence.

Native AMD acceptance for this candidate is pending. The authorized laptop's SSH endpoint timed out when checked again. Native acceptance gates the draft PR merge, post-merge CI verification and validation prerelease publication. Scale evidence is retained under `resumption/real-user-589a05c/targeted-v20-final/`.

## 54. Historical cleanup follow-up

Baseline is installed x64 v21-stream under Windows 11 ARM emulation. A writable copy of the existing Schema 21 QA fixture contained **3,000,019 postings**. The original fixture was preserved. **Delete Records Before Date** opened and rendered its approval preview in **3,681 ms** for Synthetic customer 0. This run exceeded the 500 ms target. The legacy dialog showed “Deleting…” after **180.311 s** for **4,000 statutory archival candidates**. The guest later stopped. After reopening Windows, the copy had no committed cleanup audit row and the party due was still **98,179,898 paise**. This is evidence of an uncompleted operation, with the restored read showing no cleanup commit.

QA-50-05 already replaced the workspace fingerprint scan with a transactional revision and moved preview reads to a WAL snapshot. The current review found extra party-status counts and a second ledger scan for item counts, a submit handler that could issue duplicate requests, and sanitized local backup work holding the command writer after a deletion. Both confirmation modals now guard one submit, keep execution inputs fixed, retain errors with a refresh action, and show worker phases through a per-request IPC channel. Preview reuses the selected IDs for batched indexed item counts and propagates SQL errors. Automatic local backup replacement uses the existing verified snapshot path under the maintenance and backup locks, leaving the command writer available during copying and verification. Transactional revision, retention, journal, balance, report, and foreign-key checks remain in place.

Supporting evidence includes two focused frontend tests, six smart data management tests, and seven backup retention tests. The duplicate-submit regression originally sent two IPC requests and now sends one. The x64 NSIS candidate built successfully and its extracted payload is PE32+ x86-64. Installer SHA-256 is `6f7e92c11e72e63ab1145dc664487df85c310c37eb5ac0fff59ee5b55e0354c8`. The inventory found **129 IPC commands and 360 source control sites**. An exhaustive interaction audit, candidate Windows timings, end-to-end scale financial reconciliation, and verification of this revision's hosted CI remain open.

The candidate code is `e808b78`. Hosted integrity passed. The crash-recovery regression also passed locally, covering rollback before commit and recovery of queued file cleanup after commit. The installer payload SHA-256 is `24022fbc0672611d74385668bd9842e0990816bcccdd96122301633ef73fe91a`. [Hosted integrity run](https://github.com/Manthan-13521/HisabX/actions/runs/49542089531)

On the extracted Windows x64 candidate, Playwright passed **Delete Records Before Date**, its repeat, and **Carry Forward Balance** on a separate small synthetic fixture. The first cutoff removed exactly two eligible records, the repeat removed zero, the carry-forward opening was **17,500 paise**, and the independent customer and journal checks showed **₹0 drift**. SQLite integrity and foreign-key checks passed. The three-case Windows run reported zero browser errors.

On the 3M copy, authenticated preview IPC took **79 ms** for a seven-record carry-forward and **63 ms** for a cutoff with 1,990 statutory archival candidates. These are IPC measurements. The older 3,681 ms baseline includes UI and used a different cutoff. The candidate acknowledged the large-fixture execution with queue status while automatic backup was active. An exact before/after timing comparison requires the same cutoff and UI measurement boundary.

The candidate's read-only navigation run opened all **10 main routes** on the 3M fixture and inventoried **142 visible control instances**, with zero browser exceptions and no change to the financial revision. Full interaction coverage remains open. The large cutoff case reached its UI preview in **253 ms** and showed separate validation and pre-cleanup reconciliation phases. The first 3M carry-forward attempt stayed queued past the 15-minute observation window while the daily backup held the maintenance gate.

SQLite plans on the 3M fixture confirm that the cutoff seek uses the customer prefix of `idx_tx_cust_date`. The exclusive ISO date remains a residual predicate because that index stores the epoch date. The trial-balance query reads journal lines through `idx_jl_account`, while the unbounded active report aggregate scans transactions. The cutoff run without a scheduled daily backup entered the pre-cleanup reconciliation phase within **753 ms** of confirmation. These plans explain why a fast preview can coexist with lengthy atomic execution. Unbounded financial verification and serialization with backup remain measurable costs.

With the daily backup disabled in the dedicated cutoff test copy, the Windows payload moved from pre-cleanup reconciliation to the archive/apply stage at **587.835 s** after confirmation. The long delay therefore persists inside the workspace-wide financial snapshot even when the backup gate is free. The apply phase lasted approximately **60.5 s** before the UI entered pre-commit reconciliation at **648.377 s**. The UI continued exposing its phase and state.

The **15-minute** preview validity window can elapse while an execution request waits behind the automatic backup. The follow-up routes cleanup execution to a dedicated bounded worker. If backup, restore, or maintenance already owns the gate, an authenticated request receives a conflict immediately with instructions to refresh its preview after that work finishes. The same gate still serializes irreversible execution, and the execution transaction still rejects expired or stale approvals. All three targeted command tests passed, including the held-gate response and unauthenticated rejection. The Windows and CI results for this follow-up are recorded below.

The follow-up Windows x64 installer for `0824e27` has SHA-256 `59050293e59ddbf327e0ceb6802b674f186716ea8a82690cd527cb49fe96ce24`. Its extracted payload was verified on Windows with SHA-256 `308a378ddc4e3f439b8ecdc267aab40bc96f11ae5f9060e32a5ee8295f5dd47e`. All three small-fixture Playwright cases passed again on this exact payload, including cutoff, repeated cutoff, and carry-forward, with the same **17,500 paise** opening, **₹0 drift**, clean SQLite checks, and zero browser errors. Hosted integrity passed for `0824e27`. [Follow-up integrity run](https://github.com/Manthan-13521/HisabX/actions/runs/49548821174)

The 3M **Delete Records Before Date** run committed. The **253 ms** preview used the exclusive cutoff **2024-07-21**. The run took **1,591.990 s** from confirmation to completion. The scoped ledger went from **4,001** detail rows to **2,011**, with the exact ordered set of protected posting IDs and dates, one opening posting, and **₹0** change in the stored customer balance. The selected **1,990** records were subject to statutory archival. Workspace-wide independent fiscal-year journal, SQLite integrity, and foreign-key checks were started after commit. Large execution remains slow on this Windows ARM VM.

The persisted cutoff checkpoint independently matched all customer balances and gross journal totals by account and fiscal year, with **₹0 drift**. The VM later stopped during standalone SQLite checking. On restart the original carry-forward attempt still had **zero committed cleanup audits**, **seven** active records and the same **9,816 paise** balance. Its completed daily QA backup was preserved. Only the interrupted, unpublished sanitized snapshot in the separate cutoff copy was discarded. The cutoff SQLite checks resumed from their recorded stage, and Carry Forward started once on the rebuilt payload with scheduled daily backups disabled only in that disposable test copy.

The resumed cutoff check reported **zero foreign-key errors** and started the independent full SQLite integrity scan. On the final payload, the first Carry Forward preview after restart appeared in **2,576 ms** on the 3M fixture. That first-use UI sample exceeds the 500 ms gate even though the earlier IPC-only sample was 79 ms. A repeat UI sample after commit took **72 ms** for the now-empty detail scope. During pre-cleanup processing, a 60-frame sample produced **16 ms** p95 frame intervals and a **181 ms** application heartbeat response.

The 3M **Carry Forward Balance** run committed on the `0824e27` payload in **1,314.296 s**. The seven detailed postings were cleared, exactly one opening posting remained, and the customer balance held at **9,816 paise**. Validation began at **254 ms**, pre-cleanup reconciliation at **805 ms**, ledger updates at **538.841 s**, and pre-commit reconciliation at **610.402 s**. The exact financial checks before and after ledger changes account for most of the time. The run continued to independent fiscal-year journal, customer-balance, SQLite integrity and foreign-key checks after commit.

Both commits passed the application's transactional parity checks for trial balance, Profit & Loss, cash flow, customer and worker balances, and foreign keys. The independent cutoff oracle additionally matched all customer balances and fiscal-year journal totals. The final independent Carry Forward oracle and standalone SQLite scans have no observed completion receipt. The last successful guest probe at **23:53 IST** recorded continuing reads by both validation runners. Subsequent UTM command and file-transfer requests timed out while the VM remained marked running. The VM and its scheduled checks were left active. A follow-up Playwright task was staged to check keyboard navigation, Settings refresh, Calculator, Downloads, and cancellation of both cleanup forms after the standalone checks. Those follow-up results and full control coverage remain unverified.

The **500 ms** first-use Carry Forward gate is open. Native AMD Windows x64 acceptance also remains open after the authorized laptop's SSH port probe timed out. The candidate stays on the draft validation PR. [Hosted integrity for the work and 3M commit evidence](https://github.com/Manthan-13521/HisabX/actions/runs/49611192325)

### Scheduled-check and preview follow-up

On 16 December, UTM still listed Windows 11 ARM as started. Guest RPC timed out, and attempts to restore the console through the UTM library did not expose a usable Windows desktop. The host watchdog's last readable checkpoint is **23:53:06 IST on 15 December**. It records the cutoff foreign-key pass and integrity scan start, and the Carry Forward oracle start. The later checks have no retrievable result. The VM stayed running, and no cleanup execution or full stress suite was replayed.

The **2,576 ms** first-use sample starts before Playwright activates the menu item and ends when the confirmation PIN input becomes visible. Its timer includes Playwright action readiness, WebView rendering, IPC, and both database phases. The earlier **79 ms** IPC result used a different run, and the **72 ms** warm UI result used the empty post-commit scope. None partitions the first-use latency. Source review confirmed that `cmd_preview_data_cleanup` shares the report/export queue, acquires the report reader to prepare the scope, and then acquires the writer to verify and persist the revision. The party scope also reads the workspace's protected invoice links. Their individual contributions to this sample remain unmeasured. A matched Windows trace must capture menu activation, IPC queue and work, reader and writer waits, per-statement SQL, revision validation, and confirmation rendering before any of these paths can be identified as the cause.

The existing QA coverage matrix now maps receipts to both cleanup IPC commands and six cleanup controls. All other control and conditional paths require scoped evidence. The installer remains the verified `0824e27` artifact, and the previous report commit `8e47882` passed hosted integrity. [Hosted integrity run](https://github.com/Manthan-13521/HisabX/actions/runs/49615678844)

After the Windows console was reopened, the saved cutoff result was recovered through a dedicated local QA exchange folder. Its independent `PRAGMA integrity_check` returned **ok** at **01:11:53 IST on 16 December**, with **zero** foreign-key violations. Carry Forward independently matched all customer balances and fiscal-year gross journal totals with **₹0 drift**. The standalone Carry Forward check also returned **ok** and **zero** foreign-key violations. The Mac monitor collected its completion by **01:49:12 IST**. All follow-ups reused the committed copies.

The installed-payload control audit passed keyboard help, keyboard navigation, Calculator arithmetic and clear, Downloads navigation, and cancellation of both historical cleanup forms with unchanged financial revision and audit count. Settings Refresh Stats timed out in that run. The first Carry Forward preview for Synthetic customer 0 took **8,683 ms** while the cutoff preview took **321 ms**. Subsequent warm Carry Forward clicks reached the confirmation in **18–164 ms**. The six-case audit recorded no browser exceptions and covers only the listed paths.

A diagnostic executable split the cold preview by stage. The seven-record case took **431 ms** from click to confirmation and **606 ms** through the frame measurement. Of **398 ms** in IPC, **329 ms** waited for the primary connection while a Dashboard receivables read ran. Report queue and reader-lock waits were each below **1 ms**, scope preparation finished at **39 ms**, and the two revision checks took roughly **4 ms** and **1 ms**. A 4,000-row Carry Forward case spent **395 ms** in the indexed scope query and took **448 ms** to confirmation and **527 ms** through the frame measurement. The cutoff sample took **61 ms** to confirmation. A physical-row-order query returned identical rows on six parties, with first-read times of **275–475 ms** versus **254–287 ms** for the existing plan on alternating parties. The existing indexed query was retained.

The confirmed primary-connection contention was reproduced in a targeted regression. Preview persistence now uses a short SQLite write transaction while the report reader protects the active dataset from replacement. It reauthorizes the session and verifies the revision inside that transaction before storing the preview. The concurrency case failed before the change and passed after it. Four command tests, six smart data-management tests, seven backup-retention tests, and three diagnostic IPC tests passed locally. The production Windows x64 build and post-change measurements are tracked below.

The `bb91f33` NSIS build produced a Windows x64 installer with SHA-256 `9483750c713bed2975082160280ccb1171a444d2687b83c9cfa325e98eb1dee3`. The VM verified SHA-256 `2331d6f1e380f0b751f85986a2b582fbd34f6b6e11337f10ece7d1645e3305e2` and ran the x64 executable extracted from that installer on the committed Carry Forward test copy. GitHub's integrity workflow passed on the same source commit. [Hosted integrity](https://github.com/Manthan-13521/HisabX/actions/runs/49640676791)

| Rebuilt payload measurement | Confirmation visible | Frame measurement |
| --- | ---: | ---: |
| Carry Forward, five-record QA scope | 68 ms | 219 ms |
| Carry Forward, empty post-commit QA scope | 105 ms | 412 ms |
| Carry Forward, Synthetic customer 1 | 205 ms | 289 ms |
| Carry Forward, Synthetic customer 0, 4,001 detail rows | 528 ms | 633 ms |
| Delete Records Before Date, default cutoff | 94 ms | 214 ms |
| Delete Records Before Date, 2024-07-21, matched 1,990 archival candidates | 487 ms from date entry | — |

On 16 December the owner approved **600 ms** to visible confirmation for historical deletion previews. Carry Forward passed at **68 ms** for five records and **528 ms** for 4,001 records. The matched cutoff passed at **487 ms**. The separate frame samples document rendering after confirmation. Both preview cancellation checks preserved the financial revision and cleanup audit count. The **500 ms** target for ordinary operations and the **600 ms** target for cold PDF exports continue to apply.

Ten scoped interactions passed across the ten modules. The new receipts include Dashboard shortcut routing, Entry day/week and sort, Customer add cancellation, Sales direction, Payments receipt filtering, Expenses status and date controls, Payroll add cancellation, Invoice GST mode, Analysis fiscal-year controls, and Settings Refresh Stats. The Sales retry matched a **Sales Return** as an incoming product. The earlier assertion looked only for the Product Received label. Settings stats refreshed in **101 ms** on the rebuilt payload. The broader control audit recorded zero browser exceptions and the same financial revision. The coverage matrix still has unmapped controls and conditional paths. The scoped cases and independent integrity checks complete the time-boxed closeout.

The existing `bb91f33` NSIS package installed Hisab **1.0.0** for the current user on Windows 11 ARM. The installer and registered executable matched both SHA-256 values above. The installed x64 executable opened and unlocked the isolated Carry Forward copy. The startup check preserved the **9,816 paise** balance, financial revision, and cleanup audit count. See `resumption/real-user-589a05c/historical-cleanup/approved-install.jsonl`.

Full control and branch coverage remains pending. Large cleanup commits retain the measured durations above. Native Windows AMD/x64 acceptance remains blocked by a timeout at the authorized laptop's SSH endpoint on 16 December, and the validation prerelease remains pending.

## 55. Startup and committed customer cleanup follow-up

The earlier **1,314.296 s** Carry Forward run spent **538.841 s** reaching ledger updates and another **703.894 s** after entering pre-commit reconciliation. Both sides of the transaction read workspace-wide Trial Balance, Profit and Loss, and Cash Flow. The final checks recalculated each customer's balance from ledger records and walked every foreign key. Journal consolidation also looked up source IDs without supplying the leading source-type column of its existing index. The later manual 4,000-record Carry Forward for Synthetic customer 103 has a committed cleanup audit and zero remaining detail records. The operator's run has no instrumented click-to-completion timing.

The two customer-scope operations now reconcile exact daily amounts from indexed party reads and the historical summary buckets. They verify gross debit and credit amounts in each changed journal bucket, preserve the affected opening balance, compare stored customer balances, and retain one sequential journal balance check before commit. SQLite foreign-key enforcement remains active during the transaction. The complete post-maintenance checks read a WAL snapshot, leaving the command writer available for sign-in and posting. Other cleanup scopes continue using full report parity. Backup generation, statutory archival, and queued recovery work remain part of the cleanup transaction.

Desktop initialization keeps interrupted-restore and attachment recovery before the window opens. Routine attendance, Entry and housekeeping work uses the existing scheduler. Successful sign-in now commits the account update, session and audit together. The startup log records backend and WebView creation times for each launch.

Seven targeted cleanup tests and 21 production-integrity tests passed locally, with 64 cases for properties. The new rollback regression detects an unchanged all-time adjustment shifted into the next fiscal year. The targeted cleanup interruption and startup backup-retention tests passed. The seven backup retention tests and five isolation and recovery tests also passed.

The targeted mutation run caught the reversed daily-parity comparison. Its second sample, which removes the customer name from an existing party-day summary, survived the fiscal-boundary regression. This regression verifies money and date buckets. Party-name display requires separate coverage.

The SHA-256 verified Windows x64 NSIS candidate installed as Hisab **1.0.0** in the Windows 11 ARM VM. Installer SHA-256 is `903e50dcfced138dd2934bb05da99cfed3a97c4cf0b17521666387391a1e6315`. The bundled and installed executable matched `4cbe843072a29d8fadaec07d6eec457f45dfeca7925d7581b3da805b568f9cda`.

| 3M test copy | Launch to visible Unlock | Unlock to visible navigation | Confirm to committed, refreshed, usable ledger |
| --- | ---: | ---: | ---: |
| Delete Records Before Date, Synthetic customer 2 | 1,335 ms | 381 ms | 55,227 ms |
| Carry Forward Balance, Synthetic customer 1 | 1,581 ms | 286 ms | 209,758 ms |

An additional launch measured **1,586 ms** to the visible Unlock button, **337 ms** to navigation and **483 ms** from Unlock through the first populated Dashboard financial card. The native startup log attributed **19 ms** to backend initialization and **1,231 ms** to WebView creation in that launch. These samples meet the **3 s** startup and **500 ms** unlock targets on the tested VM profiles.

The startup samples used the existing Windows WebView profiles. The cutoff archived **2,040** eligible records, left the expected **1,960** detail records and preserved **98,176,825 paise** due. The timer stopped after the updated history count and balance were visible and the Delete menu could be opened again. Carry Forward archived **4,000** records, rendered the ledger with zero remaining detail records and verified the exact **98,180,513 paise** receivable. The pre-commit verification phase began at **29.759 s** and dominated this run. The previous backup maintenance rejected four early requests before releasing the gate. From the first rejected click through the refreshed ledger the elapsed time was about **4 min 54 s**. The observed Windows free space before these runs was about **1.02 GB**, and a prior sanitized local replacement remained pending. The original fixture stayed outside the cleanup write scope. Final acceptance remains pending.

The standalone Windows reconciliation compared the two changed copies with the retained original. All **1,254** stored customer balances and **29** fiscal-year/account gross journal buckets matched exactly. Fiscal-year sales, returns, freight, adjustments and cash inflow and outflow had **₹0 drift** on both copies. Both passed the full SQLite foreign-key check. SQLite `quick_check` returned `ok` on both copies. Receipts are in `resumption/real-user-589a05c/historical-cleanup/scoped-execution-ui.jsonl` and `scoped-execution-oracle.jsonl`.

## 56. Scoped historical cleanup and sanitized recovery follow-up

The previous 4,000-record run spent about 180 seconds in pre-commit verification after the ledger update phase. The two customer-scoped operations now verify the exact daily financial buckets, stored customer balances, and each changed journal bucket's gross debit, gross credit and zero net before committing. This removes a duplicate workspace-wide journal scan from the writer transaction. The background maintenance worker still checks all customer balances, the complete journal and SQLite foreign keys on a consistent read snapshot before publishing a sanitized replacement. It releases the historical cleanup gate during the audit, and checks the cleanup generation again before publication. Snapshots and restores remain serialized. Older managed recovery points are retired only after a verified replacement exists. If retirement is blocked, the work stays pending and can resume with the same sealed generation.

Storage on the Windows VM rose from **998,989,824 bytes** free to **10,139,435,008 bytes** at installation. The cleanup removed an incomplete unpublished synthetic backup and relocated a previous cutoff QA database to the Mac after independently verifying its database and WAL SHA-256 values. The retained original 3M fixture stayed in the Windows VM. The Mac cleanup removed **469 MiB** of generated Rust incremental build data. Host free space varies with the sparse VM disk and the preserved QA copies.

The Windows 11 ARM VM installed the x64 Hisab **1.0.0** candidate. Installer SHA-256 is `ea3b179b47b8080a6f3beb8d64e1a1f61c32b3768bca7203dc9e37736cf86876`. The installed executable matched `0a6ae5d6071e34b7a8209c087687111313e87778d9b4c87cfb0fbc9f45ad311e`. The package was built before adding the regression test below. The production payload corresponds to the implementation under test.

Local verification passed **7** Smart Data Management tests, **7** backup retention tests, and **21** production-integrity tests with 32 cases per applicable property. The protected-record, legal-hold and attachment regression passed. The automatic maintenance offline retry, crash recovery and stale restore regression passed using isolated providers. A new local regression blocked removal of an older managed recovery entry, verified that maintenance reported pending and preserved the sealed replacement, retried the same backup ID, and restored the sanitized generation into a fresh test database. The restored rows excluded deleted synthetic data and passed the foreign-key check.

An earlier sealed cutoff recovery point was also relocated to the Mac. Its **5,354,569,728-byte** database and manifest matched independent SHA-256 verification before releasing the Windows copy. Windows then reported **10,632,482,816 bytes** free while the pending replacement's staging database was still present. The Mac reported **17 GiB** free after relocation.

The first installed-app automation attempt reached Hisab's login window, but WebView2 returned HTTP 404 to the local test harness. No deletion was submitted in that attempt. The app resumed an earlier pending generation-4 sanitized replacement. The previous sealed recovery point was present while the **5,359,558,656-byte** new database was staged. During a 140-second sample, Hisab's read counters advanced by **18.73 GB** and its combined CPU time increased by about **121 s**. Write counters were unchanged. Those measurements establish active verification work during the sample. The replacement manifest had yet to publish at that checkpoint. The follow-up runner waits for that backup to finish before taking new Confirm-to-commit-and-refresh measurements.

After the generation-4 replacement completed, Windows reported **15,985,340,416 bytes** free. The new acceptance used an isolated app profile and verified the installed executable again before opening it. The timer stopped only after the cleanup had committed, the new ledger count and unchanged balance were visible, and the Delete menu opened again. The 2,040-record cutoff spent about **26.1 s** in ledger updates and statutory archival and **2.3 s** from entering final reconciliation to a usable ledger. The 4,000-record Carry Forward spent about **9.2 s** in ledger updates and **1.2 s** from final reconciliation to a usable ledger. Both commits advanced the cleanup generation exactly once, preserved the expected retained record IDs and showed no maintenance-gate rejection during the measured pair. The owner accepted **29.153 s** for the 2,040-record cutoff and **11.301 s** for the 4,000-record Carry Forward on 16 December. Both measured large cleanup cases are closed for performance.

<!-- hisabx-cleanup-acceptance-results:begin -->

### Installed Windows acceptance

The earlier generation-4 replacement finished before acceptance began.

| Operation | Confirm to committed and usable | Archived | Records remaining | Change in customer balance | Owner acceptance |
| --- | ---: | ---: | ---: | ---: | --- |
| Delete Records Before Date | 29.153 s | 2,040 | 1,960 | 0 paise | Accepted |
| Carry Forward Balance | 11.301 s | 4,000 | 0 | 0 paise | Accepted |

Sanitized replacement for the new validation scopes remains pending.

Fresh-profile recovery of the new 3M snapshot remains unverified.

The independent Windows SQL oracle matched the preserved original across all stored customer balances, fiscal-year gross journal buckets and fiscal reporting totals. Its standalone foreign-key check returned zero violations.

Windows acceptance and recovery checks continue from the saved QA state. Native x64 hardware acceptance and the commercial release gates remain open.

<!-- hisabx-cleanup-acceptance-results:end -->

## 57. Installed-app interaction follow-up and maintenance status

Eight additional cases passed in the checksum-verified installed Windows app with zero WebView page errors. The isolated synthetic workspace covered creating a customer with a ₹125.43 opening receivable, searching by business name, editing the customer and finding the updated record by mobile number, creating an expense category and a ₹43.21 unpaid expense, filtering and marking it paid, generating native XLSX and PDF files and seeing them in Downloads, cancelling and then confirming an expense reversal, and reopening the customer ledger with the exact ₹125.43 balance. File signatures and zero journal debit-credit drift were checked. This sample does not close exhaustive control coverage.

A committed cleanup immediately changes the ledger, then schedules background work to remove eligible unused attachments, checkpoint and optimize SQLite, and replace outdated managed backups with a verified snapshot of the cleaned database. A second cleanup confirmation may receive a maintenance conflict before any deletion is applied. The command requires a fresh preview and confirmation after the conflicting operation finishes. The user screenshots showed the posted Carry Forward balance and both the in-progress and completed maintenance states for their visible workspace.

A read-only VM check at 15:44 IST showed the separate instrumented generation-6 QA profile still recorded as updating backups. Its staging folder had no published manifest, the sealed generation-4 recovery point remained present, and only **290,619,392 bytes** were free on Windows. The fresh restore profile did not exist. Generation-6 publication and fresh-profile recovery remain unverified. The free-space reading establishes insufficient headroom for the fresh 3M restore and does not establish the cause of the incomplete snapshot. The original fixture and verified recovery copies were preserved.

## 58. Exact desktop Hisab 3M QA workspace

The **Hisab 3M QA** shortcut resolved to `scale-v20/fresh-v20-r2`. The installed Windows x64 payload matched the checksum in §56, and this workspace had **2,980,026 active transaction rows** at the start. The test used the requested workspace and a new customer named **QA 3M Timing 1617**. The measured startup to visible Unlock was **4.915 s**, and unlock to visible navigation was **788 ms** on this run. Both exceeded the earlier startup and unlock targets.

| Operation | Visible completion | Verified result |
| --- | ---: | --- |
| Add Sale | 450 ms | ₹100.50 posted and shown on the ledger. |
| Add Payment | 373 ms | ₹30.25 received. The visible ledger and stored balance matched ₹70.25. |
| Entry | 217 ms | Both posted records appeared with their expected amounts. |
| Delete Records Before Date | 39.688 s | Archived 2,070 records before 21 July 2024, retained the expected 1,930 IDs, and preserved ₹9,81,809.57 due. |
| Carry Forward Balance | 32.245 s | Archived 4,000 records, cleared the detailed ledger, and preserved ₹9,81,774.55 due. |
| Backup Settings | 549 ms | The new generation-7 sanitized backup was pending. Windows had 5,532,725,248 bytes free against a minimum estimate of 5,469,371,952 bytes before attachments. |

The larger deletion timings in this workspace are separate from the owner's previously accepted §56 samples. Both commits advanced the cleanup generation once and showed zero customer-balance drift. Backup Settings was usable while automatic cleanup was pending. A second manual backup was deferred while the replacement was pending.

**Add Sale on an existing 4,000-record customer.** Customer Details rendered its balance in **1.063 s** while backup maintenance ran. Saving a ₹75.30 sale to visible posted row and refreshed balance took **1.071 s**, above the 500 ms target. The ledger grew from **4,000 to 4,001** detail records. Receivables increased exactly from **₹9,81,734.75 to ₹9,81,810.05**, with zero journal drift for the sale. Timing for the empty-history customer was **450 ms**. The preservation backup was active during the larger customer sample, so the difference does not isolate ledger size from concurrent backup load.

The Business Analysis **Trial Balance Integrity** indicator did not show Balanced during the **120-second wait after Business Overview rendered**. The exact receivables figure was verified separately. Generation 7 was observed updating backups with **3,938,193,408 bytes free**, and the runner was left monitoring publication and checksum.

<!-- exact-3m-follow-up:start -->

### Business Analysis and replacement backup

Business Overview rendered its live receivables in **71,201 ms** from opening Analysis and selecting the overview. The displayed figure matched the independent database sum of **61,357,467,190 paise**.

Trial Balance stayed pending in this original run. The revised build's result appears in §59.

Sanitized backup generation **7** published and the **5,368,152,064-byte** database matched the manifest SHA-256.

<!-- exact-3m-follow-up:end -->

## 59. Exact 3M workspace storage, report reads and maintenance

The exact workspace published sanitized generation **7** after its two historical cleanup commits. The **5,368,152,064-byte** backup matched manifest and independent SHA-256 `a3b16c01a26bd646a4b616d3f86fe83415ea1e0ccb657f3bf38e8d507a18a5c3`. The visible deletion timings recorded in §§56 and 58 are accepted as large historical operations. Their implementations were outside this follow-up.

Disk pressure came from concurrent generations of QA snapshots. The active workspace temporarily needed a full staging copy alongside its previous verified recovery point. The retired cleanup QA profile independently held an abandoned **5,362,053,224-byte** unpublished staging folder in addition to its sealed generation-4 backup. After checking the running app's workspace, folder age, contents and absence of a manifest, the cleanup reclaimed only that abandoned staging folder. Windows free space rose from **5,600,587,776** to **10,962,649,088 bytes**. The active 3M database, both sealed recovery points and previous evidence were preserved.

The retired QA workspace also had a **5,362,008,064-byte** working database and **8,272-byte** WAL. Both were moved to compressed Mac archives and verified by decompressing and comparing the original sizes and SHA-256 digests before the Windows copies were released. With the fresh restore staging still present, measured Windows free space rose from **5,364,072,448** to **10,725,879,808 bytes**. The two verified archives occupy **1,113,883,259 bytes** on the Mac. The retired workspace's sealed generation-4 recovery point remains in place.

Fresh-profile restore of the checksum-verified generation-7 backup completed through Business Settings in the installed Windows application. Preflight recorded **10,962,395,136 bytes free** against **10,757,275,648 bytes** needed. The UI reached **Sealing the recovery snapshot** at **28m 31s**, **Verifying the published recovery snapshot** at **51m 34s**, and **Verifying the installed database** at **66m 46s**. The fresh profile signed back in **81m 10.916s** after confirmation. Independent reconciliation found **5,950,734 journal lines**, **0 paise of drift**, and **zero foreign-key violations**. The three sampled customer scopes matched the backup's exact balances, active transactions and statutory archive membership. The sign-in and source-versus-restored comparisons were completed on the generation-7 test copy while the primary 3M workspace remained separate.

The same synthetic customer's **₹75.30** sale took **1,071 ms** from Save to the visible posting and updated balance during backup, with **4,000** prior records. The matching idle sale took **754 ms** with **4,001** prior records. Both preserved exact due and had zero journal drift. This pair shows measurable contention and an idle path still above 500 ms.

Business Overview previously requested all detailed analyses, including a customer posting scan and per-product item allocation, before showing its financial cards. A baseline read-only Mac probe on the retained 3M backup found **428,695** transactions in the current fiscal interval. The prior unindexed customer aggregate took **26.133 s** on that backup. The new overview uses a single consistent read, indexed date ranges for profit and loss, and the existing exact daily totals for cash flow. It leaves detailed product, customer, expense and payroll breakdowns out of the overview request.

Trial Balance wrote `INSERT OR IGNORE` through the report's read-only connection, and the UI left the resulting failure on “Checking”. An intermediate build removed the write and used a date-indexed aggregate for a historical cutoff. The baseline Mac probe for a date covering the entire journal took **86.018 s** using the date-first plan and **37.142 s** using the sequential aggregate. On the exact Windows 3M QA profile, that intermediate build rendered the default fiscal-year Overview in **13.514 s**, showed a balanced Trial Balance at **53.253 s**, and switched to Today in **83 ms**. It matched independently summed receivables of **61,357,482,250 paise**. The sale on the same ledger took **505 ms** with **4,002** prior records and zero journal drift. The test payment took **316 ms** and left exactly **98,194,051 paise** due.

Migration 22 builds exact daily journal totals by account and daily active profit-and-loss totals using the existing Asia/Kolkata report boundaries. SQLite triggers update the totals in the same transaction as postings, edits, reversals and cascaded deletes. Expense and archived accounting calculations retain their existing source totals.

The first migration-22 candidate exposed a regression in the broader suite. Editing the direction of a valid large payment can make gross account movement exceed signed 64-bit even when the customer's exact balance remains representable. That candidate was withdrawn before installation. The revised projection stores monetary components as integer billions and remainders, reconstructs report amounts with checked wider arithmetic, and evaluates per-item cost without overflowing its pre-rounding product. The focused test verifies two gross journal movements of **5,000,000,000,000,000,000 paise** accumulate exactly and a cost of that size is rounded exactly. The migration-rollback fixture now removes schema-22 objects when it constructs its legacy schema. On the revised source, **21 production-integrity**, **6 accounting**, and **7 cleanup** release-mode tests passed. The rebuilt Windows x64 installer has SHA-256 `6323e6196f99ac6ab6eee5eff704da211619ce98388ee0544e2f97f7fb7b7f2a`.

On an APFS clone of a retained synthetic database, the initial projection matched the independent source queries for all nine journal accounts and all seven active profit-and-loss totals. The ledger had **5,996,284 journal lines** and **0 paise** drift. The host backfill took **188.696 s**. Its journal aggregate took **3.76 ms** versus **31.568 s** from source lines, and its profit-and-loss aggregate took **1.08 ms** versus **29.980 s** for the source postings plus **81.298 s** for source items. These are SQL-only measurements from the initial candidate.

The installed schema-22 executable matched the payload extracted from its bundled installer, SHA-256 `f51784e679dbd8d2b0ba71ff76945eadd8598b0f4e2b72e3701c6274823bf9de`. The first harness compared the installed file against the unbundled executable, which has a different checksum. After checking the packaged payload, the already installed binary was used without reinstalling. Its one-time schema upgrade and first visible Unlock took **393.377 s** on the original 3M QA profile. Unlock then took **425 ms**. The pre-migration recovery snapshot was retained, and Windows had **5,328,519,168 bytes free** after the checks.

| Installed Windows interaction | Visible timing | Result |
| --- | ---: | --- |
| Post-migration Analysis navigation and fiscal-year Overview | 803 ms | Matched independent live receivables of 61,357,487,766 paise. |
| Post-migration Analysis navigation through Trial Balance | 981 ms | Balanced at ₹76,37,73,819.81. |
| Today after changing the Analysis period | 50 ms | Overview rendered. |
| Ordinary Analysis route to default Sales Trends | 299 ms | First visible results on that navigation. |
| Fiscal-year Overview and Trial Balance after clicking the tab | 81 ms each | Measured inside the installed WebView from the actual click. Receivables matched 61,357,493,153 paise after posting. |
| Immediate repeat of the fiscal-year tab | 9 ms | Overview and balanced Trial Balance rendered. |
| Save Sale on a customer with 4,004 prior records | 693 ms | ₹75.30 posted once, the ledger grew to 4,005 records, and exact balance and journal reconciliation passed. This first sample exceeded 500 ms. |
| Save a distinct sale on the same customer with 4,006 prior records | 129 ms | Actual click to the posted ledger row and refreshed balance. The automation measured 363 ms including interaction overhead. The ₹153.46 sale posted once and reconciled with zero journal drift. |
| Save distinct payment and refresh the same customer's balance | 266 ms | ₹21.43 posted once, leaving 98,199,438 paise due with zero journal drift. |
| Open Entry and verify both distinct postings | 197 ms | The same customer and the exact ₹153.46 sale and ₹21.43 payment were visible. |

The first payment attempt matched an existing payment and showed **Possible Duplicate Payment Detected**. The database confirmed zero duplicate writes. The subsequent distinct amount completed and reconciled. Backup maintenance read **COMPLETED**, generation **7**, with no local replacement pending. The busy **1,071 ms** and idle **754 ms** numbers above are the matched pre-change sale comparison. The revised UI timings were taken after the replacement finished.

After the fresh-profile restore and reconciliation passed, the **5,368,152,064-byte** restored QA working copy was compressed and verified again against SHA-256 `0c6b2f1d8708ccfe0cb8f5d7abefd76f825339f9f9ab07b4bc7fc86c7ef40b8a` before releasing the Windows copy. The Mac archive occupies **1,113,329,269 bytes**. Final Windows free space rose from **5,329,825,792** to **10,697,846,784 bytes**, above the earlier **5,469,371,952-byte** backup estimate for this dataset. The exact active profile, its sealed generation-7 backup, the schema-upgrade snapshot, and the retired workspace's sealed recovery point were preserved.

## 60. Final installed-app acceptance follow-up

The four frontend failures were stale mocks. The Customer Details rendering, compact sale form and grouped product tests lacked the combined `cmd_get_customer_workspace` detail-and-ledger response. The Settings test lacked Tauri's environment detection in its browser mock. Updating these mocks preserved the existing assertions and resolved all four failures without app changes. The full `tests/frontend.test.tsx` suite passed **41/41**.

The checksum-matched installed x64 app opened the original 3M QA workspace on a new process in **2.731 s** to visible Unlock. Unlock to visible navigation took **552 ms** and passes the owner-approved **600 ms** unlock threshold (18 December 2026). The 500 ms ordinary-operation target remains in effect. The environment was the Windows 11 ARM VM running the x64 build, with OS caches left intact. The schema was 22 before and after launch, and the recovery-snapshot inventory was unchanged. The **393.377 s** reported in §59 measured the one-time schema upgrade together with its safety snapshot and first startup.

A single manual backup was started from Business Settings to exercise concurrent posting. While the same 3M snapshot was being staged, a **₹117.62** sale on a customer with **4,007** prior records reached the visible ledger and updated balance in **278 ms**. A **₹17.79** cash receipt reached its updated balance in **168 ms**. The same staging directory existed before and after both commits. Each posting appeared exactly once, with **₹0 journal drift**, and the customer's final receivable was **₹9,82,247.67**. Entry showed both exact amounts. The WebView reported zero page errors in the initial pass.

The new **5,368,152,064-byte** test backup published in about **20 minutes** and appeared in Business Settings. A read-only inspection confirmed that it included both test transactions and the exact resulting receivable of **98,224,767 paise**. That snapshot reflects a consistent state after both postings. The earlier verified sanitized generation and pre-migration snapshot remained available. The already-accepted fresh-profile restore in §59 was used as the recovery evidence for this follow-up.

The new QA-only backup and manifest were retained as a compressed Mac archive. Decompression independently verified database SHA-256 `5d806101e327d624e6388638ec5528ceb3e92f37d9405b2cfe6604ca479054be` before its VM copy was released. Windows finished with **10,703,597,568 bytes free**. Detailed session evidence is in `hisabx-qa-exchange-20261216/final-acceptance-ui.jsonl`.

The installed Windows control follow-up verified Customer Details search, sort, filter and Next/Prev, required-field validation and draft discard in Adjustment, reopening and cancelling Entry sale and payment editors, opening and cancelling reversal confirmation, Payments notes search and cash/bank filtering, Expenses category and method selection, Analysis custom dates and Trial Balance, previewing an invoice linked to the existing sale without posting it again, and the typed confirmation and password guard on the restore dialog. The read-only and cancelled follow-ups preserved financial revision **183,123**, cleanup audit count **7** and the customer's receivable. No WebView page errors were recorded.

The full Payments notes, bank exclusion and cash inclusion sequence completed in **16.470 s** during backup. Shorter test waits expired while exercising that sequence. The later run verified the expected cash receipt and the bank exclusion. This is a functional pass, with no individual timing claim for the combined search-and-filter path. The pass applies to the listed paths. Conditional controls outside recorded scenarios, native x64 acceptance of this build, signing and the prior hardware and cloud release gates remain open. Commercial release remains on hold.

The revised build also passed **7 backup-retention** and **5 isolation/recovery** release tests. Frontend regressions confirmed the selected fiscal dates, the dedicated Overview request, visible Trial Balance errors and a successful retry. The broader frontend selection had **10 passing tests and 4 failures**. All four failures reproduced on the unchanged Git baseline, involving two Customer Details fixtures, the sale-modal fixture and the Settings mock. They are outside this follow-up.

A checkpoint in background cleanup now uses SQLite's PASSIVE mode so a report holding a read snapshot cannot make it wait while holding the ordinary command writer. The customer page relies on the posting dialogs' existing invalidation of the ledger and financial cards. It no longer immediately invalidates those same active queries a second time after a sale or payment. When startup has exclusive access to a workspace with an openable database, it reclaims abandoned staging before migrations and other startup writes. Failed immediate staging removal now surfaces the storage error. Sealed recovery points keep their existing retention protections.

## 61. Targeted Payments search and method-filter performance (18 December 2026)

The exact existing 3M test profile (`scale-v20/fresh-v20-r2`) was used in the Windows 11 ARM VM with the installed x64 executable. A daily local backup was actively staging the 5,368,152,064-byte database throughout each measured interaction. The same known ₹17.79 receipt for Synthetic customer 243 was searched using its unique notes. The bank filter excluded it, and cash included it. The financial revision stayed at 183,123.

| Interaction | Installed baseline | Installed candidate | Result (≤500 ms) |
| --- | ---: | ---: | --- |
| Notes search | 164 ms | 162 ms | PASS |
| Bank filter with search | 13,292 ms | 124 ms | PASS |
| Cash filter with search | 22,576 ms | 49 ms | PASS |

Confirmed root cause: `active_search_page` in `src-tauri/src/services/ledger.rs` rejected every nonempty payment-method filter, forcing the general search through the full active payment index. On a decompressed copy of the previously checksum-verified 3M snapshot, the legacy bank and cash queries took 27,465 and 35,122 ms. Applying the same filter to the existing bounded indexed search matches took 8 and 11 ms respectively, with identical zero/one-row results. These were host SQL measurements, independent of the installed UI timings. The issue is a query-path selection defect reproduced during backup, rather than evidence of backup lock contention.

The correction allows the Payments method filter in the existing indexed first-page query, applies the exact normalized method constraint before totals and ordering, and incorporates the normalized method in the existing cache key. The candidate cap and existing fallbacks remain; Sales, paging, exports and unrelated filters retain their existing behavior. The focused release-mode integration test `register_search_and_payment_queries_preserve_legacy_results` passed, comparing rows, counts and both exact money totals against the legacy query for bank/cash, case/whitespace normalization and repeated method changes. `git diff --check` passed. No new dependencies or database schema changes were needed.

The Windows x64 candidate installer built successfully. Installer SHA-256 `53683e509c87c3d1ab08ded56906827cae15cc87945f6d402fee29fb295bfa67`, extracted payload SHA-256 `371595a7645985005ef99984d312ee6a4275e4338ef880743364a5af3cec96df`. The installed payload matched this checksum and opened the same QA profile. The candidate was exercised through actual WebView control interactions during a manual backup on the same database. The backup stage grew from 38,367,232 to 78,786,560 bytes across the three measured interactions, demonstrating active snapshot copying. The baseline daily backup was in a later stage, so these are independent concurrent-backup samples. The cash filter and notes search both displayed the exact ₹17.79 receipt; the bank filter displayed zero matching records. The financial revision remained 183,123. All three observed interaction timings passed the 500 ms target.

The earlier daily backup published successfully. Its verified SHA-256 was `8cdc6e898fb68f818feb98116792e70c6fe56531782cb544e608e484f654cf98`. An attempt at transparent NTFS compression preserved the digest but reduced free space, so the test-only database and manifest were moved to `hisabx-qa-exchange-20261216/verified-payments-daily-20261218` after a full decompression checksum and length check on the Mac. The original generation-7 backup and pre-migration snapshot remained in the VM. Windows free space increased from 3,626,864,640 to 10,752,094,208 bytes after relocation. The candidate manual backup was left running through its normal completion process. No fresh restoration or unrelated stress campaign was repeated.

Evidence is recorded in `hisabx-qa-exchange-20261216/payments-filter-ui.jsonl`. The Payments issue is resolved for the measured workflow. Native AMD/Intel Windows hardware acceptance, physical power-loss recovery, genuine Google Drive quota rejection, deferred restricted cybersecurity validation, code signing and final release gates remain pending. Commercial release remains NO-GO.

The initial candidate was pushed as `66af935` to draft PR #1. GitHub CI completed 42 library tests successfully and failed one migration-crash test because the v17 reconstruction fixture left schema-22 projections in place. The production migration correctly rejected the duplicate table. Reusing the existing `drop_v22_financial_daily_totals.sql` fixture in the test setup corrected the reconstruction; the exact release-mode migration rollback/restart test then passed locally. This is a test-only correction and does not affect the checksum-verified installer. CI was requested again for the corrected test fixture.

## 62. Live 3M Google Drive migration (21 December 2026)

The Windows 11 ARM VM is running the checksum-matched Windows x64 release candidate from `4446b5f`. The local installer and GitHub prerelease asset both match SHA-256 `53683e509c87c3d1ab08ded56906827cae15cc87945f6d402fee29fb295bfa67`. The candidate remains a prerelease and the draft PR integrity check is green. [Installer](https://github.com/Manthan-13521/HisabX/releases/tag/v1.0.0-validation-4446b5f) · [Draft PR](https://github.com/Manthan-13521/HisabX/pull/1).

The reported live-cloud rejection was reproduced in the synthetic Restore launcher's explicit fail-closed QA configuration. The release source enables isolation only if `HISAB_FORBID_DEFAULT_DATA_DIR` or `HISAB_FAIL_CLOSED_ISOLATION` is explicitly true. The normal installed release's provider URLs do not require a live-cloud flag. The verified QA sessions used the existing session-scoped live-cloud opt-in, dedicated synthetic paths and memory secret store. HTTPS validation, OAuth, archive authentication and cloud retention protections remain intact. An ordinary fresh Windows-user installation with its default OS credential store still needs direct acceptance evidence.

The owner connected Google Drive through the installed UI and the authorized QA account. Two synthetic image receipts were posted before the upload, with 2,311 and 2,318 paise received, and the customer's balance changed from 98,224,767 to 98,220,138 paise with zero journal drift. The source and remote recovery point were preserved. A targeted storage cleanup removed two redundant local QA snapshots after verifying the source remained available and the provider reported verified publication of the latest cloud recovery point. The attempt to transfer a redundant local snapshot to the host failed with a shared-folder copy error; the local duplicate was subsequently removed with the source and cloud point preserved.

| Measurement | Observed result |
| --- | --- |
| Original SQLite snapshot | 5,368,152,064 bytes |
| Encrypted Google archive | 1,031,753,941 bytes (19.22% of database size; about 80.78% smaller) |
| Backup ID timestamp to verified provider completion | 25m 28s (14:15:38–14:41:06 IST); click timestamp not captured |
| Backup ID timestamp to final snapshot DB file modification | 15m 57s; snapshot copy and integrity intervals not individually recorded |
| Final snapshot DB modification to encrypted archive modification | 2m 12s; combined preparation interval, compression and encryption not individually timed |
| Encrypted archive modification to verified provider completion | 7m 20s; includes upload and verification, approximately 2.35 MB/s effective archive throughput |
| Cloud recovery | Fresh synthetic application profile, real Google sign-in and discovery, recovery password entered through UI. The 1,031,753,941-byte encrypted download was complete at 15:18:09 IST; database extraction had completed by 15:18:39. Exact download-start and decryption timings not captured. |
| Independent downloaded snapshot check | SHA-256 `e4d0b7f3de96bd3c638187269bd057c5c255e9a4a885fc2206331992dee08ae9` matched the downloaded manifest, cleanup generation 7. Both 1,511-byte image attachments matched their manifest SHA-256 hashes. |
| Guest memory and storage | 6,432,751,616 bytes RAM. At 19:28 IST, 3,009,372,160 bytes available RAM and 5,548,597,248 bytes free disk. The extracted and sealed 5.37 GB copies both existed. Peak memory and disk use were not continuously sampled. |
| Complete recovery / independent financial parity | PASS. Restored database usable; 35 table digests, both attachments and totals match. Full integrity and foreign-key checks passed. |
| New backup / rotation / upload from restored workspace | PASS. New encrypted cloud backup verified; 2 verified recovery points retained. |

**Open performance finding (high impact at 3M).** At 19:25:28–19:25:41 IST, restore PID 8972 read another 1,795,813,376 logical I/O bytes and consumed 10.84 CPU seconds, with no appreciable database writes. At 19:28 the authenticated extraction and durable `.hisab-restore-pending` database were both present, while the active database remained 905,216 bytes. The observed delay occurred in post-download database validation; the durable pending snapshot was undergoing verification before installation. Wall time includes any intervening VM inactivity. The observed UI continued displaying “Downloading & Decrypting...” throughout database verification. `restore_listed_cloud_backup` in `src-tauri/src/cloud/sync.rs` invokes `restore_from_cloud_backup_folder` in `src-tauri/src/state.rs` with a no-op progress callback; `prepare_restore` and `recover_pending_restore_with_progress` in `src-tauri/src/backup.rs` perform four integrity/foreign-key passes around staging, migrations, durable replay and final installation. Those independent verification connections do not explicitly configure the normal application connection's existing 256 MiB page cache. Repeated verification is confirmed by code inspection; the actual performance benefit of a bounded-cache or equivalent verified-copy optimization has not yet been measured. Do not remove recovery or integrity protections based on timings alone.

An unattended, read-only reconciliation runner independently verified the extracted database hash and both receipts, fingerprinted business tables in the authenticated uploaded snapshot, then compared the installed database after publication and checked financial aggregates, attachment hashes and full SQLite/foreign-key integrity. Evidence is stored in the QA exchange directory (`rdiag-result.json`, `r6-stage.json`, `migration-reconcile-20261221.jsonl`, `restore-cleanup-20261221.jsonl`). Existing evidence and the original fixture are preserved. No production source modifications were needed for the isolation configuration. Native AMD64 hardware, physical power-loss, actual quota rejection, authorized security validation, signing and remaining commercial gates are still pending.

### Baseline continuation (same installed build, no optimization)

The second Application A Google backup `hisab_backup_20261221T091336Z_cloud` reached verified provider completion at **09:43:08.790 UTC (15:13:08 IST)**. The backup ID is 09:13:36 UTC (14:43:36 IST), giving **29m 32.790s** from ID creation to success. The provider reported exactly **2** active backups with **2,063,511,318 bytes** total. Its regenerated 5,368,152,064-byte local snapshot was confirmed redundant against successful cloud publication and removed to recover temporary disk headroom. The active original database, both Google backups and all in-flight restore files were retained.

The existing Application B restore proceeded without restarting or downloading again. It extracted the selected first upload at 15:18:38.800 IST, published the durable pending manifest at 19:16:10.693 IST, and had installed the full database by the new database file's modification time of 19:38:15.942 IST. At 19:57:22.037 IST the monitor observed that the pending and install directories had been cleared and the installed file remained 5,368,152,064 bytes. This is evidence of completed database replacement and recovery cleanup, approximately **4h 44m** after the first observed active restore at 15:13 IST. Exact click and query start times and any VM-idle intervals were not captured. Phase times are bounded by filesystem observations: extraction to pending publication **3h 57m 32s**; pending publication to installed file modification **22m 5s**; installed-file modification to observed recovery cleanup **19m 6s**. These intervals include the relevant integrity, foreign-key, checksum and file-copy operations, whose individual installed-build boundaries are not emitted on this login recovery route. The final sample before cleanup recorded **348,191,891,868 logical read bytes** and **17,137,688,372 write bytes** for the restore process. Temporary Windows free storage reached **177,889,280 bytes**; removal of the verified duplicate Application A local snapshot and successful Application B staging cleanup raised it to **16,287,428,608 bytes**. Duration is an ARM-emulated Windows baseline, with wall-time VM inactivity unmeasured.

The independent read-only snapshot comparison uses the uploaded database itself, not a manually copied original workspace. It recorded **2,973,972 transactions** (the existing fixture after earlier synthetic historical deletion), **2,975,376 journal entries**, **5,950,756 journal lines**, and **1,255 customer records**. Debit and credit totals were each **115,186,630,859 paise**, and the sum of customer balances was **57,591,708,491 paise**. Uploaded business table fingerprinting completed in **376.422 s** using the established bounded verification cache for the independent runner. The initial runner attempted an intermediate migration table name, which is renamed by schema 16. The harness-only error was corrected and per-table durable checkpoints added; no application changes were made. Application B's independent fingerprint comparison completed at 20:02:17 IST in **307.702 s**, with exact equality for all **35** business-table row digests, both attachment hashes and the listed totals. Journal drift was **₹0**. Independent full SQLite integrity returned **ok** in **1,095.805 s** (18m 15.805s) and foreign-key verification returned **zero violations** in **147.617 s** (2m 27.617s). Independent reconciliation completed at 20:23:02 IST with PASS. Each integrity scan is individually expensive even with a bounded verification cache.

Repeated recovery-key prompts were investigated in the source. The test launch used `HISAB_SECRET_BACKEND=memory`; a process restart necessarily discards the in-memory recovery password and OAuth credentials while the database still records the configured password verifier. The actual release uses `OsKeyringStore` (Windows Credential Manager). A new device must supply the portable password once to decrypt the archive; the login-recovery path uses it for decryption and does not save it to the new machine's vault. The cloud overview also maps a vault read error to a missing secret via `.ok().flatten()`, so a failed real credential-store read could produce the same prompt. That remains a potential distinct cause, not a reproduced production defect. The normal Windows user environment has none of the six Hisab QA variables configured; the default data directory already contains an unclassified database and was left untouched. For a safe persistent-credential acceptance check, Application B was relaunched after completed restore with the existing isolated dataset and a unique non-default Windows Credential Manager namespace, explicit session-only cloud authorization and fail-closed QA path protection. The restored login screen opened at 19:58 IST. The owner unlocked the restored application and authorized Google Drive through the actual interface. The recovery password was saved through the application and the card showed **Configured** at 20:04 IST. The operator then selected **Back Up Now** in the installed application at approximately 20:05 IST; the UI showed encryption/upload underway. The first background diagnostic sample confirmed a new local backup staging directory (ID 14:33:57 UTC), with 10,917,023,744 bytes free and both previous verified remote points still present. The backup creation time shows automatic backup had already begun immediately after key configuration, while the provider state still displayed IDLE. The manual click queued behind the automatic backup on the cloud synchronization lock. The automatic backup published successfully, and the queued manual request began preparing a second snapshot at 20:36:27 IST. This additional operation was left undisturbed to avoid interrupting an active backup; its completion is outside the completed baseline.

**Application B publication PASS.** New backup `hisab_backup_20261221T143357Z_cloud_auto` was created at 20:03:57.769 IST. The staged 5,368,152,064-byte local snapshot's final file modification was 20:29:18.008 IST, **25m 20.239s** after ID creation (includes local copy and verification). The final 1,031,758,412-byte encrypted archive's modification time was 20:31:34.593 IST (**2m 16.585s** after local completion, includes archive creation and encryption). Provider UPLOADING was recorded at 20:31:39.711 IST; the provider's verified success was recorded at 20:35:45.611 IST (**4m 5.900s** for upload, verification and rotation combined). Total ID-to-verified-success time was **31m 47.842s**. The monitor observed IDLE with no pending upload, no failures, and both the new backup and the later Application A backup verified. The provider retained exactly two points (**2,063,515,789 bytes**), and the encrypted staging directory was removed. The older Application A backup was rotated only after the new recovery point was verified. Remaining guest free space was **10,908,553,216 bytes**. Separate exact network transfer and remote verification durations were unavailable because the provider status did not expose individual completion timestamps. Evidence: `migration-b-backup-monitor.jsonl`.

At 20:37:34 IST a separate Windows process confirmed the recovery-password credential entry in the isolated Windows Credential Manager namespace; the saved password itself was never read by the diagnostic. The new cloud backup successfully used the vault key without requesting it again. A full application restart followed by UI confirmation was deferred because the queued manual backup was active. Evidence: `migration-b-credential-check.json`.

**Additional confirmed UX/design bottleneck.** While an automatic backup was building its snapshot, the provider remained IDLE and the interface allowed Back Up Now. The manual command `cmd_run_cloud_backup_now` calls `run_cloud_sync` synchronously; its blocking cloud synchronization mutex serializes the requests, and `provider_needs_sync` unconditionally allows a forced manual request. Thus a user can unknowingly queue a complete redundant backup while an automatic one is already running. The live observation confirmed this behavior. A future targeted change should expose preparation and verification stages, make concurrent requests coalesce or reject with accurate status, move expensive operations to the background command pathway, and retain transactional recovery, verification and rotation guarantees. Restore phase timing should be instrumented before any optimization of the repeated validation scans. No application code was modified.

**Outcome.** The real Google Drive migration baseline passed recovery, independently verified financial/attachment parity, full SQLite integrity, foreign-key integrity and new verified backup publication. Performance remains a high-impact issue; the VM restoration wall time was approximately 4h 44m, and the new backup took 31m 48s. The run does not establish native AMD64 performance, physical power-loss behavior, quota rejection, comprehensive signing/security completion, or unrestricted commercial readiness.

## 63. Backup and restore candidate (22 December 2026, Windows 11 ARM VM)

**Candidate a9b49fd, acceptance in progress.** The [integrity run](https://github.com/Manthan-13521/HisabX/actions/runs/50879846220) passed. The draft remains open. No release or pilot replacement. The x64 NSIS build completed with a host debug-stripping warning and no signing. Installer SHA-256 `c29fa465a090500a151078a804d14cc3f4d9708bb7632877b8b49b34e63be664`. Windows installer returned 0. The installed executable matched the extracted NSIS payload `969eb8ca3608ea3bfcaa0bbfbefeb06f7d2e670eddf508b877c1239a83bba0c4`. The existing 5,368,152,064-byte QA workspace opened through the installed application.

**High impact, restore.** Section 62 bounds the delay to 3h 57m 32s between extraction and publication, plus later installation and checks. It does not separate CPU, VM inactivity, disk latency and SQL. In backup.rs the old path ran full integrity and foreign-key checks on incoming, sealed, pending and installed images. The new path checks incoming rows, repeats after a changed digest and rechecks on independent crash replay. Same-process reuse requires an exact manifest match, file size, digest and absence of unexpected sidecars. Installation copies are checked before replacement and again after activation. A changed staging manifest was accepted by the prior publication path in the regression test and is now rejected. Private extracted cloud data moves into staging on the same volume after flushing. Original local backup sources remain immutable. This saves one database copy. The validation connection uses a 128 MiB SQLite cache target, not a process RAM limit.

**High impact, duplicate work.** The old scheduler could hold the sync lock while the interface still offered a second manual job. command_dispatch.rs rejects overlapping user transfers before enqueueing. cloud/sync.rs rejects concurrent cloud work, state.rs avoids waiting in reverse lock order, and the cloud controls show processing stages. No archive format, encryption, retention, provider protocol, ledger or scheduling change. The baseline does not establish network retry as the primary delay.

**Evidence and design references.** Retained [SQLite snapshot isolation](https://sqlite.org/backup.html) and distinct [integrity and foreign-key checks](https://sqlite.org/pragma.html#pragma_integrity_check), used [nonblocking Rust lock acquisition](https://doc.rust-lang.org/std/sync/struct.Mutex.html#method.try_lock) and retained [Windows file flushing](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers). Reviewed [Drive upload modes](https://developers.google.com/workspace/drive/api/guides/manage-uploads) and [R2 upload options](https://developers.cloudflare.com/r2/objects/upload-objects/). No new resumability claim.

**Regression evidence.** Release tests passed 44 library, 7 retention, 11 cloud, 5 isolation/recovery, 21 production integrity and 1 additional disk-preflight case. The contention test also passed after changing its duplicate attempt to a separate thread. Includes crash replay, failed publication, corruption, wrong password, interrupted downloads and retry, synthetic quota failures, provider rotation, R2 compatibility and financial recovery. Disk preflight uses simulated available bytes. Three frontend precision checks and one browser check passed. These tests do not establish live provider performance.

**Storage and credentials.** Only C: was writable local storage. Three existing immutable QA snapshot databases were NTFS-compressed in place and matched their manifest checksums afterward. Windows reserved space temporarily increased, leaving 242 MiB free before a volume cache flush released space. No original profile or verified backup was removed. In the new isolated Windows vault, Google was connected while Hisab displayed Required and Credential Manager contained no corresponding recovery entry. After Save Key the UI displayed Configured and a separate process confirmed entry presence without reading its value. This distinguishes Google authorization from key persistence. Earlier memory-only QA sessions could not persist across restarts. A new recovery device still requires the portable key.

**Live A, verified Google Drive publication.** With attachments enabled the app reported success for `hisab_backup_20261221T200308Z_cloud` and the provider record showed verified. UI phase transitions from opt-a.jsonl, rounded to 0.1 s. Includes scheduling and event-delivery overhead. The scheduled daily snapshot had completed separately before this click.

| Measurement | Section 62 baseline | Candidate |
|---|---|---|
| A backup | 29m 32.790s from ID | 39m 52.484s from UI action, target missed |
| Preparation and copy | Not isolated | ~5.9s and 4m 28.9s |
| Snapshot integrity | Included in preparation | 28m 22.2s |
| Checksum and attachment publication | Not isolated | 44.6s and <0.1s between notifications |
| Compression and encryption | B 2m 16.585s | A 3m 28.6s |
| Upload, verification and rotation | B 4m 05.900s | A 2m 41.6s |
| Archive | B 1,031,758,412 bytes | A 1,031,757,388 bytes |
| Memory and temporary disk | No reliable peaks | A process lifetime peak working set 408,276,992 bytes through upload. ~6.28 GB free-space decrease from copy start through upload, affected by NTFS reservations |

The snapshot integrity phase alone exceeded the complete backup target. From 20:07:30 to 20:35:37 UTC, process counters changed by 60,990,107,404 logical read bytes and 612.7 CPU seconds. Includes ~7 s of copying. This indicates heavy read amplification on a 5.37 GB snapshot. It does not measure physical reads or prove a lock wait. The UI reported the stages. Neither a speedup nor an 8–12 minute backup is established. No change to integrity strength. The published local database matched its manifest after compression.

**Fresh B checkpoint.** The old baseline restore profile was offline with a clean exit and a zero-byte WAL. Its database hash matched before and after transparent NTFS compression. A exited cleanly after publication. Windows reported 11.11 GB free. No separate local test disk appeared. A new empty NTFS-compressed directory on C: was used for B to leave room for staging and rollback. This storage difference affects timing comparability. The same installed executable opened with its own data, WebView and Windows vault namespace. Confirmed zero transactions before selecting Recover Business from Cloud Backup and Google Drive. Google consent requested at 20:50:57 UTC. Pending live recovery, financial and attachment comparison, second open and republication. No substitute local restore.

## 64. Fresh recovery and targeted SQLite verification (22 December 2026)

Application B opened at zero postings and connected through the installed recovery UI. Google discovery selected the exact A archive `hisab_backup_20261221T200308Z_cloud` with attachments. A was not backed up again. Entry, confirmation and dashboard timestamps came from opt-b.jsonl. The 8c72aec checkout contained the a9b49fd executable from section 63.

| Stage | Elapsed seconds |
|---|---:|
| Request through start of download | 0.797 |
| Download and remote verification | 73.254 |
| Authenticated decryption and extraction | 73.066 |
| Manifest, space check and staging | 0.013 |
| Incoming checksum | 38.153 |
| SQLite integrity, first | 693.368 |
| Foreign keys and attachment metadata, first | 72.616 |
| Schema check and session cleanup | 0.120 |
| Seal | 44.401 |
| SQLite integrity, second | 643.238 |
| Foreign keys and attachment metadata, second | 110.495 |
| Preserve empty profile | 0.078 |
| Published checksum | 41.716 |
| Installation copy including attachments | 172.346 |
| Pre-replacement check and activation | 33.296 |
| Installed verification through UI phase reset | 30.066 |
| Success notification | 0.694 |
| Sign-in through usable dashboard | 1.967 |
| **Total to dashboard** | **2,029.684** |

These are differences between visible phase events, not isolated SQL traces. Confirmation to success was 33m 47.717s and to dashboard 33m 49.684s, above 30 minutes. Process peak working set observed through completion was 166,785,024 bytes. Free storage fell from 16.50 GB to 2.25 GB during installation, recovering to 9.38 GB. B used NTFS compression. Prior elapsed time of ~284 minutes included unmeasured VM idle time, so the entire improvement cannot be attributed to code.

**Reconciliation PASS.** Independent opt-reconcile.jsonl matched all 35 business-table digests including transaction lines, journals, GST-bearing rows, summaries, P&L, sales, payments, customer and attachment links. 2,973,972 transactions, 2,975,376 entries, 5,950,756 journal lines, 1,255 customers, two receipts totaling 3,022 bytes with matching hashes. Debits and credits each 115,186,630,859 paise. Receivables ₹61,35,29,583.53 less payables ₹3,76,12,498.62 matched net 57,591,708,491 paise. Zero unexplained drift. The FY overview displayed Balanced (₹76,37,74,166.19). Reported profit ₹10,91,57,111.71 was explicitly incomplete due to missing unit costs on 285,799 sale lines. Matching data does not fill those missing costs. Separate post-install integrity_check returned ok in 1,239.897s and foreign_key_check returned zero violations in 49.364s. Fingerprinting took 414.703s on the uploaded snapshot and 216.409s on B. The read-only verifier created a zero-byte WAL and shared-memory file next to A's sealed snapshot. After checking creation times and exclusive access, these reader artifacts were moved outside the backup folder.

**Section 63 timing reconciliation.** The four dominant stages account for 2,341.347s. The remaining 51.137s comprise 5.923s initial UI and preparation, 44.613s checksum, 0.064s attachment handling and publication, and 0.537s phase reset through observed success. This accounts for the full 2,392.484s without unexplained wait.

**1dabb46.** The verified cloud image used schema 22, WAL and empty sessions and cleanup previews. Reproduction showed [WAL mode](https://sqlite.org/wal.html) conversion changed header bytes 18, 19, 27 and 95, and [unconditional empty DELETE](https://sqlite.org/lang_delete.html#the_truncate_optimization) changed 27 and 95. The old test counted two integrity passes. New snapshots switch only the private copy to rollback journal mode and omit transient previews. Legacy WAL images are authenticated before normalization and hashed again before the first full check. Empty cleanup writes are avoided. The final image is hashed again and any subsequent change still forces full revalidation. The regression now counts one full integrity and foreign-key pair on clean WAL, two with an expired preview. Larger bounded online copy batches reduce sleeps. A 256 MiB [cache target](https://sqlite.org/pragma.html#pragma_cache_size) on private validation connections addresses random reads. [Memory mapping](https://sqlite.org/mmap.html) was rejected because I/O failures can terminate the process. No encryption or durability changes. Targeted locked release tests passed 25 library, 7 retention, 11 cloud and 5 isolation/recovery. [GitHub integrity](https://github.com/Manthan-13521/HisabX/actions/runs/50982093916) passed.

### Installed x64 verification, 1dabb46

NSIS SHA-256 `8b68a763a4d63f71bfb0bb036670a6ea94519f5cd140ef7f7f928e2725167701`, installer exit 0. Installed SHA-256 matched extracted payload `482b581312ccf544b11ca4de1161bc54664e5de96546579056a19fccbe700031`. Windows 11 ARM VM restarted after approval. The second empty B profile inherited NTFS compression for recovery, with 14.77 GB free. Same Google archive and credentials through the installed login UI, no local restore. The original A backup was not repeated.

| Stage | Optimized restore, seconds |
|---|---:|
| Startup of request | 0.868 |
| Download and verification | 108.464 |
| Decryption and extraction | 77.705 |
| Manifest, disk and staging | 0.016 |
| Original and normalized checksums | 38.262 + 35.947 |
| Full SQLite integrity | 1099.185 |
| Foreign keys and attachment metadata | 55.259 |
| Schema and cleanup | 0.156 |
| Seal | 64.504 |
| Preserve profile | 0.080 |
| Published checksum | 31.978 |
| Installation | 176.547 |
| Copy check and replacement | 34.496 |
| Installed verification and UI reset | 30.223 |
| Success notification and unlock | 1.050 + 1.828 |
| **Total to dashboard** | **1756.568 (29m 16.568s)** |

**Restore target met in one observed run.** 273.116 seconds faster end to end. One full check pair, no second check on unchanged normalized contents. The single integrity pass itself ran longer than either earlier pass. Do not extrapolate to other disks or hardware. Observed peak working set through recovery 316,276,736 bytes. Free space briefly reached 487,251,968 bytes during installation due to NTFS reservations. Application-level space estimates cannot guarantee sufficient physical headroom on compressed volumes.

All six displayed dashboard totals matched. Independent reconciliation resumed after a shared-folder checkpoint write failed at table 32. The first 31 table hashes were retained and the four remaining tables completed with a local checkpoint. verified-b-compare.jsonl and verified-b-tail.jsonl confirm 35 matching tables and two matching attachments, 2,973,972 transactions, 1,255 customers, 5,950,756 journal lines, same debit, credit and customer totals and ₹0 drift. The independent standalone PRAGMAs above apply to first B. The optimized B ran full checks inside restore and exact post-install comparison separately.

**B backup publication PASS, duration target FAIL.** The restored B application saved its recovery key in its own Windows credential namespace. Back Up Now required no additional key entry. Windows compression inheritance was turned off for new archive and backup files only to avoid reserving extra storage for incompressible ciphertext. Existing restored data stayed compressed. Google showed the latest two verified archives including the original A and new B `hisab_backup_20261222T063718Z_cloud` (1,031,757,678 bytes). The first view showed stale provider rows until refresh. Measured from the action to verification, not until the later list refresh.

| B backup action | Seconds |
|---|---:|
| Preparation through destination check | 18.310 |
| SQLite online copy | 145.476 |
| Full snapshot integrity | 1949.695 |
| SHA-256 | 41.259 |
| Attachment handling and publication | 0.077 |
| Compression and encryption | 218.048 |
| Upload and Google verification | 102.467 |
| UI reset through verification observation | 1.558 |
| **Total** | **2476.890 (41m 16.890s)** |

High impact remains. Copy time decreased from 268.860s to 145.476s on different profiles, but the integrity phase increased from 1,702.231s to 1,949.695s. From 06:39:59.982 to 07:12:08.402 UTC, Hisab accrued 674.1875 CPU seconds and 59,363,442,688 logical read bytes with only 24,720 bytes written. More than 11 database volumes of reads during a single check. The larger cache did not demonstrate a backup speedup. Cold storage, caching and ARM emulation were not isolated. No evidence attributes the delay to Drive. No fast-check substitution, skipped verification or increased timeout. Lifetime observed peak working set 368,844,800 bytes. Free space fell to 1.207 GB during upload and returned to 2.237 GB. Keep recovery copies and add headroom before more large operations. No unrestricted release, signature, native AMD64, or post-restart key persistence claim.

## 65. Final backup investigation and performance inventory

### Scope and timing conventions

Windows results below are installed x64 on Windows 11 ARM under UTM unless indicated. No native AMD64 timing is inferred. Times are milliseconds unless a unit is given. A dash means no comparable observation. First use means the first recorded action in that process, without purging OS caches. Status applies only to the named measurements. Composite form workflows, headings and storage are not individual latency passes. Missing coverage stays open.

Evidence key uses the numbered sections above. A = §49 installed follow-up, I = §65 99267e9, B = §52 v20, C = §53 3dd646a, D = §§54–58 installed cleanup candidates, E = §§59–60 schema 22, F = §61 66af935, G = §63 a9b49fd, H = §64 1dabb46. The earlier evidence remains tied to its own binaries. M means the synthetic 3M series, with counts changing through controlled cleanup. H has 2,973,972 active postings. S denotes separate small synthetic profiles. Ordinary target 500, unlock and cold PDF 600, Entry and Payments party/wildcard 650. Bulk operations use separate targets.

| # | Operation | Previous | Latest observed | First / repeat | During backup | Data, build and evidence | Target | Status and correctness boundary |
|---|---|---|---|---|---|---|---|---|
|1|Install and first startup|—|Installer matched, empty profile opened|— / —|—|S H|3 s startup|UNMEASURED. Installation duration unavailable. B upgrade 462.226 s includes migration|
|2|Normal startup and unlock|1,586 / 483 D|2,731 / 552 E, 3,654 / 310 I|new process / —|—|M E I|3 s / 600|FAIL latest observed startup, PASS unlock. See harness scope below|
|3|Dashboard metrics|—|483 from unlock to first populated card D|— / —|—|M D|500|UNMEASURED for all metrics|
|4|Customer and supplier directory|§48 stalled|373 first customer page|373 / —|—|M A|500|PASS for customer page. Supplier-only timing unavailable|
|5|Customer detail and ledger|1,071 v19|180 DOM, 300 visible|180 / 28|—|M B|500|PASS. Five cards and ledger rows|
|6|Create and edit customer|—|641 create with search, 539 edit with search|— / —|—|S D §57 manual-acceptance.jsonl|500 per action|UNMEASURED individually. Opening receivable preserved|
|7|Add Sale and Product Received|1,071 busy, 754 idle|129 sale after 4,006 records|693 / 129 distinct sale E|278 sale E|M E|500|PASS latest sale, earlier miss retained. Posted once. Receipt of goods unmeasured|
|8|Receive and give payment|226 received B|266 received E, 148 given B|— / —|168 received E|M B E|500|PASS measured postings. Zero drift|
|9|Returns and adjustments|—|286 adjustment|— / —|—|M B|500|PASS adjustment. Return timing unmeasured|
|10|Edit and reverse|—|392 payment edit, 263 reversal|— / —|—|M B|500|PASS measured pair. Reconciliation in §52|
|11|Receipt upload, preview and download|—|Two restored files matched|— / —|—|M H|500 interactive|UNMEASURED for individual controls|
|12|Entry Day and Week|217 entry D|197 entry E, 539 combined toggle and sort D|— / —|—|M D E, module-controls.jsonl|650|PASS visible postings. Separate Week latency unavailable|
|13|Sales and Payments registers|—|Matching results in rows below|— / —|—|M C F|500|UNMEASURED initial full registers|
|14|Search, filters, sorting, paging|846 broad Sales, 85.004 s amount sort, bank 13,292|Sales rows 370–475, sort 75|Sales 370 / 121, sort 75 / 7|Notes 162, bank 124, cash 49|M C F|500, 650 exceptions|PASS listed searches. First-page IDs and totals matched. Next/Prev exercised without separate timing|
|15|Invoice and PDF|—|Linked sale preview without reposting|— / —|—|M E|500 / 600 cold|UNMEASURED final creation and PDF|
|16|Analysis and Sales Trends|~71 s prior report|299 ordinary Trends, Overview 81|post-migration Overview 803 / 9|—|M E|500 ordinary|PASS ordinary route. Migration separated|
|17|P&L, Cash Flow, Trial Balance|unfinished Trial Balance|81 Trial Balance tab|post-migration 981 / 9|—|M E|500 ordinary|PASS balanced Trial Balance. 8e6c102 Cash Flow 47, P&L visible after 10 s wait expired, exact time unavailable|
|18|GST and other reports|—|Tax mode controls only|— / —|—|D §54|500 interactive|UNMEASURED for report completion|
|19|Customer PDF and XLSX|1,985 / 336 B|563 / 241|PDF 563, 289 separate parties / 199|—|M C|600 cold PDF, 500 others|PASS. PDF bytes and 28,053 normalized cells matched|
|20|Register PDF and XLSX|—|Expense PDF 366, XLSX 442|— / —|—|S D §57 manual-acceptance.jsonl|600 cold PDF, 500 ordinary|PASS expense files and signatures. Sales and Payments exports unmeasured|
|21|Downloads Manager|—|137 dropdown navigation|— / —|—|D scale-controls.jsonl|500|PASS opening only. Expense publications verified separately|
|22|Carry Forward|209.758 s §55|11.301 s accepted §56, 32.245 s §58|preview 528 for 4,001 / —|—|M D|600 preview, accepted execution|PASS accepted case. 4,000 rows, unchanged due|
|23|Delete before date|55.227 s §55|29.153 s accepted §56, 39.688 s §58|preview 487 for 1,990 / —|—|M D|600 preview, accepted execution|PASS accepted case. 2,040 archived, 1,960 retained, zero drift|
|24|Background maintenance|—|Generation 7 completed|— / —|278 sale, 168 receipt|M E|500 concurrent|PASS concurrent commits. Whole maintenance duration unmeasured|
|25|Local backup and restore|B 1,378.701 s / 3,495.384 s|I backup 18m 42.112s, E restore 81m 10.916s|— / —|Calculator 131|M B E I|30 min restore|FAIL historical local time. Exact journal and FK checks passed. H cloud recovery separate|
|26|Google Drive backup and restore|G restore 33m 49.684s|H 41m 16.890s / 29m 16.568s|— / —|—|M G H|<15 / <30 min|FAIL backup, PASS recovery. 35 tables and both files matched|
|27|R2 backup and restore|—|4.68 s fresh restore|— / —|—|§33 live 25,207,240-byte archive, earlier build|30 min restore|UNMEASURED at M scale. Small restore succeeded|
|28|Compression, encryption and verification|G 208.6 s combined, 1,702.231 s check|H 218.048 s combined, 1,949.695 s check|— / —|—|M G H|within 15 min backup|FAIL total. Verified encrypted publication|
|29|System Health and integrity|Settings refresh harness timed out|I refresh 91, H restore integrity 1,099.185 s|— / —|—|M D H|500 refresh, integrity part of recovery|PASS refresh Healthy, 2,973,972 records. Integrity passed|
|30|Resources and storage|G peak 408,276,992 bytes|H 5,368,152,064 byte database, 1,031,757,678 byte archive|— / —|H 368,844,800 bytes, I 1,267,625,984 bytes sampled|M G H I v-metrics.csv and rc-local.csv|no numeric limit|UNMEASURED long-term growth. Disk pressure observed|

### 22 December, storage and backup profiling

Read-only original check before recovery cleanup (rc-original.jsonl). Compared with the exact Drive A manifest and independent digests from §64. All 35 table digests and both receipt hashes matched, including 2,973,972 transactions, 1,255 customers and 5,950,756 journal lines. Both sides totalled 115,186,630,859 paise. Customer due totalled 57,591,708,491 paise. Zero discrepancy. SQLite integrity returned ok in 1,514.867 s and foreign keys returned zero violations in 96.144 s. This ARM64 Node reader is an independent check, separate from the installed x64 application.

The original and its credentials were left in place. Previous cloud A was independently restored twice, and the last known listing also contained B. The older migration profile differed in last_auto_backup_at. Its financial and receipt data matched. Removed that profile and its launcher, NewB, redundant local cloud snapshots and obsolete QA builds. Archived stage and resource logs before cleanup. No remote deletion requested. Hisab rotates the third managed backup per business, so a fresh upload requires a separate empty QA account. The original daily snapshot and the separate sanitized generation are retained pending proof of redundancy.

**High impact, backup verification.** In src-tauri/src/backup.rs, create_backup_with_progress checks the standalone private destination once after releasing the source read transaction. No second full check was found on this path. A read-only x64 diagnostic linked with the same bundled SQLite 3.54.1 library verified the SHA-256-matched B snapshot. It counted SQLite file reads without logging contents. Out of 7,821,471 4 KiB reads, 6,511,104 returned to pages already read. Only 84,875 immediately followed the preceding page. The 1 GiB diagnostic finished in 812.937 s with 194.812 s user CPU and 162.781 s kernel CPU. The first 700,000 reads had zero repeats. The later scattered index checks dominate rereads. The diagnostic read about 32 GB compared with §64's 59.36 GB process counter over most of the prior phase. These counters differ in scope and cache warmth. They cannot isolate antivirus, storage virtualization or CPU emulation. Evidence in rc-profile.csv and rc-monitor.csv.

Only the private check on Windows snapshots of at least 2 GiB can request a 1 GiB SQLite page cache when both available physical and commit memory reach 2.75 GiB. After the initial candidate observed only 2.77 GiB free, the final budget was graduated from 256 MiB at 2 GiB headroom to 1 GiB at 2.75 GiB. Smaller files or lower headroom keep 256 MiB. This is a per-connection cache suggestion, released before hashing. The memory reading is an admission check, not a reservation. No mapping, second snapshot, parallel archive writer, stale result reuse or shortcut to full verification. The unchanged restore path remains accepted on §64 evidence. SQLite documents [online snapshot semantics](https://www.sqlite.org/backup.html), [index and foreign-key coverage](https://www.sqlite.org/pragma.html#pragma_integrity_check) and [cache limits](https://www.sqlite.org/pragma.html#pragma_cache_size). [Windows mapped file failures](https://learn.microsoft.com/en-us/windows/win32/memory/reading-and-writing-from-a-file-view) and [PostgreSQL backup verification](https://www.postgresql.org/docs/current/app-pgverifybackup.html) informed the decision to retain independent verification and recovery evidence.

Targeted release-mode Rust tests on macOS, isolation on, memory secrets, 64 property cases, one test thread, filters backup / restore / cloud / recovery. Prior §64 candidate logs show 43 passes. Updated library 26, retention 6, isolation and recovery 5, cloud 7, **44 passed**. Includes memory boundaries, interrupted publication and recovery, replay, retention, provider fixtures and R2 parser checks. No live R2 or physical interruption claim.

### Installed candidate 99267e9

Unsigned Windows x64 NSIS 1.0.0, [code CI passed](https://github.com/Manthan-13521/HisabX/actions/runs/51013404729). Local directory HisabX-1.0.0-rc.20261222. SHA256SUMS.txt rechecked. Installer SHA-256 `cb2087dc6fbfe80e1d0f7a8708127ac39384e085ff6fd145e55b7279c6a1de81`. NSIS returned 0 and installed payload matched independently extracted SHA-256 `ad14981a00a725ce7e04ac081fba139a2782e806e9b39915f5fbacd26771d55e`. The 44 targeted tests passed on the final change. No change to restore, UI, schema, accounting, cloud requests, encryption or retention.

Playwright used the installed UI on VerifiedB, the already reconciled 3M recovery. Launch through observing Unlock took 3,654 ms including instrumentation attachment. The native app reported 823 ms readiness. Unlock through navigation took 310 ms. The slower first observation does not invalidate the prior §60 run or isolate a startup regression. System Health refresh returned Healthy in 91 ms with two receipts and 2,973,972 financial records. Calculator opened during copy in 131 ms. Concurrency evidence is limited to this interaction and previous §60 posts, not an exhaustive concurrency pass. On intermediate 8e6c102, P&L displayed ₹11,27,35,841.82 less ₹35,78,730.11 = ₹10,91,57,111.71. The fixture lacks cost data. The P&L readiness wait expired before the later visible check. Cash Flow tab rendered in 47 ms.

| Phase, seconds | §64 H installed Drive | I installed manual local |
|---|---:|---:|
| Preparation to copy | 18.310 | 0.071 |
| Snapshot copy | 145.476 | 236.704 |
| Full SQLite check | 1,949.695 | 841.594 |
| SHA-256 | 41.259 | 43.060 |
| Attachment copy through publication start | 0.077 including publication | 0.058 |
| Publication, retention and visible completion | included above for local portion | 0.625 |
| Compression and encryption | 218.048 | unmeasured |
| Upload and Google verification | 102.467 | unmeasured |
| Final Drive UI observation | 1.558 | unmeasured |
| Total | 2,476.890 cloud | 1,122.112 local only |

rc-local.jsonl phase boundaries use the UI observer clock and the completion timer starts just before the click. Last interval includes measurement overhead. The installed check fell 56.8% across these runs. Sampled process reads within the check were 31,125,749,984 bytes, versus 59,363,442,688 previously. Timing and working set vary with disk and free memory. This is consistent with fewer repeated disk requests at a higher memory cost. No claim of a controlled cloud-to-cloud comparison. Even local preparation exceeds the 15-minute cloud goal.

Drive OAuth expired without a confirmed separate account. The cached identity still matched the existing QA account with two managed backups. A third upload could delete one automatically, so no new publication, encrypted archive, Drive recovery or cloud timing is claimed. The final manual run used live networking disabled. Previous cloud backups and pilot assets were not modified.

Independent rc-snapshot.jsonl check of hisab_backup_20261222T084119Z_manual passed. Manifest SHA-256 for the database, both attachment checksums and lengths, all 35 table digests, customer total and journal sides matched the original oracle. Zero mismatches, zero paise drift, zero foreign-key violations (17.589 s). The installed app performed full integrity_check before publishing. The independent reader did not duplicate that check. No restore format or verification changes. Removed the temporary VerifiedB profile and local test archive after clean shutdown, empty WAL, independent verification and evidence capture. The Hisab 3M QA shortcut, 5,368,152,064-byte original and installed payload were rechecked. Other uncertain or unique recovery material and validation evidence were retained.

| Free space | Before | After | Net change |
|---|---:|---:|---:|
|Mac host, df available KiB|17,454,008|29,789,544|+12,335,536 KiB (12.63 GB)|
|Windows C, bytes|2,206,683,136|23,841,132,544|+21,634,449,408 (21.63 GB)|

The guest occupies host storage. Do not add these figures. Net space includes VM allocation and unrelated background filesystem changes. No physical disk compaction or reboot was required.

**Development paused at 99267e9. Commercial release NO-GO.** The live separate-account verification and sub-15-minute backup target remain open. Remaining independent gates are native Windows AMD64 acceptance, authorized physical power loss, isolated live Drive quota rejection and recovery, restricted security review, signing and signature verification, uncovered user controls in the table, and controlled business pilot approval. No merge or publication. Check the report-only commit's Actions run separately from the tested code run.

## 66. Final real-user acceptance, 2cded7a

**Approved threshold update.** The §65 installed manual local backup took 1,122.112 s (18m 42.112s). PASS against the revised 1,200 s local 3M limit, with 77.888 s margin. The 20-minute threshold does not cover cloud transfer. No optimization or production change. The §65 table remains the 30-operation history. It is separate from new restored-profile results. Ordinary actions retain 500 ms, unlock and cold PDF 600 ms, Entry and the specified search exceptions 650 ms, full restore 30 min and historical executions the §56 approvals.

Windows 11 ARM UTM, x64 emulation. Verified installer SHA-256 `cb2087dc6fbfe80e1d0f7a8708127ac39384e085ff6fd145e55b7279c6a1de81` and installed executable SHA-256 `ad14981a00a725ce7e04ac081fba139a2782e806e9b39915f5fbacd26771d55e`. Original fresh-v20-r2 opened through installed WebView2 with isolated process credentials. Observed PID 4372 and matched its startup log and WebView data path. Windows had 23,841,054,720 bytes free at preflight. Original §65 witness covers 2,973,972 postings, 1,255 customers, 5,950,756 journal lines, two attachments, 35 matching tables, zero drift and clean SQLite and FK results. These counts predate this attempt.

| Current source profile action | First observation | Repeat | Outcome |
|---|---:|---:|---|
| Launch to visible unlock including automation attach | 2,840 ms | — | PASS against 3 s, internal readiness 2,065 ms |
| Unlock to visible navigation | 314 ms | — | PASS against 600 ms |
| Open Settings and prepare Drive | — | — | Visually checked masked screen. Temporary credential store has no key. Empty provider display cannot establish empty remote storage |

### Inventory and evidence boundaries

Source review includes 10 non-payroll routes plus Login. The TypeScript syntax inventory identified 158 button, 108 input, 29 select, one textarea, one navigation link template and eight additional interactive container or table sites. That gives **305 control sites**, plus **14 modal uses** and **16 shortcut bindings**. 119 entries are inside conditional or repeated constructs. A template may render many times or be unreachable in a particular state. These counts are not a runtime census. Evidence kept in the local QA exchange under accept-inventory.json, accept-source-matrix.json, accept-launch.jsonl and masked accept-settings.png. The external inventory helper was adapted to read dispatch_hisab_commands! after the earlier selector matched only a macro parameter. The broader command scan includes excluded modules and is not the UI denominator.

| Page or component group | Sites including modal uses |
|---|---:|
|Login, Dashboard, Entry|12 / 8 / 8|
|Customers, Customer Details, cleanup dialog|19 / 27 / 7|
|Sales, Payments, transaction table, sale and payment editors|7 / 7 / 9 / 20 / 10|
|Expenses, Invoice, Analysis, Sales Trends|26 / 20 / 7 / 1|
|Settings, cloud backup, cloud recovery|40 / 21 / 17|
|Shell, Calculator, Downloads, maintenance, Quick Navigation, shortcut help|6 / 13 / 7 / 1 / 3 / 1|
|Shared attachment viewer, customer selector, date input, export, dialog, pagination, product selector|2 / 5 / 3 / 2 / 3 / 3 / 4|

The independent receivable scenario uses paise. Starting at 1,000,000, the sale, receipt and return should produce 1,500,000, 1,200,000 and 1,100,000. Repricing the sale should yield 1,200,000 and reversing the receipt 1,500,000. These are expected values only.

### Checkpoint — external authorization required

A fresh query-only transaction confirmed 2,973,972 postings, 1,255 customers, 57,591,708,491 paise net due, two attachments and two cached verified Google records. Google sign-in expired before callback after approximately three minutes, captured in accept-result.png. Settings then displayed Not Connected, 2/2 cached backups, 1.92 GB and disabled Back Up Now. No key rotation, backup submission or remote deletion was performed. The cached list is not a fresh remote verification. In src-tauri/src/cloud/sync.rs the verified publication path prunes entries beyond CLOUD_RETENTION_KEEP_COUNT (two). A third publication to the same business and account risks permanent deletion of a protected point. Use a separately authorized empty QA account and verify the identity and inventory before submission.

**Restored workspace coverage** — zero tested, zero passed, zero failed, 305 source control sites blocked plus 14 modal uses and 16 shortcut bindings pending runtime mapping. Source-profile preflight does not count toward this denominator. Backup, download, restore, post-restore counts, drift in paise, full integrity, foreign keys, mutation persistence and restored operation timings are UNMEASURED this run. No confirmed product defect. The timeout establishes an incomplete authorization, not a calculation failure. No alternate workspace substituted. All subsequent phases depend on this fresh restore. Commercial release remains **NO-GO**. No production edits or publication.

### Authorization follow-up

The timeout was resolved. Google sign-in and reconnection returned Connected in the installed app. Both returned the original account, confirmed by an identity digest comparison. The refreshed provider records showed two verified points, hisab_backup_20261222T063718Z_cloud and hisab_backup_20261221T200308Z_cloud. These supersede the preflight cached listing. Evidence in accept-connected.png. The isolated session has no stored recovery password. No new backup was requested. Cloud sync verifies a new upload then permanently prunes older entries beyond two per business in src-tauri/src/cloud/sync.rs. A separate empty account is required to meet both fresh publication and preservation on this implementation. This is a retention constraint, not a failed backup or a failed restoration.

### Option 1 — installed recovery and offline acceptance, 22 December 2026

Supersedes the zero-coverage checkpoint. Owner selected restore-only after both sign-ins resolved to the same populated account. **Fresh publication pending** for A and B. No upload or retention rotation requested. B discovered and recovered `hisab_backup_20261222T063718Z_cloud` through the installed app in fresh AcceptB. No local file import. Subsequent interactions used the same restored profile relaunched with outbound cloud isolation and memory-only credentials. Leave that isolation in place. Evidence in the QA exchange folder, accept-b.jsonl, accept-compare.jsonl, accept-offline.jsonl and accept-evidence. Times are observed progress transitions, including sampling overhead. Combined stages cannot be split reliably.

| Recovery interval | Seconds |
|---|---:|
| Initial observer through download start | 0.838 |
| Download and verify | 42.509 |
| Decrypt and extract | 33.979 |
| Manifest, free space and staging | 0.066 |
| Incoming checksum | 45.711 |
| SQLite integrity | 1,014.209 |
| Foreign key phase | 87.596 |
| Schema check / migrations | 0.190 |
| Seal recovery snapshot | 90.501 |
| Preserve current workspace | 0.093 |
| Verify published snapshot | 46.075 |
| Install database and attachments | 122.515 |
| Validate installation copy | 43.808 |
| Verify installed database | 44.925 |
| Finalization | 0.992 |
| Success to dashboard | 1.619 |
| **Total to dashboard** | **1,575.626 (26m 15.626s), PASS** |

Before any acceptance mutations the independent comparison matched 35/35 tables against the §65 source witness and both attachment digests. Both sides had 2,973,972 postings, 1,255 customers, 57,591,708,491 paise net due and 5,950,756 journal lines. Debits and credits each 115,186,630,859 paise. **0 paise drift**. Additional read-only integrity_check ok (677.372 s), foreign_key_check zero violations (76.663 s). These checks ran after recovery and are excluded from time to usability.

### Restored B interactions

Installed WebView2 via Playwright, real forms and confirmations. Read-only SQL used for verification. Times in ms unless indicated. Saves generally measure submit to dialog close, with persistence and ledger checks afterwards. No inference of full paint timing or percentile from a single observation.

| Workflow | Observations | Verification |
|---|---|---|
| Offline restart and unlock | 2,978 / 308 | Navigation available |
| Create customer / supplier | 297 / 272 | ₹10,000 receivable and ₹2,000 payable |
| Sale / cash receipt / return / edit sale / reverse receipt | 257 / 257 / 254 / 285 / 237 | Indigo due ₹15,000 → ₹12,000 → ₹11,000 → ₹12,000 → ₹15,000. Cancellation before reversal |
| Purchase / bank payment | 249 / 154 | Copper payable ₹2,500.50 → ₹1,500.50 |
| Two-line IGST sale | 182 | ₹200 less ₹10 discount plus ₹10 freight and ₹36 IGST. ₹236 billed, ₹190 revenue, ₹32.50 costs. Entry grouped |
| UPI / cheque / other / bank | 243 / 213 / 229 / 333 | ₹1.01 / 2.02 / 3.03 / 4.04. Duplicate cancelled without change then explicitly confirmed, second edited to ₹4.05 (232) |
| Credit adjustment | 162 | ₹10.25, Indigo due ₹15,211.60 |
| Supplier settlement / advance / excess receipt | 485 / 501 / 260 | ₹1,500.50 paid, ₹10 paid, ₹12 received. Due 0 → +1,000 → −200 paise. One 501 ms observation above target |
| Prior FY sale / current payment | 232 / 191 | ₹250 plus saved 18% IGST, ₹100 received. Entry by creation date |
| Date cutoff / carry forward | Previews 46 / 168, execution ~2,993 / 3,564 | Cancel and confirmation exercised. ₹295 opening with ₹100 retained receipt, then single ₹195 opening. Archived ₹250 subtotal and ₹45 tax. Outstanding unchanged |
| Customer downloads | PDF 110, Excel 119, later supplier Excel 663 / 117 / 115 | Snapshot at ₹15,236 in PDF. PNG attachment viewed. Save Copy destination unverified |
| Non-GST and GST invoice | 195 / 197 | INV-0001 and INV-0002, 3 × ₹17.29, ₹51.87 and ₹61.21 including ₹9.34 tax on second. Both reissued PDFs parsed |
| Expense | Untimed | Create category, unpaid ₹43.21, mark paid, filter, Excel/PDF both ₹43.21, cancel then reverse. Journal balanced |
| Entry, directory, registers | Customer pages 109–198, Sales 87–164, Payments 86–90 | Seven dates and Week, sort, pagination and size changes. Directory receivable, payable, settled and all observed |
| Sales search / sent filter | 263 / 91 | ₹6,236 sent, ₹1,000 received before filtering. Sent-only PDF and Excel ₹6,236 |
| Payments search / UPI filter | 380 / 8,605 | ₹14.15 in and ₹1,000 out before later settlement. Excel net −₹985.85. UPI PDF ₹1.01 |
| Filtered register publication | Sales PDF 33.846 s, Excel 18.213 s. Payments Excel ~31 s and PDF ~150 s from preceding result to file timestamp | Both Payments times approximate. Automation timed out before publication. Files subsequently found and parsed |

### Independent checks after the acceptance entries

At the 11:30:41 UTC read snapshot B contained 1,261 parties and 2,973,991 transaction rows. Expected net due in paise = 57,591,708,491 + 1,521,160 − 200 + 19,500 = **57,593,248,951**, exactly stored. Debit and credit each **115,190,516,791** over 5,950,815 lines, zero individually imbalanced entries, zero FK violations (74.252 s), integrity_check ok (655.631 s). No subsequent financial mutation intended. See accept-postcheck.jsonl. These are separate from the unmodified recovery comparison. Earlier harness comparisons that used gross billing as revenue or required unarchived daily totals to stay unchanged were invalid. Archived amounts, net revenue and balances were checked separately.

| Additional interactions | Observed result |
|---|---|
| Authentication | Wrong input rejected. Sign out, valid unlock, temporary PIN change, unlock with changed credential, revert and unlock with original succeeded in B only. No credential recorded in this report |
| Party controls | Phone edit 390 ms, located by phone. Double click created exactly one zero-balance party. Cancel created none. Empty party and already carried party previews showed zero eligible records. Repeat commit deliberately withheld |
| Activity and filters | Customer ledger type, method and date options sampled. Yesterday empty, payment received five, bank two. Sales and Payments type/date presets and payment methods exercised. Today after settlement ₹26.15 received plus ₹100 summarized, including ₹8.09 bank, ₹1.01 UPI, ₹2.02 cheque, ₹3.03 other and ₹12 live cash. Empty Sales and Payments yielded zero. Payments no-match 8.044 s on follow-up after earlier still-loading sample. Sampling loops with fixed waits excluded from latency grades |
| Dashboard | Today 350, Yesterday 177, Week 170, Month 158, FY 261 ms including observer waits. Today ₹5,190 net sales. All Time and blank Custom still calculating at ~14.25 s each. Do not count stale cards as completion |
| Analysis | Trends weekly 329, monthly 200, yearly 186 and daily 184 ms sampled. Overview displayed trial balance Balanced ₹76,37,87,697.19. FY gross ₹11,27,42,031.82 less returns ₹35,79,730.11 = ₹10,91,62,301.71, also on dashboard. Cash Flow, Customer Balances, Expenses and Sales Analysis opened. No independent all-account trial balance signoff |
| P&L periods | Today / week / month sampled 496 / 443 / 462 ms including 400 ms wait. Previous FY 30.153 s, previous calendar 16.154 s, this calendar 23.403 s. Year picker modes opened. Blank Custom 148.881 s, subsequent All Time 435 ms and Today 438 ms with possible result reuse. First FY sample still loading at 14.229 s, later completed |
| P&L files | Excel 285 and PDF 208 ms. ₹6,190 − ₹1,000 + ₹10 freight − ₹32.50 known cost − ₹10.25 credit = ₹5,157.25. Both explicitly incomplete due to two missing costs. Neither is final economic profit |
| Settings and tools | Unicode product rechecked after navigation at ₹33.22/kg and ₹10.01 cost. Theme switched and restored. Calculator 7 × 8 = 56. Health showed Healthy and on-demand check not run. Independent SQLite check above. No auto-backup policy changes |
| Shortcuts | F1 help, Ctrl+K palette, F2 date focus, F3 and Ctrl+F search, F4–F7 forms, F10–F12 routes, Ctrl+N, Escape observed. Ctrl+S on incomplete sale left balance unchanged. Ctrl+P output pending. F9 excluded |
| Downloads | Latest ten shown. Copy success notification. Removing a B test PDF temporarily produced File unavailable, restoring it returned Downloaded. Clear timed out at first and later showed no recent exports, 33 files remained. Native viewer, folder selection and paste destination not independently confirmed |
| Full JSON | 44.649 s, parsed 1,260 customers and count of 2,973,991 transactions before rapid-click party creation. Counts matched SQL. Only counts for transactions, expenses and invoices |

### Reproducible findings — production unchanged

1. **High — Opening Balance silently returns unrelated rows.** CustomerDetailPage.tsx:528 submits OPENING_BALANCE. In src-tauri/src/services/ledger.rs:592 build_transaction_where_clause lowercases and only handles opening, silently ignoring the unknown value. Reproduced after 2.5 s with Indigo (15 rendered rows) and Copper (6), each with one opening. Copper showed a ₹12 payment first. customer_export.rs accepts both aliases. Copper filtered PDF (180 ms) and Excel (464 ms) each showed just the ₹2,000 opening as intended. No stored balance change. Accept both aliases in the list predicate and regression-test list/export parity. Evidence accept-opening.jsonl and accept-open-*.png.
2. **High — customer identity lost in PDF.** Both Indigo and Copper PDFs replaced Greek and Devanagari in the business name with question marks. Copper workbook preserved QA Δ परीक्षण. src-tauri/src/services/pdf.rs sanitize_pdf_text substitutes unsupported glyphs before WinAnsi Helvetica rendering. Use embedded Unicode fonts and shaping, test rendered names as well as values. Amounts matched.
3. **Medium — misleading Full JSON label.** SettingsPage.tsx calls export_full_json in services/exports.rs. The snapshot serializes master data but only totals the number of transactions, invoices and expenses. Label the scope explicitly with a link to real backup. No restore attempted from JSON.
4. **High — reporting delays.** AnalyticsPage.tsx:60–85 maps empty Custom bounds to undefined and immediately invokes the unrestricted getAnalysis path. services/analytics.rs get_analysis builds multiple reports including grouped party aggregates. Defer fetching until bounds are supplied or All Time explicitly selected. Profile subqueries before further changes. Dashboard timings are separate observations.
5. **High — filtered register delays.** services/ledger.rs active_search_page:1193 explicitly excludes all_matches exports, and the sales fallback for paged search excludes exports too. report_exports.rs uses the full-register path. Exact timing split between SQL, contention and publication is unresolved. Trace the generic filtered totals and row selection before changing this path. Compare against indexed selection with exact result parity. Slow filtered Payments and delayed directory load observed under maintenance. Independent integrity reading overlapped the latter, so attribution to maintenance alone is unsupported.

No permission to change production code. Failures of automation selectors, sampling deadlines and incorrect oracle assumptions are distinct from the reproduced findings. Logs and screenshots retained in the isolated QA results directory. Payroll excluded.

### Maintenance, persistence and coverage closeout

The local generation 9 sanitized point `hisab_backup_20261222T111314Z_sanitized` was the only remaining managed directory in AcceptB at inspection. Staging started at 11:13:14 UTC. Its file length stayed at 2,168,455,168 bytes across the 11:44:59–11:48:00 samples while process writes increased. Reached 5,368,152,064 bytes by 11:50. Publication occurred between 12:06:02 and 12:07:02 UTC, **52m48s–53m48s from staging**. This concurrent maintenance run exceeded 20 minutes. It is separate from the accepted manual backup. No attribution to a specific lock or copy restart without a trace. Windows evidence in sanitized-observations.txt. Independent SHA-256 matched manifest for the database and all three listed attachments. The snapshot predates later changes and was not used as the final ledger oracle. Settings explicitly showed cloud cleanup pending. No remote replacement or sanitized restore claimed. The two original remote copies may still contain pre-cleanup history.

Normal close after local publication, same executable reopened in isolated B in 2,374 ms, original credential unlocked in 339 ms. Four UI cards and read-only ledger values matched Indigo +1,521,160, Copper −200, Dates +19,500 and Rapid 0 paise. Carried opening, both invoices and Unicode product visible. Subsequent temporary legal holds were removed only on the new QA parties. Copper blocked **both** cleanup previews with a legal-hold explanation. No additional deletion attempted. A temporary bank branch edit persisted across navigation and was restored. Evidence accept-auth, accept-persistence, accept-hold4 and accept-profile in the Windows QA results folder.

**Medium — Analysis print shortcut.** Two Ctrl+P attempts on Analysis produced no visible print action (accept-print0/1.png). src/lib/shortcuts.tsx handles invoice printing directly but otherwise emits print_report. AnalyticsPage.tsx has no matching subscriber. Scope the hint to supported pages or connect it to the intended report action. Physical printing not tested.

**Coverage limits.** All ten non-payroll routes and Login reached. Of 16 source shortcut bindings, one excluded (payroll), 15 exercised including the later Ctrl+P probe. Thirteen demonstrated the corresponding UI action, Ctrl+P failed on Analysis, Ctrl+S only tested invalid submission. The 305 source sites and 14 modal uses are templates with conditional and repeated instances. There is no defensible unique tested/passed/failed/blocked count for those sites. Script success events include repeat observations, partial assertions and corrected selectors. They cannot establish exhaustive control coverage. Outstanding proof includes every card and export after every mutation, exact deep ordering and all filter combinations, Entry expiry boundary and every receipt action, linked invoice protections, attachment preference round-trip, native print/file handoff, forced network failure, interrupted cleanup, and full control mapping. No manual backup rerun, provider disconnect, live retention change, physical fault or real business mutation. Fresh upload remains pending by owner decision.

**Verdict — NO-GO for unrestricted release.** Restore and financial reconciliation passed within the tested scope. Address the reproduced display, PDF and reporting findings with approval, finish missing coverage and external gates including native AMD64, controlled pilot, power loss, Drive quota, deferred security and signing. No production changes, release or merge.

## 67. Root-cause review and proposed corrections at 2cded7a

**Investigation only.** No production, installer, database, credential or cloud changes. This supplements §66. Windows probes ran read-only against AcceptB on the ARM VM, using Node SQLite 3.51.3. They isolate SQL costs, excluding UI, IPC and queues. Plans may differ in the installed binary. The backup mechanism test used the exact libsqlite3-sys 0.40.0 amalgamation (SQLite 3.54.1) on macOS in a disposable database. No second 3M restore or cloud upload.

### 1. Protect recovery points first — High

**Copy restart reproduced.** services/maintenance.rs:230 obtains a separate read-only source. backup.rs:221–229 calls unchecked_transaction and immediately starts the online copy. The default deferred transaction has no established read view until a database read. SQLite can close the read view it opened for an individual backup step. A commit on another connection can then restart the copy. Even normal application activity can write session timestamps (auth.rs:265). See [SQLite transaction semantics](https://sqlite.org/lang_transaction.html) and [online backup behavior](https://sqlite.org/backup.html).

Controlled WAL experiment using two source connections, 3,109 pages, 1,024 pages per step, and a committed update of one row after each of the first three steps. The figures are pages remaining.

| Source mode | Sequence | Steps |
|---|---|---:|
| No explicit transaction | 2085, 2085, 2085, 2085, 1061, 37, 0 | 7 |
| Deferred BEGIN as currently used | 2085, 2085, 2085, 2085, 1061, 37, 0 | 7 |
| Deferred BEGIN followed by a table read | 2085, 1061, 37, 0 | 4 |

This establishes the restart mechanism. The VM recorded 2,168,455,168 staging bytes unchanged across three minutes while process writes rose by 2,984,926,604 bytes. The file reached final size by 11:50 UTC, leaving another 16–17 minutes before publication. Neither file length nor process-wide writes prove a specific restart count. The 53 minutes cannot all be attributed to restarts or SQLite verification. Instrument step progress, WAL growth, disk headroom, integrity, FK, hashes, attachment copy, publication and pruning separately.

**Correction.** Establish a real read of the cleanup generation within the dedicated transaction before backup_init. Assert read state in a regression. Compare the generation to the destination, release the source snapshot directly after copy and retain the existing generation gate through publication. Keep one bounded copy worker. Protect attachment files from removal while referenced. Account for WAL growth during the pinned interval, check free space during work and abort staging safely under pressure. On cancellation or failure retain the previous verified point, disclose pending cleanup and retry safely. Preserve the existing full integrity check, hashes, encryption, flush and atomic rename.

**Additional retention risk.** backup.rs:235–309 checks structural integrity on creation. The regular candidate check at 672 verifies sealed bytes. The sanitized replacement at 1439–1509 can then retire prior managed copies. Restore also requires foreign-key integrity at 1105. Structural success alone cannot establish this. A disposable orphan fixture returned integrity_check ok and one foreign_key_check row. This is a validation gap, with no observed loss. An independent read-only foreign-key check of the actual generation 9 sanitized database (5,368,152,064 bytes) returned **zero violations in 81.929 s**. This was a separate file from the live ledger and was not restored again. Require FK success on the finalized staged database before publication and before trusting an older unproven candidate for destructive retention. Establish proof bound to the exact bytes, generation and attachment manifest. Reject any mismatch before pruning. Keep local and cloud statuses independent. No remote deletion during QA.

**Acceptance.** Compare start-of-copy records, journal and attachments against the separately restored snapshot while a second connection commits real postings. Later writes must remain in the live ledger. Require monotonically decreasing remaining pages for the fixed source, no missing receipts, and recoverability following interruption before and after rename. Inject low space and a bad FK only in disposable copies. Preserve the 20-minute manual local target and record concurrent maintenance independently.

### 2. Dashboard and reporting — High

**Dashboard recent rows.** analytics.rs:89 computes daily totals but also asks ledger.rs:813 for ten recent transactions. The generic query joins customers before limiting. The all-time SQL probe chose a customer scan, party-index lookups and a temporary sort. Returning ten rows took 59.187 s on first observation. In a second comparison inside one read transaction, using bound limit and offset, the original took 7,868.4 ms. Driving from existing idx_tx_active_all_sort with a customer CROSS JOIN by primary key took 2.66 ms and returned the identical ten rows across all selected columns. The index supplied date, created time and ID order and eliminated the temporary sort. This is a query result only. state.rs:755–785 also uses the shared connection for dashboard reads, so long execution can delay other work.

**Correction.** Specialize only the recent active date-ordered query. Use the existing ordered index, then customer and invoice lookups. Preserve date bounds and all tie breakers. Check both zero-row and tied pages. Confirm the bundled plan before forcing an index. If contention remains, put this read on an authorized bounded reader with a consistent snapshot and correct invalidation. Avoid adding another index.

**Analysis.** AnalyticsPage.tsx:60–95 and DashboardPage.tsx:30–52 pass two undefined dates immediately on choosing blank Custom. This requests all time. The P&L tab calls get_analysis even when it needs just one report. services/analytics.rs:160–429 also invokes cash flow, groups parties, sums products received, joins line items and groups daily activity. Unbounded paths explicitly use NOT INDEXED. Bounded paths force idx_tx_date even across whole years. accounting.rs:1214–1297 adds transaction passes for cash flow. Both Analysis exporters call the combined service. The P&L active aggregate alone at accounting.rs:984 was 10.89 ms then 0.44 ms across 1,804 daily rows. That excludes archives, expenses and rendering. It demonstrates why tuning that aggregate first would miss the larger work.

**Correction.** Give Custom a draft state and only submit valid intended bounds. Keep explicit All Time and deliberate open-ended ranges. Route each tab and export to its required service using one authorized snapshot. Reuse existing P&L, cost-completeness, historical, expense and journal logic. The profit and cash command names in command_dispatch.rs alone do not register callable handlers. Use existing accounting functions with scoped handlers. Cancel superseded reads. Introduce additional transactionally maintained summaries only for residual measured scans, with edit/reversal, historical transfer, rebuild and drift tests. Compare dates across IST midnight and FY boundaries, including archived and inline payments. Never count incomplete cost as zero profit.

### 3. Payments, Sales and export contention — High

**Measured decomposition.** lib.rs:371 uses the register reader. ledger.rs:1178–1304 supports a method on the Payments first page. The earlier 8.605 s UPI delay cannot be explained by a blanket method fallback. active_register_search.sql first constructs matching IDs across notes, products, references and parties, deduplicates up to 150,001 and only then applies the active payment and method predicates. Short unspaced terms choose the broad reference branch. The exact Payments CTE on B after settlement took 6,851 ms first observed for QA2CD (nine postings, ₹26.15 receipts), 484 and 400 ms for UPI (one, ₹1.01), 394 ms for the missing term. Isolating the eight branches warm, the broad reference scan took 397 ms for zero hits. Short notes took 7 ms, customer names 1 ms and other branches rounded below 1 ms each. These observations establish real search cost without proving the lock share of the earlier spike.

**Exports.** Both register exports request all_matches. That bypasses active_search_page at ledger.rs:1193. A search also disables payment_rollup_supports. The generic filtered count for QA2CD plus UPI took 11,162 ms for one result. Its plan scanned the active payments index, customer names and item names. Generic row selection can repeat matching after totals and collect all rows into memory. The 150 s PDF observation included additional work, with no evidence that PDF drawing consumed most of it. command_dispatch.rs:113–118 groups report and download commands, and state.rs:525 serializes access to the report connection. Long reports can queue other actions. Register reads have their own dispatch paths. No measured deadlock.

**Correction.** First reuse exact matching across counts, rows and export. Share one read snapshot and a deduplicated selection, never a truncated preview. For broad scopes stream stable ordered batches with bounded memory and a bounded spill strategy. Retain the original predicate as a parity oracle. For short substring references, benchmark a compact indexed candidate set over normalized reference values before any schema change. A normal leading-wildcard search cannot be fixed by adding another ordinary reference index. Retain final LIKE verification, wildcard, two-character, Unicode, empty, null, method, direction, invoice, inline, reversal and archived-total semantics. Cap candidate amplification and preserve the broad-match fallback. Benchmark storage and posting cost before adopting a new index. Separate long exports from interactive reports if queue telemetry warrants it. Keep authenticated file handling, cancellation, one export at a time and atomic completion.

### 4. User-facing correctness and reliability

| Priority | Failure mechanism | Smallest correction and proof |
|---|---|---|
| High | CustomerDetailPage.tsx:528 sends OPENING_BALANCE. ledger.rs:592 ignores the lowercased alias. customer_export.rs:229 accepts it. | Canonicalize aliases once for list and export. Keep legacy opening, explicitly handle empty/all, and reject unknown nonempty types after compatibility review. Assert one opening on both observed parties, zero on a party without one and identical IDs and amounts in filtered files. Check carry-forward separately. |
| High | pdf.rs:506 replaces unsupported characters before text measurement and writing. The original glyphs cannot be recovered downstream. | Use licensed embedded fallback fonts, script shaping and a Unicode text map. Measure and wrap shaped runs, keep combining sequences together, subset fonts and test multi-page statements and invoices visually and via extraction. Verify mixed Hindi, Greek, Latin, rupees and paise. Do not rasterize financial text. |
| Medium | SettingsPage.tsx:602 calls a partial master-data export “Full JSON”. services/exports.rs:1704 exports counts for transactions, expenses and invoices. lib.rs:1224 runs that work on with_conn. | Rename to describe scope, explain that migration requires backup, preserve schema and inspect the 44.649 s observation with queue, count and output timers. Use the existing snapshot reader pattern for long reads. Validate counts and no writer starvation. |
| Medium | shortcuts.tsx:208 handles invoices, elsewhere emits print_report without an Analysis subscriber. | Bind Analysis to the existing selected-report output or scope the advertised shortcut honestly. Prevent duplicate dispatch. Check print preview, cancel, bounds and totals. No automatic printing. |

**Implementation order and stop conditions.** First address recovery validation and copy stability, then filter and document fidelity. Apply the targeted dashboard and report fixes before considering broader search indexing. Each patch should be independently reversible. Use the existing QA-only traces plus a per-operation identifier for queue wait, lock wait, SQL, bytes, publication and visible completion. Exclude secrets and financial text. Compare cold and repeated interactions during idle and active backup using the same synthetic profiles. Require zero paise drift, no FK violations and unaffected posting isolation. Keep approved thresholds, skip unrelated campaigns and gate deployment on affected installed-app checks. No production correction is claimed in this review.

## 68. Additional long-term reliability review — 2cded7a

**Scope.** Follow-up investigation only. Reused §66 AcceptB, verified the running Windows process, offline WebView profile and executable SHA-256 against §66. Navigated installed Sales and Invoices with Playwright, changed an unsaved draft, restored its quantity and returned to Dashboard. No invoice issued, no financial mutation, no cloud operation, no production edits. Distinguish UI reproductions from code paths and untested failure conditions. Severity ranks potential business impact. File references under services, cloud or Rust modules are relative to src-tauri/src.

### 68.1 Reproduced in the installed app

**High — Make Invoice silently loses the selected sale.** SalesPage.tsx:337 passes saleTxId. InvoicePage.tsx:97–149 fetches up to ten consecutive pages of 200 sent sales on opening, then searches that array twice. A miss leaves the standalone form available without reporting the lookup failure. Filtering out invoiced sales happens after the cap. Read-only rank 2,000 was 11 December 2026. For Synthetic customer 287 on 1 December and 443 on 25 November, Make Invoice retained the requested ID in the URL but both forms had an empty customer and link selection after 2,001 options loaded including Standalone. Screenshots and logs in C:/Temp/HxOptQA/results/accept-older* and accept-older2*.

- Load a requested ID directly through an authenticated, workspace-scoped lookup. Validate active sent status, customer, complete lines and invoice eligibility. Block submission until resolution. Explain deleted, reversed and already invoiced cases. Keep final checks inside issuance. Fetch picker results only when needed with indexed search and stable pagination. Do not enlarge the cap.
- Test ranks 1, 2,000, 2,001 and an older FY, duplicate links, a reversal between load and save, rapid selection changes and missing IDs. Verify exact source ID, amount, taxes and one invoice. No silent conversion to standalone.

**High — Linked preview can diverge from the document being issued.** A linked ₹236.00 sale allowed the first quantity to change from 1.25 to 2.25. The preview became ₹330.40 while the link stayed selected. Read-only SQL still showed 23,600 paise and two invoices. No save was attempted. InvoicePage.tsx:193–245 calculates from editable local fields but sends the sale ID and selected overrides. services/exports.rs:552–650 reconstructs products and amounts from the stored sale. Evidence in accept-drift.jsonl and accept-linked-preview.png.

- Render the linked preview from the same validated sale revision and calculation inputs as issuance. Make derived fields read-only. Only expose supported overrides. On a changed revision require a refreshed preview. Clear stale autofill and ignore a late response for an earlier sale. Compare displayed lines and taxes against the saved invoice, PDF and reprint, including discounts, partial payments and returns.

### 68.2 Recovery and storage risks

**Release blocker — a successful backup can exceed its own restore format.** backup.rs:287–316 publishes a pretty-printed manifest without testing the reader's 5 MiB limit. list_backups:334–390 parses without that limit and sets manifest_valid from the database hash. read_manifest:985 rejects more than 5,242,880 bytes before restore at 1168. Sanitized replacement also reopens the newly published manifest at 1470, so the same mismatch can stop retirement and leave additional published files.

- In-memory size experiment based on the actual 1,204-byte generation 9 metadata, with unique UUIDs, hashes and 79-character relative paths. At 18,857 entries the size was 5,242,616 bytes. At 18,858 it was 5,242,894 bytes, 14 over the limit. At 20,000 it was 5,560,370 bytes. The crossover depends on field sizes. This models roughly five attachments a day over ten years. No oversized live backup was created. The current three-attachment point is below this limit.
- Use one bounded format validator at creation, listing, cloud packaging, restore and retention. Before publication re-open the staged result with the restore reader. Preserve the last recoverable point and surface an actionable error on failure. Provide a backward-compatible bounded streaming reader for existing large manifests and a versioned chunked inventory for growth. Bound entry count, total sizes and paths, retain encryption, metadata authentication, per-file hashes and existing rollback checks. Never silently drop attachments. Test at the byte boundary and one byte over, missing receipts, truncation, malformed and duplicate entries, interrupted retry, legacy restore and low space.

**High — misleading backup status and growing Settings latency.** SettingsPage.tsx:108–118 and 623–646 default missing results to an empty list and show Verified for manifestValid. list_backups hashes every database before lib.rs:927 truncates to three. It neither verifies each attachment there nor applies all restore checks. A missing receipt can coexist with a correct database hash. Three §66-sized databases imply about 16.1 GB of reads per full listing before any additional directories. This is modeled I/O, not a measured UI delay.

- Separate loading, failed, empty, last verified and current verification states. Enumerate metadata first, sort and page before expensive work. Verify selected candidates on a bounded worker and associate the result with exact file identity, manifest and time. Always verify before replacement, restore or pruning. Test slow media, inaccessible folders, missing attachments and altered bytes. A past verification must never authorize deletion on its own.

**High — incomplete attachment inventory can be mistaken for orphan files.** services/housekeeping.rs:322–375 uses rows.flatten() and skips invalid paths when building its reference set. A row read or conversion error can omit a live reference before deletion of older files. Filesystem removal cannot be undone by rolling back SQLite. At 244–281 a pending deletion row is removed even when the file removal fails. No missing user receipt was observed.

- Abort destructive processing on any incomplete inventory. Preserve a retryable record on sharing violations, access failures and invalid paths. Recheck live references and active snapshot ownership immediately before deletion. Stage removals through a durable, recoverable queue with bounded batches and idempotent completion. Do not hold an immediate writer transaction during a whole directory walk. Distinguish absent files from inaccessible ones. Test shared content, legal archives, malformed thumbnail references, locked files and interruption at each boundary.
- Read-only EXPLAIN on B found a scan of attachments for the per-file relative_path OR thumbnail_path check, and a scan of expenses for receipt_attachment_id. Transactions and statutory archives used indexes. Up to 500 queued paths can therefore trigger repeated scans. Benchmark a set-based reference check and narrowly scoped indexes before adding storage or write cost. services/data_management.rs:1438–1479 also suppresses lookup errors in preview estimates. Propagate unknown status instead of reporting zero.

**High risk — age alone is insufficient proof a staging directory was abandoned.** services/housekeeping.rs:286–302 considers matching staging directories older than an hour. The manual clean command at lib.rs:1982 uses the command connection without visibly acquiring backup ownership. A directory timestamp can age while its files are still being written. No active directory deletion was reproduced. Require a shared job ownership check covering all cleanup entry points. Skip active and uncertain jobs. Test an aged active directory, crashed worker and Windows sharing locks on an expendable fixture.

### 68.3 Maintenance and cloud state

**High — failed work can be reported complete.** services/maintenance.rs:143–179 logs errors then clears attachment and optimize flags. At 327–410 the completion branch uses backup flags, clears other pending work and erases errors. Some state reads default to zero. A failed optimization can legitimately be deferred, but the UI must distinguish this from completed removal. Make each phase update conditional on success and the same cleanup generation. Preserve an error and retry state across restart. Keep optional optimization separate from mandatory privacy cleanup. Verify with file denial, database busy, disk full, failed state writes and a newer generation arriving during retry.

**High — cleanup generation errors collapse to zero.** services/data_management.rs:293–301 maps missing, malformed and unreadable generation metadata to zero. Cleanup increments it at 2316. backup.rs:1284 compares it to incoming history when deciding whether to block older cloud data. A bad read can therefore weaken the age comparison. No bypass was observed. Use a fallible parser with an explicit legacy initialization rule. Reject negative or overflowing values, reconcile with durable audit history and stop destructive operations on uncertainty. Test genuine legacy databases separately from damaged current ones.

**High — cloud inventory errors can appear as zero recovery points.** cloud/sync.rs:773–828 and 855–924 use unwrap_or_default after listing, then write an idle state and replace cached inventory. A successful sign-in followed by a listing failure can clear local evidence of backups. Disconnect at 830 and 926 ignores credential deletion errors and clears cleanup flags without proving remote removal. This does not establish that any remote file was deleted or any credential persisted during QA.

- Separate authorization, inventory freshness, credential removal and pending remote sanitization. Commit inventory changes atomically only after a complete listing. Key last-known records to provider, account, business and location. Never present another account's records or infer an empty destination on failure. Persist unresolved cleanup across disconnect without contacting a disconnected provider. Respect the user's preservation decision. Test a failed second page, account switch, quota rejection, offline retry and unavailable credential store with isolated providers.
- Startup at lib.rs:2331 and Retry invoke run_pending_maintenance. Even a cloud-only pending flag can trigger another full balance, journal and FK audit at maintenance.rs:183–214 before retrying. Compare §66's 74.252 s independent FK observation for scale only. Measure actual retry stages. Preserve necessary checks and require proven generation, revision and sealed snapshot identity before reusing an audit. Avoid tight retries when disconnected.

### 68.4 Invoice history and interrupted exports

**High — reprinting can change the identity on a historical invoice.** services/exports.rs:850–882 stores amounts and party references but omits the issued seller, address and bank snapshot. get_invoice_pdf:1573–1670 reads current customer and business fields. resolve_invoice_customer_id:652–695 can also pick a name-only match with LIMIT 1, although customers.rs:396 permits the same name with another phone. No wrong delivery was attempted. Resolve ambiguous parties explicitly. Persist immutable issue-time display fields, terms, tax identity, template version and relevant payment instructions with the invoice. Reprint from that snapshot. Never fabricate missing legacy history or silently replace old bank details. Verify duplicate names, edited addresses, changed bank details, historical exports and migration recovery.

**High — invoice committed but download failed.** services/exports.rs:924 commits issuance before src/lib/downloads.ts runTrackedExport saves the file. A later write failure throws away the successful result from the caller's perspective. InvoicePage.tsx:283–293 refreshes issuance state only on overall success. Distinguish saved invoice from file delivery, expose the committed ID immediately, refresh history and retry file delivery by ID only. Preserve existing uniqueness controls. Test a full destination, denied folder, lost response and restart. Require exactly one invoice, sequence advance at most once and no duplicate financial posting.

### 68.5 Decision and verification sequence

1. Block unsafe retirement first. Align manifest limits, fail closed on uncertain generation or attachment inventory and preserve pending work. Keep existing verified recovery copies untouched.
2. Fix the two reproduced invoice defects and issue-time identity before further invoicing acceptance. Include interrupted delivery and same-name resolution.
3. Make local and cloud status truthful, then optimize measured listing, cleanup and retry costs. Maintain §67's independent backup, ledger, PDF and reporting work.
4. Require targeted installed Windows evidence, month-end and FY boundary cases where applicable, zero paise drift, exact attachment identity and clean integrity/FK checks on any changed recovery path. Keep destructive fault tests isolated. Native hardware and external acceptance remain open. No release signoff.

## 69. Production reliability campaign from 2cded7a

**Release hold.** Branch `codex/reliability-2cded7a`, [draft PR 2](https://github.com/Manthan-13521/HisabX/pull/2). No change to production release assets. This section supersedes the proposed work in §§67–68 only where explicitly tested. Times are single Windows 11 ARM guest observations under x64 emulation. Do not treat them as native AMD64 results or percentiles.

### Finding register

An installed observation applies only to its named operation. Partial means some requested cases, environments or protections still lack evidence. A dash means no comparable measurement. Prior measurements and reproductions are in §§66–68.

|#|Severity and original issue|Confirmed cause and change|Before → after and regression evidence|Windows evidence and disposition|
|---|---|---|---|---|
|1|Blocker, inventory unreadable after creation|backup.rs wrote pretty JSON without exercising the reader. Use a compact buffered writer and require a read-back match before publication. Bound input to 32 MiB and 100,000 entries.|5 MiB boundary → legacy and synthetic metadata round trips at 18,857, 18,858, 25k, 50k and 100k. Malformed and oversized cases exercised.|Three attachment blobs in fixture. Partial, physical large inventories and complete interruption matrix pending.|
|2|High, repeated SQLite copies|Unpinned stepped copy exposed pages to intervening writes. Pin the source read transaction, sample progress, limit busy retries, check space and growth, release before verification.|1,024 pages per step. Growth abort threshold 1 GiB, sampled periodically. This is no hard limit on all WAL writers.|Concurrent customer, sale, receipt succeeded. Partial, no measured lock histogram or exact restart trace.|
|3|High, invalid references in replacement|SQLite integrity alone misses broken foreign keys. Check both before publication. Validate the sealed business and cleanup counter on retry.|Retention and recovery suites plus rejection of a relabelled old database passed.|Partial, fault injection on installed build pending.|
|4|High, sanitized replacement time|§67 establishes copy restart exposure. Scheduling, I/O and verification contributions remain unresolved. Reuse a verified same-generation replacement when retrying pruning.|About 53 min → sanitized 3M result pending. Small offline retry, statutory archive and stale restore tests passed.|Partial. Manual backup cannot establish the sanitized target.|
|5|High, loss of referenced attachments|Incomplete enumeration and dropped read errors. Retain references conservatively and keep pending file work on failure in housekeeping and cleanup.|Shared versus unreferenced, legal hold and rollback tests passed.|Partial, simultaneous uploads and every reference type still require installed coverage.|
|6|High, generation fallback and staging ownership|Read errors could become generation zero. Propagate failure and carry the sealed counter into staged pre-restore manifests. Only pre-005 schemas predate counters. Remove unsafe age-based staging deletion.|Counter 7 survives pre-restore staging. Replay and failed pruning tests passed.|Partial, abandoned staging reclamation and crash matrix pending.|
|7|High, opening filter silently broadened|ledger.rs ignored the UI alias. Normalize known opening names and reject unknown filters.|Alias unit test and statement parity passed.|Indigo and Copper each returned one expected opening in 168 and 31 ms. PDF 205/115 ms, XLSX 200/115 ms. Partial for combined and empty scopes.|
|8|High, missing historical sales|Ten pages capped discovery at 2,000. Resolve authenticated sale ID directly and paginate the picker.|Historical Make Invoice → customer and date matched in 284 ms.|25 Nov sale in 3M copy. Partial, boundary ranks and simultaneous changes untested.|
|9|High, linked draft divergence|Editable source fields allowed ₹236 to become ₹330.40. Lock source lines and freight, compare revision and submitted total with server calculation before commit.|Linked PDF regression passed. Source quantity and transport disabled in Windows.|Partial, full GST/discount/rounding and race matrix pending.|
|10|High, changed reprint identity|Re-render used mutable master data. Store original issued PDF in the issuance transaction and retrieve by invoice ID. Legacy documents identified separately.|Exact reprint bytes after bank detail change tested. No new schema. Base64 storage costs about 4/3 of PDF length plus SQLite overhead.|New invoice persisted across restart. Partial for legacy coverage.|
|11|High, committed invoice mistaken for failed issue|File saving followed commit in a shared error path. Report issuance separately and direct retry to history. Also reproduced maintenance queue rejection before issue. Route invoice work to bounded export worker.|Two attempts during backup created no new invoice. Non-GST attempt reported Too many requests. Dispatch regression passed.|Partial, failed-save and reboot scenarios pending.|
|12|High, Indic character loss|Latin-only measurement and drawing. Shape and subset licensed Noto faces with Unicode mappings.|67,235-byte multilingual probe. PDFKit and PyMuPDF extracted Hindi, Marathi, Gujarati, Telugu, Tamil, Bengali, Kannada and rupees. Export suite passed.|Opening PDFs and spreadsheets included QA Δ परीक्षण. Partial, full visual layout and printing matrix pending.|
|13|High, false maintenance success|Errors cleared work prematurely. Keep failed work pending, expose verification and retry states.|Offline failure and retry integration test passed.|Partial, installed failure UI pending.|
|14|High, costly retry|Completed stages could be retried. Reuse sealed sanitized recovery point for pruning only after checks. Live reconciliation still runs because generation alone cannot establish unchanged financial rows.|Failed pruning resumed with same backup ID. Relabelled generation rejected.|Partial, repeated live audit cost remains.|
|15|High, failed provider appears empty|Suppressed listing errors lost the distinction between unavailable and empty. Propagate errors, guard scoped discovery and expose unavailable counts.|11 controlled cloud tests passed. Live collection unavailable.|Partial, authentication, transport and provider UI matrix pending.|
|16|High, misleading verification claims|Displayed status exceeded evidence. Narrow labels to actual validation stage.|No fresh remote restore claimed.|Partial, separate live destination required.|
|17|High, dashboard latency|Party-first join and sort before limiting. Drive the recent list from indexed postings. Reject blank Custom before dispatch.|59,187 ms → 2.66 ms comparable SQL probe in §67. Plan tests passed.|232 ms to a currency element, potentially prior value. Blank Custom rejected. Partial, fresh result timing unproven.|
|18|High, analysis latency|Blank custom range triggered unbounded work. Reports calculated unrelated sections. Request selected section and stream product grouping.|Blank Custom previously 148.881 s. Tab appearance for P&L 316 ms, Business Overview to balanced result 370 ms.|Missing-cost warning retained for 285,802 lines. Partial, uncached annual periods and per-report parity pending.|
|19|High, Payments search and method|Reference branch scanned 2,973,936 nonempty values. Use existing trigram candidates and exact LIKE verification. Retain fallback for short and wildcard terms.|Windows reference probe 6,540 → 2 ms. Independent nine-term ID comparisons passed. No new index.|See timings below. Broad fallback remains a risk.|
|20|High, filtered register export|All-matches bypassed selective search. Use complete candidate set when within small-result bound, preserve full fallback above it.|§66 Sales PDF 33.846 s, Payments PDF about 150 s. PDF and spreadsheet tests passed.|Partial, broad export memory and completeness across pages need more work.|
|21|Medium, misleading Full JSON|Existing contract contains masters and counts. Rename in Settings and Downloads and preserve contract.|Summary saved in 3,334 ms under backup. Compared customers, transactions, invoices, expenses and new balance. No matching credential field names.|Verified summary scope on Windows. This file contains business information and cannot restore a workspace.|
|22|Medium, print shortcut ignored|Analysis had no receiver. Route Ctrl+P to active report and guard repeated dispatch.|No OS preview result.|Windows P&L preview and cancellation observed once. Partial, printed layout and date-range parity remain open.|

### Evidence and limits

- Hosted integrity checks passed on [f93297f](https://github.com/Manthan-13521/HisabX/actions/runs/51109690154) and [20b46fe](https://github.com/Manthan-13521/HisabX/actions/runs/51111216848). [3036062](https://github.com/Manthan-13521/HisabX/actions/runs/51112978274) passed with the invoice dispatch correction. No native signing performed.
- Local results across revisions, with overlapping subsets counted separately. 50 frontend tests, 49 library tests, 7 retention, 11 mock cloud, 6 export, 5 isolation and recovery, 7 smart cleanup and 21 production integrity cases passed. After recovery changes 7 retention, 11 mock cloud, 8 isolation and security, 5 sanitized unit and 6 relevant simplified ledger cases passed. One unrelated rapid-reopen test excluded. Targeted search and worker routing tests passed. macOS emitted a rust-objcopy debug-stripping warning about libLLVM. Windows cross-build completed separately.
- Working references include [SQLite online backup](https://www.sqlite.org/backup.html), [Rustybuzz layout](https://docs.rs/rustybuzz/latest/rustybuzz/), [font subsetting](https://docs.rs/subsetter/latest/subsetter/) and [Noto fonts and licensing](https://github.com/notofonts/noto-fonts).
- QA23 used an isolated copy of §66 AcceptB, created in 105,674 ms with its attachment directory. Inventory and comparison subsequently established three blobs. Both had 2,973,991 transactions totalling 114,824,098,033 paise, an unsigned amount sum rather than a balance. Source size 5,368,152,064 bytes. No workload regeneration, source edits, cloud rotation or copy deletion. Windows free bytes before work on the isolated copy were about 16.7 billion after copying, then 11.49 billion during local verification. Sampled process working set about 976 MB. This is neither a peak memory measurement nor an isolated estimate of overhead.
- First NSIS install in private QA path succeeded, SHA-256 `4cb50429daa210c99f8711d18384bbec27a2711ed168e7a47c97d660cf8acbe0` (3039837). Windows installed executable matched NSIS payload. Empty profile first start 7,854 ms including WebView readiness 7,493 ms. Initial user QA profile remained locked at last authentication check. No reset or bypass. Separate empty synthetic fixture used below.
- During manual backup a ₹1 opening, ₹2.01 sale and ₹0.51 payment left ₹2.50 due. Creation took 480 ms, sale 386 ms and receipt 336 ms through dialog close. Independently checked daily register deltas, paired journals, reopened balance and statement generation (180 / 116 ms). JSON showed 1,262 customers and 2,973,994 postings. Trial Balance displayed ₹76,37,89,007.40. A separate observer spanning navigation between tabs was discarded. The 370 ms timing starts at Business Overview selection.

### Installed Windows follow-up and timing ledger

NSIS 1.0.0 x64 was installed in isolation for 3039837. For later builds the exact bundled EXE was extracted from NSIS and its SHA-256 checked again inside the guest before running it in a separate directory. This avoids an installer uninstalling a running QA build. The later runs establish WebView2 behavior of the payload, not clean installation or upgrade acceptance. Original installed EXE still hashed to `AD14981A00A725CE7E04AC081FBA139A2782E806E9B39915F5FBACD26771D55E`. The user’s original 3M workspace and both Drive points were excluded from destructive testing.

|Operation and revision|Observed time|Evidence and qualification|
|---|---:|---|
|3036062 large copy launch / unlock|2,509 / 457 ms|Restarted isolated working profile.|
|3036062 Payments QA2CD first / repeat|912 / 340 ms|Nine displayed payments, ₹26.15 received. First use missed 500 ms. Prior installed 3039837 took 9,632 ms.|
|UPI first / repeat|63 / 21 ms|Waited for ₹1.01 and one row, removal of prior total. Supersedes old timing based on row disappearance alone.|
|No match first / repeat|389 / 330 ms|Empty result after combined filter. Before 8,055 ms.|
|UPI PDF / Excel|340 / 223 ms|Parsed one QA2CD UPI receipt, ₹1.01.|
|Linked sale INV-0003 issue / history reprint|≤712 / ≤712 ms|Each observation includes a deliberate 650 ms toast capture. Non-GST 3 × ₹0.67 = ₹2.01. Original, stored document and repeat identical at 35,363 bytes. No change to ledger, journal or daily totals. Final build repeated the same bytes after restart. Dispatch test isolates maintenance, no simultaneous backup re-issue proof.|
|Ctrl+P on P&L|One beforeprint and one afterprint|Windows UI Automation found Print and invoked Cancel. No job sent.|
|3036062 Sales search for Indigo|181 ms|Direction then forced the general path. Observer failed to find PDF within 15 s and Excel remained disabled. PDF later found with two sent sales. A different QA2CD query also exceeded the 15 s observer window.|
|4849701 large launch / unlock|6,916 / 507 ms|Launch over 3 seconds. Observed during another profile’s daily backup. No causal attribution.|
|4849701 recovery fixture launch / unlock|1,838 / 400 ms|Empty test fixture only.|
|4849701 Indigo search / Product Sent|380 / 58 ms|7ec80ce retains the complete indexed ID set for at most 200 matches. The original direction predicate filters hydration and exact directional totals come from the same result. Both directions, sort orders, nine search terms and ID/amount comparisons passed locally.|
|4849701 Sales PDF / Excel|226 / 164 ms|Two sales, ₹236 plus ₹6,000, no received entry. Parsed PDF matched prior text from transaction count onward. Excel shared strings and cells included 1.25 Pcs, Hindi description and ₹6,236 total.|
|4849701 low storage restore|Rejected before staging|Need 10,255.9 MiB, available 5,471.0 MiB. Error remained visible, both confirmation fields cleared, resubmit disabled, Cancel worked. Target still had zero transactions. Three auth/UI tests and five recovery tests passed.|

The disposable large profile's daily setting was turned off for the final restart to avoid triggering a second large backup on a low disk. Re-enabled via Settings and checked the saved flag afterwards. No change to source scheduling rules. UI automation captured elapsed times to visible data, dialog close or file appearance as specified, not guaranteed cold OS disk cache. Several scheduled launch wrappers reported nonzero status with Node experimental SQLite warnings. Process path, attached WebView and observed actions independently confirmed launch. Superseded selector and observer timeouts are not application measurements.

### Recovery evidence and blocker

- Manual backup clicked 16:27:23.991 UTC on 22 December, staged database reached 5,368,152,064 bytes by 16:30:41. Manifest modified 17:11:34.178, published directory seen by 17:11:38. About **44 min 10 s** to manifest, over 20 min. The observer missed the toast after 40 min. File timing is not exact UI completion. Process I/O sampled at publication was about 55.18 GB read and 5.37 GB written. No exact restart count or split for that process. No cloud encryption or upload in this local test.
- Source and sealed backup compared using independent read-only SQLite. Equal counts and zero differing rows across 35 business tables including historical summaries and invoice lines. 1,261 parties, net due 57,593,248,951 paise. Debits = credits = 115,190,516,791 paise, **zero drift**. All three object hashes matched the source. No QA23 Concurrent party in the earlier snapshot. Generation 9. Database SHA-256 `987e573c460a3b01fef7866c3eee40fcad85c711dd573e9a227f5f4cba3a5c0b` matched the manifest. Independent full SQLite check returned ok in 567.207 s, foreign keys clean in 40.734 s, SHA-256 in 24.403 s. These independent timings used Node SQLite with memory mapping requested, different cache and concurrent workload. They do not prove a safe production speedup. [SQLite documents mapping and I/O fault tradeoffs](https://www.sqlite.org/mmap.html).
- A new empty test-only fixture was initialized with a synthetic bootstrap verifier from the disposable copy, retaining mandatory PIN replacement. Change and sign-in completed in the installed UI. This is not evidence of factory PIN onboarding. Early automation attempts stopped before confirmation under heavy disk and memory pressure. No duplicate submission.
- Confirmed local restore on 3036062 at 17:22:43.220 UTC. App elapsed markers showed staging 0–102 s, incoming checksum 102–172 s, SQLite integrity 172–5,051 s (**81 min 19 s**), foreign keys 5,051–5,352 s (**5 min 1 s**), schema and sealing at 5,352 s. Guest wall clock diverged from app elapsed time. Observer expired before final error and no end-to-end success was observed. The app returned to confirmation, active database remained 905,216 bytes and empty, no pre-restore copy or installation observed. The 30 min target failed.
- Another running profile, AcceptB, staged a 5,368,152,064-byte daily backup at 18:40 UTC. It finished writing that file by 19:20 UTC. The restore began with about 11.45 GB free. Two additional 5.37 GB files would leave about 0.71 GB at the publication check, which requires another full database plus reserve. This is consistent with the failed installation. Exact original error was not retained. The later low-disk preflight independently reproduced insufficient capacity. No active staging was deleted. 4849701 shares the bounded backup cache policy during private restore verification instead of always using 256 MiB and retains errors in the dialog. The large restore speed change remains unmeasured.
- Evidence retained under Windows QA23/log including reliability-during, reliability-local, reliability-restore, reliability-phases, reliability-payfinal, reliability-sales, compare and integrity JSONL. Only successful observer runs are used above. The observer callback error in the first page listener did not establish an application exception. No upload, provider rotation, signing or public release attempted.

### Decision

**One of 22 fully closed against the stated scope (21), 21 partial.** Partial includes corrected paths with untested cases. Do not infer full acceptance from passing focused tests. Remaining critical gates include a dedicated disk with space for concurrent staging, successful full-size restored-profile reconciliation, sanitized replacement under load, live provider failure/rotation on a separate authorized destination and the outstanding matrix above. Broad exports still fall back to full queries. Keep the production freeze and draft PR. **Commercial NO-GO** pending those checks, native AMD64, physical interruption, deferred security work, signing and controlled pilot approval.

Final unsigned installer for 4849701, Hisab_1.0.0_x64-setup.exe, SHA-256 `162e0fdaf5953eba5304e2cf86611e59b73a61cded120d8e3e7b17f028d8b4b9`. Bundled executable SHA-256 `02f83ad74e9581a3699a345593010ead1e0e872177851b87af765c06cbff5149`.

[Hosted integrity CI for 4849701](https://github.com/Manthan-13521/HisabX/actions/runs/51218783896) passed in 8 min 11 s. The following commit updates only this report.

## 70. Full-size local recovery follow-up — 2026-12-23 UTC

**Local recovery PASS on Windows 11 ARM, x64 emulation. Commercial release remains blocked.** Code 4849701, installer and extracted executable hashes matched §69. Authenticode reported NotSigned. Used the bundled executable in an isolated directory, without running setup again. Hosted integrity checks passed on [44df6dc](https://github.com/Manthan-13521/HisabX/actions/runs/51220223821).

- Read-only SQLite backup of the retained 3M fixture into a disposable profile took 108.849 s. Source and copy both had 2,973,972 transactions totaling 114,821,250,193 paise. Daily snapshot folder timestamps spanned approximately 20m 10s (04:41:02–05:01:12 UTC), 5,368,152,064 database bytes and two attachments. This does not establish a manual backup under 20 minutes.
- Fresh empty test profile with QA credential setup and mandatory PIN rotation. Through the Windows UI, Restore Path and Confirm Restore at 05:02:15.579 returned to login in 1,527.716 s. Unlock and opening Synthetic customer 139 brought the total to **1,530.217 s (25m 30s)**, within 30 minutes. Five-minute sampling saw SQLite verification and recovery snapshot sealing. Exact individual internal stage durations were unavailable.
- Independent checks after restore took 1,574.120 s, excluded from UI time. All 35 business tables matched the retained source by count and row values. Both attachment SHA-256 hashes matched. Restored transaction count and amount matched above. 1,255 customers, aggregate current due 57,591,708,491 paise. Debits and credits each 115,186,630,859 paise, ₹0 drift. Foreign-key check returned no rows and full SQLite integrity returned ok.
- Saved comparison and UI logs outside Git. Removed disposable QA24 profiles and snapshots after shutdown. Original database retained, 27.57 GB free in Windows. Live cloud disabled throughout. No cloud backups changed.

Closes this local recovery case only. Section 69 outstanding cases, separate provider tests, native AMD64, physical interruption, security validation, signing and pilot acceptance still gate release. No merge or publication.

## 71. Acceptance follow-up from 56aef35 — 23 December 2026

**Commercial hold.** Uses the §69 numbering for the §67–68 findings. Verified means the named issue has direct acceptance evidence. Fixed means the correction exists but some relevant acceptance cases remain. Pending means an actionable risk or missed target remains. Blocked means a required external resource is unavailable. Historical evidence remains scoped to the builds and conditions recorded above.

| # | Finding | Status | Evidence and remaining scope |
|---|---|---|---|
|1|Manifest exceeds restore reader|Fixed|§69 read-back boundaries through 100k and §70 restored two attachments. Physical high-count inventory and interruption coverage remain.|
|2|Snapshot copy restarts|Fixed|Pinned reader and concurrent write evidence in §69. Exact step restart counts and writer wait distribution still missing.|
|3|Invalid references in replacement|Fixed|Pre-publication FK check and relabel rejection. Installed invalid-reference injection outstanding.|
|4|Slow sanitized replacement|Pending|Neither §70 daily backup nor manual backup proves cleanup replacement under load.|
|5|Referenced attachment deletion|Fixed|Conservative reference enumeration and rollback checks in §69. Concurrent attachment writes across all reference types still open.|
|6|Generation fallback and stale staging|Pending|Generation failures propagate. Owner-safe reclamation after interruption remains open.|
|7|Opening Balance filter|Verified|§69 exported both opening directions. Campaign Electricals opening ₹125.40 appeared alone, UPI and an absent search returned zero, clearing filters restored the row.|
|8|Old sales missing from invoice picker|Fixed|41 pages and 2,050 IDs matched. Rank 2,001 loaded 17 June 2023, ₹450.72. Prior issued sale absent from picker. Concurrent reversal and direct missing-link cases remain.|
|9|Linked invoice differs from preview|Fixed|Locked source inputs and revision validation. Rank 2,001 preview added ₹40.56 twice to ₹450.72 for ₹531.84. No issuance claimed for that preview. Discount, tax and stale-revision edge cases remain.|
|10|Historical reprint identity|Fixed|Issued PDF matched stored bytes after restart. Legacy document coverage incomplete.|
|11|Issued invoice reported as failed download|Verified|Forced Windows write failure, accurate warning, one invoice, successful history retry after normal app restart. No power-loss claim.|
|12|Indic text loss|Fixed|§69 extraction and multilingual outputs. Physical layout and font combinations remain unverified.|
|13|Maintenance reports false success|Fixed|Controlled retry test in §69. Installed maintenance failure and recovery still pending.|
|14|Repeated work during retry|Pending|Same-generation pruning resumes. No proof that a second live audit can safely be skipped after intervening writes.|
|15|Cloud listing failure appears empty|Blocked|Controlled failure tests only. Separate isolated provider account required for live rotation and rejection.|
|16|Overstated backup verification|Fixed|§69 labels narrowed. Local list failure correction in 9319a73. Live remote claims and unreadable individual manifests need separate evidence.|
|17|Dashboard latency|Verified|Today to All Time displayed the distinct expected sales amount in 78 ms. Four totals matched including archived activity.|
|18|Business Analysis latency|Fixed|Prior calendar and financial years displayed matching gross, returns and net. Remaining tabs lack complete independent parity.|
|19|Payments search and method|Pending|Pagination corrected. First-use 934 ms still above 500 ms. Warm 336 ms on intermediate build. No attribution to a single SQL statement.|
|20|Filtered register exports|Fixed|400 Sales and 800 Payments workbook rows reconciled. More than 4,096 candidates retain exact fallback. Broad-query latency and peak memory remain open.|
|21|Misleading Full JSON|Verified|§69 summary contract and exclusion of credentials. Unchanged.|
|22|Print shortcut|Fixed|§69 Windows preview and cancellation. Physical output and printed date-range parity pending.|

### What was actually tested

The exact §70 restored QA24 profile was removed during earlier cleanup. Windows had only the retained source under the test directory. **No second restore.** QA25 used a consistent SQLite copy of that source and its attachments. §70 previously matched the two datasets across 35 tables and both files. This run does not establish behavior unique to a restored profile. The copy took 107.153 s including two count and amount probes. Live cloud off, secrets in memory and automatic daily backup disabled only in this disposable copy. No existing recovery point used for fault injection.

Windows 11 ARM under UTM, installed NSIS x64 builds in separate QA directories, WebView controls via Playwright. The original user installation retained its executable hash. Timings are individual observations, not percentiles. The original installed user app was not upgraded.

- **80e176f**, src-tauri/src/services/ledger.rs. A 200-row public page was treated as the maximum complete candidate set. Direction and exports fell back to general SQL. Cursor requests also lost the indexed lookup. Probe the public page, obtain complete IDs only through the existing 4,096 bound, retain the original cursor and filters for hydration and fall back on overflow. No public page-size increase, accounting change, extra persistent cache or timeout change.
- Synthetic customer 500 had 2,800 sent and 400 received sales. Search 324 → 311 ms, Received filter 10,167 → 257 ms and Excel 23,303 → 375 ms on the first correction. Both workbooks matched 400 dates, customers and amounts in order. PDF 491 ms, 41 pages, 400 Sales Return labels, ₹40,072.21 received and ₹0 sent. Payments XLSX 435 ms, 800 rows matched, ₹2,40,232.78. File appearance timing includes polling. The cursor change was installed afterwards.
- On 80e176f, Payments Next 18,926 → 360 ms. All 16 pages and two backward steps matched every expected reference and total. Subsequent page times 111–160 ms. Sales forward/back 56–214 ms, 400 dates and amounts matched across eight pages. First Payments search measured 934 ms including row inspection. Earlier immediate search after navigation took 2,328 ms. Timing boundaries differ. No cold-search pass.
- Before the register change, P&L previous calendar year 143 ms, ₹16,00,78,137.66 less ₹50,82,632.20. Previous FY 23 ms, ₹16,00,78,120.72 less ₹50,82,632.38. Net values matched active and archived daily summaries. Dashboard all-time sales, goods received, receipts and payments in paise were 76,377,336,822 / 13,773,384,148 / 15,024,074,366 / 7,507,250,368. An initial comparison omitted historical rows and then returns. Those observer failures were corrected using the report definition. This checks display against summaries, not an independent rebuild of every posting.
- Blocked only the disposable download directory with a file. INV-0001 issued at 2 × ₹58.81. Windows error 183 appeared with the history retry instruction. Customer due remained 98,220,138 paise. After app restart on the first correction, history returned byte-identical PDF data and one invoice. After issuance the copied workspace still matched §70 on transaction count, amount, customer count, total due and both journal sums. No new full integrity scan or claim of unchanged invoice tables.
- Regression proof. The Rust boundary test failed at 201 before the first correction and at the cursor assertion before the second. Synthetic cursor timestamp was corrected to match the fixture. Release-mode library tests bounded_register_tests and indexed_search_preserves passed including 200/201/4096/4097 and both navigation directions. The filtered register download integration test passed on the first correction. No financial formula, transaction, retention, schema or restore change. Cargo emitted a rust-objcopy missing libLLVM warning. Tests and NSIS builds completed. Windows signing remains outstanding.
- **9319a73**, SettingsPage.tsx and frontend.test.tsx. A rejected local listing previously defaulted to an empty array. With the disposable empty backup directory temporarily replaced by a file, the installed app wrongly displayed “No backups created yet.” The frontend regression failed before correction. Three targeted Vitest cases passed afterwards. The final installed app showed both retry controls with neither empty claim. Restoring directory access and clicking each retry independently showed the genuine empty lists. This covers list rejection only. The backend can still omit unreadable individual manifests. No credential, provider or backup-file format changes.
- Build command `pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`. Final unsigned installer SHA-256 `d46ee5788ab057a06b5f66100adaedd2c8f5ce5b51c5aebe927d785755048464`. Installed executable matched extracted payload `99ce714c2b3b59796047f79f50d08f9c8448cf8c845cd9fff23edcf385242ab6`. Final automated launch to attached login 4,639 ms and unlock 377 ms. Launch includes observer attachment and exceeded 3 s by this measure.

**4 Verified, 13 Fixed with incomplete acceptance, 4 Pending, 1 Blocked.** No acceptance claim for the missing restored profile, full user-control matrix, live provider actions, native AMD64, physical interruption, security audit, signing or controlled pilot. No release authorized.

## 72. Revised backup policy and ordered completion plan

User approved deferring sanitized replacement until the next daily backup. Approval received after explaining that existing recovery copies retain deleted records until replacement. This changes the immediate backup-erasure promise. Implementation and acceptance are pending.

1. Establish persistent scheduling at 10:00 Windows local time. If closed then, catch up at next launch after the due time. One successful automatic daily snapshot per workspace per local day. Manual backup remains explicit. Failed attempts must remain visible and retry safely without retiring the last verified recovery point. Test restarts, clock changes, overlapping triggers and missed days.
2. Historical deletion commits financial changes and queues its generation for the next scheduled replacement. Coalesce multiple deletions. Keep pending status until a verified local replacement and required remote cleanup succeed. Never label deferred erasure complete. Restore checks must retain cleanup-generation protection.
3. Verify and fix generation-conditional maintenance writes, cloud disconnect/pending state and retry audit invalidation. A generation alone cannot certify unchanged financial data. Reuse audits only with an exact validated data revision and safe concurrency.
4. Verify startup cleanup ordering under exclusive dataset ownership, preserve active restoration work, and report cleanup failures. Include remaining database bytes, attachments and reserve in copy-loop storage checks.
5. Validate Payments and Sales query plans against bundled SQLite and actual 3M statistics. Preserve wildcard, Unicode, ordering, cursor and financial total semantics.
6. Expose invalid individual backup manifests and provider errors, limit expensive listing checks to displayed candidates without weakening retention validation, and surface post-commit attachment housekeeping failures.
7. Finish the remaining invoice, attachment, report and interruption cases from §71 on isolated Windows fixtures. Reuse completed tests. Build the candidate, reconcile financial outcomes, update this report, push and verify CI. Commercial publication remains on hold.

The two resubmitted Antigravity attachments are byte-identical to the previous pair. Their timings and conclusions are external investigation evidence until reproduced here. QA26 is a disposable consistent copy prepared for this work. The original 3M workspace and QA25 remain retained.

Implementation checkpoint. Confirmed the mid-copy check omitted unwritten database pages. backup.rs now reserves remaining pages times page size plus attachment bytes and margin with saturating arithmetic. Targeted release-mode snapshot_headroom_tests passed. state.rs now retires finished restore markers under exclusive dataset access before orphaned backup staging cleanup and records cloud temporary-directory removal errors. Full startup interruption and installed Windows verification are still pending. These uncommitted corrections are not a release candidate. Daily scheduling, generation guards, remote state and search-plan corrections remain in progress.

Further implementation checkpoint. Settings now exposes a persisted daily backup time, default 10:00, validated by the backend and read using the computer's local timezone. The scheduler checks every minute while retaining hourly payroll housekeeping. TypeScript checking passed and release Cargo check passed before the final hourly housekeeping adjustment. This is unfinished work, not accepted behavior. Deletion-triggered replacement deferral, durable daily attempt/publication handling, scheduler clock/restart tests, prior test timezone assumptions and installed Windows verification still require completion. No release or commit of these changes.

## 73. Daily schedule and reliability candidate, 24 December 2026 IST

**Release held.** Working tree based on 9a98cf7, including the uncommitted §72 changes. Darwin arm64 development host. Tests use synthetic databases, fail-closed isolation and memory credentials. No production data or cloud account was used.

The local default is 10:00 computer time. An enabled app checks each minute and catches up after the deadline on launch. A powered-off machine cannot run the app. Manual backups and pre-restore safety copies remain explicit exceptions. Pending deletion cleanup replaces managed backups at the next eligible daily slot even if routine backups are off. External copies are outside that replacement. Until verified replacement, older copies may contain deleted records. Cloud retry can use temporary disk space even when upload fails.

|Issue|Change and evidence scope|
|---|---|
|6|Exclusive startup retires interrupted preparation and pre-restore staging before database open. Preserve live restore markers and unrelated folders. A stricter cloud name check missed the legacy crashed-stage fixture and was corrected.|
|14|The worker checks the generation on success and failure. Backup-only waiting no longer repeats the completed deletion audit. A newer deletion starts its own reconciliation. The shared-receipt acceptance case checks two generations and one scheduled replacement.|
|15|Refresh propagates listing errors, disconnected providers retain cleanup state, automatic upload staging is disposable, and cloud completion checks generation. Real offline/reconnect, changed accounts and provider deletion remain unverified.|
|16|The damaged-manifest test failed with zero entries before correction. Invalid candidates are shown without restore. Only the three displayed candidates require DB hashing by the list command. Retention still verifies candidates separately.|
|4|The §72 space check reserves remaining pages, attachments and margin. Host timing below is distinct from Windows acceptance.|
|5|After-commit housekeeping failures return a warning with the committed result. Maintenance drains queued batches and leaves failures retryable. Windows file-sharing failure injection remains open.|
|10|Reconstructed legacy reprints omit bank fields. The immutable PDF path is unchanged. Original missing bank details cannot be reconstructed. Legacy PDF review pending.|
|1|The old 32 MiB cap failed the expanded inventory test. The 128 MiB bound accepts the tested 100,000 long multilingual names. The count and size bounds still reject excess input. This is not an arbitrary 4096-byte path guarantee.|
|13|Simulated UI coverage checks the retry warning and pending state. Live Windows 3M failure dialog remains open.|
|18|All-time balances use transactionally maintained party totals, cash components and methods share a pass, and all-time products use row order with deterministic within-sale allocation and original name selection. Date-bounded paths retain range checks.|
|19|Payments uses the distinct indexed phrases for notes, items and references. Tests compare wildcard, Unicode, edit, rollback and export results against the ledger.|
|12, 20|Additional settlement-note wrapping margin and direction-sensitive Sales PDF footer. Rendered Indic pages and 41-page return export not accepted yet.|

Baseline release-mode library run had 50 passes, two loopback permission errors and the stale midnight scheduling assertion. Added red tests for damaged manifests and long names. Frontend build passed. The four Vitest suites passed 53 tests with `pnpm exec vitest run --maxWorkers=1`. The Playwright stage of `pnpm test:integrity` could not listen on 127.0.0.1:14180 (EPERM). The same sandbox restriction blocked two local HTTP library tests and two cloud isolation cases. No external network substituted. Windows 11 ARM was running under UTM, but utmctl list exited 134 and the configured exchange directory was outside writable roots. Native Windows 10/11 x64, installed WebView2, physical power loss, targeted mutation and all other outstanding gates remain open.

Windows candidate build used the cached SDK copied to a writable temporary XWIN_CACHE_DIR because the default clang-cl symlink could not be replaced. Offline pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis produced unsigned Hisab_1.0.0_x64-setup.exe (7,468,040 bytes, SHA-256 fef7874b240f8d638760f637fdbbf0c184f14ec712520d106f912dca4a42d101). The extracted PE32+ x86-64 executable SHA-256 is 6e7a41ceb61df6912898d02fdf2914b988dfca530f7d29f5a5ecee5c8ef33ec2. Verified exact equality with the raw executable after replacing only TAURI_BUNDLE_TYPE_VAR_UNK with TAURI_BUNDLE_TYPE_VAR_NSS. This is package evidence only. No installation or publication.

Final bounded Rust regression on the candidate passed 90 tests (54 library, 7 retention, 3 isolation/recovery, 5 simplified-ledger acceptance, 21 production integrity). The last run includes the legacy cloud staging correction, disconnect test, restart/publication-gap test and automatic cloud staging change. Build warnings for host rust-objcopy missing libLLVM affected debug stripping. The command was

```sh
export PATH="$(dirname "$(rustup which cargo)"):$PATH" HISAB_FAIL_CLOSED_ISOLATION=1 HISAB_SECRET_BACKEND=memory PROPTEST_CASES=64; cargo test --manifest-path src-tauri/Cargo.toml --release --locked --lib --test hisab_simplified_ledger_acceptance --test production_integrity --test hisab_backup_retention --test hisab_isolation_and_recovery -- --test-threads=1 --skip checked_range_retry --skip large_backup_streams --skip interrupted_and_corrupted_cloud --skip scheduled_cloud_sync_recovers --skip acceptance_automatic_maintenance_cloud --skip acceptance_single_instance
```

The six exclusions cover four tests blocked by loopback EPERM above, the mock R2 maintenance campaign needing a listener, and Windows single-instance focus. The mocked frontend retry notice is separate from installed failure injection. No release tag, remote push, signed build or CI acceptance.

Targeted mutation follow-up supersedes the outstanding mutation item above. Unmutated production_integrity passed in a disposable source copy (PROPTEST_CASES=8, memory credentials and single-thread execution). Cargo Mutants 27.1.0, release profile, src/services/accounting.rs:1250:13 removal of the received PAYMENT arm in get_cash_flow. One caught, zero survivors, equivalent, timed out, unviable or untested in this single sample. Other mutations remain unsampled. The initial all-target compilation found an omitted auto_backup_time in generate_samples. Added the optional field and verified cargo test --release --locked --example generate_samples --no-run. The example is outside the installer payload.

### 3M follow-up and schema 23 candidate

The first installer and bounded counts above describe intermediate builds. A new all-time product summary requires schema 23. A pre-migration recovery copy is created by the existing migration path. The first upgrade may require several minutes and multiple GB of free space. The summary tracks active single-line invoices and returns. Split invoices retain the Rust per-line allocation rules, and ambiguous name casing falls back to the original ordered report. Date-bounded product reports retain exact range reads. Cash Flow now uses payment_daily_rollups on aligned IST days and the streaming fallback elsewhere. The single-arm mutation result predates the rollup selection change. A partial covering index now supplies matching party payments. Text-only matches exclude already matched parties.

The generated host profile used release_gate_profile with HISAB_RELEASE_QA_TIER=3000000, HISAB_RELEASE_QA_COLD=1 and HISAB_RELEASE_QA_ONLY=payments-party,payments-wildcard,daily-review,entry. Deterministic anchor 2026-12-10, 1,250 parties, 2 million sent single-line sales at 50,000 paise and 1 million receipts at 25,000 paise. This is a synthetic scale fixture. It does not establish multi-line, high product cardinality, attached receipt or Windows response times. Some measurements overlapped builds or backup validation. Connection memory release does not clear application or OS caches.

- Before the second optimization, balances, cash flow and sales took 12, 2662 and 6861 ms first use. Totals matched. On this schema 22 run the sanitized local replacement took 1,075,910 ms for a 4,707,368,960-byte database, including integrity work, with one listed checksum-valid backup afterward. This measured the replacement service without a deletion or cloud transfer. It is not the final Windows scheduler timing.
- That run passed functional assertions. Payments party first use was 1388.439 ms, wildcard 3.834 ms and Entry 984.523 ms. Entry exceeded the 650 ms threshold despite 11 repeated samples at p50 253.735 and p95 268.059 ms. On another restored synthetic copy startup expired the fixed December 10 Entry activity. The assertion requiring nonempty activity failed there. Subsequent copy profiles exclude Entry and cannot close this gate.
- On a schema 23 copy before the covering index, upgrade/open took 257185 ms. First use was 15 ms for balances, 10 ms for Cash Flow and 3 ms for Sales Analysis. Payments party first use of 1051.334 ms still exceeded the release threshold, leading to the additional index. Only verified synthetic copies were used.

### Final local candidate checkpoint

Schema 23 with idx_payment_party_page, working tree based on 9a98cf7. The same bounded command above passed 91 tests (54 library, 7 backup retention, 3 isolation, 5 simplified ledger and 22 production integrity) with six exclusions as listed. The additional regression covers single versus split invoice allocation, quantity and spelling changes, returns, deletion, rollback, and rebuilding from v22. The migration crash/replay and rejected migration retry tests passed. The separate release-mode hisab_exports_and_pdf_parity integration target passed 6/6. Frontend 53/53. Git diff whitespace check passed.

Final synthetic Darwin arm64 service measurements via release_gate_profile --ignored --exact --nocapture. HISAB_RELEASE_QA_COLD=1. Fresh copy from the generated 3M v22 source, HISAB_RELEASE_QA_ONLY=payments-party,payments-wildcard,analysis-review. Upgrade/open including migration safety snapshot took 188.587 s. The all-time assertions verified 100,000,000,000 paise sales, 25,000,000,000 paise incoming payments and 4,000,000,000 milli-units. The two products contained 100,000 and 1,900,000 single-line sales. On a separate fresh clone of the migrated database, HISAB_RELEASE_QA_ONLY=entry and HISAB_RELEASE_QA_NEW_ENTRY_WEEK=1 generated 70,000 synthetic activity entries over the current IST week after startup. Open took 20 ms. The earlier stale Entry assertion and its replacement fixture are both disclosed here.

|Operation|First ms|Second ms or repeated p50 / p95 ms|
|---|---:|---:|
|Balances|10|3|
|Cash Flow|4|1|
|Sales Analysis|1|under 1|
|Payments party|13.239|0.400 / 1.070|
|Payments wildcard|2.279|0.103 / 0.119|
|Entry|412.892|200.989 / 217.580|

Both profiles passed. Repeated register samples n=11. Query plan on the migrated copy showed a customer_id seek via idx_payment_party_page and indexed note, item, reference and ID probes. These measurements exclude WebView rendering. They do not predict results for multi-line heavy ledgers, other hardware, or Windows. Timings for the earlier schema 22 backup do not certify schema 23 backup duration.

**Latest package supersedes intermediate hashes.** Unsigned current-user Windows x64 Hisab_1.0.0_x64-setup.exe, 7,445,754 bytes, SHA-256 18eb4af46c722b56e9a0c289c892b37a6cec60c97c681457657b28f0e1fe34c8. Extracted executable SHA-256 ecc740927fd06142930abc5eccab5f428dd840009ef4508cc571ab41894e3a2a. Exact match after the NSIS bundle marker adjustment. Release held. No installed-app validation of this hash, no live cleanup failure popup, no native Windows acceptance, no cloud round trip and no final visual confirmation of the Indic note, legacy bank omission or multi-page return footer. No production installation, publication or CI claim.

## 74. Windows 11 ARM UTM Playwright checkpoint, 25 December 2026

The extracted §73 x64 application ran in an isolated Windows profile. Fresh profile HX74-30810-6729 passed schema 23 initialization, PIN rotation, nine route checks, filters and tab selection, required-field cancellation, customer creation, editing, expense and decimal sale checks. Receipt attachment confirmation timed out. Duplicate review, native downloads, attendance and wage checks did not pass in this run. The original runner expected browser downloads and ISO dates in attendance labels. This evidence does not count toward 3M repetitions.

Windows runner HX76-328-26742 opened the original synthetic shortcut dataset read-only. It reported 2,973,972 transactions, a 5,368,152,064-byte database and 16.83 GB free before SQLite snapshot. Results recorded separately from fresh-profile checks. Release held.

## 75. Direct Windows 3M QA testing, 25 December 2026

The §74 scratch snapshot was interrupted at the user's request. A partial file may remain in the HX76 scratch directory. No snapshot was used for the following UI tests.

The user authorized synthetic writes directly in the original Hisab 3M QA shortcut profile. Windows 11 ARM UTM ran the installed x64 executable (SHA-256 ad14981a00a725ce7e04ac081fba139a2782e806e9b39915f5fbacd26771d55e), which predates §73. The first direct Playwright run (HisabTest-955-26052, QA663622) reached round four. The Payments method filter, Profit & Loss, Cash Flow and Customer Balances each exceeded eight seconds at least once. Some requests overlapped after timeouts. Customer creation and notes edits succeeded. The register visibly contained three synthetic ₹125.50 receipts. Reusing identical PNG bytes retained proof1.png and showed a duplicate warning. The runner waited for a renamed file and failed to dismiss the dirty dialog, blocking later actions. Manual intervention was involved. This run was stopped and does not qualify as five passes. No historical deletion or restore was attempted.

### Five-round retry on the installed app

Windows evidence in `C:\Temp\HisabRetry-2467-21828\results.json` contains 165 UI cases, 162 passed and 3 failed. All 33 workflows were attempted five times. The retry recognized duplicate receipt reuse, checked the opening balance before confirming separate synthetic payments and allowed slower queries to finish. The three failures were payment method selection/reset timeouts in rounds 2–4 (60 s wait limit). Rounds 1 and 5 took 57.919 and 57.751 s. Payment reference lookup took 18.576, 8.721, 9.342, 8.083 and 9.161 s. Profit & Loss took 43.128, 37.222, 17.895, 16.010 and 23.617 s. Customer Balances took 1.185, 0.533, 0.656, 0.727 and 0.574 s. These are UI workflow times with possible overlap and caching, not isolated SQL measurements.

Five passes each for unlock, Entry, Sales, direction filter, Payments, Analysis, eight analysis tabs, Customers, create customer, find/edit, receipt payment, decimal sale, PDF and Excel ledger exports, payment search, expense, payroll page, worker creation, attendance, wages, non-GST bill, GST invoice, Settings, Dashboard and sign out. Export checks cover file signatures and invoice amount assertions, not visual layout. Synthetic records remain. Full feature coverage, scheduled backup, restore, maintenance, cloud and §73 release validation cannot be inferred. The recovered JSON did not include final integrity status. A separate read-only query found 2,974,001 transactions.

The separate SQLite read-only transaction reported a journal imbalance of zero paise across all journal lines. Foreign-key and structural integrity checks were still pending at this checkpoint. Release remains on hold.

## 76. Hisab 1.0.1 Windows x64 packaging, 25 December 2026

The owner requested publication with the three payment timeouts unresolved. The prior installed Windows 11 ARM UTM ledger returned zero foreign-key violations and zero net journal imbalance on 2,974,001 transactions. SQLite integrity_check was still running at 10:33 IST. Section 75 covers an earlier executable. No five-round 3M upgrade, restore or native Windows x64 acceptance of 1.0.1 has been established.

TypeScript, Vite and 53 frontend tests passed. Tauri and cargo-xwin produced an unsigned NSIS installer. Debug symbol stripping and linker debug information emitted warnings. 7zz tested all eight archive entries and the extracted x64 GUI executable matched the release binary after the Tauri NSIS marker substitution.

- Hisab_1.0.1_x64-setup.exe SHA-256 `fe6570a400086e458d2830c5a4387cf13350369d91c52f9160810b66cfa48503`
- Installed payload SHA-256 `2b2537b80b542aa67f7a3befc8ad41d73d21f89d756da04aa3658a4514f19d59`

GitHub DNS lookup failed during preparation. Packaging does not establish remote publication or automatic delivery.

Release-mode macOS host tests passed 91/91 selected cases (54 library, 7 backup retention, 3 isolation/recovery, 5 simplified ledger, 22 production integrity). Six tests excluded for loopback or platform dependencies matched checked_range_retry, large_backup_streams, interrupted_and_corrupted_cloud, scheduled_cloud_sync_recovers, acceptance_automatic_maintenance_cloud and acceptance_single_instance. Isolation was fail-closed with in-memory secrets, 64 property cases and one test thread.

## 77. Hisab 1.0.2 streamlined installer, 25 December 2026

Installer-only change from 7eaa4b7 plus version metadata and documentation. The Windows x64 NSIS cross-build, TypeScript and Vite passed. Generated script checks passed for current-user setup, the Install button, skipped folder and finish pages, previous location, existing-install maintenance, shortcuts, artwork dimensions and launch conditions. All nine archive entries tested successfully. The extracted payload matched the compiled x64 binary after Tauri's NSIS marker change.

- Installer SHA-256 `37ab988e03ef94ef5e5846df25828a516a466ce015722170bdbd7348a9f01280`
- Payload SHA-256 `d66fa81563a4f3f7abfc8d56c8426fa745c879cc437cae899845944a2c684462`

Unsigned local build. Live Windows layout, fresh install, upgrade, repair, uninstall and automatic launch remain untested for this version. No new accounting tests or changes. Prior QA limitations remain. GitHub DNS unavailable from the build environment.

## 78. First-login change for 1.0.3

Baseline 7d0c834, section 77. Only the salted provisioning hash is supplied to new business accounts. Existing passwords are preserved. With fail-closed isolation and memory secrets, cargo test --release --locked --test hisab_isolation_and_security passed initial_pin_only_authorizes_replacement_and_revokes_all_initial_sessions and the explicit stdin-driven fresh_business_password_rotation_and_reopen case (--ignored --nocapture). The temporary synthetic database rejected the prior PIN, enforced replacement before access, kept the changed password across reopening, rejected reuse and required legacy PIN rotation. Vitest passed 53/53. Windows x64 build, generated installer checks, nine archive entries, binary comparison and provisioning hash presence passed. Installer SHA-256 is 3cbddf62b0dc693d655df56db29bb98e283be7f2f966012941f487ecb65e4f34. Unsigned and unpublished. Live Windows login and installer acceptance remain untested.

## 79. Windows 11 ARM UTM upgrade verification, 25 December 2026

Observed startup failure in the old installed app on schema 23. The v1.0.3 installer matched section 78 before execution. Selected Install, Do not uninstall and Next. Setup completed, created a desktop shortcut and launched Hisab automatically. The installed x64 executable matched SHA-256 055024ec7c489350af36b7ca430f4fa5880c29c9357174e65ff2e74011e1ed80. Saved the old QA launcher as Open Hisab 3M QA.cmd.pre103 and updated its executable reference with the same isolated synthetic profile, in-memory secrets and fail-closed isolation. Read-only SQL confirmed schema 23 and 2,974,001 transactions, matching the earlier count. Reopened through Hisab 3M QA, authenticated with the existing password and saw populated dashboard balances. No database copy, restore or downgrade. This verifies upgrade and startup under emulation only. Fresh Windows setup, native x64, full ledger integrity and five-round regression on 1.0.3 remain unverified.

## 80. Login lockout and countdown, 25 December 2026

Local changes after the ef800fe UI redesign. On macOS the release-mode hisab_isolation_and_security test auth_argon2_lockout_and_password_rotation passed on a temporary synthetic profile with memory secrets and fail-closed isolation. Checked attempts 1–10 with simulated expiry, unchanged deadlines during lock, structured IPC deadline, successful reset and session invalidation. Vitest passed 56/56 including simulated 1, 10 and 15 minute countdowns. TypeScript and Vite production build passed. No Windows installer, live Windows lockout or publication for this change.

## 81. Customer directory totals

After section 80, the Customers page reuses the unfiltered directory count and live dashboard balances. The existing Customers render test passed before editing. TypeScript and all 56 Vitest tests passed afterward, including three displayed totals and one initial directory request. Mocked frontend coverage only. No backend changes or live Windows verification for this addition.

## 82. Customer city and five-digit lookup codes

Before editing, 54 library tests and the customer directory reversal test passed. Two loopback tests failed with permission errors. After schema 24, 54 library, 7 backup retention, 3 isolation/recovery and 23 production integrity tests passed locally, including migration, same-name lookup, edits, reopen and ID retirement. Four network tests were excluded due to loopback restrictions. Rust reported a debug stripping warning. TypeScript, Vite and 57 Vitest tests passed. An in-memory SQLite check covered 100,000 unique codes, two overflow rows, retirement and duplicate rejection. Codes are permanent per ledger. After exhaustion, new customer creation fails and excess legacy customers retain UUIDs without codes.

Playwright server binding and Chromium launch were blocked. No installed Windows or 3M acceptance run for this change. Older builds cannot open upgraded databases.

## 83. Daily entry assistant instructions

Documentation only. The project guide links to skills/hisab-daily-entry/SKILL.md. Five targeted frontend checks passed before writing and 45 mocked frontend tests passed during drafting. Final static checks matched 13 UI strings and 10 workflow instructions. Manual walkthrough expectations for synthetic sheets follow.

- Automatic, matching #01234 and name, dated sale of 3 units at ₹100 plus ₹20 transport and a separate ₹50 UPI payment sent to the customer. Save ₹320 Product Sent and ₹50 Payment Given without approval, then reconcile both in Entry.
- Review with the same sheet on an empty ledger. Wait for approval before saving either transaction.
- Missing date, mismatched second row, ₹319 written total or possible duplicate. Hold the whole batch in either mode.
- Timeout on the first save. Check the register and stop before the second save. Switching modes alone never retries a transaction.

These are instruction walkthroughs. No live OCR, assistant preference persistence, Windows writes or end-to-end agent execution were tested.

## 84. Hisab 1.0.4 Windows x64 candidate, 25 December 2026

Base ef800fe plus sections 80–83 and the authenticated opt-in skill installation under Business Settings → Security. The skill is embedded in the executable. Installation writes static instructions to the current user's three assistant skill directories. It supplies no credentials or screen permissions. Remove skips changed files.

- Baseline Settings render passed. Final vitest run passed 58 tests including the Settings install/remove actions. TypeScript and Vite passed via npm run build.
- Release-mode cargo test --locked with temporary profiles, HISAB_FAIL_CLOSED_ISOLATION=1, memory secrets and PROPTEST_CASES=64 passed 56 library, 7 retention, 3 isolation/recovery, 23 production integrity and 2 targeted login tests. File tests repeated installation five times and checked changed-file preservation, removal and directory link refusal on macOS.
- Four local network cases were filtered out (checked_range_retry, large_backup_streams, interrupted_and_corrupted_cloud, scheduled_cloud_sync_recovers). Playwright was blocked by EPERM binding 127.0.0.1:14180. UTM contained an active older session. No changes to its business data. Live Windows 1.0.4 setup, AI tool discovery and handwritten entry were not verified.
- Tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis used the cached SDK. Debug symbol and linker warnings occurred. 7zz verified nine archive entries. The extracted Windows x64 GUI binary contains the exact bundled SKILL.md. Compared with the original x64 executable, only Tauri's three-byte NSIS bundle marker changed. No Playwright, test profiles or databases were present as installer files.
- Unsigned installer SHA-256 9d8ff333c817a010e45a4024eadde670891ff1a29c2342a62f413169eeecb5dd. Extracted application SHA-256 ea445ee2ad1e4d221776df2b5d5ab2fdd4a2a528d9541ba2b56b384ef421fe86. Back up before schema 24. This evidence does not establish native Windows acceptance.

## 85. Hisab 1.0.5 daily entry update, 26 December 2026

Based on 01c517a. No accounting or schema changes. All 58 Vitest tests passed. An isolated Rust harness ran the two installation tests and a third test using the original 1.0.4 release guide across all three targets. Five upgrade/reinstall cycles passed and a same-length edit was preserved. Fourteen static wording checks passed. These do not exercise AI decisions.

TypeScript, Vite and the Tauri x64 NSIS cross-build passed on macOS with the cached SDK, with debug stripping and cross-build warnings. 7zz checked nine entries. The extracted x64 application contains the new instructions and version and differs from the build by the three NSIS marker bytes. Unsigned installer SHA-256 b8f02e65fe5aaffb777450a925cee6ab915af5ad9874e51dd9295ee9658c4750. Extracted executable SHA-256 9f690b581bc0ac0badf73a2f28b3568793fe871379cd4fea748b572b4e88cc67. Full Rust regression, installed Windows acceptance and end-to-end AI use were not part of these checks.

## 86. Cash Flow, payment proof and linked invoices, 28 December 2026

Local changes based on Hisab 1.0.5 (`2530291`). All inputs were synthetic. No customer profile, VM ledger, existing invoice, backup or cloud account was used.

- Before the change, the FY 2026–27 fixture returned 22,000,000 paise for cash movement despite net cash of 20,000,000 paise. The first ₹100 UPI receipt after a ₹100 sale failed with a party, amount and date conflict. The linked invoice preview returned ₹5,900 for all three ₹5,000 tax bases.
- After the change, two cash receipts totalling ₹2,20,000 and two payments given totalling ₹20,000 net to ₹2,00,000 for the method and report. The following FY is excluded. Tests also cover inline purchases, paid expenses, wage and advance reversals, archived outflows and reconciliation. Archived expenses and payroll that have no stored method are grouped separately.
- Repeated amounts pass. Matching payment references or exact receipt uploads for the same customer warn. Confirming a separate payment commits once. Tests cover edits, customer isolation, receipt backup and restore, a discarded draft during upload, concurrent retries and rollback. The synthetic v6/v7 upgrade fixtures now remove newer projections before replaying migrations. Runtime migrations are unchanged.
- Linked previews and mocked PDF requests agree at ₹5,000 without tax, ₹5,250 for 2.5% each CGST/SGST and ₹5,600 for 12% IGST. Switching an untaxed link manually to 9% each shows ₹5,900 with a mismatch warning. Switching back clears it. Standalone defaults remain unchanged.

### Local validation on macOS ARM64

```sh
pnpm install --frozen-lockfile
pnpm build
pnpm test
pnpm test:integrity
export HISAB_FAIL_CLOSED_ISOLATION=1 HISAB_SECRET_BACKEND=memory PROPTEST_CASES=64
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --offline --lib --test production_integrity --test hisab_backup_retention --test hisab_isolation_and_recovery --test hisab_attachment_compression --test hisab_transactions_and_reconciliation --no-fail-fast -- --test-threads=1
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --offline --test hisab_unified_lifecycle_validation --test hisab_payroll_attendance_upgrade --test hisab_entry_and_edit_acceptance --test hisab_exports_and_pdf_parity -- duplicate_ concurrent_payments housekeeping_expires excess_wage_payment safe_transaction_editing all_pdf_and_xlsx analysis_expense --test-threads=1
```

- Production frontend build passed. Vitest passed 63/63. Rust passed 105/105 plus 10/10 selected regressions. No failing property seeds.
- Cargo Mutants on a disposable copy ran the release baseline for `cash_methods_net` and `same_amount_payments`. It caught both selected mutations, removal of the outgoing minus sign and inversion of the duplicate candidate check. Zero survived, timed out or were unviable. No equivalent or untested cases in this sample. Other mutations were outside scope.
- The Vitest portion of the integrity command passed. Playwright could not launch Chromium in this macOS sandbox (Mach bootstrap failure). WebKit also stopped before test execution. Browser workflows, Windows ARM VM and native x64 acceptance, installed builds and 3M performance remain unverified for this change. No release was made.

## 87. Windows 11 ARM UTM verification, 28 December 2026

Tested local revision 7b944af on Windows 11 ARM in UTM. Playwright controlled the actual WebView2 UI of the extracted x64 NSIS payload. SHA-256 745cef2ad254d52facf3a154e92b44f0864ff76402c2305c91c452f02b0686c1 matched in the guest. Synthetic Run105598894, PID 2304, used a separate temporary profile. The runner checked a fresh database and configured only its temporary login before rotating the password through the UI.

- PASS. FY 2026–27 cash received ₹2,20,000 less two separate ₹10,000 payments given. Overview, net cash and CASH method each showed ₹2,00,000.
- PASS. A ₹100 sale followed by two ₹100 UPI payments required no duplicate confirmation. An additional ₹100 payment with proof saved. Reusing its PNG for the same customer required confirmation and saved once. Four ₹100 payments persisted.
- PASS. Linked ₹5,000 sale opened at ₹5,000. Manual GST showed ₹5,900 and a mismatch warning. Non-GST returned to ₹5,000.
- PASS. Read-only database checks returned the expected closing balance of −19,530,000 paise, zero journal imbalance, integrity ok and no foreign-key errors. No browser errors recorded.
- Earlier runs stopped on navigation and an unsuccessful sample attachment. Selected Business Overview before the FY control and used a fresh 128×128 PNG in the completed run. All entries used 28 December. No installer upgrade, PDF generation, native AMD64, regular or 3M profile was tested in this run.

## 88. Hisab 1.0.6 invoice print acceptance, 28 December 2026

Based on 7b944af. The previous print CSS forced the invoice to 210 mm before margins. The notification container also lacked the print exclusion. The revised styles use the printable width and allow page flow past the viewport. No change to posted amounts, authentication, database schema or input handlers.

- Frontend production build and 63 Vitest cases passed. Built the unsigned x64 NSIS installer with cargo-xwin. The installer checksum and 7zz archive test passed. The extracted executable SHA-256 f997e538c620f073d07389c20c4b012ee1671ec6976d724ab4c0761ddc03aa07 matched in the guest.
- Windows 11 ARM UTM, isolated Run17109489, PID 9540. Playwright linked a synthetic Campaign Electricals ₹100 sale and verified the load notification was visible. Printed via WebView2 Page.printToPDF with 0.45 inch margins. A4 portrait, US Letter portrait and A4 landscape each produced one page with the bill header, four ₹100.00 amounts including the full grand total and no notification. The rightmost text ended 49.9 points inside A4 portrait. Also visually inspected the rendered portrait page. An earlier pre-release capture occurred before the sale painted. The final run waited for the actual linked amount and notification.
- Five single clicks on 7 separated by AC each showed 7 after 800 ms. Each multiplication by 8 returned 56. Sequential typing produced TEST NOTE in the customer draft. These tests use direct WebView input. No cause established for intermittent remote-input behavior.
- These checks did not operate the Microsoft Print to PDF dialog or a physical printer, run the separate browser spec, upgrade an existing install or exercise native x64 hardware. No production data was used.

## 89. Hisab 2.0.0 packaging, 28 December 2026

Version-only update to 0eac37c. All 63 frontend tests passed. TypeScript, Vite and cargo-xwin NSIS build succeeded with a debug stripping warning. The installer is unsigned. Both installer and extracted application carry Windows file and product version 2.0.0.0. The payload is AMD64. The archive test passed with nine entries and no QA datasets or Playwright tools. Installer SHA-256 3cb0b53483dbf8cd1dd7e02eaebdeb87105f7d9004f6882c820f42872e69fdc8. The Windows runtime evidence above covers the preceding candidate. No separate 2.0.0 upgrade or native hardware run.

## 90. Hisab 2.0.1 Entry subtotal, 30 December 2026

Based on 60e00b9. The two rendered Entry tests first reproduced ₹6 and ₹11 for one ₹56 item. After calculating the displayed Entry subtotal from quantity and rate, both showed ₹56 with separate discounts and unchanged totals ₹75.19 and ₹57.68. Fractional multi-item quantities and the unchanged customer ledger were checked. No storage or posting changes.

All 66 Vitest tests passed. TypeScript, Vite and the Windows x64 NSIS build passed. Verified the installer checksum, nine archive entries and 2.0.1.0 version resources on the installer and AMD64 payload. Unsigned. No live Windows run for this display change.

## 91. Customer Details transaction editing, 30 December 2026

Base 6e661c5. pnpm test passed 66 before and 68 after. Mocked cust_1 tests checked original IDs on sale/payment updates, workspace refresh, ₹400 payment replacing ₹300 with ₹3,760 due, fresh Add forms and disabled linked invoice HSB-0011. pnpm build passed. The isolated release Cargo production_integrity test filter edit passed 5/5 including concurrent edits, fiscal boundaries and rollback. pnpm test:integrity reached Playwright but macOS denied Chromium Mach port registration. No live Windows or full browser verification.

2.0.2 release verification, 30 December 2026. pnpm test 68/68. Tauri cargo-xwin NSIS x64 build passed, unsigned. Installer archive and SHA-256 verified, both PE versions 2.0.2.0. UTM Windows 11 ARM Run770622710 tested extracted AMD64 payload SHA-256 509913aa64add68ab35ce1682c24b49d7e4daffad558ce4ce272b49f1c15be97 in a fresh synthetic profile via Playwright WebView2. Customer Details sale ₹100 to ₹500 and cash receipt ₹200 to ₹300 displayed ₹200 receivable, two rows. Read-only SQLite confirmed both amounts, integrity OK and zero foreign-key failures. No browser errors recorded. Installer wizard and native x64 hardware untested.
