//! Tauri IPC command layer — all `#[tauri::command]` handlers for Hisab Desktop V1.0.0.

#[cfg(feature = "qa-instrumentation")]
pub mod qa_trace;

mod attachment_compression;
mod command_dispatch;
mod daily_skill;
pub mod auth;
pub mod backup;
pub mod cloud;
pub mod dataset_lock;
pub mod db;
pub mod error;
pub mod models;
mod search_projection;
mod financial_projection;
pub mod services;
pub mod shortcuts;
pub mod single_instance;
pub mod state;
pub mod storage;

use crate::error::AppError;
use crate::models::*;
use crate::services::engine::EngineResult;
use crate::services::{
    accounting, analytics, business, customer_export, customers, downloads, engine, expenses,
    exports, health, housekeeping, labour, ledger, product_catalog, report_exports, system_health,
};
use crate::state::AppState;
use std::path::PathBuf;
use tauri::{Emitter, Manager};

// ═══════════════════════════════════════════════════════════════════════════
// HEALTH & AUTH
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_health_check() -> &'static str {
    "ok"
}

#[tauri::command]
fn cmd_login(
    username: String,
    password: String,
    state: tauri::State<AppState>,
) -> Result<AuthSessionInfo, String> {
    state
        .with_conn(|conn| auth::login(conn, &username, password))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_logout(token: String, state: tauri::State<AppState>) -> Result<(), String> {
    state
        .with_conn(|conn| auth::logout(conn, &token))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_auth_status(
    token: Option<String>,
    state: tauri::State<AppState>,
) -> Result<AuthStatusResponse, String> {
    let ok = *state.db_integrity_ok.lock().map_err(|_| "Lock poisoned")?;
    let err_msg = state
        .db_integrity_error
        .lock()
        .map_err(|_| "Lock poisoned")?
        .clone();
    let warnings = state
        .startup_warnings
        .lock()
        .map_err(|_| "Lock poisoned")?
        .clone();

    let can_cloud_recover = cloud::sync::is_fresh_or_damaged_for_login_recovery(&state);

    if !ok {
        return Ok(AuthStatusResponse {
            authenticated: false,
            username: None,
            must_change_password: false,
            db_integrity_ok: false,
            db_integrity_error: err_msg,
            startup_warnings: warnings,
            can_cloud_recover_on_login: can_cloud_recover,
        });
    }

    let mut resp = state
        .with_conn(|conn| auth::auth_status(conn, token.as_deref(), ok, err_msg, warnings))
        .map_err(|e| e.to_ipc_string())?;
    resp.can_cloud_recover_on_login = can_cloud_recover;
    Ok(resp)
}

#[tauri::command]
fn cmd_change_password(
    token: String,
    current_password: String,
    new_password: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| auth::change_password(conn, &token, current_password, new_password))
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// BUSINESS PROFILE & PRODUCT CATALOG
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_daily_skill(
    token: String,
    enable: bool,
    state: tauri::State<AppState>,
) -> Result<Vec<&'static str>, String> {
    state.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    let home = std::env::home_dir().filter(|p| p.is_absolute())
        .ok_or("Cannot locate your user folder")?;
    Ok(daily_skill::sync(&home, enable))
}

#[tauri::command]
fn cmd_get_business_profile(
    token: String,
    state: tauri::State<AppState>,
) -> Result<BusinessProfile, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            business::get_business_profile(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_business_profile(
    token: String,
    input: UpdateBusinessProfileInput,
    state: tauri::State<AppState>,
) -> Result<BusinessProfile, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (profile, _) = business::update_business_profile(conn, input)?;
            Ok(profile)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_product_catalog(
    token: String,
    search: Option<String>,
    include_inactive: Option<bool>,
    state: tauri::State<AppState>,
) -> Result<Vec<ProductCatalogItem>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            product_catalog::list_products(
                conn,
                search.as_deref(),
                include_inactive.unwrap_or(false),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_upsert_product_catalog(
    token: String,
    input: UpsertProductCatalogInput,
    state: tauri::State<AppState>,
) -> Result<ProductCatalogItem, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            product_catalog::upsert_product(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// CUSTOMERS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_list_customers(
    token: String,
    filter: CustomerListFilter,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<CustomerRecord>, String> {
    state
        .with_authorized_reader(&token, |conn| customers::list_customers(conn, &filter))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_customer(
    token: String,
    input: CreateCustomerInput,
    city: Option<String>,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::create_customer_with_city(conn, input, city.as_deref().unwrap_or_default())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_customer(
    token: String,
    input: UpdateCustomerInput,
    city: Option<String>,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::update_customer_with_city(conn, input, city.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_invoice_sale(token: String, sale_id: String, state: tauri::State<AppState>) -> Result<TransactionRecord, String> {
    state.with_report_reader(&token, |conn| {
        let sale = ledger::get_transaction_by_id(conn, &sale_id)?;
        if sale.category != "SALE" || sale.transaction_type != "sent" || sale.is_reversed
            || sale.linked_invoice_number.is_some() || sale.items.is_empty() {
            return Err(AppError::Conflict("Select an active, uninvoiced Product Sent sale with items.".into()));
        }
        Ok(sale)
    }).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_customer_detail(
    token: String,
    customer_id: String,
    state: tauri::State<AppState>,
) -> Result<CustomerDetailResponse, String> {
    state
        .with_authorized_reader(&token, |conn| customers::get_customer_detail(conn, &customer_id))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_customer_workspace(
    token: String,
    customer_id: String,
    state: tauri::State<AppState>,
) -> Result<CustomerWorkspace, String> {
    state
        .with_authorized_reader(&token, |conn| {
            let (detail, active_count) = customers::get_customer_workspace_detail(conn, &customer_id)?;
            let ledger = ledger::first_customer_workspace_page(conn, customer_id, active_count)?;
            Ok(CustomerWorkspace { detail, ledger })
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// SALES, ADJUSTMENTS, REVERSALS & PAYMENTS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_post_sale(
    token: String,
    input: PostSaleInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res: EngineResult = engine::post_sale(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_sale(
    token: String,
    input: UpdateSaleInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res: EngineResult = engine::update_sale(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_adjustment(
    token: String,
    input: CreateAdjustmentInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::create_adjustment(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_transaction(
    token: String,
    input: ReverseTransactionInput,
    state: tauri::State<AppState>,
) -> Result<EngineResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            engine::reverse_transaction(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_payment(
    token: String,
    input: CreatePaymentInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (tx, _) = ledger::create_payment(conn, input)?;
            Ok(tx)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_payment(
    token: String,
    input: UpdatePaymentInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::update_payment(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_entry_activity(
    token: String,
    filter: Option<EntryActivityFilter>,
    state: tauri::State<AppState>,
) -> Result<EntryActivityResponse, String> {
    state
        .with_authorized_reader(&token, |conn| ledger::read_entry_activity(conn, &filter.unwrap_or_default()))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_transactions(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<TransactionRecord>, String> {
    state
        .with_ledger_reader(&token, |conn| ledger::list_transactions(conn, &filter))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_sales_register(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<SalesRegisterResponse, String> {
    state
        .with_sales_reader(&token, |conn| ledger::list_sales_register_in_authorized_snapshot(conn, &filter))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_payments(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<PaymentsPageResponse, String> {
    state
        .with_register_reader(&token, |conn| ledger::list_payments_in_authorized_snapshot(conn, &filter))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_attach_receipt(
    token: String,
    tx_id: String,
    attachment_id: String,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::attach_receipt_to_transaction(conn, &tx_id, &attachment_id)?;
            ledger::get_transaction_by_id(conn, &tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// EXPENSES
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_list_expense_categories(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<ExpenseCategoryRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::list_expense_categories(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_expense_category(
    token: String,
    input: CreateExpenseCategoryInput,
    state: tauri::State<AppState>,
) -> Result<ExpenseCategoryRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::create_expense_category(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_expense(
    token: String,
    input: CreateExpenseInput,
    state: tauri::State<AppState>,
) -> Result<ExpenseRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::create_expense(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_mark_expense_paid(
    token: String,
    expense_id: String,
    payment_method: Option<String>,
    paid_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<ExpenseRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::mark_expense_paid(
                conn,
                &expense_id,
                payment_method.as_deref(),
                paid_date.as_deref(),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_expenses(
    token: String,
    filter: ExpenseFilter,
    state: tauri::State<AppState>,
) -> Result<ExpenseListResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::list_expenses(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_expense(
    token: String,
    expense_id: String,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::reverse_expense(conn, &expense_id, reason.as_deref().unwrap_or(""))
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// PAYROLL (WORKERS, ATTENDANCE, ADVANCES, SALARY PAYMENTS)
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_labour_list(
    token: String,
    search: Option<String>,
    date: Option<String>,
    month: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<LabourListResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::get_labour_list(
                conn,
                search.as_deref(),
                date.as_deref(),
                month.as_deref(),
                page,
                limit,
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_labour_summary(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<LabourThreeMonthSummaryResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::get_labour_three_month_summary(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_mark_attendance(
    token: String,
    input: MarkAttendanceInput,
    state: tauri::State<AppState>,
) -> Result<usize, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::mark_attendance(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_labour_staff(
    token: String,
    input: CreateLabourInput,
    state: tauri::State<AppState>,
) -> Result<String, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::create_labour_staff(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_labour_staff(
    token: String,
    input: UpdateLabourInput,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::update_labour_staff(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_archive_labour_staff(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::archive_labour_staff(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_pay_labour(
    token: String,
    input: PayLabourInput,
    state: tauri::State<AppState>,
) -> Result<LabourPaymentRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::pay_labour(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_labour_payments(
    token: String,
    labour_id: Option<String>,
    month: Option<String>,
    state: tauri::State<AppState>,
) -> Result<Vec<LabourPaymentRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::list_labour_payments(conn, labour_id.as_deref(), month.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_add_labour_advance_entry(
    token: String,
    input: AddLabourAdvanceEntryInput,
    state: tauri::State<AppState>,
) -> Result<LabourAdvanceEntryRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::add_labour_advance_entry(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_labour_advance_entries(
    token: String,
    labour_id: Option<String>,
    state: tauri::State<AppState>,
) -> Result<Vec<LabourAdvanceEntryRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::list_labour_advance_entries(conn, labour_id.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_payroll_register(
    token: String,
    month: Option<String>,
    search: Option<String>,
    state: tauri::State<AppState>,
) -> Result<PayrollRegisterResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            if let Err(err) = labour::reconcile_retention_if_month_changed(conn) {
                let warn = format!("Attendance retention cleanup could not complete: {err}");
                let _ = labour::set_retention_warning(conn, Some(&warn));
            }
            labour::get_payroll_register(conn, month.as_deref(), search.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_attendance_for_date(
    token: String,
    date: String,
    state: tauri::State<AppState>,
) -> Result<Vec<DateAttendanceRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::get_attendance_for_date(conn, &date)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_set_worker_wage_rate(
    token: String,
    input: SetWorkerWageRateInput,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::set_worker_wage_rate(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_worker_payroll_detail(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<WorkerPayrollDetailResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::get_worker_payroll_detail(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_labour_payment(
    token: String,
    payment_id: String,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::reverse_labour_payment(conn, &payment_id, reason.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_labour_advance(
    token: String,
    advance_id: String,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::reverse_labour_advance(conn, &advance_id, reason.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// DASHBOARD & ANALYSIS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_dashboard_stats(
    token: String,
    filter: Option<DateRangeFilter>,
    state: tauri::State<AppState>,
) -> Result<DashboardStatsResponse, String> {
    state
        .read_dashboard(&token, &filter.unwrap_or_default())
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_analysis_section(token: String, filter: DateRangeFilter, section: String, state: tauri::State<AppState>) -> Result<serde_json::Value, String> {
    state.with_report_reader(&token, |conn| analytics::analysis_section(conn, &filter, &section))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_analysis(
    token: String,
    filter: Option<DateRangeFilter>,
    state: tauri::State<AppState>,
) -> Result<AnalysisResponse, String> {
    state
        .with_report_reader(&token, |conn| analytics::get_analysis(conn, &filter.unwrap_or_default()))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_analysis_overview(
    token: String,
    filter: Option<DateRangeFilter>,
    state: tauri::State<AppState>,
) -> Result<crate::models::AnalysisOverviewResponse, String> {
    state
        .with_report_reader(&token, |conn| {
            analytics::get_analysis_overview(conn, &filter.unwrap_or_default())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_sales_trends(
    token: String,
    granularity: String,
    state: tauri::State<AppState>,
) -> Result<SalesTrendsResponse, String> {
    state
        .with_report_reader(&token, |conn| analytics::get_sales_trends(conn, &granularity))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_trial_balance(
    token: String,
    as_of_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::TrialBalanceResponse, String> {
    state
        .with_report_reader(&token, |conn| accounting::get_trial_balance(conn, as_of_date.as_deref()))
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// ATTACHMENTS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_store_attachment_base64(
    token: String,
    filename: String,
    base64_data: String,
    keep_original: Option<bool>,
    app: tauri::AppHandle,
) -> Result<AttachmentInfo, String> {
    let state = app.state::<AppState>();
    state.with_conn(|conn| {
        auth::require_session(conn, &token)?;
        storage::store_attachment_from_base64(conn, &state.paths, &filename, &base64_data, keep_original.unwrap_or(false))
    })
    .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_attachment_preview(
    token: String,
    attachment_id: String,
    prefer_thumbnail: Option<bool>,
    state: tauri::State<AppState>,
) -> Result<AttachmentPreviewResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            storage::get_attachment_preview(
                conn,
                &state.paths,
                &attachment_id,
                prefer_thumbnail.unwrap_or(false),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_resolve_attachment_path(
    token: String,
    attachment_id: String,
    state: tauri::State<AppState>,
) -> Result<String, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let p = storage::resolve_attachment_path(conn, &state.paths, &attachment_id)?;
            Ok(p.to_string_lossy().to_string())
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// BACKUP, RESTORE, DIAGNOSTICS & SHORTCUTS
// ═══════════════════════════════════════════════════════════════════════════

fn report_backup_phase(
    app: &tauri::AppHandle,
    operation: &'static str,
    started: std::time::Instant,
    phase: &'static str,
) {
    if let Err(error) = app.emit("hisab-backup-progress", serde_json::json!({
        "operation": operation, "phase": phase, "elapsedMs": started.elapsed().as_millis()
    })) {
        tracing::debug!(%error, "Backup phase could not be delivered to the window");
    }
}

#[tauri::command]
fn cmd_create_backup(
    token: String,
    custom_dir: Option<String>,
    label: Option<String>,
    state: tauri::State<AppState>,
    app: tauri::AppHandle,
) -> Result<BackupEntry, String> {
    let started = std::time::Instant::now();
    let phase = |stage| report_backup_phase(&app, "backup", started, stage);
    phase("Waiting for backup access");
    let _maintenance = state.maintenance_lock.lock()
        .map_err(|_| AppError::Internal("Maintenance lock poisoned".into()).to_ipc_string())?;
    let _backup = state.backup_lock.lock()
        .map_err(|_| AppError::Internal("Backup lock poisoned".into()).to_ipc_string())?;
    state.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    let dir_path = custom_dir.as_deref().map(str::trim)
        .filter(|s| !s.is_empty()).map(PathBuf::from);
    let source = state.open_snapshot_source().map_err(|e| e.to_ipc_string())?;
    let entry = backup::create_backup_with_progress(
        &source,
        &state.paths,
        dir_path.as_deref(),
        label.as_deref().unwrap_or("manual"),
        true,
        &phase,
    ).map_err(|e| e.to_ipc_string())?;
    let is_managed_dir = dir_path.as_deref().map(|p|
        std::fs::canonicalize(p).ok() == std::fs::canonicalize(&state.paths.backups_dir).ok()
    ).unwrap_or(true);
    if is_managed_dir {
        phase("Checking backup retention");
        if let Err(error) = backup::enforce_managed_retention(&state.paths) {
            tracing::warn!(%error, "Backup was published but retention could not complete");
        }
    }
    Ok(entry)
}

#[tauri::command]
fn cmd_list_backups(
    token: String,
    custom_dir: Option<String>,
    state: tauri::State<AppState>,
) -> Result<Vec<BackupEntry>, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    let dir_path = custom_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mut entries =
        backup::list_recent_backups(&state.paths, dir_path.as_deref(), 3).map_err(|e| e.to_ipc_string())?;
    entries.truncate(3);
    Ok(entries)
}

#[tauri::command]
fn cmd_list_pre_restores(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<PreRestoreEntry>, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    let mut entries = backup::list_pre_restores(&state.paths).map_err(|e| e.to_ipc_string())?;
    entries.truncate(3);
    Ok(entries)
}

#[tauri::command]
fn cmd_validate_and_restore_backup(
    token: Option<String>,
    backup_path: String,
    password: Option<String>,
    confirm_text: Option<String>,
    allow_pre_cleanup_restore: Option<bool>,
    state: tauri::State<AppState>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let started = std::time::Instant::now();
    let phase = |stage| report_backup_phase(&app, "restore", started, stage);
    phase("Authorizing restore");
    if confirm_text.as_deref().map(str::trim) != Some("RESTORE") {
        return Err(error::AppError::Validation(
            "Type RESTORE in uppercase to confirm restoring this backup".into(),
        )
        .to_ipc_string());
    }
    let integrity_ok = *state.db_integrity_ok.lock().map_err(|_| "Lock poisoned")?;
    let mut active_gen = 0i64;
    if integrity_ok {
        let tok = token.unwrap_or_default();
        let pw = password.unwrap_or_default();
        active_gen = state
            .with_conn(|conn| {
                let account_id = auth::require_session(conn, &tok)?;
                auth::verify_account_password(conn, &account_id, pw)?;
                services::data_management::get_cleanup_generation(conn)
            })
            .map_err(|e| e.to_ipc_string())?;
    }
    let folder = PathBuf::from(backup_path.trim());
    let is_pre_restore = !folder.join("manifest.json").exists()
        && folder
            .file_name()
            .map(|n| n.to_string_lossy().starts_with("pre_restore_"))
            .unwrap_or(false);
    if !is_pre_restore && active_gen > 0 && !allow_pre_cleanup_restore.unwrap_or(false) {
        let bkp_gen = backup::read_backup_cleanup_generation(&folder).map_err(|e| e.to_ipc_string())?;
        if bkp_gen < active_gen {
            return Err(error::AppError::Conflict(format!(
                "This backup belongs to an older pre-cleanup generation (backup gen {}, active gen {}). Restoring it would reintroduce permanently deleted records. Explicitly confirm pre-cleanup restore or use a sanitized post-cleanup backup.",
                bkp_gen, active_gen
            ))
            .to_ipc_string());
        }
    }
    let pre_dir = if is_pre_restore {
        let stage_dir = state
            .paths
            .backups_dir
            .join(format!(".hisab-pre-restore-stage-{}", uuid::Uuid::new_v4()));
        let res = (|| -> error::AppResult<PathBuf> {
            let verified = backup::stage_pre_restore_backup(&state.paths, &folder, &stage_dir)?;
            if active_gen > 0 && !allow_pre_cleanup_restore.unwrap_or(false) {
                let staged_db = verified.join("hisab.db");
                if staged_db.exists() {
                    let conn = rusqlite::Connection::open_with_flags(
                        &staged_db,
                        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                    )?;
                    let pre_gen = services::data_management::get_cleanup_generation(&conn)?;
                    if pre_gen < active_gen {
                        return Err(error::AppError::Conflict(format!(
                            "This pre-restore snapshot belongs to an older pre-cleanup generation (snapshot gen {}, active gen {}). Restoring it would reintroduce permanently deleted records.",
                            pre_gen, active_gen
                        )));
                    }
                }
            }
            state.restore_local_backup_with_progress(&verified, &phase)
        })();
        let _ = std::fs::remove_dir_all(&stage_dir);
        let pre = res.map_err(|e| e.to_ipc_string())?;
        if let Ok(_bkp_guard) = state.backup_lock.lock() {
            let _ = backup::enforce_managed_retention(&state.paths);
        }
        pre
    } else {
        state
            .restore_local_backup_with_progress(&folder, &phase)
            .map_err(|e| e.to_ipc_string())?
    };
    Ok(pre_dir.to_string_lossy().to_string())
}

#[tauri::command]
fn cmd_get_diagnostics(
    token: String,
    state: tauri::State<AppState>,
) -> Result<DiagnosticsResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::get_diagnostics(conn, &state.paths)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_system_health_summary(
    token: String,
    state: tauri::State<AppState>,
) -> Result<SystemHealthSummary, String> {
    state
        .read_system_health(&token)
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_run_system_integrity_check(
    token: String,
    state: tauri::State<AppState>,
) -> Result<SystemIntegrityReport, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            system_health::run_system_integrity_check(conn, &state.paths)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_shortcuts(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<shortcuts::ShortcutBinding>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            shortcuts::get_shortcuts(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_save_shortcuts(
    token: String,
    updates: Vec<shortcuts::UpdateShortcutInput>,
    state: tauri::State<AppState>,
) -> Result<Vec<shortcuts::ShortcutBinding>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            shortcuts::save_shortcuts(conn, updates)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reset_shortcuts(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<shortcuts::ShortcutBinding>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            shortcuts::reset_shortcuts(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_db_instance_info(
    token: String,
    state: tauri::State<AppState>,
) -> Result<serde_json::Value, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let id = db::get_db_instance_id(conn)?;
            Ok(serde_json::json!({
                "dbInstanceId": id,
                "appVersion": env!("CARGO_PKG_VERSION"),
                "appName": "Hisab",
            }))
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// EXPORTS & INVOICES
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_next_invoice_number(
    token: String,
    state: tauri::State<AppState>,
) -> Result<String, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::get_next_invoice_number(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_generate_invoice_pdf(
    token: String,
    input: GenerateInvoiceInput,
    state: tauri::State<AppState>,
) -> Result<(ExportResult, InvoiceRecord), String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited.to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::generate_invoice_pdf(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_generate_linked_invoice_pdf(
    token: String,
    input: GenerateLinkedInvoiceInput,
    expected_revision: i64,
    expected_total: i64,
    state: tauri::State<AppState>,
) -> Result<(ExportResult, InvoiceRecord), String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited.to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::generate_linked_invoice_checked(conn, input, Some(expected_total), Some(expected_revision))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_invoices(
    token: String,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<Vec<InvoiceRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::list_invoices(conn, limit.unwrap_or(50))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_invoices_paginated(
    token: String,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<InvoiceRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::list_invoices_paginated(conn, page.unwrap_or(1), limit.unwrap_or(50))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_invoice_pdf(
    token: String,
    invoice_id: String,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited.to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::get_invoice_pdf(conn, &invoice_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_full_json(
    token: String,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited
        .to_ipc_string());
    };
    state
        .with_report_reader(&token, |conn| {
            housekeeping::ensure_disk_space(
                &state.paths.data_dir,
                8 * 1024 * 1024,
                "generating full JSON export",
            )?;
            exports::export_full_json(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

macro_rules! report_export_cmd {
    ($fn_name:ident, $arg:ident : $arg_ty:ty, $handler:path) => {
        #[tauri::command]
        fn $fn_name(
            token: String,
            $arg: $arg_ty,
            state: tauri::State<AppState>,
        ) -> Result<ExportResult, String> {
            let Ok(_export_guard) = state.export_lock.try_lock() else {
                return Err(AppError::RateLimited
                .to_ipc_string());
            };
            state
                .with_report_reader(&token, |conn| {
                    housekeeping::ensure_disk_space(
                        &state.paths.data_dir,
                        8 * 1024 * 1024,
                        "generating report export",
                    )?;
                    $handler(conn, &$arg)
                })
                .map_err(|e| e.to_ipc_string())
        }
    };
}

report_export_cmd!(cmd_export_customers_xlsx, filter: CustomerListFilter, exports::export_customers_xlsx);
report_export_cmd!(cmd_export_customers_pdf, filter: CustomerListFilter, exports::export_customers_pdf);
report_export_cmd!(cmd_export_transactions_xlsx, filter: TransactionFilter, exports::export_transactions_xlsx);
report_export_cmd!(cmd_export_transactions_pdf, filter: TransactionFilter, exports::export_transactions_pdf);
report_export_cmd!(cmd_export_customer_history_xlsx, filter: CustomerHistoryExportFilter, customer_export::export_customer_history_xlsx);
report_export_cmd!(cmd_export_customer_history_pdf, filter: CustomerHistoryExportFilter, customer_export::export_customer_history_pdf);
report_export_cmd!(cmd_export_sales_register_xlsx, filter: TransactionFilter, report_exports::export_sales_register_xlsx);
report_export_cmd!(cmd_export_sales_register_pdf, filter: TransactionFilter, report_exports::export_sales_register_pdf);
report_export_cmd!(cmd_export_payments_register_xlsx, filter: TransactionFilter, report_exports::export_payments_register_xlsx);
report_export_cmd!(cmd_export_payments_register_pdf, filter: TransactionFilter, report_exports::export_payments_register_pdf);
report_export_cmd!(cmd_export_expenses_register_xlsx, filter: ExpenseFilter, report_exports::export_expenses_register_xlsx);
report_export_cmd!(cmd_export_expenses_register_pdf, filter: ExpenseFilter, report_exports::export_expenses_register_pdf);
report_export_cmd!(cmd_export_analysis_xlsx, input: AnalysisExportInput, report_exports::export_analysis_xlsx);
report_export_cmd!(cmd_export_analysis_pdf, input: AnalysisExportInput, report_exports::export_analysis_pdf);

#[tauri::command]
fn cmd_export_payroll_register_pdf(
    token: String,
    month: Option<String>,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited
        .to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            housekeeping::ensure_disk_space(
                &state.paths.data_dir,
                8 * 1024 * 1024,
                "generating payroll PDF export",
            )?;
            report_exports::export_payroll_register_pdf(conn, month.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_payroll_register_xlsx(
    token: String,
    month: Option<String>,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited
        .to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            housekeeping::ensure_disk_space(
                &state.paths.data_dir,
                8 * 1024 * 1024,
                "generating payroll Excel export",
            )?;
            report_exports::export_payroll_register_xlsx(conn, month.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_worker_statement_pdf(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited
        .to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            housekeeping::ensure_disk_space(
                &state.paths.data_dir,
                8 * 1024 * 1024,
                "generating worker PDF export",
            )?;
            report_exports::export_worker_statement_pdf(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_worker_statement_xlsx(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    let Ok(_export_guard) = state.export_lock.try_lock() else {
        return Err(AppError::RateLimited
        .to_ipc_string());
    };
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            housekeeping::ensure_disk_space(
                &state.paths.data_dir,
                8 * 1024 * 1024,
                "generating worker Excel export",
            )?;
            report_exports::export_worker_statement_xlsx(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

fn resolve_app_downloads_dir(
    app: &tauri::AppHandle,
    state: &AppState,
) -> error::AppResult<PathBuf> {
    use tauri::Manager;
    downloads::resolve_downloads_dir(app.path().download_dir().ok(), &state.paths.data_dir)
}

#[tauri::command]
fn cmd_export_customer_history_download(
    token: String,
    filter: CustomerHistoryExportFilter,
    kind: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<SaveDownloadResult, String> {
    let export = || -> error::AppResult<SaveDownloadResult> {
        use std::io::Write;
        let _export_guard = state.export_lock.try_lock().map_err(|_| AppError::RateLimited)?;
        let data = state.with_report_reader(&token, |conn| {
            customer_export::build_customer_history_report(conn, &filter)
        })?;
        let dir = resolve_app_downloads_dir(&app, &state)?;
        std::fs::create_dir_all(&dir)?;
        housekeeping::ensure_disk_space(&dir, 8 * 1024 * 1024, "generating customer statement")?;
        let mut staged = tempfile::Builder::new().prefix(".hisab-report-").tempfile_in(&dir)?;
        let (filename, mime, signature): (_, _, &[u8]) = match kind.as_str() {
            "pdf" => {
                let (filename, bytes) = customer_export::render_customer_history_pdf(&data);
                staged.as_file_mut().write_all(&bytes)?;
                (filename, "application/pdf", b"%PDF-")
            }
            "xlsx" => {
                let (filename, mut workbook) = customer_export::build_customer_history_workbook(&data)?;
                workbook.save_to_writer(staged.as_file_mut())
                    .map_err(|e| AppError::Storage(format!("XLSX generation failed: {e}")))?;
                (filename, customer_export::XLSX_MIME, b"PK\x03\x04")
            }
            _ => return Err(AppError::Validation("Unsupported customer statement format".into())),
        };
        let size = downloads::seal_staged_download(&mut staged, signature)?;
        // Only the final atomic publication and history update use the writer.
        // Reauthorize here to avoid publishing a pre-restore snapshot afterward.
        state.with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (actual, path) = downloads::publish_staged_download(staged, &dir, &filename)?;
            let result = downloads::register_published_download(conn, actual, &path, mime, size);
            if result.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            result
        })
    };
    export().map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_save_and_register_download(
    token: String,
    filename: String,
    mime_type: String,
    data_b64: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<SaveDownloadResult, String> {
    let save = || -> error::AppResult<SaveDownloadResult> {
        state.with_report_reader(&token, |_| Ok(()))?;
        let dir = resolve_app_downloads_dir(&app, &state)?;
        let filename = downloads::sanitize_export_filename(&filename)?;
        let (staged, size) = downloads::stage_encoded_download(&dir, &data_b64)?;
        state.with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (actual, path) = downloads::publish_staged_download(staged, &dir, &filename)?;
            let result = downloads::register_published_download(conn, actual, &path, &mime_type, size);
            if result.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            result
        })
    };
    save().map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_recent_downloads(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<DownloadEntry>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            downloads::list_recent_downloads(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_clear_download_history(
    token: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            downloads::clear_download_history(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_open_downloaded_file(
    token: String,
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_report_reader(&token, |conn| {
            let dir = resolve_app_downloads_dir(&app, &state)?;
            downloads::open_downloaded_file(conn, &dir, &id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_show_downloaded_file_in_folder(
    token: String,
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_report_reader(&token, |conn| {
            let dir = resolve_app_downloads_dir(&app, &state)?;
            downloads::show_downloaded_file_in_folder(conn, &dir, &id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_open_downloads_folder(
    token: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let dir = resolve_app_downloads_dir(&app, &state)?;
            downloads::open_downloads_folder(&dir)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_copy_downloaded_file_to_clipboard(
    token: String,
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_report_reader(&token, |conn| {
            let dir = resolve_app_downloads_dir(&app, &state)?;
            downloads::copy_downloaded_file_to_clipboard(conn, &dir, &id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// CLOUD BACKUP & DISASTER RECOVERY
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_cloud_overview(
    token: String,
    state: tauri::State<AppState>,
) -> Result<cloud::CloudBackupOverview, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::get_cloud_overview(&state).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_cloud_storage_usage(
    token: String,
    refresh_remote: Option<bool>,
    app: tauri::AppHandle,
) -> Result<cloud::CloudStorageUsageView, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::get_cloud_storage_usage(&st, refresh_remote.unwrap_or(false))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_cloud_settings(
    token: String,
    input: cloud::UpdateCloudSettingsInput,
    state: tauri::State<AppState>,
) -> Result<cloud::CloudBackupOverview, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::update_cloud_settings(&state, input).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_set_cloud_recovery_password(
    token: String,
    password: String,
    state: tauri::State<AppState>,
) -> Result<cloud::CloudBackupOverview, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::set_recovery_password(&state, password).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_verify_cloud_recovery_password(
    token: String,
    password: String,
    state: tauri::State<AppState>,
) -> Result<bool, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            cloud::sync::verify_stored_recovery_password(conn, &password)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_connect_google_drive(
    token: String,
    client_id: String,
    client_secret: Option<String>,
    endpoint_override: Option<String>,
    app: tauri::AppHandle,
) -> Result<cloud::CloudBackupOverview, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::connect_google_drive_oauth(&st, client_id, client_secret, endpoint_override)
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_disconnect_google_drive(
    token: String,
    state: tauri::State<AppState>,
) -> Result<cloud::CloudBackupOverview, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::disconnect_google_drive(&state).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_save_and_test_r2(
    token: String,
    input: cloud::SaveR2ConfigInput,
    app: tauri::AppHandle,
) -> Result<cloud::CloudBackupOverview, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::save_and_test_r2_config(&st, input).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_disconnect_r2(
    token: String,
    state: tauri::State<AppState>,
) -> Result<cloud::CloudBackupOverview, String> {
    state
        .with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::disconnect_r2(&state).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_run_cloud_backup_now(
    token: String,
    providers: Option<Vec<cloud::CloudProviderKind>>,
    app: tauri::AppHandle,
) -> Result<cloud::CloudSyncRunResult, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::run_cloud_sync(&st, true, providers, "manual")
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_discover_cloud_backups(
    token: String,
    provider: cloud::CloudProviderKind,
    r2_override: Option<cloud::SaveR2ConfigInput>,
    all_businesses: Option<bool>,
    app: tauri::AppHandle,
) -> Result<Vec<cloud::CloudRemoteBackup>, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    cloud::sync::discover_cloud_backups(&st, provider, r2_override, all_businesses.unwrap_or(false))
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_restore_from_cloud(
    token: String,
    provider: cloud::CloudProviderKind,
    backup: cloud::CloudRemoteBackup,
    recovery_password: String,
    pin: String,
    confirm_text: String,
    r2_override: Option<cloud::SaveR2ConfigInput>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| {
        let account_id = auth::require_session(conn, &token)?;
        auth::verify_account_password(conn, &account_id, pin)
    })
    .map_err(|e| e.to_ipc_string())?;
    cloud::sync::restore_from_cloud_backup(
        &st,
        provider,
        backup,
        &recovery_password,
        &confirm_text,
        r2_override,
    )
    .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_login_connect_google_drive(
    client_id: String,
    client_secret: Option<String>,
    endpoint_override: Option<String>,
    app: tauri::AppHandle,
) -> Result<cloud::google_drive::GoogleQuotaInfoSer, String> {
    let st = app.state::<AppState>();
    if !cloud::sync::is_fresh_or_damaged_for_login_recovery(&st) {
        return Err(error::AppError::Unauthorized.to_ipc_string());
    }
    let info = cloud::google_drive::run_oauth_pkce_flow(
        st.secrets.as_ref(),
        &client_id,
        client_secret.as_deref(),
        &endpoint_override.unwrap_or_default(),
    )
    .map_err(|e| e.to_ipc_string())?;
    Ok(cloud::google_drive::GoogleQuotaInfoSer { email: info.email })
}

#[tauri::command]
fn cmd_login_discover_cloud_backups(
    provider: cloud::CloudProviderKind,
    google_client_id: Option<String>,
    google_endpoint_override: Option<String>,
    r2_config: Option<cloud::SaveR2ConfigInput>,
    app: tauri::AppHandle,
) -> Result<Vec<cloud::CloudRemoteBackup>, String> {
    let st = app.state::<AppState>();
    if !cloud::sync::is_fresh_or_damaged_for_login_recovery(&st) {
        return Err(error::AppError::Unauthorized.to_ipc_string());
    }
    match provider {
        cloud::CloudProviderKind::GoogleDrive => cloud::google_drive::list_managed_backups(
            st.secrets.as_ref(),
            &google_client_id.unwrap_or_default(),
            &google_endpoint_override.unwrap_or_default(),
            None,
            None,
        )
        .map_err(|e| e.to_ipc_string()),
        cloud::CloudProviderKind::CloudflareR2 => {
            cloud::sync::discover_cloud_backups(&st, provider, r2_config, true)
                .map_err(|e| e.to_ipc_string())
        }
    }
}

#[tauri::command]
fn cmd_login_restore_from_cloud(
    provider: cloud::CloudProviderKind,
    backup: cloud::CloudRemoteBackup,
    recovery_password: String,
    confirm_text: String,
    google_client_id: Option<String>,
    google_endpoint_override: Option<String>,
    r2_config: Option<cloud::SaveR2ConfigInput>,
    app: tauri::AppHandle,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    if !cloud::sync::is_fresh_or_damaged_for_login_recovery(&st) {
        return Err(error::AppError::Unauthorized.to_ipc_string());
    }
    if matches!(provider, cloud::CloudProviderKind::GoogleDrive) {
        if let Some(cid) = google_client_id.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = st.with_conn(|conn| {
                conn.execute(
                    "UPDATE cloud_backup_settings SET google_client_id = ?1, google_endpoint_override = ?2 WHERE id = 1",
                    rusqlite::params![cid.trim(), google_endpoint_override.as_deref().unwrap_or("")],
                )?;
                Ok(())
            });
        }
    }
    cloud::sync::restore_from_cloud_backup(
        &st,
        provider,
        backup,
        &recovery_password,
        &confirm_text,
        r2_config,
    )
    .map_err(|e| e.to_ipc_string())
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ReplaceSanitizedBackupsResult {
    local: backup::SanitizedLocalBackupResult,
    cloud: Option<cloud::sync::SanitizedCloudBackupResult>,
}

#[tauri::command]
fn cmd_get_data_management_overview(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::data_management::DataManagementOverview, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::data_management::get_data_management_overview(conn, &state.paths)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_customer_data_status(
    token: String,
    customer_id: String,
    state: tauri::State<AppState>,
) -> Result<services::data_management::CustomerDataStatus, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::data_management::get_customer_data_status(conn, &customer_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_toggle_customer_legal_hold(
    token: String,
    customer_id: String,
    legal_hold: bool,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::data_management::toggle_customer_legal_hold(
                conn,
                &customer_id,
                legal_hold,
                reason.as_deref().unwrap_or(""),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_preview_data_cleanup(
    token: String,
    request: services::data_management::CleanupPreviewRequest,
    state: tauri::State<AppState>,
) -> Result<services::data_management::CleanupPreviewResult, String> {
    preview_data_cleanup_inner(&state, &token, &request).map_err(|e| e.to_ipc_string())
}

fn preview_data_cleanup_inner(
    state: &AppState,
    token: &str,
    request: &services::data_management::CleanupPreviewRequest,
) -> error::AppResult<services::data_management::CleanupPreviewResult> {
    #[cfg(feature = "qa-instrumentation")]
    let trace_stage = {
        let started = std::time::Instant::now();
        move |stage: &'static str| {
            crate::qa_trace::event(serde_json::json!({
                "kind": "cleanup_preview_stage", "stage": stage,
                "elapsed_us": started.elapsed().as_micros(),
            }));
        }
    };
    state.with_report_reader(token, |conn| {
        #[cfg(feature = "qa-instrumentation")]
        trace_stage("reader_authorized");
        let preview = services::data_management::prepare_cleanup_preview(conn, request)?;
        #[cfg(feature = "qa-instrumentation")]
        trace_stage("scope_ready");

        // The report reader keeps restore from replacing the database while
        // SQLite serializes this short preview write with financial writes.
        let mut connection = db::open_existing_connection(&state.paths.db_path)?;
        let write = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        #[cfg(feature = "qa-instrumentation")]
        trace_stage("writer_transaction_started");
        auth::require_session(&write, token)?;
        services::data_management::persist_cleanup_preview(&write, request, &preview)?;
        write.commit()?;
        #[cfg(feature = "qa-instrumentation")]
        trace_stage("preview_persisted");
        Ok(preview)
    })
}

fn execute_data_cleanup_inner(
    state: &AppState,
    token: &str,
    request: services::data_management::CleanupExecuteRequest,
    progress: impl Fn(&'static str),
) -> Result<services::data_management::CleanupExecuteResult, String> {
    // Keep irreversible deletion serialized with snapshot backup and restore.
    let _maintenance = match state.maintenance_lock.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::WouldBlock) => {
            let reader = state.open_snapshot_source().map_err(|e| e.to_ipc_string())?;
            auth::require_read_session(&reader, token).map_err(|e| e.to_ipc_string())?;
            return Err(AppError::Conflict(
                "Backup, restore or maintenance is in progress. Wait for it to finish, then refresh the cleanup preview.".into(),
            ).to_ipc_string());
        }
        Err(std::sync::TryLockError::Poisoned(_)) => {
            return Err(AppError::Internal("Maintenance lock poisoned".into()).to_ipc_string());
        }
    };
    state
        .with_conn(|conn| {
            let account_id = auth::require_session(conn, token)?;
            services::data_management::execute_cleanup_with_progress(
                conn, &state.paths, &account_id, request, progress,
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_execute_data_cleanup(
    token: String,
    request: services::data_management::CleanupExecuteRequest,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
    webview: tauri::Webview,
    app: tauri::AppHandle,
) -> Result<services::data_management::CleanupExecuteResult, String> {
    let state = app.state::<AppState>();
    let progress = progress.map(|id| id.channel_on::<_, &'static str>(webview));
    let result = execute_data_cleanup_inner(&state, &token, request, |stage| {
        if let Some(channel) = &progress {
            let _ = channel.send(stage);
        }
    })?;
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app_clone.state::<AppState>();
        if let Err(err) = services::maintenance::run_pending_maintenance(&st) {
            tracing::warn!("Background automatic maintenance warning: {err}");
        }
    });
    Ok(result)
}

#[tauri::command]
fn cmd_get_maintenance_status(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::maintenance::MaintenanceStatusView, String> {
    state
        .with_authorized_reader(&token, services::maintenance::get_maintenance_status)
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_retry_maintenance(
    token: String,
    app: tauri::AppHandle,
) -> Result<services::maintenance::MaintenanceStatusView, String> {
    let st = app.state::<AppState>();
    st.with_conn(|conn| auth::require_session(conn, &token))
        .map_err(|e| e.to_ipc_string())?;
    services::maintenance::run_pending_maintenance(&st).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_clean_unnecessary_files(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::housekeeping::HousekeepingSummary, String> {
    let _guard = state.backup_lock.try_lock().map_err(|_| "Backup or recovery busy. Retry cleanup later.")?;
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::housekeeping::clean_unnecessary_files(conn, &state.paths)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_optimize_database(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::housekeeping::OptimizeDbResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            Ok(())
        })
        .map_err(|e| e.to_ipc_string())?;
    services::housekeeping::optimize_database(&state).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_replace_backups_with_sanitized(
    token: String,
    pin: String,
    include_cloud: Option<bool>,
    app: tauri::AppHandle,
) -> Result<ReplaceSanitizedBackupsResult, String> {
    use tauri::Manager;
    let st = app.state::<AppState>();
    let local = st
        .with_conn(|conn| {
            let account_id = auth::require_session(conn, &token)?;
            auth::verify_account_password(conn, &account_id, pin)?;
            backup::replace_local_backups_with_sanitized(conn, &st.paths)
        })
        .map_err(|e| e.to_ipc_string())?;

    let cloud = if include_cloud.unwrap_or(true) {
        let res = cloud::sync::replace_cloud_backups_with_sanitized(&st)
            .map_err(|e| e.to_ipc_string())?;
        Some(res)
    } else {
        None
    };

    Ok(ReplaceSanitizedBackupsResult { local, cloud })
}

#[tauri::command]
fn cmd_get_retention_policy(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::retention_policy::RetentionPolicySnapshot, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::retention_policy::get_retention_policy_snapshot(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_worker_data_status(
    token: String,
    labour_id: String,
    state: tauri::State<AppState>,
) -> Result<services::data_management::WorkerDataStatus, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::data_management::get_worker_data_status(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_toggle_worker_legal_hold(
    token: String,
    labour_id: String,
    legal_hold: bool,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::data_management::toggle_worker_legal_hold(
                conn,
                &labour_id,
                legal_hold,
                reason.as_deref().unwrap_or(""),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_check_attachment_duplicates(
    token: String,
    data_b64: String,
    state: tauri::State<AppState>,
) -> Result<Vec<storage::AttachmentDuplicateHit>, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_b64.trim())
        .map_err(|e| error::AppError::Validation(format!("Invalid base64: {e}")).to_ipc_string())?;
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            storage::check_attachment_duplicates(conn, &bytes)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_check_duplicate_payment(
    token: String,
    customer_id: String,
    amount_paise: i64,
    tx_date: String,
    reference_no: Option<String>,
    attachment_id: Option<String>,
    exclude_tx_id: Option<String>,
    state: tauri::State<AppState>,
) -> Result<storage::DuplicatePaymentCheckResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            storage::find_duplicate_payment_candidates_excluding(
                conn,
                &customer_id,
                amount_paise,
                &tx_date,
                reference_no.as_deref().unwrap_or(""),
                attachment_id.as_deref(),
                exclude_tx_id.as_deref(),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_run_maintenance_scheduler(
    token: String,
    state: tauri::State<AppState>,
) -> Result<services::housekeeping::MaintenanceSchedulerReport, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            services::housekeeping::run_due_maintenance_tasks(conn, &state.paths)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// APP ENTRY POINT
// ═══════════════════════════════════════════════════════════════════════════

pub fn run() {
    let startup_started = std::time::Instant::now();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let (startup_data_dir, _) = match single_instance::resolve_startup_data_dir() {
        Ok(dirs) => dirs,
        Err(err) => {
            single_instance::append_startup_log(
                None,
                &format!("Startup data directory resolution failed: {err}"),
            );
            single_instance::show_startup_error_dialog(
                "Hisab Startup Error",
                &format!("Could not prepare Hisab data folder:\n{err}"),
            );
            return;
        }
    };

    single_instance::install_startup_panic_hook(startup_data_dir.clone());
    single_instance::append_startup_log(
        Some(&startup_data_dir),
        &format!("Launching Hisab Desktop v{}", env!("CARGO_PKG_VERSION")),
    );

    let guard = match single_instance::acquire_or_focus_existing::<
        Box<dyn Fn() + Send + Sync>,
    >(&startup_data_dir)
    {
        Ok(single_instance::InstanceAcquireResult::Acquired(g)) => g,
        Ok(single_instance::InstanceAcquireResult::FocusedExisting { .. }) => {
            return;
        }
        Err(err) => {
            let msg = format!("{err}");
            single_instance::append_startup_log(
                Some(&startup_data_dir),
                &format!("Single-instance acquisition failed: {msg}"),
            );
            single_instance::show_startup_error_dialog(
                "Hisab Already Running or Busy",
                &format!(
                    "{msg}\n\nLog file: {}",
                    single_instance::startup_log_path(Some(&startup_data_dir)).display()
                ),
            );
            return;
        }
    };

    let guard_slot: std::sync::Arc<
        std::sync::Mutex<Option<single_instance::SingleInstanceGuard<Box<dyn Fn() + Send + Sync>>>>,
    > = std::sync::Arc::new(std::sync::Mutex::new(Some(guard)));
    let setup_guard_slot = std::sync::Arc::clone(&guard_slot);
    let setup_data_dir = startup_data_dir.clone();
    let exit_data_dir = startup_data_dir.clone();

    let app_build = tauri::Builder::default()
        .setup(move |app| {
            use tauri::Manager;
            let runtime_default_dir = app.path().app_local_data_dir().ok();
            let env_data_dir = std::env::var("HISAB_DATA_DIR").ok();
            let data_dir = match env_data_dir {
                Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
                _ if state::is_fail_closed_isolation_enabled() => {
                    return Err(
                        "Fail-closed isolation active: HISAB_DATA_DIR must be explicitly set and non-empty"
                            .into(),
                    );
                }
                _ => runtime_default_dir
                    .clone()
                    .unwrap_or_else(|| setup_data_dir.clone()),
            };
            state::ensure_isolated_data_dir(&data_dir, runtime_default_dir.as_deref())
                .map_err(|e| format!("Failed isolation check: {e}"))?;
            #[cfg(feature = "qa-instrumentation")]
            qa_trace::initialize(&data_dir)?;
            let backend_started = std::time::Instant::now();
            let mut state = AppState::initialize_for_desktop(data_dir.clone()).map_err(|e| {
                single_instance::append_startup_log(
                    Some(&data_dir),
                    &format!("AppState::initialize failed: {e}"),
                );
                format!("Failed to initialize backend state: {e}")
            })?;
            let progress_app = app.handle().clone();
            state.cloud_progress = Some(Box::new(move |operation, phase| {
                if let Err(error) = progress_app.emit("hisab-cloud-progress", serde_json::json!({
                    "operation": operation, "phase": phase
                })) {
                    tracing::debug!(%error, "Cloud phase could not be delivered");
                }
            }));
            let backend_ms = backend_started.elapsed().as_millis();
            app.manage(state);
            app.manage(command_dispatch::CommandDispatch::new()?);

            // Wire window focus handler for secondary single-instance launches
            if let Ok(slot) = setup_guard_slot.lock() {
                if let Some(ref g) = *slot {
                    let focus_app = app.handle().clone();
                    g.set_focus_handler(Box::new(move || {
                        if let Some(win) = focus_app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }));
                }
            }

            // Build main WebView2 window with per-dataset directory isolation and bounded lock recovery
            let win_cfg = app
                .config()
                .app
                .windows
                .first()
                .cloned()
                .ok_or_else(|| "Missing main window configuration in tauri.conf.json".to_string())?;
            let wv_dir = single_instance::resolve_webview_data_dir(&data_dir);
            let _ = std::fs::create_dir_all(&wv_dir);
            let webview_started = std::time::Instant::now();
            let mut last_win_err: Option<String> = None;
            let mut created_win = None;
            for attempt in 0..24u32 {
                match tauri::WebviewWindowBuilder::from_config(app.handle(), &win_cfg)
                    .map_err(|e| e.to_string())
                    .and_then(|b| b.data_directory(wv_dir.clone()).build().map_err(|e| e.to_string()))
                {
                    Ok(win) => {
                        created_win = Some(win);
                        break;
                    }
                    Err(err_str) => {
                        let transient = single_instance::is_webview_lock_conflict(&err_str);
                        single_instance::append_startup_log(
                            Some(&data_dir),
                            &format!(
                                "Webview window creation attempt {} failed (transient={}): {}",
                                attempt + 1,
                                transient,
                                err_str
                            ),
                        );
                        last_win_err = Some(err_str);
                        if !transient || attempt == 23 {
                            break;
                        }
                        let backoff_ms = (120 + (attempt as u64) * 30).min(350);
                        std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
                    }
                }
            }
            if created_win.is_none() {
                let err_msg = last_win_err.unwrap_or_else(|| "Unknown WebView creation failure".into());
                return Err(format!(
                    "Unable to open Hisab application window (WebView2 data folder {} may still be shutting down): {}",
                    wv_dir.display(),
                    err_msg
                )
                .into());
            }
            single_instance::append_startup_log(
                Some(&data_dir),
                &format!(
                    "Startup readiness: backend={backend_ms}ms webview={}ms total={}ms",
                    webview_started.elapsed().as_millis(),
                    startup_started.elapsed().as_millis()
                ),
            );

            let maint_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                use tauri::Manager;
                let st = maint_handle.state::<AppState>();
                if let Err(error) = st.run_startup_backup_maintenance() {
                    tracing::warn!(%error, "Startup backup maintenance could not finish");
                }
                if let Err(err) = services::maintenance::run_pending_maintenance(&st) {
                    tracing::warn!("Startup resumable maintenance warning: {err}");
                }
            });

            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let mut last_optimize: Option<std::time::Instant> = None;
                let mut last_retention: Option<std::time::Instant> = None;
                loop {
                    use tauri::Manager;
                    let st = app_handle.state::<AppState>();
                    if last_retention.is_none_or(|last| last.elapsed().as_secs() >= 3600) {
                        st.run_payroll_retention_if_due();
                        last_retention = Some(std::time::Instant::now());
                    }
                    st.run_auto_backup_if_due();
                    if last_optimize.is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(86400))
                        && st.optimize_query_planner()
                    {
                        last_optimize = Some(std::time::Instant::now());
                    }
                    std::thread::sleep(std::time::Duration::from_secs(60));
                }
            });

            let cloud_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(8));
                use tauri::Manager;
                {
                    let st = cloud_handle.state::<AppState>();
                    cloud::sync::run_scheduled_cloud_sync_if_due(&st.paths, &st, "startup");
                }
                loop {
                    // Check every 5 minutes for overdue 24h schedule OR pending connectivity recovery retry
                    std::thread::sleep(std::time::Duration::from_secs(300));
                    let st = cloud_handle.state::<AppState>();
                    cloud::sync::run_scheduled_cloud_sync_if_due(&st.paths, &st, "scheduler");
                }
            });
            Ok(())
        })
        .invoke_handler(move |invoke: tauri::ipc::Invoke<tauri::Wry>| {
            #[cfg(feature = "qa-instrumentation")]
            qa_trace::event(serde_json::json!({"kind":"ipc_received","command":invoke.message.command()}));
            macro_rules! dispatch_hisab_commands {
                ($($command:ident),+ $(,)?) => {{
                    let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool =
                        tauri::generate_handler![$($command),+];
                    match invoke.message.command() {
                        "cmd_health_check" => handler(invoke),
                        $(stringify!($command))|+ => {
                            let app = invoke.message.webview().app_handle().clone();
                            app.state::<command_dispatch::CommandDispatch>().enqueue(invoke, handler);
                            true
                        }
                        _ => false,
                    }
                }};
            }
            dispatch_hisab_commands![
                cmd_health_check,
                cmd_login,
                cmd_logout,
                cmd_auth_status,
                cmd_change_password,
                cmd_daily_skill,
                cmd_get_business_profile,
                cmd_update_business_profile,
                cmd_list_product_catalog,
                cmd_upsert_product_catalog,
                cmd_list_customers,
                cmd_create_customer,
                cmd_update_customer,
                cmd_invoice_sale,
                cmd_get_customer_detail,
                cmd_get_customer_workspace,
                cmd_post_sale,
                cmd_update_sale,
                cmd_create_adjustment,
                cmd_reverse_transaction,
                cmd_create_payment,
                cmd_update_payment,
                cmd_get_entry_activity,
                cmd_list_transactions,
                cmd_list_sales_register,
                cmd_list_payments,
                cmd_attach_receipt,
                cmd_list_expense_categories,
                cmd_create_expense_category,
                cmd_create_expense,
                cmd_mark_expense_paid,
                cmd_list_expenses,
                cmd_reverse_expense,
                cmd_get_labour_list,
                cmd_get_labour_summary,
                cmd_mark_attendance,
                cmd_create_labour_staff,
                cmd_update_labour_staff,
                cmd_archive_labour_staff,
                cmd_pay_labour,
                cmd_list_labour_payments,
                cmd_add_labour_advance_entry,
                cmd_list_labour_advance_entries,
                cmd_get_payroll_register,
                cmd_get_attendance_for_date,
                cmd_set_worker_wage_rate,
                cmd_get_worker_payroll_detail,
                cmd_reverse_labour_payment,
                cmd_reverse_labour_advance,
                cmd_get_dashboard_stats,
                cmd_analysis_section,
                cmd_get_analysis,
                cmd_get_analysis_overview,
                cmd_get_sales_trends,
                cmd_get_trial_balance,
                cmd_store_attachment_base64,
                cmd_get_attachment_preview,
                cmd_resolve_attachment_path,
                cmd_create_backup,
                cmd_list_backups,
                cmd_list_pre_restores,
                cmd_validate_and_restore_backup,
                cmd_get_diagnostics,
                cmd_get_system_health_summary,
                cmd_run_system_integrity_check,
                cmd_get_shortcuts,
                cmd_save_shortcuts,
                cmd_reset_shortcuts,
                cmd_get_db_instance_info,
                cmd_get_next_invoice_number,
                cmd_generate_invoice_pdf,
                cmd_generate_linked_invoice_pdf,
                cmd_list_invoices,
                cmd_list_invoices_paginated,
                cmd_get_invoice_pdf,
                cmd_export_full_json,
                cmd_export_customers_xlsx,
                cmd_export_customers_pdf,
                cmd_export_transactions_xlsx,
                cmd_export_transactions_pdf,
                cmd_export_customer_history_xlsx,
                cmd_export_customer_history_pdf,
                cmd_export_customer_history_download,
                cmd_export_sales_register_xlsx,
                cmd_export_sales_register_pdf,
                cmd_export_payments_register_xlsx,
                cmd_export_payments_register_pdf,
                cmd_export_expenses_register_xlsx,
                cmd_export_expenses_register_pdf,
                cmd_export_payroll_register_xlsx,
                cmd_export_payroll_register_pdf,
                cmd_export_worker_statement_xlsx,
                cmd_export_worker_statement_pdf,
                cmd_export_analysis_xlsx,
                cmd_export_analysis_pdf,
                cmd_get_cloud_overview,
                cmd_get_cloud_storage_usage,
                cmd_update_cloud_settings,
                cmd_set_cloud_recovery_password,
                cmd_verify_cloud_recovery_password,
                cmd_connect_google_drive,
                cmd_disconnect_google_drive,
                cmd_save_and_test_r2,
                cmd_disconnect_r2,
                cmd_run_cloud_backup_now,
                cmd_discover_cloud_backups,
                cmd_restore_from_cloud,
                cmd_login_connect_google_drive,
                cmd_login_discover_cloud_backups,
                cmd_login_restore_from_cloud,
                cmd_get_data_management_overview,
                cmd_get_customer_data_status,
                cmd_toggle_customer_legal_hold,
                cmd_preview_data_cleanup,
                cmd_execute_data_cleanup,
                cmd_clean_unnecessary_files,
                cmd_optimize_database,
                cmd_replace_backups_with_sanitized,
                cmd_get_retention_policy,
                cmd_get_worker_data_status,
                cmd_toggle_worker_legal_hold,
                cmd_check_attachment_duplicates,
                cmd_check_duplicate_payment,
                cmd_run_maintenance_scheduler,
                cmd_get_maintenance_status,
                cmd_retry_maintenance,
                cmd_save_and_register_download,
                cmd_list_recent_downloads,
                cmd_clear_download_history,
                cmd_open_downloaded_file,
                cmd_show_downloaded_file_in_folder,
                cmd_open_downloads_folder,
                cmd_copy_downloaded_file_to_clipboard,
            ]
        })
        .build(tauri::generate_context!());

    let app = match app_build {
        Ok(a) => a,
        Err(err) => {
            let msg = format!(
                "Hisab failed to start cleanly:\n{err}\n\nStartup log: {}",
                single_instance::startup_log_path(Some(&exit_data_dir)).display()
            );
            single_instance::append_startup_log(Some(&exit_data_dir), &msg);
            if let Ok(mut slot) = guard_slot.lock() {
                if let Some(mut g) = slot.take() {
                    g.shutdown();
                }
            }
            single_instance::show_startup_error_dialog("Hisab Startup Error", &msg);
            return;
        }
    };

    let exit_guard_slot = std::sync::Arc::clone(&guard_slot);
    let shutting_down = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    app.run(move |app_handle, event| {
        use std::sync::atomic::Ordering;
        match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if shutting_down.load(Ordering::Acquire) == 2 {
                    return;
                }
                api.prevent_exit();
                if shutting_down.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    let handle = app_handle.clone();
                    let status = shutting_down.clone();
                    std::thread::spawn(move || {
                        handle.state::<command_dispatch::CommandDispatch>().drain();
                        if let Some(st) = handle.try_state::<AppState>() {
                            cloud::sync::run_scheduled_cloud_sync_if_due(&st.paths, &st, "shutdown");
                            st.checkpoint_wal_truncate();
                        }
                        status.store(2, Ordering::Release);
                        handle.exit(code.unwrap_or(0));
                    });
                }
            }
            tauri::RunEvent::Exit => {
                single_instance::append_startup_log(Some(&exit_data_dir), "Clean application exit");
                if let Ok(mut slot) = exit_guard_slot.lock() {
                    if let Some(mut g) = slot.take() {
                        g.shutdown();
                    }
                }
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod restore_fault_tests;

#[cfg(test)]
mod crash_recovery_tests;

#[cfg(test)]
mod privileged_command_tests {
    use super::*;
    use crate::cloud::secrets::MemorySecretStore;
    use crate::services::data_management::{CleanupExecuteRequest, CONFIRMATION_PHRASE};
    use std::sync::Arc;

    #[test]
    fn authorized_customer_command_returns_validation_for_out_of_range_opening() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            temp.path().to_owned(),
            Arc::new(MemorySecretStore::new()),
        ).unwrap();
        let password = "synthetic-ipc-fixture";
        let token = state.with_conn(|conn| {
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [auth::hash_password(password)?],
            )?;
            Ok(auth::login(conn, "business", password.into())?.token)
        }).unwrap();
        let app = tauri::test::mock_app();
        app.manage(state);
        let error = cmd_create_customer(token, CreateCustomerInput {
            name: "Synthetic IPC party".into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: Some(i64::MIN),
            opening_date: Some("2026-04-01".into()),
        }, None, app.state()).unwrap_err();
        let error: serde_json::Value = serde_json::from_str(&error).unwrap();
        assert_eq!(error["code"], "VALIDATION_ERROR");
        let count = app.state::<AppState>().with_conn(|conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM customers", [], |row| row.get::<_, i64>(0))?)
        }).unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn cleanup_reports_busy_maintenance_without_waiting_for_the_preview_to_expire() {
        let temp = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::initialize_with_secrets(
            temp.path().to_owned(), Arc::new(MemorySecretStore::new()),
        ).unwrap());
        let password = "synthetic-maintenance-test";
        let token = state.with_conn(|conn| {
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [auth::hash_password(password)?],
            )?;
            Ok(auth::login(conn, "business", password.into())?.token)
        }).unwrap();
        let maintenance = state.maintenance_lock.lock().unwrap();
        let (send, received) = std::sync::mpsc::channel();
        let worker_state = state.clone();
        let worker = std::thread::spawn(move || {
            let result = execute_data_cleanup_inner(&worker_state, &token, CleanupExecuteRequest {
                preview_id: "unused-test-preview".into(), pin: "unused-test-pin".into(),
                confirmation_phrase: CONFIRMATION_PHRASE.into(), acknowledge_backup_copies: true,
            }, |_| {});
            send.send(result).unwrap();
        });
        let response = received.recv_timeout(std::time::Duration::from_secs(2));
        drop(maintenance);
        worker.join().unwrap();
        let error = response.expect("cleanup blocked on maintenance").unwrap_err();
        let payload: serde_json::Value = serde_json::from_str(&error).unwrap();
        assert_eq!(payload["code"], "CONFLICT");
        assert!(payload["message"].as_str().unwrap().contains("refresh the cleanup preview"));
    }

    #[test]
    fn cleanup_preview_completes_while_the_primary_connection_is_reading() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            temp.path().to_owned(),
            Arc::new(MemorySecretStore::new()),
        ).unwrap();
        let password = "synthetic-preview-test";
        let (token, customer_id) = state.with_conn(|conn| {
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [auth::hash_password(password)?],
            )?;
            let token = auth::login(conn, "business", password.into())?.token;
            let customer = customers::create_customer(conn, CreateCustomerInput {
                name: "Synthetic preview party".into(),
                phone: None,
                business_name: None,
                gst_number: None,
                address: None,
                notes: None,
                opening_balance_paise: None,
                opening_date: None,
            })?;
            Ok((token, customer.id))
        }).unwrap();
        let request = services::data_management::CleanupPreviewRequest {
            operation: "RESET_CUSTOMER_WITH_BALANCE".into(),
            customer_id: Some(customer_id),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        };
        let (send, receive) = std::sync::mpsc::channel();
        let result = std::thread::scope(|scope| {
            let state = &state;
            let primary = state.conn.lock().unwrap();
            let read_transaction = primary.as_ref().unwrap().unchecked_transaction().unwrap();
            let _: i64 = read_transaction
                .query_row("SELECT COUNT(*) FROM customers", [], |row| row.get(0)).unwrap();
            scope.spawn(move || send.send(preview_data_cleanup_inner(state, &token, &request)).unwrap());
            let result = receive.recv_timeout(std::time::Duration::from_secs(2));
            read_transaction.commit().unwrap();
            drop(primary);
            result
        });
        let preview = result.expect("preview waited for a dashboard reader").unwrap();
        state.with_conn(|conn| {
            let stored: String = conn.query_row(
                "SELECT snapshot_hash FROM data_cleanup_previews WHERE preview_id = ?1",
                [&preview.preview_id],
                |row| row.get(0),
            )?;
            assert_eq!(stored, preview.snapshot_hash);
            let audit_count: i64 = conn.query_row("SELECT COUNT(*) FROM data_cleanup_audit", [], |row| row.get(0))?;
            assert_eq!(audit_count, 0);
            Ok(())
        }).unwrap();
    }

    #[test]
    fn command_handlers_reject_unauthenticated_cleanup_and_payment_confirmation() {
        let temp = tempfile::tempdir().unwrap();
        let state = AppState::initialize_with_secrets(
            temp.path().to_owned(), Arc::new(MemorySecretStore::new()),
        ).unwrap();
        let app = tauri::test::mock_app();
        app.manage(state);
        let cleanup = execute_data_cleanup_inner(app.state::<AppState>().inner(), "", CleanupExecuteRequest {
            preview_id: "unused-test-preview".into(), pin: "unused-test-pin".into(),
            confirmation_phrase: CONFIRMATION_PHRASE.into(), acknowledge_backup_copies: true,
        }, |_| {}).unwrap_err();
        let payment = cmd_create_payment(String::new(), CreatePaymentInput {
            customer_id: "unused-test-party".into(), payment_type: "received".into(),
            payment_method: "cash".into(), amount_paise: 100, reference_no: "".into(),
            date: None, notes: None, receipt_attachment_id: None, idempotency_key: "qa-unauthenticated".into(),
            allow_duplicate: true,
        }, app.state()).unwrap_err();
        let list_dl = cmd_list_recent_downloads(String::new(), app.state()).unwrap_err();
        let clear_dl = cmd_clear_download_history(String::new(), app.state()).unwrap_err();
        for error in [cleanup, payment, list_dl, clear_dl] {
            let payload: serde_json::Value = serde_json::from_str(&error).unwrap();
            assert_eq!(payload["code"], "UNAUTHORIZED");
        }
        app.state::<AppState>().with_conn(|conn| {
            for query in ["SELECT COUNT(*) FROM data_cleanup_audit", "SELECT COUNT(*) FROM transactions"] {
                assert_eq!(conn.query_row(query, [], |row| row.get::<_, i64>(0))?, 0);
            }
            Ok(())
        }).unwrap();
    }
}
