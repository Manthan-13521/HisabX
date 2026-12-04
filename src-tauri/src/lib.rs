//! Tauri IPC command layer — all `#[tauri::command]` handlers for Hisab Desktop V1.0.0.

pub mod auth;
pub mod backup;
pub mod dataset_lock;
pub mod db;
pub mod error;
pub mod models;
pub mod services;
pub mod shortcuts;
pub mod state;
pub mod storage;

use crate::models::*;
use crate::services::engine::EngineResult;
use crate::services::{
    accounting, analytics, business, customer_export, customers, engine, expenses, exports,
    health, labour, ledger, product_catalog, report_exports,
};
use crate::state::AppState;
use std::path::PathBuf;
use tauri::Manager;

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

    if !ok {
        return Ok(AuthStatusResponse {
            authenticated: false,
            username: None,
            must_change_password: false,
            db_integrity_ok: false,
            db_integrity_error: err_msg,
            startup_warnings: warnings,
        });
    }

    state
        .with_conn(|conn| auth::auth_status(conn, token.as_deref(), ok, err_msg, warnings))
        .map_err(|e| e.to_ipc_string())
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
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::list_customers(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_customer(
    token: String,
    input: CreateCustomerInput,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::create_customer(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_customer(
    token: String,
    input: UpdateCustomerInput,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::update_customer(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_customer_detail(
    token: String,
    customer_id: String,
    state: tauri::State<AppState>,
) -> Result<CustomerDetailResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::get_customer_detail(conn, &customer_id)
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
fn cmd_list_transactions(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<TransactionRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::list_transactions(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_sales_register(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<SalesRegisterResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::list_sales_register(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_payments(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<PaymentsPageResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::list_payments_with_summary(conn, &filter)
        })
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
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            analytics::get_dashboard_stats(conn, &filter.unwrap_or_default())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_analysis(
    token: String,
    filter: Option<DateRangeFilter>,
    state: tauri::State<AppState>,
) -> Result<AnalysisResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            analytics::get_analysis(conn, &filter.unwrap_or_default())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_trial_balance(
    token: String,
    as_of_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::TrialBalanceResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_trial_balance(conn, as_of_date.as_deref())
        })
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
    state: tauri::State<AppState>,
) -> Result<AttachmentInfo, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            storage::store_attachment_from_base64(conn, &state.paths, &filename, &base64_data)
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

#[tauri::command]
fn cmd_create_backup(
    token: String,
    custom_dir: Option<String>,
    label: Option<String>,
    state: tauri::State<AppState>,
) -> Result<BackupEntry, String> {
    let _bkp_guard = state
        .backup_lock
        .lock()
        .map_err(|_| error::AppError::Internal("Backup lock poisoned".into()).to_ipc_string())?;
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let dir_path = custom_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let entry = backup::create_backup(
                conn,
                &state.paths,
                dir_path.as_deref(),
                label.as_deref().unwrap_or("manual"),
            )?;
            let is_managed_dir = dir_path
                .as_deref()
                .map(|p| {
                    std::fs::canonicalize(p).ok()
                        == std::fs::canonicalize(&state.paths.backups_dir).ok()
                })
                .unwrap_or(true);
            if is_managed_dir {
                let _ = backup::apply_backup_retention(&state.paths);
            }
            Ok(entry)
        })
        .map_err(|e| e.to_ipc_string())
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
        backup::list_backups(&state.paths, dir_path.as_deref()).map_err(|e| e.to_ipc_string())?;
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
    state: tauri::State<AppState>,
) -> Result<String, String> {
    if confirm_text.as_deref().map(str::trim) != Some("RESTORE") {
        return Err(error::AppError::Validation(
            "Type RESTORE in uppercase to confirm restoring this backup".into(),
        )
        .to_ipc_string());
    }
    let integrity_ok = *state.db_integrity_ok.lock().map_err(|_| "Lock poisoned")?;
    if integrity_ok {
        let tok = token.unwrap_or_default();
        let pw = password.unwrap_or_default();
        state
            .with_conn(|conn| {
                let account_id = auth::require_session(conn, &tok)?;
                auth::verify_account_password(conn, &account_id, pw)
            })
            .map_err(|e| e.to_ipc_string())?;
    }
    let folder = PathBuf::from(backup_path.trim());
    let is_pre_restore = !folder.join("manifest.json").exists()
        && folder
            .file_name()
            .map(|n| n.to_string_lossy().starts_with("pre_restore_"))
            .unwrap_or(false);
    let pre_dir = if is_pre_restore {
        let stage_dir = state
            .paths
            .backups_dir
            .join(format!(".hisab-pre-restore-stage-{}", uuid::Uuid::new_v4()));
        let res = (|| -> error::AppResult<PathBuf> {
            let verified = backup::stage_pre_restore_backup(&state.paths, &folder, &stage_dir)?;
            state.restore_from_backup_folder(&verified)
        })();
        let _ = std::fs::remove_dir_all(&stage_dir);
        let pre = res.map_err(|e| e.to_ipc_string())?;
        if let Ok(_bkp_guard) = state.backup_lock.lock() {
            let _ = backup::enforce_managed_retention(&state.paths);
        }
        pre
    } else {
        state
            .restore_from_backup_folder(&folder)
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
    state: tauri::State<AppState>,
) -> Result<(ExportResult, InvoiceRecord), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::generate_linked_invoice_pdf(conn, input)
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
fn cmd_get_invoice_pdf(
    token: String,
    invoice_id: String,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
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
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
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
            state
                .with_conn(|conn| {
                    auth::require_session(conn, &token)?;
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
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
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
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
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
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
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
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            report_exports::export_worker_statement_xlsx(conn, &labour_id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// APP ENTRY POINT
// ═══════════════════════════════════════════════════════════════════════════

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    tauri::Builder::default()
        .setup(|app| {
            let data_dir = match std::env::var("HISAB_DATA_DIR") {
                Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
                _ => app
                    .path()
                    .app_local_data_dir()
                    .map_err(|e| format!("Failed to resolve local data dir: {e}"))?,
            };
            let state = AppState::initialize(data_dir)
                .map_err(|e| format!("Failed to initialize backend state: {e}"))?;
            app.manage(state);

            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                loop {
                    use tauri::Manager;
                    let st = app_handle.state::<AppState>();
                    st.run_auto_backup_if_due();
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmd_health_check,
            cmd_login,
            cmd_logout,
            cmd_auth_status,
            cmd_change_password,
            cmd_get_business_profile,
            cmd_update_business_profile,
            cmd_list_product_catalog,
            cmd_upsert_product_catalog,
            cmd_list_customers,
            cmd_create_customer,
            cmd_update_customer,
            cmd_get_customer_detail,
            cmd_post_sale,
            cmd_create_adjustment,
            cmd_reverse_transaction,
            cmd_create_payment,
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
            cmd_get_dashboard_stats,
            cmd_get_analysis,
            cmd_get_trial_balance,
            cmd_store_attachment_base64,
            cmd_get_attachment_preview,
            cmd_resolve_attachment_path,
            cmd_create_backup,
            cmd_list_backups,
            cmd_list_pre_restores,
            cmd_validate_and_restore_backup,
            cmd_get_diagnostics,
            cmd_get_shortcuts,
            cmd_save_shortcuts,
            cmd_reset_shortcuts,
            cmd_get_db_instance_info,
            cmd_get_next_invoice_number,
            cmd_generate_invoice_pdf,
            cmd_generate_linked_invoice_pdf,
            cmd_list_invoices,
            cmd_get_invoice_pdf,
            cmd_export_full_json,
            cmd_export_customers_xlsx,
            cmd_export_customers_pdf,
            cmd_export_transactions_xlsx,
            cmd_export_transactions_pdf,
            cmd_export_customer_history_xlsx,
            cmd_export_customer_history_pdf,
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
        ])
        .build(tauri::generate_context!())
        .expect("error while building Hisab Desktop")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                use tauri::Manager;
                let st = app_handle.state::<AppState>();
                st.checkpoint_wal_truncate();
            }
        });
}

#[cfg(test)]
mod restore_fault_tests;
