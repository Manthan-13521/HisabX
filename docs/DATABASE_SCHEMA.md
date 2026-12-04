# Hisab Desktop — Database Schema (`001_hisab_initial.sql`)

All financial figures are stored as integer **paise** (`i64`, `₹1 = 100 paise`), quantities as **milli-units** (`i64`, `1 unit = 1000 milli`), and GST rates as **basis points** (`i64`, `1% = 100 bps`). Foreign keys are strictly enforced (`PRAGMA foreign_keys = ON`) in SQLite WAL mode.

---

## 1. System, Auth & Configuration Tables

| Table | Purpose | Key Constraints / Notes |
| :--- | :--- | :--- |
| `schema_migrations` | Tracks applied SQL migrations | `version INTEGER PRIMARY KEY` (`1`) |
| `app_metadata` | Isolation & version fingerprint | `app_id = 'hisab'`, `app_version = '1.0.0'`, `source_baseline` |
| `auth_account` | Local encrypted operator credentials | Argon2id `password_hash`, `failed_attempts`, `locked_until`, `must_change_password` |
| `auth_sessions` | Active session tokens | Stored as SHA-256 `token_hash`, FK `account_id -> auth_account(id) ON DELETE CASCADE` |
| `attachments` | Uploaded bills, receipts & logo metadata | SHA-256 dedupe, `status IN ('STAGING', 'COMMITTED', 'QUARANTINED')` |
| `business_profile` | Singleton store settings (`id = 1`) | Profile, bank details, GST type/mode, FY start month (`1..12`), currency (`₹`), `invoice_prefix`, `invoice_next_seq`, `gl_next_entry_seq`, payment methods JSON, auto-backup config |
| `keyboard_shortcuts` | Per-action user keybindings | `action_id PRIMARY KEY`, `keys`, `updated_at` |
| `audit_log` | Append-only action trail | `id AUTOINCREMENT`, `action`, `entity_type`, `entity_id`, `details_json` |

---

## 2. Parties, Product Catalog & Core Transactions

| Table | Purpose | Key Columns & Rules |
| :--- | :--- | :--- |
| `customers` | Unified counterparties (both receivable & payable) | `opening_balance_paise` (signed), cached `total_purchase_paise`, `total_paid_paise`, `current_due_paise` (positive = receivable, negative = payable, zero = settled). Always reconcilable against `transactions`. |
| `product_catalog` | Lightweight reusable product autocomplete | `name_lower UNIQUE`, `unit`, `default_sell_price_paise`, nullable `default_direct_cost_paise`, `hsn_code`, `default_gst_bps`. **No stock quantity, FIFO, or warehouse columns.** |
| `transactions` | Immutable financial event log | `category IN ('SALE','PAYMENT','OPENING','ADJUSTMENT')`, `doc_kind IN ('SALE','PRODUCT_RECEIVED','PAYMENT','OPENING_RECEIVABLE','OPENING_PAYABLE','ADJ_RECEIVABLE','ADJ_PAYABLE','REVERSAL')`, `amount_paise >= 0`, `paid_amount_paise >= 0`, `transportation_cost_paise`, `outward_freight_paise`, `discount_paise`, `cgst_paise`, `sgst_paise`, `igst_paise`, `subtotal_paise`, `payment_method`, `receipt_attachment_id`, `idempotency_key UNIQUE`, `is_reversed`, `reversal_of_tx_id`, `total_direct_cost_paise`, `gross_profit_paise`, `cost_status`. |
| `transaction_items` | Line items of a `SALE` or `PRODUCT_RECEIVED` transaction | FK `transaction_id -> transactions(id) ON DELETE CASCADE`, optional `product_id`, `name`, `unit`, `qty_milli > 0`, `price_paise >= 0`, `discount_paise`, `tax_bps`, `hsn_code`, nullable `direct_cost_paise`. |

---

## 3. Invoices, Expenses & Payroll

| Table | Purpose | Key Columns & Rules |
| :--- | :--- | :--- |
| `invoices` | Printable GST & Non-GST bills | `invoice_number UNIQUE`, `customer_id`, optional unique `linked_sale_tx_id` (`idx_invoices_sale_tx_unique`), `is_gst_invoice`, `subtotal_paise`, `discount_paise`, `cgst_bps`, `sgst_bps`, `igst_bps`, `cgst_paise`, `sgst_paise`, `igst_paise`, `transportation_cost_paise`, `total_amount_paise`, `paid_amount_paise`. Linking to a Sale **never duplicates ledger balances**. |
| `invoice_items` | Line items rendered inside invoices | FK `invoice_id -> invoices(id) ON DELETE CASCADE`, `name`, `unit`, `hsn_code`, `qty_milli`, `price_paise`, `discount_paise`, `amount_paise`. |
| `expense_categories` | System & custom user-defined categories | `name_lower UNIQUE`, `gl_account_id`, `is_system`, `is_active`. |
| `expenses` | Business operating expenses (Accrual & Paid) | `category`, `description`, `amount_paise > 0`, `payment_method`, `is_paid`, `paid_date`, `vendor_name`, `receipt_attachment_id`, `is_reversed`, `reversal_of_id`, `idempotency_key UNIQUE`. |
| `labour_staff` | Workers for Daily or Monthly payroll | `wage_type IN ('DAILY','MONTHLY')`, `salary_paise >= 0`, `is_active`. |
| `labour_attendance` | Daily attendance & overtime log | `UNIQUE(labour_id, att_date)`, `status IN ('present','absent','half_day')`, `daily_rate_snapshot_paise`, `overtime_paise`. |
| `labour_advance_entries` | Cash/bank advances paid to staff | `staff_id`, `entry_date`, `year_month`, `amount_paise > 0`, `payment_method`, `is_reversed`. |
| `labour_payments` | Salary/wage payout vouchers | `labour_id`, `month`, `base_earned_paise`, `overtime_paise`, `bonus_paise`, `deduction_paise`, `advance_deducted_paise`, `net_paid_paise`, `payment_method`, `payment_date`, `is_reversed`, `idempotency_key UNIQUE`. |

---

## 4. Internal Double-Entry General Ledger (Integrity Layer)

| Table | Purpose | Key Constraints |
| :--- | :--- | :--- |
| `accounts` | System Chart of Accounts | `account_type IN ('ASSET','LIABILITY','EQUITY','INCOME','EXPENSE')` — backing Sales, AR, AP, Cash/Bank, Taxes, Operating Expenses, Payroll Payable/Expense cleanly. |
| `journal_entries` | Balanced journal headers | `entry_no UNIQUE`, `source_type`, `source_id`, `is_reversed`, `reversal_of_entry_id`, `idempotency_key UNIQUE`. |
| `journal_lines` | Balanced debit/credit postings | `CHECK((debit_paise > 0 AND credit_paise = 0) OR (credit_paise > 0 AND debit_paise = 0))`. Every entry enforces `SUM(debit_paise) == SUM(credit_paise)`. |

---

## 5. Excluded Tables (Not Present in Hisab)

The following AquaSync ERP tables were deliberately omitted from `001_hisab_initial.sql`:
- `suppliers`, `supplier_transactions`, `purchase_orders`, `purchase_order_items`
- `stock_items`, `stock_movements`, `fifo_batches`, `fifo_allocations`, `stock_verifications`
- `warehouses`, `manufacturing_runs`, `bom_items`, `work_in_progress`
- `orders`, `order_items`, `dispatches`, `agent_sessions`, `ai_proposals`
