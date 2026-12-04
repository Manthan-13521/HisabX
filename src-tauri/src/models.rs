//! All IPC data-transfer objects (DTOs) aligned strictly with migrations 001–005 and services.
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
}

// ═══════════════════════════════════════════════════════════════════════════
// BUSINESS PROFILE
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
    pub cgst_bps: i64,
    pub sgst_bps: i64,
    pub igst_bps: i64,
    pub bank_name: String,
    pub bank_branch: String,
    pub bank_account: String,
    pub bank_ifsc: String,
    pub theme: String,
    pub auto_backup_enabled: bool,
    pub backup_dir: String,
    pub backup_retention_days: i64,
    pub last_auto_backup_at: Option<String>,
    // V1.2 fields
    pub inventory_valuation_method: String,
    pub allow_negative_stock: bool,
    pub gst_registration_type: String,
    pub gst_price_mode: String,
    pub financial_year_start_month: i64,
    pub invoice_next_seq: i64,
    pub invoice_prefix: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBusinessProfileInput {
    pub name: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub gst_number: Option<String>,
    pub invoice_description: Option<String>,
    pub cgst_bps: Option<i64>,
    pub sgst_bps: Option<i64>,
    pub igst_bps: Option<i64>,
    pub bank_name: Option<String>,
    pub bank_branch: Option<String>,
    pub bank_account: Option<String>,
    pub bank_ifsc: Option<String>,
    pub theme: Option<String>,
    pub auto_backup_enabled: Option<bool>,
    pub backup_dir: Option<String>,
    pub backup_retention_days: Option<i64>,
    pub inventory_valuation_method: Option<String>,
    pub allow_negative_stock: Option<bool>,
    pub gst_registration_type: Option<String>,
    pub gst_price_mode: Option<String>,
    pub financial_year_start_month: Option<i64>,
    pub invoice_prefix: Option<String>,
}

// ═══════════════════════════════════════════════════════════════════════════
// CUSTOMERS & SUPPLIERS (PARTIES)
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
    pub id: String,
    pub name: String,
    pub phone: String,
    pub business_name: String,
    pub gst_number: String,
    pub address: String,
    pub total_purchase_paise: i64,
    pub total_paid_paise: i64,
    pub current_due_paise: i64,
    pub party_role: String,
    pub supplier_total_purchase_paise: i64,
    pub supplier_total_paid_paise: i64,
    pub supplier_payable_paise: i64,
    pub created_at: String,
    pub updated_at: String,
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
    pub current_balance_paise: i64,
    pub sales_return_paise: i64,
    pub supplier_purchase_paise: i64,
    pub supplier_paid_paise: i64,
    pub supplier_return_paise: i64,
    pub supplier_payable_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerDetailResponse {
    pub customer: CustomerRecord,
    pub financials: CustomerFinancials,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCustomerInput {
    pub name: String,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub gst_number: Option<String>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePartyInput {
    pub name: String,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub gst_number: Option<String>,
    pub address: Option<String>,
    pub party_role: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCustomerInput {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub business_name: Option<String>,
    pub gst_number: Option<String>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePartyRoleInput {
    pub id: String,
    pub party_role: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerListFilter {
    pub has_due: Option<bool>,
    pub search: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub selector: Option<bool>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedResponse<T> {
    pub data: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

// ═══════════════════════════════════════════════════════════════════════════
// TRANSACTIONS, PURCHASES, RETURNS & PAYMENTS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionItemDto {
    pub name: String,
    pub qty_milli: i64,
    pub price_paise: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionItemLinkInfo {
    #[serde(default)]
    pub line_id: i64,
    pub item_id: Option<String>,
    pub name: String,
    pub qty_milli: i64,
    pub price_paise: i64,
    pub hsn_code: String,
    pub discount_paise: i64,
    pub unit_cost_paise: Option<i64>,
    pub cogs_paise: Option<i64>,
    pub returned_qty_milli: i64,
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
    pub amount_paise: i64,
    pub paid_amount_paise: i64,
    pub transportation_cost_paise: i64,
    pub payment_method: Option<String>,
    pub notes: String,
    pub receipt_attachment_id: Option<String>,
    pub items: Vec<TransactionItemDto>,
    pub created_at: String,
    // V1.2 extended document & costing fields
    pub doc_kind: String,
    pub is_reversed: bool,
    pub reversal_of_tx_id: Option<String>,
    pub linked_sale_tx_id: Option<String>,
    pub subtotal_paise: i64,
    pub discount_paise: i64,
    pub outward_freight_paise: i64,
    pub inward_freight_paise: i64,
    pub total_cogs_paise: i64,
    pub gross_profit_paise: i64,
    pub cost_status: String,
    pub item_links: Vec<TransactionItemLinkInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSaleInput {
    pub customer_id: String,
    pub sale_type: String,
    pub items: Vec<TransactionItemDto>,
    pub transportation_cost_paise: i64,
    pub paid_amount_paise: i64,
    pub date: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleItemV2Input {
    pub item_id: Option<String>,
    pub name: String,
    pub qty_milli: i64,
    pub price_paise: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub hsn_code: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostSaleV2Input {
    pub customer_id: String,
    pub sale_type: String, // "sent" | "received"
    pub items: Vec<SaleItemV2Input>,
    #[serde(default)]
    pub outward_freight_paise: i64,
    #[serde(default)]
    pub paid_amount_paise: i64,
    pub payment_method: Option<String>,
    pub date: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub doc_kind: Option<String>, // 'SALE' | 'FREE_SAMPLE' | 'REPAIR_OUT' | 'WARRANTY_SWAP'
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseItemInputDto {
    pub item_id: String,
    pub name: String,
    pub qty_milli: i64,
    pub unit_cost_paise: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub hsn_code: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePurchaseInput {
    pub supplier_id: String,
    pub items: Vec<PurchaseItemInputDto>,
    #[serde(default)]
    pub inward_freight_paise: i64,
    #[serde(default)]
    pub paid_amount_paise: i64,
    pub payment_method: Option<String>,
    pub date: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SalesReturnItemInput {
    pub source_line_id: Option<i64>,
    #[serde(flatten)]
    pub item: SaleItemV2Input,
}

impl From<SaleItemV2Input> for SalesReturnItemInput {
    fn from(item: SaleItemV2Input) -> Self {
        Self { source_line_id: None, item }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSalesReturnInput {
    pub original_tx_id: String,
    pub return_items: Vec<SalesReturnItemInput>,
    #[serde(default)]
    pub is_damaged: bool,
    pub date: Option<String>,
    #[serde(default)]
    pub notes: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePurchaseReturnInput {
    pub supplier_id: String,
    pub items: Vec<PurchaseItemInputDto>,
    pub original_purchase_tx_id: Option<String>,
    pub date: Option<String>,
    #[serde(default)]
    pub notes: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaySupplierInput {
    pub supplier_id: String,
    pub payment_method: String,
    pub amount_paise: i64,
    pub date: Option<String>,
    pub notes: Option<String>,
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
    pub payment_type: String,
    pub payment_method: String,
    pub amount_paise: i64,
    pub date: Option<String>,
    pub notes: Option<String>,
    pub receipt_attachment_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionFilter {
    pub customer_id: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub only_payments: Option<bool>,
    pub category: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentSummaryStats {
    pub total_receipts_paise: i64,
    pub total_disbursements_paise: i64,
    pub net_cashflow_paise: i64,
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
}

// ═══════════════════════════════════════════════════════════════════════════
// DASHBOARD & ANALYTICS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStatsResponse {
    pub daily_sales_paise: i64,
    pub monthly_sales_paise: i64,
    pub yearly_sales_paise: i64,
    pub total_receivables_paise: i64,
    pub low_stock_alert_count: i64,
    pub recent_sales: Vec<TransactionRecord>,
    pub recent_payments: Vec<TransactionRecord>,
    // V1.2 KPIs
    pub total_cogs_paise: i64,
    pub gross_profit_paise: i64,
    pub total_stock_value_paise: i64,
    pub total_supplier_payables_paise: i64,
    pub monthly_expenses_paise: i64,
    pub uncosted_sales_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub date: String,
    pub revenue_paise: i64,
    pub expenses_paise: i64,
    pub profit_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearlyMonthPoint {
    pub month: String,
    pub revenue_paise: i64,
    pub profit_paise: i64,
    pub growth_pct: f64,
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
pub struct CustomerInsightPoint {
    pub id: String,
    pub name: String,
    pub total_purchase_paise: i64,
    pub current_due_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductProfitabilityRow {
    pub item_id: Option<String>,
    pub name: String,
    pub sold_qty_milli: i64,
    pub revenue_paise: i64,
    pub cogs_paise: i64,
    pub gross_profit_paise: i64,
    pub gross_margin_bps: i64,
    pub uncosted_lines: i64,
    pub default_sell_price_paise: i64,
    pub current_avg_cost_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedAnalyticsResponse {
    pub total_revenue_paise: i64,
    pub total_expenses_paise: i64,
    pub net_profit_paise: i64,
    pub total_receivables_paise: i64,
    pub total_payables_paise: i64,
    pub current_cash_flow_paise: i64,
    pub cash_in_paise: i64,
    pub cash_out_paise: i64,
    pub trend_data: Vec<TrendPoint>,
    pub yearly_report: Vec<YearlyMonthPoint>,
    pub top_customers: Vec<CustomerInsightPoint>,
    pub highest_pending: Vec<CustomerInsightPoint>,
    pub top_products: Vec<ProductStatPoint>,
    pub least_performing_products: Vec<ProductStatPoint>,
    pub total_payments_received_paise: i64,
    pub total_payments_given_paise: i64,
    pub methods_breakdown: Vec<MethodBreakdownPoint>,
    pub profit_margin_pct: f64,
    pub receivable_ratio_pct: f64,
    pub cash_flow_status: String,
    // V1.2 COGS / Profit & Integrity fields
    pub total_cogs_paise: i64,
    pub gross_profit_paise: i64,
    pub gross_margin_pct: f64,
    pub costed_revenue_paise: i64,
    pub uncosted_revenue_paise: i64,
    pub operating_expenses_paise: i64,
    pub labour_advances_paise: i64,
    pub supplier_payables_paise: i64,
    pub product_profitability: Vec<ProductProfitabilityRow>,
}

// ═══════════════════════════════════════════════════════════════════════════
// INVENTORY
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryItemRecord {
    pub id: String,
    pub name: String,
    pub sku: String,
    pub category: String,
    pub unit: String,
    pub current_stock_milli: i64,
    pub reserved_stock_milli: i64,
    pub available_stock_milli: i64,
    pub minimum_stock_milli: i64,
    pub version: i64,
    pub updated_at: String,
    // V1.2 costing & catalogue fields
    pub item_type: String,
    pub hsn_code: String,
    pub default_gst_bps: i64,
    pub default_sell_price_paise: i64,
    pub avg_cost_paise: i64,
    pub total_stock_value_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryKpis {
    pub total_products: i64,
    pub healthy: i64,
    pub near_minimum: i64,
    pub low_stock: i64,
    pub out_of_stock: i64,
    pub todays_consumption_milli: i64,
    pub total_stock_value_paise: i64,
    pub uncosted_items_count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryPageResponse {
    pub items: Vec<InventoryItemRecord>,
    pub kpis: InventoryKpis,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryMovementRecord {
    pub id: String,
    pub txn_code: String,
    pub item_id: String,
    pub item_name: String,
    pub action: String,
    pub reason: String,
    pub quantity_milli: i64,
    pub previous_stock_milli: i64,
    pub new_stock_milli: i64,
    pub notes: String,
    pub created_at: String,
    pub tx_date: String,
    pub unit_cost_paise: i64,
    pub value_delta_paise: i64,
    pub stock_value_after_paise: i64,
    pub linked_transaction_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateStockItemInput {
    pub name: String,
    pub sku: String,
    pub category: Option<String>,
    pub unit: String,
    pub minimum_stock_milli: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateStockItemV2Input {
    pub name: String,
    pub sku: String,
    pub category: Option<String>,
    pub unit: String,
    pub minimum_stock_milli: i64,
    pub item_type: Option<String>,
    pub hsn_code: Option<String>,
    pub default_gst_bps: Option<i64>,
    pub default_sell_price_paise: Option<i64>,
    pub opening_stock_milli: Option<i64>,
    pub opening_unit_cost_paise: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStockItemInput {
    pub id: String,
    pub name: Option<String>,
    pub category: Option<String>,
    pub unit: Option<String>,
    pub minimum_stock_milli: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStockItemV2Input {
    pub id: String,
    pub name: Option<String>,
    pub category: Option<String>,
    pub unit: Option<String>,
    pub minimum_stock_milli: Option<i64>,
    pub item_type: Option<String>,
    pub hsn_code: Option<String>,
    pub default_gst_bps: Option<i64>,
    pub default_sell_price_paise: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignLegacyCostInput {
    pub item_id: String,
    pub unit_cost_paise: i64,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMovementInput {
    pub item_id: String,
    pub quantity_milli: i64,
    pub reason: String,
    pub notes: Option<String>,
    pub expected_version: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMovementV2Input {
    pub item_id: String,
    pub quantity_milli: i64,
    pub unit_cost_paise: Option<i64>,
    pub reason: String,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub expected_version: Option<i64>,
}

// ═══════════════════════════════════════════════════════════════════════════
// LABOUR & VEHICLES
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabourStaffView {
    pub id: String,
    pub name: String,
    pub role: String,
    pub salary_paise: i64,
    pub phone: String,
    pub today_status: Option<String>,
    pub month_present_days: i64,
    pub month_half_days: i64,
    pub month_earned_paise: i64,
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
    pub salary_per_day_paise: i64,
    pub months: Vec<LabourMonthSummary>,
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
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddLabourAdvanceEntryInput {
    pub labour_id: String,
    pub amount_paise: i64,
    pub entry_date: Option<String>,
    pub payment_method: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLabourInput {
    pub name: String,
    pub role: String,
    pub salary_paise: i64,
    pub phone: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLabourInput {
    pub id: String,
    pub name: Option<String>,
    pub role: Option<String>,
    pub salary_paise: Option<i64>,
    pub phone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceItemInput {
    pub labour_id: String,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkAttendanceInput {
    pub date: String,
    pub records: Vec<AttendanceItemInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayLabourInput {
    pub labour_id: String,
    pub amount_paise: i64,
    pub notes: Option<String>,
    pub paid_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAdvanceInput {
    pub labour_id: String,
    pub month: String,
    pub amount_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VehicleRecord {
    pub id: String,
    pub owner_name: String,
    pub vehicle_number: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateVehicleInput {
    pub owner_name: String,
    pub vehicle_number: String,
}

// ═══════════════════════════════════════════════════════════════════════════
// ATTACHMENTS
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

// ═══════════════════════════════════════════════════════════════════════════
// INVOICES & EXPORTS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceProductLine {
    pub desc: String,
    pub hsn: String,
    pub qty_milli: i64,
    pub rate_paise: i64,
    #[serde(default)]
    pub line_net_paise: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateInvoiceInput {
    pub invoice_number: String,
    pub invoice_date: String,
    pub dc_number: String,
    pub order_number: String,
    pub vehicle_number: String,
    pub waybill_number: String,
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
    pub bank_name: String,
    pub bank_branch: String,
    pub bank_account: String,
    pub bank_ifsc: String,
    pub products: Vec<InvoiceProductLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateLinkedInvoiceInput {
    pub invoice_number: Option<String>, // None = auto sequential prefix+next_seq
    pub sale_transaction_id: String,
    pub dc_number: String,
    pub order_number: String,
    pub vehicle_number: String,
    pub waybill_number: String,
    pub cgst_bps: i64,
    pub sgst_bps: i64,
    pub igst_bps: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceRecord {
    pub id: String,
    pub invoice_number: String,
    pub invoice_date: String,
    pub customer_id: Option<String>,
    pub customer_name: String,
    pub subtotal_paise: i64,
    pub cgst_paise: i64,
    pub sgst_paise: i64,
    pub igst_paise: i64,
    pub grand_total_paise: i64,
    pub created_at: String,
    pub sale_transaction_id: Option<String>,
    pub stock_handled_by_sale: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerHistoryExportFilter {
    pub customer_id: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierHistoryExportFilter {
    pub supplier_id: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryExportFilter {
    pub search: Option<String>,
    pub item_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryMovementExportFilter {
    pub item_id: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountingExportInput {
    pub report_kind: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub account_id: Option<String>,
    pub source_type: Option<String>,
    pub search: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrdersExportFilter {
    pub status: Option<String>,
    pub customer_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnsExportFilter {
    pub return_kind: Option<String>,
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

// ═══════════════════════════════════════════════════════════════════════════
// BACKUP & DIAGNOSTICS
// ═══════════════════════════════════════════════════════════════════════════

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
pub struct DiagnosticsResponse {
    pub data_dir: String,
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
}
