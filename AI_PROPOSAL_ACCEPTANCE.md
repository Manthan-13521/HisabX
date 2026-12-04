# AquaSync V1.4 — Live AI Proposal & Customer Export Acceptance Report (Phase 4)

**Test Script:** `scratch/p4_ai_acceptance.cjs` (`scratch/p4_ai_acceptance_result.json`, **`"passed": true`**)  
**Target Binary:** Installed ARM64 CFG Release Candidate on live Windows 11 ARM64 VM (`AquaSync Business Desktop` + `aquasync-agent.exe`).

---

## 1. AI CLI & Owner Proposal Approval Gate Verification

| Check | Scenario Tested | Observed Verdict |
|---|---|---|
| **Scope Least-Privilege (`read` vs `propose`)** | Logged in via `aquasync-agent.exe auth login --scope read`; verified read searches succeeded while `proposals create` was blocked. | **PASS** (`exitCode: 2`, `FORBIDDEN`) |
| **Multi-Batch ERP Flow (`WIRE-CU-01`, `FAN-ECO-1200`)** | Agent proposed supplier purchase with staged PNG receipt, production batch completion, and sales/payment drafts under `propose` scope; owner verified & approved in Approvals UI. | **PASS** (`Execution Receipt Verified (APPLIED)` + Audit History tab recorded) |
| **Uncertain Field Gate (`BLOCKED_VERIFICATION`)** | Batch containing uncertain `paidAmountPaise` blocked approval until owner opened `"Verify / Fix"`, updated amount, and clicked `"Verify & Unlock Row"`. | **PASS** |
| **Prompt Injection Defense** | Staged receipt `sourceDocument.extractedText` carrying adversarial instructions rendered strictly inside `"Untrusted Data Only"` container with no privilege/script execution. | **PASS** |
| **Batch Rejection** | Submitted proposal batch rejected via `"Reject Batch"` -> `"Confirm Rejection"`. | **PASS** (`Proposal rejected cleanly`, status `REJECTED`, zero DB mutation) |
| **Approve-Only + CLI Single-Use Apply + Replay Block** | Owner issued `"Approve Only"` token; CLI ran `proposals apply --id ... --approval-id ...` (`exitCode: 0`); immediate replay with same `approval-id` was blocked. | **PASS** (replay rejected with non-zero exit) |
| **Stale Balance Precondition Rejection** | Mutated customer balance concurrently after proposal creation, then attempted approval on stale batch. | **PASS** (rejected cleanly with stale balance error) |
| **Attachment SHA-256 Tamper Rejection** | Overwrote staged PNG receipt bytes between proposal staging and owner approval/apply. | **PASS** (rejected with tamper/checksum mismatch error) |
| **Session Revocation (`Revoke All Sessions`)** | Revoked all agent sessions in Settings UI, then retried CLI call with previously valid token. | **PASS** (token rejected with `exitCode: 2`) |
| **Financial & Shutdown Integrity** | Interactive close (`CloseMainWindow()`), Trial Balance, Balance Sheet, and CLI `status --json`. | **PASS** (`forced: 0`, `walBytes: 0`, `balanceMismatches: 0`, Trial Balance & Balance Sheet balanced) |

---

## 2. Live Customer Complete-History PDF & Excel Verification

- **Lifetime Download (`Rajesh Electricals`):** Downloaded `p4_rajesh_lifetime.xlsx` (`9,903` B) and `p4_rajesh_lifetime.pdf` (`7,528` B) from `#/customers/<id>`. Verified real Excel serial date cells (`yyyy-mm-dd`), numeric INR quantities/amounts, zero leakage of `Shakti` transactions, and explicit `"PENDING_NON_POSTED"` separation for open orders.
- **Date-Filtered Download (`2026-11-01` to `2026-12-31`):** Downloaded `p4_rajesh_nov.xlsx` (`9,455` B) and `p4_rajesh_nov.pdf` (`6,226` B); verified October net balance (`Rs. 2,000.00`) carried forward accurately as November `Opening Balance` -> `Rs. 3,500.00` closing receivable balance.
- **Visual Polish Re-check (`Phase 5`):** After initial `qlmanage` visual check identified tight `DocKind` badge + order header wrapping, wrapped `format_doc_badge_lines` and pending order header lines in `src-tauri/src/services/customer_export.rs` and confirmed crisp A4 alignment on `p5_polished_customer.pdf.png`.
