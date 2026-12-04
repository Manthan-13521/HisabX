# Database Data Dictionary (Schema v8)

All monetary columns ending in `_paise` store `INTEGER` paise (`₹1.00 = 100`).
All quantity columns ending in `_milli` store `INTEGER` milli-units (`1.000 = 1000`).
All tax rates ending in `_bps` store `INTEGER` basis points (`1% = 100 bps`).

## Core V1 & V1.2 Business Tables (`001`–`005`)
- `auth_account`: Single local owner account (`username = 'business'`). Stores Argon2id `password_hash`, `must_change_password`, lockout counters.
- `business_profile` (`id = 1`): Business name, GSTIN, default tax basis points, theme, backup schedule, plus V1.2 `inventory_valuation_method` (`'WEIGHTED_AVG' | 'FIFO'`), `allow_negative_stock`, `gst_registration_type` (defaults `'PENDING_CONFIRMATION'`), `gst_price_mode` (defaults `'PENDING_CONFIRMATION'`), `financial_year_start_month`, `invoice_prefix`, `invoice_next_seq`.
- `customers` (`id` UUID): Parties ledger supporting `'CUSTOMER' | 'SUPPLIER' | 'BOTH'` (`party_role`), isolated Customer AR (`total_purchase_paise`, `total_paid_paise`, `current_due_paise`) and Supplier AP (`supplier_total_purchase_paise`, `supplier_total_paid_paise`, `supplier_payable_paise`).
- `transactions` (`id` UUID):
  - `category`: `'SALE' | 'PAYMENT' | 'PURCHASE' | 'SALES_RETURN' | 'PURCHASE_RETURN'`
  - `transaction_type`: `'sent' | 'received' | 'paid' | 'purchase_in' | 'purchase_out' | 'return_in' | 'return_out'`
  - `amount_paise` (grand total), `paid_amount_paise`, `outward_freight_paise`, `inward_freight_paise`, `total_cogs_paise`, `gross_profit_paise`, `cost_status` (`'COSTED' | 'PARTIAL_COST' | 'MISSING_COST' | 'LEGACY_UNTRACKED' | 'NOT_APPLICABLE'`), `doc_kind`, `is_reversed`, `reversal_of_tx_id`, `linked_sale_tx_id`, `payment_method` (`'cash' | 'upi' | 'bank' | NULL`), IST date + epoch ms, `idempotency_key`.
- `transaction_items`: Line items (`item_id` FK -> `inventory_items`, `name`, `qty_milli`, `price_paise`, `discount_paise`, `unit_cost_paise`, `cogs_paise`, `hsn_code`).
- `inventory_items` (`id` UUID): `name`, `sku`, `category`, `unit`, `current_stock_milli`, `minimum_stock_milli`, `item_type`, `hsn_code`, `default_gst_bps`, `default_sell_price_paise`, `avg_cost_paise`, `total_stock_value_paise`, `version`, `is_archived`.
- `inventory_lots` & `inventory_transactions`: Cost layers and chronological movement ledger (`tx_date`, `unit_cost_paise`, `value_delta_paise`, `stock_value_after_paise`, `linked_transaction_id`).
- `expenses`: Operating expenses (`RENT`, `ELECTRICITY`, `TRANSPORT`, `MAINTENANCE`, `WAGES`, `MARKETING`, `BANK_CHARGES`, `OTHER`).
- `labour_staff`, `labour_attendance` (includes `daily_rate_snapshot_paise`), `labour_payments`, `labour_advances`, `labour_advance_entries` (append-only audit entries), `vehicles`, `invoices` (`sale_transaction_id` unique 1:1 link), `attachments`, `audit_log`.

## V1.1 Tables (`004_v1_1_ai_automation.sql`)
- `app_metadata`: `db_instance_id` (UUID binding proposals/approvals strictly to this DB), `app_version`, `initialized_at`.
- `agent_sessions`: Scoped expiring agent tokens (`scope IN ('read', 'propose')`, `agent_source`, `revoked_at`).
- `proposal_batches`: Header (`id`, `db_instance_id`, `status`, `content_sha256`, `preconditions_json`, `summary_json`, `source_document_json`, `expires_at`).
- `proposal_items`: Row-level payload (`operation_type`, `payload_json`, `uncertain_fields_json`, `verified_by_owner`, `row_status`, `warnings_json`, `preview_json`, `row_sha256`).
- `proposal_approvals`: Single-use owner approval binding (`id`, `batch_id`, `approved_item_ids_json`, `bound_content_sha256`, `bound_db_instance_id`, `bound_preconditions_json`, `approved_by_account_id`, `expires_at`, `consumed_at`, `revoked_at`).
- `ai_audit_events`: Immutable indexed AI/proposal lifecycle log (`before_json`, `after_json`, `proposal_snapshot_sha256`, `attachment_refs_json`, `reversal_of_id`, `approved_at`, `executed_at`).
- `keyboard_shortcuts`: Owner shortcut key overrides (`action_id`, `keys`).

## V1.3 Tables (`006_v1_3_erp_core.sql`)
- `accounts`, `journal_entries`, `journal_lines`: Double-Entry Chart of Accounts & immutable balanced General Ledger powering Trial Balance, P&L, Balance Sheet, Cash Flow, and Day Book.
- `boms`, `bom_items`, `production_batches`, `production_consumptions`: Reusable Bills of Materials, material availability, WIP, finished goods costing, wastage/scrap, and `ABSORBED_INTERNAL | CASH_PAID_DIRECT | ACCRUED_LABOUR` wage sources.
- `orders`, `order_items`, `order_dispatches`, `order_dispatch_items`: Customer orders, `inventory_items.reserved_stock_milli` reservations, advance deposits, partial/full dispatches, and delivery confirmation.
- `stock_verifications`, `stock_verification_items`: Concurrency-guarded physical stock counts (`system_version_at_count`) with owner authorization and GL variance posting.
- `business_health_rules`, `business_health_issues`: Deterministic offline accounting/operational anomaly rules and explainable issue records (`CRITICAL | WARNING | INFO`).

## V1.4 Tables (`008_v1_4_cost_planning.sql`)
- `bom_revisions`: Immutable BOM snapshots (`bom_id`, `version_no`, `output_qty_milli`, `standard_labour_paise`, `standard_overhead_paise`, `items_json`) linked from `production_batches.bom_revision_id` so historical batch cost variance never drifts when recipes are edited later.
- `incoming_supplies`: Auditable expected/ordered supplier deliveries (`ORDERED | PARTIAL | RECEIVED | CANCELLED`) with `expected_unit_cost_paise`, `expected_date`, `lead_time_days`. Never invented automatically.
- `purchase_drafts`, `purchase_draft_items`: Non-destructive purchase plan drafts (`DRAFT | CONVERTED | CANCELLED`) with `plan_fingerprint` and line-level `suggested_qty_milli` / `estimated_unit_cost_paise` (no stock or accounting impact until converted into an actual Purchase).
