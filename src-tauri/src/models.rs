//! Hisab Desktop V1.0.0 — IPC Data Transfer Objects.
//!
//! Money in i64 paise (100 paise = ₹1). Quantities in i64 milli-units (1000 = 1 unit).
//! Tax rates in i64 basis-points (100 bps = 1%). All serde fields: camelCase.

use serde::{Deserialize, Serialize};

// ═══════════════════════════════════════════════════════════════════════════
// AUTH
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSessionInfo {
    pub token: String,
    pub username: String,
    pub must_change_password: bool,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatusResponse {
    pub authenticated: bool,
    pub username: Option<String>,
    pub must_change_password: bool,
    pub db_integrity_ok: bool,
    pub db_integrity_error: Option<String>,
    pub startup_warnings: Vec<String>,
    pub can_cloud_recover_on_login: bool,
}

// ═══════════════════════════════════════════════════════════════════════════
// BUSINESS PROFILE & SETTINGS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessProfile {
    pub business_id: String,
    pub name: String,
    pub slug: String,
    pub phone: String,
    pub address: String,
    pub gst_number: String,
    pub invoice_description: String,
    pub invoice_terms: String,
    pub cgst_bps: i64,
    pub sgst_bps: i64,
    pub igst_bps: i64,
    pub gst_registration_type: String,
    pub gst_price_mode: String,
    pub bank_name: String,
    pub bank_branch: String,
    pub bank_account: String,
    pub bank_ifsc: String,
    pub currency_symbol: String,
    pub financial_year_start_month: i64,
    pub invoice_prefix: String,
    pub invoice_next_seq: i64,
    pub logo_attachment_id: Option<String>,
    pub payment_methods: Vec<String>,
    pub report_footer_note: String,
    pub show_gst_on_reports: bool,
    pub theme: String,
    pub auto_backup_enabled: bool,
    pub auto_backup_time: String,
    pub backup_dir: String,
    pub backup_retention_days: i64,
    pub last_auto_backup_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBusinessProfileInput {
    pub name: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub gst_number: Option<String>,
    pub invoice_description: Option<String>,
    pub invoice_terms: Option<String>,
    pub cgst_bps: Option<i64>,
    pub sgst_bps: Option<i64>,
    pub igst_bps: Option<i64>,
    pub gst_registration_type: Option<String>,
    pub gst_price_mode: Option<String>,
    pub bank_name: Option<String>,
    pub bank_branch: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
    pub currency_symbol: Option<String>,
    pub financial_year_start_month: Option<i64>,
    pub invoice_prefix: Option<String>,
    pub invoice_next_seq: Option<i64>,
    pub logo_attachment_id: Option<Option<String>>,
    pub payment_methods: Option<Vec<String>>,
    pub report_footer_note: Option<String>,
    pub show_gst_on_reports: Option<bool>,
    pub theme: Option<String>,
    pub auto_backup_enabled: Option<bool>,
    pub auto_backup_time: Option<String>,
    pub backup_dir: Option<String>,
    pub backup_retention_days: Option<i64>,
}

// ═══════════════════════════════════════════════════════════════════════════
// PRODUCT CATALOG (LIGHTWEIGHT REUSABLE PRODUCT NAMES — NO INVENTORY/STOCK)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductCatalogItem {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub default_sell_price_paise: i64,
    pub default_direct_cost_paise: Option<i64>,
    pub hsn_code: String,
    pub default_gst_bps: i64,
    pub is_active: bool,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertProductCatalogInput {
    pub id: Option<String>,
    pub name: String,
    pub unit: Option<String>,
    pub default_sell_price_paise: Option<i64>,
    pub default_direct_cost_paise: Option<Option<i64>>,
    pub hsn_code: Option<String>,
    pub default_gst_bps: Option<i64>,
    pub is_active: Option<bool>,
}

// ═══════════════════════════════════════════════════════════════════════════
// CUSTOMERS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerActivitySummary {
    pub date: String,
    pub amount_paise: i64,
    pub first_item_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerRecord {
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub customer_code: Option<String>,
    pub id: String,
    pub name: String,
    pub phone: String,
    pub business_name: String,
    pub gst_number: String,
    pub address: String,
    pub notes: String,
    pub opening_balance_paise: i64,
    pub total_purchase_paise: i64,
    pub total_paid_paise: i64,
    pub current_due_paise: i64,
    pub created_at: String,
    pub updated_at: String,
    pub revision: i64,
    pub last_sale: Option<CustomerActivitySummary>,
    pub last_payment: Option<CustomerActivitySummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerFinancials {
    pub product_sent_paise: i64,
    pub product_received_paise: i64,
    pub payment_received_paise: i64,
    pub payment_given_paise: i64,
    pub opening_balance_paise: i64,
    pub adjustments_net_paise: i64,
    pub current_balance_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerDetailResponse {
    pub customer: CustomerRecord,
    pub financials: CustomerFinancials,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerWorkspace {
    pub detail: CustomerDetailResponse,
    pub ledger: PaginatedResponse<TransactionRecord>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCustomerInput {
    pub name: String,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub gst_number: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub opening_balance_paise: Option<i64>,
    pub opening_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCustomerInput {
    pub id: String,
    pub expected_revision: i64,
    pub name: String,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub gst_number: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerListFilter {
    pub has_due: Option<bool>,
    pub balance_type: Option<String>, // "RECEIVABLE" | "PAYABLE" | "SETTLED"
    pub search: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub selector: Option<bool>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerPageCursor {
    pub epoch_ms: i64,
    pub created_at: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedResponse<T> {
    pub data: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<LedgerPageCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_cursor: Option<LedgerPageCursor>,
}

// ═══════════════════════════════════════════════════════════════════════════
// SALES, RECEIPTS & PAYMENTS (TRANSACTIONS)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionItemDto {
    pub product_id: Option<String>,
    pub name: String,
    pub unit: String,
    pub qty_milli: i64,
    pub price_paise: i64,
    pub discount_paise: i64,
    pub tax_bps: i64,
    pub hsn_code: String,
    pub direct_cost_paise: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionRecord {
    pub id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub tx_date: String,
    pub category: String,
    pub transaction_type: String,
    pub doc_kind: String,
    pub received_kind: Option<String>,
    pub amount_paise: i64,
    pub paid_amount_paise: i64,
    pub transportation_cost_paise: i64,
    pub discount_paise: i64,
    pub cgst_paise: i64,
    pub sgst_paise: i64,
    pub igst_paise: i64,
    pub subtotal_paise: i64,
    pub payment_method: Option<String>,
    pub reference_no: String,
    pub notes: String,
    pub receipt_attachment_id: Option<String>,
    pub is_reversed: bool,
    pub reversal_of_tx_id: Option<String>,
    pub total_direct_cost_paise: i64,
    pub gross_profit_paise: i64,
    pub cost_status: String,
    pub linked_invoice_number: Option<String>,
    pub items: Vec<TransactionItemDto>,
    pub created_at: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleItemInput {
    pub product_id: Option<String>,
    pub name: String,
    #[serde(default = "default_unit")]
    pub unit: String,
    pub qty_milli: i64,
    pub price_paise: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub tax_bps: i64,
    #[serde(default)]
    pub hsn_code: String,
    pub direct_cost_paise: Option<i64>,
}

fn default_unit() -> String {
    "Pcs".to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostSaleInput {
    pub customer_id: String,
    pub sale_type: String, // "sent" | "received"
    pub items: Vec<SaleItemInput>,
    #[serde(default)]
    pub transportation_cost_paise: i64,
    #[serde(default)]
    pub bill_discount_paise: i64,
    #[serde(default)]
    pub cgst_paise: i64,
    #[serde(default)]
    pub sgst_paise: i64,
    #[serde(default)]
    pub igst_paise: i64,
    #[serde(default)]
    pub paid_amount_paise: i64,
    pub payment_method: Option<String>,
    #[serde(default)]
    pub reference_no: String,
    pub date: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAdjustmentInput {
    pub customer_id: String,
    pub direction: String, // "receivable" | "payable"
    pub amount_paise: i64,
    pub date: Option<String>,
    pub notes: String,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReverseTransactionInput {
    pub original_tx_id: String,
    pub reason: String,
    pub date: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePaymentInput {
    pub customer_id: String,
    pub payment_type: String, // "received" | "paid"
    pub payment_method: String, // "cash" | "bank" | "upi" | "cheque" | "other"
    pub amount_paise: i64,
    #[serde(default)]
    pub reference_no: String,
    pub date: Option<String>,
    pub notes: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
    #[serde(default)]
    pub allow_duplicate: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSaleInput {
    pub tx_id: String,
    pub expected_revision: i64,
    pub customer_id: String,
    pub sale_type: String,
    pub items: Vec<SaleItemInput>,
    #[serde(default)]
    pub transportation_cost_paise: i64,
    #[serde(default)]
    pub bill_discount_paise: i64,
    #[serde(default)]
    pub cgst_paise: i64,
    #[serde(default)]
    pub sgst_paise: i64,
    #[serde(default)]
    pub igst_paise: i64,
    #[serde(default)]
    pub reference_no: String,
    pub date: Option<String>,
    pub receipt_attachment_id: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePaymentInput {
    pub tx_id: String,
    pub expected_revision: i64,
    pub customer_id: String,
    pub payment_type: String,
    pub payment_method: String,
    pub amount_paise: i64,
    #[serde(default)]
    pub reference_no: String,
    pub date: Option<String>,
    pub notes: Option<String>,
    pub receipt_attachment_id: Option<String>,
    #[serde(default)]
    pub allow_duplicate: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryActivityFilter {
    pub mode: Option<String>, // "day" | "week"
    pub date_ist: Option<String>,
    pub sort_dir: Option<String>, // "desc" | "asc"
    pub page: Option<i64>,
    pub limit: Option<i64>,
    pub cursor_seq: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryActivityItem {
    pub entry_seq: i64,
    pub entry_date_ist: String,
    pub entered_at: String,
    pub can_edit: bool,
    pub edit_disabled_reason: Option<String>,
    #[serde(flatten)]
    pub tx: TransactionRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryDayTab {
    pub date_ist: String,
    pub label: String,
    pub weekday: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryActivitySummary {
    pub product_sent_paise: i64,
    pub payment_received_paise: i64,
    pub product_received_paise: i64,
    pub payment_given_paise: i64,
    pub total_entries: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryActivityResponse {
    pub mode: String,
    pub selected_date_ist: String,
    pub window_start_ist: String,
    pub window_end_ist: String,
    pub available_days: Vec<EntryDayTab>,
    pub summary: EntryActivitySummary,
    pub data: Vec<EntryActivityItem>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
    pub next_cursor_seq: Option<i64>,
    pub has_more: bool,
    pub query_elapsed_us: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionFilter {
    pub customer_id: Option<String>,
    pub product_id: Option<String>,
    pub product_name: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub only_payments: Option<bool>,
    pub category: Option<String>,
    pub transaction_type: Option<String>,
    pub payment_method: Option<String>,
    pub search: Option<String>,
    pub sort_by: Option<String>,  // "date" | "amount" | "type"
    pub sort_dir: Option<String>, // "asc" | "desc"
    pub include_reversed: Option<bool>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
    pub cursor_epoch_ms: Option<i64>,
    pub cursor_created_at: Option<String>,
    pub cursor_id: Option<String>,
    pub cursor_dir: Option<String>, // "next" | "prev"
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentSummaryStats {
    pub total_receipts_paise: i64,
    pub total_disbursements_paise: i64,
    pub net_cashflow_paise: i64,
    pub historical_receipts_paise: i64,
    pub historical_disbursements_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentsPageResponse {
    pub data: Vec<TransactionRecord>,
    pub summary: PaymentSummaryStats,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<LedgerPageCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_cursor: Option<LedgerPageCursor>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesRegisterResponse {
    pub data: Vec<TransactionRecord>,
    pub sent_total_paise: i64,
    pub received_total_paise: i64,
    pub sent_count: i64,
    pub received_count: i64,
    pub historical_sent_total_paise: i64,
    pub historical_received_total_paise: i64,
    pub historical_sent_count: i64,
    pub historical_received_count: i64,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<LedgerPageCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_cursor: Option<LedgerPageCursor>,
}

// ═══════════════════════════════════════════════════════════════════════════
// EXPENSES
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseCategoryRecord {
    pub id: String,
    pub name: String,
    pub gl_account_id: String,
    pub is_system: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateExpenseCategoryInput {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseRecord {
    pub id: String,
    pub expense_date: String,
    pub expense_date_epoch_ms: i64,
    pub category_id: Option<String>,
    pub category: String,
    pub description: String,
    pub amount_paise: i64,
    pub payment_method: String,
    pub is_paid: bool,
    pub paid_date: Option<String>,
    pub vendor_name: String,
    pub receipt_attachment_id: Option<String>,
    pub notes: String,
    pub is_reversed: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateExpenseInput {
    pub expense_date: Option<String>,
    pub category: String,
    pub description: String,
    pub amount_paise: i64,
    pub payment_method: String,
    #[serde(default = "default_true")]
    pub is_paid: bool,
    pub vendor_name: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub notes: Option<String>,
    pub idempotency_key: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseFilter {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub category: Option<String>,
    pub payment_method: Option<String>,
    pub is_paid: Option<bool>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseListResponse {
    pub expenses: Vec<ExpenseRecord>,
    pub total_count: i64,
    pub total_amount_paise: i64,
    pub paid_amount_paise: i64,
    pub unpaid_amount_paise: i64,
    pub historical_count: i64,
    pub historical_total_amount_paise: i64,
    pub historical_paid_amount_paise: i64,
}

// ═══════════════════════════════════════════════════════════════════════════
// PAYROLL (WORKERS, ATTENDANCE, ADVANCES, SALARY PAYMENTS)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourStaffView {
    pub id: String,
    pub name: String,
    pub role: String,
    pub phone: String,
    pub wage_type: String, // "DAILY" | "MONTHLY"
    pub salary_paise: i64,
    pub notes: String,
    pub today_status: Option<String>,
    pub month_present_days: i64,
    pub month_half_days: i64,
    pub month_earned_paise: i64,
    pub month_overtime_paise: i64,
    pub month_bonus_paise: i64,
    pub month_deduction_paise: i64,
    pub lifetime_earned_paise: i64,
    pub total_paid_paise: i64,
    pub due_paise: i64,
    pub advance_paise: i64,
    pub month_advance_paise: i64,
    pub status_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourPageSummary {
    pub total_staff: i64,
    pub present_today: i64,
    pub total_payroll_expense_paise: i64,
    pub total_paid_paise: i64,
    pub total_advance_paise: i64,
    pub total_due_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourListResponse {
    pub staff: Vec<LabourStaffView>,
    pub summary: LabourPageSummary,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourMonthSummary {
    pub month: String,
    pub year: i32,
    pub present_days: i64,
    pub half_days: i64,
    pub earned_paise: i64,
    pub overtime_paise: i64,
    pub bonus_paise: i64,
    pub deduction_paise: i64,
    pub paid_paise: i64,
    pub status: String,
    pub due_amount_paise: i64,
    pub advance_amount_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourThreeMonthSummaryResponse {
    pub labour_id: String,
    pub name: String,
    pub wage_type: String,
    pub salary_paise: i64,
    pub months: Vec<LabourMonthSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourPaymentRecord {
    pub id: String,
    pub labour_id: String,
    pub staff_name: String,
    pub month: String,
    pub base_earned_paise: i64,
    pub overtime_paise: i64,
    pub bonus_paise: i64,
    pub deduction_paise: i64,
    pub advance_deducted_paise: i64,
    pub settled_wages_paise: i64,
    pub excess_to_advance_paise: i64,
    pub net_paid_paise: i64,
    pub payment_method: String,
    pub payment_date: String,
    pub notes: String,
    pub is_reversed: bool,
    pub reversed_at: Option<String>,
    pub reversal_reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourAdvanceEntryRecord {
    pub id: String,
    pub staff_id: String,
    pub staff_name: String,
    pub entry_date: String,
    pub year_month: String,
    pub amount_paise: i64,
    pub payment_method: String,
    pub notes: String,
    pub is_reversed: bool,
    pub reversed_at: Option<String>,
    pub reversal_reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLabourInput {
    pub name: String,
    pub role: Option<String>,
    pub phone: Option<String>,
    pub wage_type: Option<String>,
    pub salary_paise: i64,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLabourInput {
    pub id: String,
    pub name: Option<String>,
    pub role: Option<String>,
    pub phone: Option<String>,
    pub wage_type: Option<String>,
    pub salary_paise: Option<i64>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceItemInput {
    pub labour_id: String,
    pub status: String,
    #[serde(default)]
    pub overtime_paise: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkAttendanceInput {
    pub date: String,
    pub records: Vec<AttendanceItemInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddLabourAdvanceEntryInput {
    pub labour_id: String,
    pub amount_paise: i64,
    pub entry_date: Option<String>,
    pub payment_method: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayLabourInput {
    pub labour_id: String,
    pub month: Option<String>,
    pub amount_paise: i64,
    #[serde(default)]
    pub overtime_paise: i64,
    #[serde(default)]
    pub bonus_paise: i64,
    #[serde(default)]
    pub deduction_paise: i64,
    #[serde(default)]
    pub advance_deducted_paise: i64,
    pub payment_method: Option<String>,
    pub payment_date: Option<String>,
    pub notes: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetWorkerWageRateInput {
    pub labour_id: String,
    pub daily_rate_paise: i64,
    pub wage_type: Option<String>,
    pub effective_from: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollMonthTab {
    pub month: String,
    pub year: i32,
    pub month_num: u32,
    pub label: String,
    pub short_label: String,
    pub days_in_month: u32,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollDashboardSummary {
    pub total_active_workers: i64,
    pub present_today: i64,
    pub half_day_today: i64,
    pub absent_today: i64,
    pub unmarked_today: i64,
    pub current_month_earned_paise: i64,
    pub selected_month_earned_paise: i64,
    pub total_outstanding_wages_paise: i64,
    pub total_worker_advances_paise: i64,
    pub total_paid_selected_month_paise: i64,
    pub total_lifetime_paid_paise: i64,
    pub retention_cutoff_month: String,
    pub last_retention_at: Option<String>,
    pub retention_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollDayCell {
    pub day: u32,
    pub date: String,
    pub status: String, // "present" | "absent" | "half_day" | "unmarked"
    pub rate_snapshot_paise: i64,
    pub earned_paise: i64,
    pub overtime_paise: i64,
    pub editable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollRegisterWorkerRow {
    pub id: String,
    pub name: String,
    pub role: String,
    pub phone: String,
    pub wage_type: String,
    pub current_daily_rate_paise: i64,
    pub notes: String,
    pub today_status: String, // "present" | "absent" | "half_day" | "unmarked"
    pub days: Vec<PayrollDayCell>,
    pub present_days: i64,
    pub half_days: i64,
    pub absent_days: i64,
    pub unmarked_days: i64,
    pub payable_days_x2: i64,
    pub month_earned_paise: i64,
    pub previous_balance_net_paise: i64,
    pub month_payments_cash_paise: i64,
    pub month_advances_given_paise: i64,
    pub advance_applied_paise: i64,
    pub lifetime_earned_paise: i64,
    pub lifetime_paid_paise: i64,
    pub lifetime_advances_given_paise: i64,
    pub available_advance_paise: i64,
    pub outstanding_wages_paise: i64,
    pub status_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayrollRegisterResponse {
    pub active_months: Vec<PayrollMonthTab>,
    pub selected_month: String,
    pub days_in_month: u32,
    pub today_date: String,
    pub today_day: Option<u32>,
    pub summary: PayrollDashboardSummary,
    pub workers: Vec<PayrollRegisterWorkerRow>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourWageHistoryRecord {
    pub id: String,
    pub labour_id: String,
    pub effective_from: String,
    pub wage_type: String,
    pub daily_rate_paise: i64,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourMonthlySummaryRecord {
    pub id: String,
    pub labour_id: String,
    pub year_month: String,
    pub present_days: i64,
    pub half_days: i64,
    pub absent_days: i64,
    pub unmarked_days: i64,
    pub earned_wages_paise: i64,
    pub overtime_paise: i64,
    pub is_finalized: bool,
    pub finalized_at: Option<String>,
    pub retention_purged_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAttendanceDayDetail {
    pub date: String,
    pub status: String,
    pub rate_snapshot_paise: i64,
    pub earned_paise: i64,
    pub overtime_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAttendanceMonthDetail {
    pub month: String,
    pub label: String,
    pub present_days: i64,
    pub half_days: i64,
    pub absent_days: i64,
    pub unmarked_days: i64,
    pub earned_paise: i64,
    pub overtime_paise: i64,
    pub records: Vec<WorkerAttendanceDayDetail>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerPayrollDetailResponse {
    pub id: String,
    pub name: String,
    pub role: String,
    pub phone: String,
    pub wage_type: String,
    pub current_daily_rate_paise: i64,
    pub notes: String,
    pub is_active: bool,
    pub lifetime_earned_paise: i64,
    pub total_cash_paid_paise: i64,
    pub total_advances_given_paise: i64,
    pub total_advance_applied_paise: i64,
    pub outstanding_wages_paise: i64,
    pub available_advance_paise: i64,
    pub status_label: String,
    pub wage_history: Vec<LabourWageHistoryRecord>,
    pub recent_attendance_months: Vec<WorkerAttendanceMonthDetail>,
    pub monthly_summaries: Vec<LabourMonthlySummaryRecord>,
    pub payments: Vec<LabourPaymentRecord>,
    pub advances: Vec<LabourAdvanceEntryRecord>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateAttendanceRecord {
    pub labour_id: String,
    pub name: String,
    pub role: String,
    pub wage_type: String,
    pub effective_daily_rate_paise: i64,
    pub status: String, // "present" | "absent" | "half_day" | "unmarked"
    pub overtime_paise: i64,
}

// ═══════════════════════════════════════════════════════════════════════════
// DASHBOARD & UNIFIED ANALYSIS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DateRangeFilter {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStatsResponse {
    pub total_sales_sent_paise: i64,
    pub total_products_received_paise: i64,
    pub payments_received_paise: i64,
    pub payments_given_paise: i64,
    pub total_receivables_paise: i64,
    pub total_payables_paise: i64,
    pub business_expenses_paise: i64,
    pub payroll_expenses_paise: i64,
    pub net_cash_movement_paise: i64,
    pub recent_transactions: Vec<TransactionRecord>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub date: String,
    pub sales_paise: i64,
    pub expenses_paise: i64,
    pub net_profit_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesTrendBucket {
    pub key: String,
    pub label: String,
    pub range_label: String,
    pub gross_sales_paise: i64,
    pub sales_returns_paise: i64,
    pub net_sales_paise: i64,
    pub sales_count: i64,
    pub returns_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesTrendsResponse {
    pub granularity: String,
    pub period_label: String,
    pub start_date: String,
    pub end_date: String,
    pub financial_year_start_month: i64,
    pub total_net_sales_paise: i64,
    pub total_gross_sales_paise: i64,
    pub total_returns_paise: i64,
    pub total_sales_count: i64,
    pub total_returns_count: i64,
    pub query_duration_us: u64,
    pub buckets: Vec<SalesTrendBucket>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductStatPoint {
    pub name: String,
    pub total_revenue_paise: i64,
    pub total_sold_milli: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MethodBreakdownPoint {
    pub method: String,
    pub total_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerBalancePoint {
    pub id: String,
    pub name: String,
    pub business_name: String,
    pub phone: String,
    pub product_sent_paise: i64,
    pub product_received_paise: i64,
    pub payment_received_paise: i64,
    pub payment_given_paise: i64,
    pub current_balance_paise: i64, // >0 receivable, <0 payable
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitAndLossReport {
    pub gross_sales_paise: i64,
    pub sales_returns_paise: i64,
    pub sales_revenue_paise: i64,
    pub freight_recovered_paise: i64,
    pub adjustments_income_paise: i64,
    pub net_revenue_paise: i64,
    pub recorded_direct_cost_paise: i64,
    pub gross_profit_paise: i64,
    pub gross_margin_pct: f64,
    pub has_complete_cost_data: bool,
    pub costed_lines_count: i64,
    pub uncosted_lines_count: i64,
    pub operating_expenses_paise: i64,
    pub payroll_expenses_paise: i64,
    pub net_profit_paise: i64,
    pub profit_margin_pct: f64,
    pub expense_breakdown: Vec<(String, i64)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowReport {
    pub customer_payments_received_paise: i64,
    pub sale_inline_payments_received_paise: i64,
    pub total_cash_in_paise: i64,
    pub customer_payments_given_paise: i64,
    pub received_goods_inline_paid_paise: i64,
    pub expense_payments_paise: i64,
    pub payroll_payments_paise: i64,
    pub payroll_advances_paise: i64,
    pub total_cash_out_paise: i64,
    pub net_cash_flow_paise: i64,
    pub methods_breakdown: Vec<MethodBreakdownPoint>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisOverviewResponse {
    pub profit_and_loss: ProfitAndLossReport,
    pub net_cash_flow_paise: i64,
    pub total_receivables_paise: i64,
    pub total_payables_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisResponse {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub profit_and_loss: ProfitAndLossReport,
    pub cash_flow: CashFlowReport,
    pub total_receivables_paise: i64,
    pub total_payables_paise: i64,
    pub net_outstanding_paise: i64,
    pub customer_balances: Vec<CustomerBalancePoint>,
    pub products_received_total_paise: i64,
    pub trend_data: Vec<TrendPoint>,
    pub top_products: Vec<ProductStatPoint>,
    pub expense_summary: ExpenseListResponse,
    pub payroll_summary: LabourPageSummary,
}

// ═══════════════════════════════════════════════════════════════════════════
// ATTACHMENTS, INVOICES, EXPORTS & BACKUP
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub id: String,
    pub sha256: String,
    pub original_filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub has_thumbnail: bool,
    pub status: String,
    pub file_exists: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentPreviewResponse {
    pub info: AttachmentInfo,
    pub data_url: String,
    pub is_thumbnail: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceProductLine {
    pub product_id: Option<String>,
    pub desc: String,
    pub unit: String,
    pub hsn: String,
    pub qty_milli: i64,
    pub rate_paise: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub line_net_paise: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateInvoiceInput {
    pub invoice_number: String,
    pub invoice_date: String,
    pub is_gst_invoice: bool,
    pub customer_id: Option<String>,
    pub customer_name: String,
    pub customer_business_name: String,
    pub customer_addr1: String,
    pub customer_addr2: String,
    pub customer_gst: String,
    pub bdesc: String,
    pub cgst_bps: i64,
    pub sgst_bps: i64,
    pub igst_bps: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub transportation_cost_paise: i64,
    #[serde(default)]
    pub paid_amount_paise: i64,
    pub payment_method: Option<String>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub bank_name: String,
    pub bank_branch: String,
    pub bank_account: String,
    pub bank_ifsc: String,
    pub products: Vec<InvoiceProductLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateLinkedInvoiceInput {
    pub invoice_number: Option<String>,
    pub sale_transaction_id: String,
    pub is_gst_invoice: bool,
    pub cgst_bps: i64,
    pub sgst_bps: i64,
    pub igst_bps: i64,
    pub notes: Option<String>,
    pub terms: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceRecord {
    pub id: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub is_gst_invoice: bool,
    pub customer_id: Option<String>,
    pub customer_name: String,
    pub linked_sale_tx_id: Option<String>,
    pub subtotal_paise: i64,
    pub discount_paise: i64,
    pub transportation_cost_paise: i64,
    pub cgst_paise: i64,
    pub sgst_paise: i64,
    pub igst_paise: i64,
    pub grand_total_paise: i64,
    pub paid_amount_paise: i64,
    pub payment_method: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerHistoryExportFilter {
    pub customer_id: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub product_id: Option<String>,
    pub product_name: Option<String>,
    pub transaction_type: Option<String>,
    pub payment_method: Option<String>,
    pub only_payments: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisExportInput {
    pub section: String, // "overview" | "pnl" | "cashflow" | "balances" | "expenses" | "payroll" | "sales"
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: usize,
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadEntry {
    pub id: String,
    pub filename: String,
    pub file_path: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub downloaded_at: String,
    #[serde(default)]
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDownloadResult {
    pub entry: DownloadEntry,
    pub entries: Vec<DownloadEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub backup_id: String,
    pub path: String,
    pub created_at: String,
    pub db_size_bytes: u64,
    pub attachment_count: usize,
    pub manifest_valid: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreRestoreEntry {
    pub snapshot_id: String,
    pub path: String,
    pub created_at: String,
    pub db_size_bytes: u64,
    pub has_objects: bool,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsResponse {
    pub data_dir: String,
    pub backups_dir: String,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
    pub attachment_count: i64,
    pub attachment_bytes: u64,
    pub missing_attachments: Vec<String>,
    pub quarantined_files: usize,
    pub db_integrity_ok: bool,
    pub foreign_key_ok: bool,
    pub customer_balance_mismatches: i64,
    pub schema_version: i64,
    pub app_version: String,
    pub source_baseline: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudProviderCachedStatus {
    pub provider: String,
    pub status: String,
    pub last_backup_at: Option<String>,
    pub last_error: Option<String>,
    pub is_cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemHealthSummary {
    pub data_dir: String,
    pub backups_dir: String,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
    pub attachment_count: i64,
    pub attachment_bytes: u64,
    pub quarantined_files: usize,
    pub local_backup_count: usize,
    pub local_backup_bytes: u64,
    pub available_disk_bytes: Option<u64>,
    pub customer_count: i64,
    pub transaction_count: i64,
    pub invoice_count: i64,
    pub expense_count: i64,
    pub schema_version: i64,
    pub app_version: String,
    pub cloud_providers: Vec<CloudProviderCachedStatus>,
    pub last_integrity_check_at: Option<String>,
    pub last_integrity_ok: Option<bool>,
    pub last_integrity_mismatches: Option<i64>,
    pub collected_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemIntegrityReport {
    pub checked_at: String,
    pub db_integrity_ok: bool,
    pub foreign_key_ok: bool,
    pub customer_balance_mismatches: i64,
    pub missing_attachments: Vec<String>,
    pub quarantined_files: usize,
    pub healthy: bool,
    pub elapsed_ms: i64,
}
