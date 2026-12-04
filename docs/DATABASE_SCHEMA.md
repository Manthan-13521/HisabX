# AquaSync Business Desktop V1 — SQLite Database Schema

All timestamps are ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SS.sssZ`), and business-date analytics use `Asia/Kolkata` (IST, UTC+05:30) day/month/year bounds computed identically to `lib/tenantTime.ts`.

## Tables & Precision

| Table | Key Columns & Precision | Purpose |
| --- | --- | --- |
| `schema_migrations` | `version` PK, `name`, `applied_at` | Forward-only versioned migrations |
| `auth_account` | `id` PK, `username` UNIQUE, `password_hash` (Argon2id PHC), `must_change_password`, `failed_attempts`, `locked_until` | Single business account auth |
| `auth_sessions` | `token_hash` (SHA-256) PK, `account_id` FK, `expires_at` | Active desktop sessions |
| `business_profile` | `id=1` CHECK, `name`, `slug`, `phone`, `address`, `gst_number`, `invoice_description`, `cgst_bps`, `sgst_bps`, `igst_bps`, `bank_*`, `theme`, `auto_backup_*`, `backup_dir` | Business identity, invoice defaults, backup & theme settings |
| `customers` | `id` PK, `name`, `name_lower`, `phone`, `business_name`, `business_name_lower`, `gst_number`, `address`, `total_purchase_paise`, `total_paid_paise`, `current_due_paise` | Customer/supplier accounts and denormalized balance cache |
| `attachments` | `id` PK, `sha256`, `original_filename`, `mime_type`, `size_bytes`, `relative_path`, `thumbnail_path`, `status` | Managed attachment metadata & checksums |
| `transactions` | `id` PK, `customer_id` FK, `tx_date`, `tx_date_epoch_ms`, `category` (`SALE`\|`PAYMENT`), `transaction_type` (`sent`\|`received`\|`paid`), `amount_paise`, `paid_amount_paise`, `transportation_cost_paise`, `payment_method`, `notes`, `receipt_attachment_id` FK, `idempotency_key` UNIQUE | Unified sales/purchases/payments ledger |
| `transaction_items` | `id` PK, `transaction_id` FK CASCADE, `line_order`, `name`, `qty_milli`, `price_paise` | Line items for `SALE` transactions |
| `inventory_items` | `id` PK, `name`, `name_lower`, `sku` UNIQUE, `category`, `unit`, `current_stock_milli` (>=0), `minimum_stock_milli` (>=0), `version`, `is_archived` | Stock catalog with optimistic concurrency |
| `inventory_transactions` | `id` PK, `txn_code` UNIQUE, `item_id` FK, `action` (`STOCK_IN`\|`STOCK_OUT`), `reason`, `quantity_milli`, `previous_stock_milli`, `new_stock_milli`, `notes` | Immutable stock movement ledger |
| `labour_staff` | `id` PK, `name`, `role`, `salary_paise`, `phone`, `is_active` | Workforce roster |
| `labour_attendance` | `id` PK, `labour_id` FK, `att_date` (`YYYY-MM-DD`), `status` (`present`\|`half_day`\|`absent`), UNIQUE(`labour_id`, `att_date`) | Daily attendance records |
| `labour_payments` | `id` PK, `labour_id` FK, `amount_paise`, `notes`, `paid_at` | Wage disbursements |
| `labour_advances` | `id` PK, `labour_id` FK, `month` (`YYYY-MM`), `amount_paise`, UNIQUE(`labour_id`, `month`) | Monthly advance overrides |
| `vehicles` | `id` PK, `owner_name`, `vehicle_number` UNIQUE | Fleet vehicles for invoices |
| `invoices` | `id` PK, `invoice_number`, `invoice_date`, `customer_id`, `payload_json`, `subtotal_paise`, `cgst_paise`, `sgst_paise`, `igst_paise`, `grand_total_paise` | Saved GST Tax Invoices |
| `audit_log` | `id` PK, `action`, `entity_type`, `entity_id`, `details_json`, `created_at` | Immutable financial & security audit trail |

## Critical Indexes for 3.325M+ Scale

- `idx_customers_name`: `(name_lower ASC, id ASC)` — instant prefix search & sorted pagination
- `idx_customers_phone`: `(phone)` — phone prefix search
- `idx_customers_due`: `(current_due_paise DESC)` — "Has Dues" & top pending queries
- `idx_tx_cust_date`: `(customer_id, tx_date_epoch_ms DESC, created_at DESC)` — customer ledger & last sale/payment lookup
- `idx_tx_date`: `(tx_date_epoch_ms DESC, id DESC)` — global sales/payments pagination
- `idx_tx_analytics`: `(category, transaction_type, tx_date_epoch_ms DESC)` — dashboard & advanced analytics aggregations
- `idx_tx_items_tx`: `(transaction_id, line_order)` & `idx_tx_items_name`: `(name)` — product analytics & item display
- `idx_inv_tx_item`: `(item_id, created_at DESC)` & `idx_inv_tx_action_date`: `(action, created_at DESC)` — stock ledger & today's consumption
- `idx_att_labour_date`: `(labour_id, att_date DESC)` & `idx_att_date`: `(att_date DESC)` — payroll & attendance queries
- `idx_lab_pay_labour_date`: `(labour_id, paid_at DESC)` — 3-month summary & lifetime paid
