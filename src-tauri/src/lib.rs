//! Tauri IPC command layer — all `#[tauri::command]` handlers for AquaSync Business Desktop V1.

pub mod auth;
pub mod backup;
pub mod db;
pub mod dataset_lock;
pub mod error;
pub mod models;
pub mod proposals;
pub mod services;
pub mod shortcuts;
pub mod state;
pub mod storage;

use crate::models::*;
use crate::services::{
    accounting, analytics, business, cost_analysis, customer_export, customers, engine, expenses,
    exports, health, inventory, labour, ledger, manufacturing, orders, parse_tx_date, planning,
    pricing, report_exports, stock_verify,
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
// BUSINESS PROFILE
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
// LEDGER — SALES & PAYMENTS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_create_sale(
    token: String,
    input: CreateSaleInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (tx, _) = ledger::create_sale(conn, input)?;
            Ok(tx)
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
fn cmd_list_payments(
    token: String,
    customer_id: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<PaymentsPageResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            ledger::list_payments_with_summary(
                conn,
                customer_id.as_deref(),
                page.unwrap_or(1),
                limit.unwrap_or(25),
            )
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
            ledger::attach_receipt_to_transaction(conn, &tx_id, &attachment_id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// INVENTORY
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_inventory(
    token: String,
    search: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<InventoryPageResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::get_inventory_page(conn, search.as_deref(), page, limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_inventory_item(
    token: String,
    input: CreateStockItemInput,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::create_inventory_item(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_inventory_item(
    token: String,
    input: UpdateStockItemInput,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::update_inventory_item(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_stock_in(
    token: String,
    input: StockMovementInput,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::stock_in(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_stock_out(
    token: String,
    input: StockMovementInput,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::stock_out(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_movement_history(
    token: String,
    item_id: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<InventoryMovementRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::get_movement_history(conn, item_id.as_deref(), page, limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_archive_inventory_item(
    token: String,
    item_id: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::archive_inventory_item(conn, &item_id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// LABOUR & VEHICLES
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
) -> Result<(), String> {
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
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::pay_labour(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_advance(
    token: String,
    input: UpdateAdvanceInput,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::update_advance(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_vehicles(token: String, state: tauri::State<AppState>) -> Result<Vec<VehicleRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::list_vehicles(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_vehicle(
    token: String,
    input: CreateVehicleInput,
    state: tauri::State<AppState>,
) -> Result<VehicleRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::create_vehicle(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_delete_vehicle(
    token: String,
    vehicle_id: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::delete_vehicle(conn, &vehicle_id)
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// ANALYTICS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_get_dashboard_stats(
    token: String,
    state: tauri::State<AppState>,
) -> Result<DashboardStatsResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            analytics::get_dashboard_stats(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_advanced_analytics(
    token: String,
    timeframe: Option<String>,
    state: tauri::State<AppState>,
) -> Result<AdvancedAnalyticsResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            analytics::get_advanced_analytics(conn, timeframe.as_deref().unwrap_or("30d"))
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
// BACKUP & DIAGNOSTICS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_create_backup(
    token: String,
    custom_dir: Option<String>,
    label: Option<String>,
    state: tauri::State<AppState>,
) -> Result<BackupEntry, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let dir_path = custom_dir
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            backup::create_backup(
                conn,
                &state.paths,
                dir_path.as_deref(),
                label.as_deref().unwrap_or("manual"),
            )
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
    backup::list_backups(&state.paths, dir_path.as_deref()).map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_validate_and_restore_backup(
    token: Option<String>,
    backup_path: String,
    state: tauri::State<AppState>,
) -> Result<String, String> {
    // Allow restore if authenticated OR if DB is currently corrupted (emergency recovery flow)
    let integrity_ok = *state.db_integrity_ok.lock().map_err(|_| "Lock poisoned")?;
    if integrity_ok {
        let tok = token.unwrap_or_default();
        state
            .with_conn(|conn| auth::require_session(conn, &tok))
            .map_err(|e| e.to_ipc_string())?;
    }
    let folder = PathBuf::from(backup_path.trim());
    let pre_dir = state
        .restore_from_backup_folder(&folder)
        .map_err(|e| e.to_ipc_string())?;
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
            let db_size_bytes = std::fs::metadata(&state.paths.db_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let wal_size_bytes = std::fs::metadata(state.paths.db_dir.join("aquasync.db-wal"))
                .map(|m| m.len())
                .unwrap_or(0);

            let (attachment_count, attachment_bytes): (i64, i64) = conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0) FROM attachments WHERE status = 'COMMITTED'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;

            let mut missing_attachments = Vec::new();
            let mut stmt = conn.prepare(
                "SELECT original_filename, relative_path FROM attachments WHERE status = 'COMMITTED'",
            )?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            for (orig, rel) in rows {
                let p = state.paths.attachments_dir.join(&rel);
                if !p.exists() {
                    missing_attachments.push(orig);
                }
            }

            let quarantined_files = std::fs::read_dir(&state.paths.quarantine_dir)
                .map(|rd| rd.flatten().filter(|e| e.path().is_file()).count())
                .unwrap_or(0);

            let db_integrity_ok = db::verify_db_integrity(conn).is_ok();
            let foreign_key_ok = db::verify_foreign_keys(conn).unwrap_or(false);
            let customer_balance_mismatches = customers::count_balance_mismatches(conn)?;
            let schema_version: i64 = conn
                .query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))
                .unwrap_or(0);

            Ok(DiagnosticsResponse {
                data_dir: state.paths.data_dir.to_string_lossy().to_string(),
                db_path: state.paths.db_path.to_string_lossy().to_string(),
                db_size_bytes,
                wal_size_bytes,
                attachment_count,
                attachment_bytes: attachment_bytes.max(0) as u64,
                missing_attachments,
                quarantined_files,
                db_integrity_ok,
                foreign_key_ok,
                customer_balance_mismatches,
                schema_version,
                app_version: env!("CARGO_PKG_VERSION").to_string(),
            })
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// EXPORTS & INVOICES
// ═══════════════════════════════════════════════════════════════════════════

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
fn cmd_export_customers_xlsx(
    token: String,
    filter: CustomerListFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::export_customers_xlsx(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_customers_pdf(
    token: String,
    filter: CustomerListFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::export_customers_pdf(conn, &filter)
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

#[tauri::command]
fn cmd_export_transactions_xlsx(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::export_transactions_xlsx(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_transactions_pdf(
    token: String,
    filter: TransactionFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            exports::export_transactions_pdf(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_customer_history_xlsx(
    token: String,
    filter: CustomerHistoryExportFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customer_export::export_customer_history_xlsx(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_customer_history_pdf(
    token: String,
    filter: CustomerHistoryExportFilter,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customer_export::export_customer_history_pdf(conn, &filter)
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

report_export_cmd!(cmd_export_suppliers_xlsx, filter: CustomerListFilter, report_exports::export_suppliers_xlsx);
report_export_cmd!(cmd_export_suppliers_pdf, filter: CustomerListFilter, report_exports::export_suppliers_pdf);
report_export_cmd!(cmd_export_supplier_history_xlsx, filter: SupplierHistoryExportFilter, report_exports::export_supplier_history_xlsx);
report_export_cmd!(cmd_export_supplier_history_pdf, filter: SupplierHistoryExportFilter, report_exports::export_supplier_history_pdf);
report_export_cmd!(cmd_export_sales_register_xlsx, filter: TransactionFilter, report_exports::export_sales_register_xlsx);
report_export_cmd!(cmd_export_sales_register_pdf, filter: TransactionFilter, report_exports::export_sales_register_pdf);
report_export_cmd!(cmd_export_purchases_register_xlsx, filter: TransactionFilter, report_exports::export_purchases_register_xlsx);
report_export_cmd!(cmd_export_purchases_register_pdf, filter: TransactionFilter, report_exports::export_purchases_register_pdf);
report_export_cmd!(cmd_export_payments_register_xlsx, filter: TransactionFilter, report_exports::export_payments_register_xlsx);
report_export_cmd!(cmd_export_payments_register_pdf, filter: TransactionFilter, report_exports::export_payments_register_pdf);
report_export_cmd!(cmd_export_inventory_summary_xlsx, filter: InventoryExportFilter, report_exports::export_inventory_summary_xlsx);
report_export_cmd!(cmd_export_inventory_summary_pdf, filter: InventoryExportFilter, report_exports::export_inventory_summary_pdf);
report_export_cmd!(cmd_export_inventory_movements_xlsx, filter: InventoryMovementExportFilter, report_exports::export_inventory_movements_xlsx);
report_export_cmd!(cmd_export_inventory_movements_pdf, filter: InventoryMovementExportFilter, report_exports::export_inventory_movements_pdf);
report_export_cmd!(cmd_export_accounting_xlsx, input: AccountingExportInput, report_exports::export_accounting_xlsx);
report_export_cmd!(cmd_export_accounting_pdf, input: AccountingExportInput, report_exports::export_accounting_pdf);
report_export_cmd!(cmd_export_orders_xlsx, filter: OrdersExportFilter, report_exports::export_orders_xlsx);
report_export_cmd!(cmd_export_orders_pdf, filter: OrdersExportFilter, report_exports::export_orders_pdf);
report_export_cmd!(cmd_export_returns_xlsx, filter: ReturnsExportFilter, report_exports::export_returns_xlsx);
report_export_cmd!(cmd_export_returns_pdf, filter: ReturnsExportFilter, report_exports::export_returns_pdf);
report_export_cmd!(cmd_export_analytics_xlsx, timeframe: String, report_exports::export_analytics_xlsx);
report_export_cmd!(cmd_export_analytics_pdf, timeframe: String, report_exports::export_analytics_pdf);

// ═══════════════════════════════════════════════════════════════════════════
// V1.1 AI PROPOSALS, OWNER APPROVALS, AUDIT & KEYBOARD SHORTCUTS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_list_proposal_batches(
    token: String,
    status: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<proposals::ProposalBatchSummary>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            proposals::list_proposal_batches(conn, status.as_deref(), page, limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_proposal_batch(
    token: String,
    batch_id: String,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalBatchDetail, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            proposals::get_proposal_batch(conn, &batch_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_verify_or_edit_proposal_item(
    token: String,
    batch_id: String,
    item_id: String,
    updated_operation: Option<serde_json::Value>,
    mark_verified: bool,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalBatchDetail, String> {
    state
        .with_conn(|conn| {
            let owner_id = auth::require_owner_approval_session(conn, &token)?;
            proposals::verify_or_edit_proposal_item(
                conn,
                &owner_id,
                &batch_id,
                &item_id,
                updated_operation,
                mark_verified,
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_approve_proposal_batch(
    token: String,
    batch_id: String,
    item_ids: Option<Vec<String>>,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalApprovalRecord, String> {
    state
        .with_conn(|conn| {
            let owner_id = auth::require_owner_approval_session(conn, &token)?;
            proposals::approve_proposal_batch(conn, &owner_id, &batch_id, item_ids)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_apply_proposal_batch(
    token: String,
    batch_id: String,
    approval_id: Option<String>,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalReceipt, String> {
    let paths = state.paths.clone();
    state
        .with_conn(|conn| {
            let _owner_id = auth::require_owner_approval_session(conn, &token)?;
            proposals::apply_approved_batch(
                conn,
                &paths,
                &batch_id,
                approval_id.as_deref(),
                "desktop-ui",
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_approve_and_apply_proposal_batch(
    token: String,
    batch_id: String,
    item_ids: Option<Vec<String>>,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalReceipt, String> {
    let paths = state.paths.clone();
    state
        .with_conn(|conn| {
            let owner_id = auth::require_owner_approval_session(conn, &token)?;
            let app = proposals::approve_proposal_batch(conn, &owner_id, &batch_id, item_ids)?;
            proposals::apply_approved_batch(conn, &paths, &batch_id, Some(&app.id), "desktop-ui")
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reject_proposal(
    token: String,
    batch_id: String,
    item_id: Option<String>,
    reason: Option<String>,
    state: tauri::State<AppState>,
) -> Result<proposals::ProposalBatchDetail, String> {
    state
        .with_conn(|conn| {
            let owner_id = auth::require_owner_approval_session(conn, &token)?;
            proposals::reject_proposal(
                conn,
                &owner_id,
                &batch_id,
                item_id.as_deref(),
                reason.as_deref().unwrap_or("Rejected by owner"),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_ai_audit_events(
    token: String,
    batch_id: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<proposals::AiAuditEventRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            proposals::list_ai_audit_events(conn, batch_id.as_deref(), page, limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_agent_sessions(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<auth::AgentSessionView>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            auth::list_active_agent_sessions(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_revoke_all_agent_sessions(
    token: String,
    state: tauri::State<AppState>,
) -> Result<usize, String> {
    state
        .with_conn(|conn| {
            auth::require_owner_approval_session(conn, &token)?;
            auth::revoke_all_agent_sessions(conn)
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
            auth::require_owner_approval_session(conn, &token)?;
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
            auth::require_owner_approval_session(conn, &token)?;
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
            }))
        })
        .map_err(|e| e.to_ipc_string())
}

// ═══════════════════════════════════════════════════════════════════════════
// V1.2 CONNECTED BUSINESS ENGINE, PURCHASES, SUPPLIERS, RETURNS & EXPENSES
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_list_parties(
    token: String,
    filter: CustomerListFilter,
    role_filter: Option<String>,
    state: tauri::State<AppState>,
) -> Result<PaginatedResponse<CustomerRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::list_parties(conn, &filter, role_filter.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_party(
    token: String,
    input: CreatePartyInput,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::create_party(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_party_role(
    token: String,
    input: UpdatePartyRoleInput,
    state: tauri::State<AppState>,
) -> Result<CustomerRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            customers::update_party_role(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_post_sale_v2(
    token: String,
    input: PostSaleV2Input,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::post_sale_v2(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_post_purchase(
    token: String,
    input: CreatePurchaseInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::post_purchase(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_post_sales_return(
    token: String,
    input: CreateSalesReturnInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::post_sales_return(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_post_purchase_return(
    token: String,
    input: CreatePurchaseReturnInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::post_purchase_return(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_pay_supplier(
    token: String,
    input: PaySupplierInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::pay_supplier(conn, input)?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_transaction(
    token: String,
    input: ReverseTransactionInput,
    state: tauri::State<AppState>,
) -> Result<TransactionRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let res = engine::reverse_transaction(
                conn,
                &input.original_tx_id,
                &input.reason,
                input.date,
                &input.idempotency_key,
            )?;
            ledger::get_transaction_by_id(conn, &res.tx_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_expense(
    token: String,
    expense_date: String,
    category: String,
    description: String,
    amount_paise: i64,
    payment_method: String,
    vendor_name: Option<String>,
    notes: Option<String>,
    state: tauri::State<AppState>,
) -> Result<expenses::ExpenseRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let (d, ms) = parse_tx_date(Some(&expense_date))?;
            expenses::create_expense(
                conn,
                expenses::CreateExpenseInput {
                    expense_date: d,
                    expense_date_epoch_ms: ms,
                    category: category.trim().to_uppercase(),
                    description: description.trim().to_string(),
                    amount_paise,
                    payment_method: payment_method.trim().to_lowercase(),
                    vendor_name: vendor_name.unwrap_or_default().trim().to_string(),
                    receipt_attachment_id: None,
                    notes: notes.unwrap_or_default().trim().to_string(),
                },
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_expenses(
    token: String,
    category: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<expenses::ExpenseListResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let s_ms = match start_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(s) => Some(crate::services::ist_start_of_day_epoch_ms(s)?),
                None => None,
            };
            let e_ms = match end_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(e) => Some(crate::services::ist_end_of_day_epoch_ms(e)?),
                None => None,
            };
            expenses::list_expenses(
                conn,
                category.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                s_ms,
                e_ms,
                page.unwrap_or(1),
                limit.unwrap_or(50),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_delete_expense(
    token: String,
    id: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            expenses::delete_expense(conn, &id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_inventory_item_v2(
    token: String,
    input: CreateStockItemV2Input,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::create_inventory_item_v2(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_inventory_item_v2(
    token: String,
    input: UpdateStockItemV2Input,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::update_inventory_item_v2(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_assign_legacy_opening_cost(
    token: String,
    input: AssignLegacyCostInput,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::assign_legacy_opening_cost(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_stock_in_v2(
    token: String,
    input: StockMovementV2Input,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::stock_in_v2(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_stock_out_v2(
    token: String,
    input: StockMovementV2Input,
    state: tauri::State<AppState>,
) -> Result<InventoryItemRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            inventory::stock_out_v2(conn, input)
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
    year_month: Option<String>,
    state: tauri::State<AppState>,
) -> Result<Vec<LabourAdvanceEntryRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            labour::list_labour_advance_entries(conn, labour_id.as_deref(), year_month.as_deref())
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

// ═══════════════════════════════════════════════════════════════════════════
// V1.3 — ACCOUNTING, MANUFACTURING, PRICE CONTEXT, ORDERS, STOCK VERIFY, HEALTH
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
fn cmd_list_accounts(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<accounting::AccountRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::list_accounts(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_account(
    token: String,
    input: accounting::CreateAccountInput,
    state: tauri::State<AppState>,
) -> Result<accounting::AccountRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::create_account(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_post_manual_journal(
    token: String,
    input: accounting::ManualJournalInput,
    state: tauri::State<AppState>,
) -> Result<String, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::post_manual_journal(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_day_book(
    token: String,
    filter: accounting::DayBookFilter,
    state: tauri::State<AppState>,
) -> Result<accounting::DayBookResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_day_book(conn, &filter)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_general_ledger(
    token: String,
    account_id: String,
    start_date: Option<String>,
    end_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::GeneralLedgerResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_general_ledger(conn, &account_id, start_date.as_deref(), end_date.as_deref())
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

#[tauri::command]
fn cmd_get_profit_and_loss(
    token: String,
    start_date: Option<String>,
    end_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::ProfitAndLossStatement, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_profit_and_loss(conn, start_date.as_deref(), end_date.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_balance_sheet(
    token: String,
    as_of_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::BalanceSheetStatement, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_balance_sheet(conn, as_of_date.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_cash_flow_statement(
    token: String,
    start_date: Option<String>,
    end_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<accounting::CashFlowStatement, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            accounting::get_cash_flow_statement(conn, start_date.as_deref(), end_date.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_bom(
    token: String,
    input: manufacturing::CreateBomInput,
    state: tauri::State<AppState>,
) -> Result<manufacturing::BomRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::create_bom(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_bom(
    token: String,
    input: manufacturing::UpdateBomInput,
    state: tauri::State<AppState>,
) -> Result<manufacturing::BomRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::update_bom(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_archive_bom(
    token: String,
    bom_id: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::archive_bom(conn, &bom_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_boms(
    token: String,
    include_inactive: Option<bool>,
    state: tauri::State<AppState>,
) -> Result<Vec<manufacturing::BomRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::list_boms(conn, include_inactive.unwrap_or(false))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_bom_detail(
    token: String,
    bom_id: String,
    state: tauri::State<AppState>,
) -> Result<manufacturing::BomRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::get_bom_detail(conn, &bom_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_check_bom_availability(
    token: String,
    bom_id: String,
    planned_qty_milli: i64,
    state: tauri::State<AppState>,
) -> Result<manufacturing::BomAvailabilityCheck, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::check_bom_availability(conn, &bom_id, planned_qty_milli)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_production_batch(
    token: String,
    input: manufacturing::CreateProductionBatchInput,
    state: tauri::State<AppState>,
) -> Result<manufacturing::ProductionBatchRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::create_production_batch(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_complete_production_batch(
    token: String,
    input: manufacturing::CompleteProductionBatchInput,
    state: tauri::State<AppState>,
) -> Result<manufacturing::ProductionBatchRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::complete_production_batch(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reverse_production_batch(
    token: String,
    batch_id: String,
    reason: String,
    state: tauri::State<AppState>,
) -> Result<manufacturing::ProductionBatchRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::reverse_production_batch(conn, &batch_id, &reason)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_production_batches(
    token: String,
    status_filter: Option<String>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<Vec<manufacturing::ProductionBatchRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::list_production_batches(conn, status_filter.as_deref(), limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_production_batch_detail(
    token: String,
    batch_id: String,
    state: tauri::State<AppState>,
) -> Result<manufacturing::ProductionBatchRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            manufacturing::get_production_batch_detail(conn, &batch_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_product_price_context(
    token: String,
    customer_id: Option<String>,
    item_id: String,
    state: tauri::State<AppState>,
) -> Result<pricing::ProductPriceContext, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            pricing::get_product_price_context(conn, customer_id.as_deref(), &item_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_order(
    token: String,
    input: orders::CreateOrderInput,
    state: tauri::State<AppState>,
) -> Result<orders::OrderRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::create_order(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_dispatch_order(
    token: String,
    input: orders::DispatchOrderInput,
    state: tauri::State<AppState>,
) -> Result<orders::OrderRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::dispatch_order(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_confirm_order_delivery(
    token: String,
    order_id: String,
    state: tauri::State<AppState>,
) -> Result<orders::OrderRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::confirm_order_delivery(conn, &order_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_cancel_order(
    token: String,
    input: orders::CancelOrderInput,
    state: tauri::State<AppState>,
) -> Result<orders::OrderRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::cancel_order(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_orders(
    token: String,
    status_filter: Option<String>,
    customer_id: Option<String>,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<Vec<orders::OrderRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::list_orders(conn, status_filter.as_deref(), customer_id.as_deref(), limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_order_detail(
    token: String,
    order_id: String,
    state: tauri::State<AppState>,
) -> Result<orders::OrderRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            orders::get_order_detail(conn, &order_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_stock_verification(
    token: String,
    input: stock_verify::CreateStockVerificationInput,
    state: tauri::State<AppState>,
) -> Result<stock_verify::StockVerificationRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            stock_verify::create_stock_verification(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_apply_stock_verification(
    token: String,
    verification_id: String,
    authorized_by_owner: bool,
    state: tauri::State<AppState>,
) -> Result<stock_verify::StockVerificationRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            stock_verify::apply_stock_verification(conn, &verification_id, authorized_by_owner)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_reject_stock_verification(
    token: String,
    verification_id: String,
    state: tauri::State<AppState>,
) -> Result<stock_verify::StockVerificationRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            stock_verify::reject_stock_verification(conn, &verification_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_stock_verifications(
    token: String,
    limit: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<Vec<stock_verify::StockVerificationRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            stock_verify::list_stock_verifications(conn, limit)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_stock_verification_detail(
    token: String,
    verification_id: String,
    state: tauri::State<AppState>,
) -> Result<stock_verify::StockVerificationRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            stock_verify::get_stock_verification_detail(conn, &verification_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_get_health_rules(
    token: String,
    state: tauri::State<AppState>,
) -> Result<health::HealthRulesConfig, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::get_health_rules(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_health_rules(
    token: String,
    input: health::UpdateHealthRulesInput,
    state: tauri::State<AppState>,
) -> Result<health::HealthRulesConfig, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::update_health_rules(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_run_business_health_scan(
    token: String,
    state: tauri::State<AppState>,
) -> Result<health::BusinessHealthScanResult, String> {
    let bdir = state.paths.backups_dir.clone();
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::run_business_health_scan(conn, Some(&bdir))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_run_quick_health_pulse(
    token: String,
    state: tauri::State<AppState>,
) -> Result<health::QuickHealthPulse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::run_quick_post_write_checks(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_health_issues(
    token: String,
    status_filter: Option<String>,
    state: tauri::State<AppState>,
) -> Result<Vec<health::BusinessHealthIssue>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::list_health_issues(conn, status_filter.as_deref())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_health_issue_status(
    token: String,
    issue_id: String,
    status: String,
    state: tauri::State<AppState>,
) -> Result<health::BusinessHealthIssue, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            health::update_health_issue_status(conn, &issue_id, &status)
        })
        .map_err(|e| e.to_ipc_string())
}

// ── V1.4 Cost Analysis, Profit Simulator & Purchase/Production Planning ──

#[tauri::command]
fn cmd_get_product_cost_analysis(
    token: String,
    item_id: String,
    start_date: Option<String>,
    end_date: Option<String>,
    state: tauri::State<AppState>,
) -> Result<cost_analysis::ProductCostAnalysisResponse, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            cost_analysis::get_product_cost_analysis(
                conn,
                &item_id,
                start_date.as_deref(),
                end_date.as_deref(),
            )
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_simulate_product_profit(
    token: String,
    input: cost_analysis::ProfitSimulationInput,
    state: tauri::State<AppState>,
) -> Result<cost_analysis::ProfitSimulationResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            cost_analysis::simulate_product_profit(input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_generate_purchase_and_production_plan(
    token: String,
    input: Option<planning::GeneratePlanInput>,
    state: tauri::State<AppState>,
) -> Result<planning::PlanningResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::generate_purchase_and_production_plan(conn, &input.unwrap_or_default())
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_check_plan_staleness(
    token: String,
    fingerprint: String,
    state: tauri::State<AppState>,
) -> Result<planning::PlanStalenessCheck, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::check_plan_staleness(conn, &fingerprint)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_incoming_supply(
    token: String,
    input: planning::CreateIncomingSupplyInput,
    state: tauri::State<AppState>,
) -> Result<planning::IncomingSupplyRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::create_incoming_supply(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_incoming_supplies(
    token: String,
    include_closed: Option<bool>,
    state: tauri::State<AppState>,
) -> Result<Vec<planning::IncomingSupplyRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::list_incoming_supplies(conn, include_closed.unwrap_or(false))
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_update_incoming_supply_status(
    token: String,
    id: String,
    status: String,
    received_qty_milli: Option<i64>,
    state: tauri::State<AppState>,
) -> Result<planning::IncomingSupplyRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::update_incoming_supply_status(conn, &id, &status, received_qty_milli)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_purchase_draft_from_plan(
    token: String,
    input: planning::CreatePurchaseDraftInput,
    state: tauri::State<AppState>,
) -> Result<planning::PurchaseDraftRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::create_purchase_draft_from_plan(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_list_purchase_drafts(
    token: String,
    state: tauri::State<AppState>,
) -> Result<Vec<planning::PurchaseDraftRecord>, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::list_purchase_drafts(conn)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_cancel_purchase_draft(
    token: String,
    draft_id: String,
    state: tauri::State<AppState>,
) -> Result<planning::PurchaseDraftRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::cancel_purchase_draft(conn, &draft_id)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_create_production_plan_draft(
    token: String,
    input: planning::CreateProductionPlanDraftInput,
    state: tauri::State<AppState>,
) -> Result<manufacturing::ProductionBatchRecord, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            planning::create_production_plan_draft(conn, input)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_purchase_plan_xlsx(
    token: String,
    input: Option<planning::GeneratePlanInput>,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let plan = planning::generate_purchase_and_production_plan(
                conn,
                &input.unwrap_or_default(),
            )?;
            exports::export_purchase_plan_xlsx(&plan)
        })
        .map_err(|e| e.to_ipc_string())
}

#[tauri::command]
fn cmd_export_purchase_plan_pdf(
    token: String,
    input: Option<planning::GeneratePlanInput>,
    state: tauri::State<AppState>,
) -> Result<ExportResult, String> {
    state
        .with_conn(|conn| {
            auth::require_session(conn, &token)?;
            let plan = planning::generate_purchase_and_production_plan(
                conn,
                &input.unwrap_or_default(),
            )?;
            exports::export_purchase_plan_pdf(&plan)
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
            let data_dir = match std::env::var("AQUASYNC_DATA_DIR") {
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
                use tauri::Manager;
                let st = app_handle.state::<AppState>();
                st.run_auto_backup_if_due();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmd_health_check,
            // Auth
            cmd_login,
            cmd_logout,
            cmd_auth_status,
            cmd_change_password,
            // Business
            cmd_get_business_profile,
            cmd_update_business_profile,
            // Customers
            cmd_list_customers,
            cmd_create_customer,
            cmd_update_customer,
            cmd_get_customer_detail,
            // Ledger
            cmd_create_sale,
            cmd_create_payment,
            cmd_list_transactions,
            cmd_list_payments,
            cmd_attach_receipt,
            // Inventory
            cmd_get_inventory,
            cmd_create_inventory_item,
            cmd_update_inventory_item,
            cmd_stock_in,
            cmd_stock_out,
            cmd_get_movement_history,
            cmd_archive_inventory_item,
            // Labour & Vehicles
            cmd_get_labour_list,
            cmd_get_labour_summary,
            cmd_mark_attendance,
            cmd_create_labour_staff,
            cmd_update_labour_staff,
            cmd_archive_labour_staff,
            cmd_pay_labour,
            cmd_update_advance,
            cmd_list_vehicles,
            cmd_create_vehicle,
            cmd_delete_vehicle,
            // Analytics
            cmd_get_dashboard_stats,
            cmd_get_advanced_analytics,
            // Attachments
            cmd_store_attachment_base64,
            cmd_get_attachment_preview,
            cmd_resolve_attachment_path,
            // Backup & Diagnostics
            cmd_create_backup,
            cmd_list_backups,
            cmd_validate_and_restore_backup,
            cmd_get_diagnostics,
            // Exports & Invoices
            cmd_generate_invoice_pdf,
            cmd_list_invoices,
            cmd_export_customers_xlsx,
            cmd_export_customers_pdf,
            cmd_export_transactions_xlsx,
            cmd_export_transactions_pdf,
            cmd_export_customer_history_xlsx,
            cmd_export_customer_history_pdf,
            cmd_export_suppliers_xlsx,
            cmd_export_suppliers_pdf,
            cmd_export_supplier_history_xlsx,
            cmd_export_supplier_history_pdf,
            cmd_export_sales_register_xlsx,
            cmd_export_sales_register_pdf,
            cmd_export_purchases_register_xlsx,
            cmd_export_purchases_register_pdf,
            cmd_export_payments_register_xlsx,
            cmd_export_payments_register_pdf,
            cmd_export_inventory_summary_xlsx,
            cmd_export_inventory_summary_pdf,
            cmd_export_inventory_movements_xlsx,
            cmd_export_inventory_movements_pdf,
            cmd_export_accounting_xlsx,
            cmd_export_accounting_pdf,
            cmd_export_orders_xlsx,
            cmd_export_orders_pdf,
            cmd_export_returns_xlsx,
            cmd_export_returns_pdf,
            cmd_export_analytics_xlsx,
            cmd_export_analytics_pdf,
            cmd_export_full_json,
            // V1.1 Proposals, Approvals, Audit & Shortcuts
            cmd_list_proposal_batches,
            cmd_get_proposal_batch,
            cmd_verify_or_edit_proposal_item,
            cmd_approve_proposal_batch,
            cmd_apply_proposal_batch,
            cmd_approve_and_apply_proposal_batch,
            cmd_reject_proposal,
            cmd_list_ai_audit_events,
            cmd_list_agent_sessions,
            cmd_revoke_all_agent_sessions,
            cmd_get_shortcuts,
            cmd_save_shortcuts,
            cmd_reset_shortcuts,
            cmd_get_db_instance_info,
            // V1.2 Connected Business Engine, Purchases, Suppliers, Returns & Expenses
            cmd_list_parties,
            cmd_create_party,
            cmd_update_party_role,
            cmd_post_sale_v2,
            cmd_post_purchase,
            cmd_post_sales_return,
            cmd_post_purchase_return,
            cmd_pay_supplier,
            cmd_reverse_transaction,
            cmd_create_expense,
            cmd_list_expenses,
            cmd_delete_expense,
            cmd_create_inventory_item_v2,
            cmd_update_inventory_item_v2,
            cmd_assign_legacy_opening_cost,
            cmd_stock_in_v2,
            cmd_stock_out_v2,
            cmd_add_labour_advance_entry,
            cmd_list_labour_advance_entries,
            cmd_generate_linked_invoice_pdf,
            cmd_get_next_invoice_number,
            // V1.3 Accounting, Manufacturing, Price History, Orders, Stock Verification & Health
            cmd_list_accounts,
            cmd_create_account,
            cmd_post_manual_journal,
            cmd_get_day_book,
            cmd_get_general_ledger,
            cmd_get_trial_balance,
            cmd_get_profit_and_loss,
            cmd_get_balance_sheet,
            cmd_get_cash_flow_statement,
            cmd_create_bom,
            cmd_update_bom,
            cmd_archive_bom,
            cmd_list_boms,
            cmd_get_bom_detail,
            cmd_check_bom_availability,
            cmd_create_production_batch,
            cmd_complete_production_batch,
            cmd_reverse_production_batch,
            cmd_list_production_batches,
            cmd_get_production_batch_detail,
            cmd_get_product_price_context,
            cmd_create_order,
            cmd_dispatch_order,
            cmd_confirm_order_delivery,
            cmd_cancel_order,
            cmd_list_orders,
            cmd_get_order_detail,
            cmd_create_stock_verification,
            cmd_apply_stock_verification,
            cmd_reject_stock_verification,
            cmd_list_stock_verifications,
            cmd_get_stock_verification_detail,
            cmd_get_health_rules,
            cmd_update_health_rules,
            cmd_run_business_health_scan,
            cmd_run_quick_health_pulse,
            cmd_list_health_issues,
            cmd_update_health_issue_status,
            // V1.4 Cost Analysis, Profit Simulator & Purchase/Production Planning
            cmd_get_product_cost_analysis,
            cmd_simulate_product_profit,
            cmd_generate_purchase_and_production_plan,
            cmd_check_plan_staleness,
            cmd_create_incoming_supply,
            cmd_list_incoming_supplies,
            cmd_update_incoming_supply_status,
            cmd_create_purchase_draft_from_plan,
            cmd_list_purchase_drafts,
            cmd_cancel_purchase_draft,
            cmd_create_production_plan_draft,
            cmd_export_purchase_plan_xlsx,
            cmd_export_purchase_plan_pdf,
        ])
        .build(tauri::generate_context!())
        .expect("error while building AquaSync Business Desktop")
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
