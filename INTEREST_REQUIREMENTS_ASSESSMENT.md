# AquaSync V1.4 — Interest Accounting Requirements Assessment (Design & Scope Only)

**Assessment Date:** 2026-12-03 IST  
**Schema Version:** `9` (`appVersion: "1.4.0"`)  
**Implementation Status:** **Not Implemented (Deliberate Scope Guard)** — No interest calculation rules, schema fields, posting engines, or AI interest proposals exist in V1.4. Zero interest assumptions were invented or coded.

---

## 1. Current Schema & Accounting Findings (V1.4 / Schema v9)

1. **Zero Interest Schema Entities or Columns**
   - `grep -rn -i "interest"` across `src-tauri/src` and `src/` confirms zero interest tables, columns, IPC handlers, or calculation helpers outside the explicit disclosures in `src-tauri/src/services/customer_export.rs` (`"Interest Entries: Not configured in AquaSync V1.4 schema (no interest adjustments)."`).
2. **`transactions` Table Constraints (`005_v1_2_business_logic.sql`)**
   - `transactions.category` only permits `('SALE', 'PAYMENT')`.
   - `transactions.doc_kind` `CHECK` constraint only permits:
     `'LEGACY'`, `'SALE'`, `'PURCHASE'`, `'SALES_RETURN'`, `'SALES_RETURN_DAMAGED'`, `'PURCHASE_RETURN'`, `'REPAIR_OUT'`, `'REPAIR_IN'`, `'WARRANTY_SWAP'`, `'FREE_SAMPLE'`, `'PAYMENT_RECEIVED'`, `'PAYMENT_MADE'`, `'CLEARING_SETTLEMENT'`, `'REVERSAL'`.
   - There is no `INTEREST_CHARGED`, `INTEREST_WAIVED`, `LATE_FEE`, or `CREDIT_TERM` / `DUE_DATE` column on `transactions`, `customers`, or `business_profile`.
3. **Chart of Accounts (`src-tauri/src/services/accounting.rs`)**
   - `SYSTEM_ACCOUNTS` (`31` built-in accounts) includes `1100 Customer Receivables`, `2000 Supplier Payables`, `4000 Sales Revenue`, `4100 Outward Freight Recovered`, `4200 Production Scrap Recovery`, and `5250 Bank & UPI Charges`, but no built-in `Interest Income` (`4xxx`) or `Interest Expense` (`5xxx`) system account.
4. **AI CLI / Owner Proposal Safety Boundary**
   - Because interest computation depends on owner-specific commercial agreements (grace days, annual/monthly rates, simple vs compound interest, taxability/GST applicability, and waiver rules), the AI agent CLI (`aquasync-agent.exe`) must **never** compute or propose unverified interest adjustments autonomously.

---

## 2. Owner Business Questions Required Before Future Implementation (V1.5 Candidate)

Before writing a single line of interest calculation or posting code, the business owner must specify and sign off on:

1. **Applicable Counterparties**
   - Customer overdue receivables only, supplier overdue payables too, or per-party overrides?
2. **Interest Rate & Time Basis**
   - Fixed default annual/monthly rate (e.g., `18% p.a.` or `1.5% / month`), or per-customer / per-invoice custom rates?
   - Day-count convention: `Actual/365`, `Actual/366`, `30/360`, or monthly slabs?
3. **Credit Period & Grace Days**
   - Default credit days (`0`, `15`, `30`, `45`, `60` days) from invoice date, or per-party `credit_days` + optional grace period (charge from Day `due_date + 1`, or retroactively from invoice date once overdue)?
4. **Compounding & Calculation Scope**
   - Simple interest on overdue principal only vs compound interest (monthly/quarterly rests)?
   - Should interest accrue on GST-inclusive invoice total or pre-tax principal? Should interest itself attract GST (Debit Note with HSN/SAC)?
   - FIFO bill-by-bill allocation for partial payments (`payments` matched against oldest unpaid invoices) vs running daily closing-balance product method?
5. **Posting, Waiver & Reversal Workflow**
   - Calculated display-only in statements until explicitly posted via Debit Note / Journal Entry (`owner-approved` only)?
   - How are partial waivers, write-offs, and backdated payment corrections handled without mutating closed historical postings (append-only offsetting reversal / credit note)?

---

## 3. Recommended Safe Architecture (When Approved)

1. **Migration (`v10+`)**: Add explicit `credit_days`, `interest_rate_bps`, `interest_method` metadata to `business_profile` / `customers`, invoice `due_date`, an immutable `interest_accrual_runs` / `interest_entries` audit log, and extend `doc_kind` (`'INTEREST_DEBIT_NOTE'`, `'INTEREST_CREDIT_WAIVER'`, etc.) plus system accounts (`Interest Income`, `Interest Expense`).
2. **Deterministic Integer/Fixed-Point Engine**: Compute interest strictly in Rust (`i64` / `i128` paise + explicit rounding rule) inside `engine.rs` / `accounting.rs`, never in frontend JS or LLM prompts.
3. **Statement & Export Integration**: Add dedicated interest debit/credit lines into `customer_export.rs` and `report_exports.rs` so customer statements, P&L, Trial Balance, and Balance Sheet tie out to the exact paisa.
