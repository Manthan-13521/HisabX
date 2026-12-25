//! Smart Data Cleanup, Permanent Deletion, Ledger Reset, Financial Period Closing,
//! and 20-Year Storage Management for Hisab Desktop.

use crate::auth;
use crate::db::DbPaths;
use crate::error::{AppError, AppResult};
use crate::models::{CashFlowReport, ProfitAndLossReport};
use crate::services::accounting::{
    consolidate_journals_for_sources_in_tx, consolidate_orphaned_v5_journals_in_tx, get_cash_flow,
    get_profit_and_loss, get_trial_balance, TrialBalanceResponse,
};
use crate::services::customers::compute_customer_financials;
use crate::services::health::count_balance_mismatches;
use crate::services::housekeeping::{
    dir_size_bytes, measure_temp_bytes, run_automatic_housekeeping,
};
use crate::services::labour::{compute_attendance_day_earned, compute_worker_ledger_totals};
use crate::services::retention_policy::{get_retention_policy_snapshot, RetentionPolicySnapshot};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms, parse_date_key};
use crate::state::AppState;
use chrono::{Duration, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use uuid::Uuid;

pub const CONFIRMATION_PHRASE: &str = "DELETE PERMANENTLY";
pub const CARRY_FORWARD_CONFIRMATION_PHRASE: &str = "CARRY FORWARD";
pub const DELETE_RECORDS_CONFIRMATION_PHRASE: &str = "DELETE RECORDS";

pub fn expected_confirmation_phrase(operation: &str) -> &'static str {
    match operation {
        "RESET_CUSTOMER_WITH_BALANCE" => CARRY_FORWARD_CONFIRMATION_PHRASE,
        "DELETE_CUSTOMER_BEFORE_DATE" => DELETE_RECORDS_CONFIRMATION_PHRASE,
        _ => CONFIRMATION_PHRASE,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleRecordCounts {
    pub customers: i64,
    pub zero_balance_parties: i64,
    pub products: i64,
    pub transactions: i64,
    pub transaction_items: i64,
    pub expenses: i64,
    pub invoices: i64,
    pub attachments: i64,
    pub labour_staff: i64,
    pub labour_attendance: i64,
    pub labour_payments: i64,
    pub journal_entries: i64,
    pub historical_tx_summaries: i64,
    pub historical_expense_summaries: i64,
    pub closed_periods: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedFinancialPeriodRecord {
    pub id: String,
    pub period_key: String,
    pub label: String,
    pub start_date: String,
    pub end_date: String,
    pub closed_at: String,
    pub cleanup_audit_id: Option<String>,
    pub closing_receivables_paise: i64,
    pub closing_payables_paise: i64,
    pub closing_wages_due_paise: i64,
    pub closing_worker_advances_paise: i64,
    pub total_sales_paise: i64,
    pub total_expenses_paise: i64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataCleanupAuditRecord {
    pub id: String,
    pub operation: String,
    pub scope_label: String,
    pub target_party_id: Option<String>,
    pub cutoff_date: Option<String>,
    pub period_key: Option<String>,
    pub records_deleted: i64,
    pub records_protected: i64,
    pub attachments_deleted: i64,
    pub summary_amount_paise: i64,
    pub opening_balance_before_paise: Option<i64>,
    pub opening_balance_after_paise: Option<i64>,
    pub cleanup_generation: i64,
    pub bytes_before: i64,
    pub bytes_after: i64,
    pub status: String,
    pub notes: String,
    pub executed_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataManagementOverview {
    pub db_size_bytes: u64,
    pub wal_size_bytes: u64,
    pub reclaimable_bytes: u64,
    pub attachments_bytes: u64,
    pub backups_bytes: u64,
    pub temp_bytes: u64,
    pub total_storage_bytes: u64,
    pub counts: ModuleRecordCounts,
    pub oldest_tx_date: Option<String>,
    pub newest_tx_date: Option<String>,
    pub oldest_expense_date: Option<String>,
    pub newest_expense_date: Option<String>,
    pub protected_gst_invoices_count: i64,
    pub legal_hold_parties_count: i64,
    pub estimated_removable_tx_count: i64,
    pub estimated_removable_expense_count: i64,
    pub cleanup_generation: i64,
    pub last_cleanup_at: Option<String>,
    pub last_optimized_at: Option<String>,
    pub last_housekeeping_at: Option<String>,
    pub closed_periods: Vec<ClosedFinancialPeriodRecord>,
    pub recent_audits: Vec<DataCleanupAuditRecord>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerDataStatus {
    pub customer_id: String,
    pub customer_name: String,
    pub current_due_paise: i64,
    pub legal_hold: bool,
    pub legal_hold_reason: String,
    pub active_tx_count: i64,
    pub oldest_tx_date: Option<String>,
    pub newest_tx_date: Option<String>,
    pub protected_gst_tx_count: i64,
    pub can_fresh_zero_reset: bool,
    pub can_permanent_delete: bool,
    pub blockers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerDataStatus {
    pub labour_id: String,
    pub worker_name: String,
    pub wage_type: String,
    pub outstanding_wages_paise: i64,
    pub available_advance_paise: i64,
    pub legal_hold: bool,
    pub legal_hold_reason: String,
    pub payment_count: i64,
    pub advance_count: i64,
    pub attendance_count: i64,
    pub can_permanent_delete: bool,
    pub blockers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPreviewRequest {
    pub operation: String,
    pub customer_id: Option<String>,
    pub cutoff_date: Option<String>,
    pub period_key: Option<String>,
    pub period_label: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPreviewResult {
    pub preview_id: String,
    pub snapshot_hash: String,
    pub expires_at: String,
    pub operation: String,
    pub scope_label: String,
    pub can_execute: bool,
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
    pub target_customer_name: Option<String>,
    pub before_balance_paise: i64,
    pub after_balance_paise: i64,
    pub transactions_to_delete: i64,
    pub transaction_items_to_delete: i64,
    pub expenses_to_delete: i64,
    pub attachments_to_unreference: i64,
    pub parties_to_delete: i64,
    pub protected_tx_skipped: i64,
    pub statutory_records_to_archive: i64,
    pub summary_amount_paise: i64,
    pub estimated_db_bytes_reclaimable: u64,
    pub estimated_attachment_bytes_reclaimable: u64,
    pub report_impact_note: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupExecuteRequest {
    pub preview_id: String,
    pub pin: String,
    pub confirmation_phrase: String,
    pub acknowledge_backup_copies: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupExecuteResult {
    pub housekeeping_warning: Option<String>,
    pub audit_id: String,
    pub operation: String,
    pub cleanup_generation: i64,
    pub deleted_transactions: i64,
    pub deleted_expenses: i64,
    pub deleted_parties: i64,
    pub protected_records_retained: i64,
    pub archived_statutory_records: i64,
    pub attachments_queued_for_deletion: i64,
    pub attachments_files_removed: i64,
    pub bytes_reclaimed: u64,
    pub before_balance_paise: i64,
    pub after_balance_paise: i64,
    pub integrity_verified: bool,
    pub trial_balance_ok: bool,
    pub balance_mismatches: i64,
}

fn statutory_invoice_cutoff_date(conn: &Connection) -> AppResult<Option<String>> {
    let snap = get_retention_policy_snapshot(conn)?;
    Ok(snap.effective_statutory_cutoff_date)
}

fn protected_invoice_tx_ids(conn: &Connection) -> AppResult<HashSet<String>> {
    let mut set = HashSet::new();
    let Some(cutoff) = statutory_invoice_cutoff_date(conn)? else {
        return Ok(set);
    };
    let mut stmt = conn.prepare(
        "SELECT DISTINCT linked_sale_tx_id
         FROM invoices
         WHERE invoice_date >= ?1 AND linked_sale_tx_id IS NOT NULL",
    )?;
    for id in stmt
        .query_map([&cutoff], |r| r.get::<_, String>(0))?
        .flatten()
    {
        set.insert(id);
    }
    // Also protect any reversal row pointing to a protected tx
    if !set.is_empty() {
        let mut rev_stmt = conn.prepare(
            "SELECT id, reversal_of_tx_id FROM transactions INDEXED BY idx_tx_reversal_of WHERE reversal_of_tx_id IS NOT NULL",
        )?;
        for r in rev_stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .flatten()
        {
            if set.contains(&r.1) {
                set.insert(r.0);
            }
        }
    }
    Ok(set)
}

fn party_has_retained_invoice(conn: &Connection, party_id: &str, policy: &RetentionPolicySnapshot) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM invoices WHERE customer_id = ?1
         AND invoice_date >= ?2)",
        params![party_id, policy.effective_statutory_cutoff_date],
        |row| row.get(0),
    )?)
}

fn worker_has_retained_payroll(conn: &Connection, worker_id: &str, cutoff: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM labour_payments WHERE labour_id = ?1 AND payment_date >= ?2)
          OR EXISTS(SELECT 1 FROM labour_advance_entries WHERE staff_id = ?1 AND entry_date >= ?2)
          OR EXISTS(SELECT 1 FROM labour_attendance WHERE labour_id = ?1 AND att_date >= ?2)
          OR EXISTS(SELECT 1 FROM labour_monthly_summaries WHERE labour_id = ?1 AND year_month >= substr(?2, 1, 7))",
        params![worker_id, cutoff],
        |row| row.get(0),
    )?)
}

pub fn get_cleanup_generation(conn: &Connection) -> AppResult<i64> {
    let value: String = conn.query_row(
        "SELECT value FROM app_metadata WHERE key = 'cleanup_generation'", [], |r| r.get(0)
    )?;
    value.parse::<i64>().ok().filter(|g| *g >= 0)
        .ok_or_else(|| AppError::Validation("Invalid cleanup generation. Recovery review required.".into()))
}

fn compute_snapshot_hash(conn: &Connection) -> AppResult<String> {
    #[cfg(feature = "qa-instrumentation")]
    let started = std::time::Instant::now();
    let revision: i64 = conn.query_row(
        "SELECT revision FROM cleanup_data_revision WHERE id = 1", [], |r| r.get(0),
    )?;
    let policy = get_retention_policy_snapshot(conn)?;
    let inputs = serde_json::to_vec(&(
        revision,
        get_cleanup_generation(conn)?,
        policy.effective_statutory_cutoff_date,
        policy.gst_earliest_deletable_date,
        policy.companies_act_earliest_deletable_date,
    )).map_err(|e| AppError::Internal(format!("Failed to encode cleanup revision: {e}")))?;
    let hash = format!("revision-v1:{}", hex::encode(Sha256::digest(inputs)));
    #[cfg(feature = "qa-instrumentation")]
    crate::qa_trace::event(serde_json::json!({
        "kind": "cleanup_revision_check", "elapsed_us": started.elapsed().as_micros(),
    }));
    Ok(hash)
}

pub fn get_data_management_overview(
    conn: &Connection,
    paths: &DbPaths,
) -> AppResult<DataManagementOverview> {
    let db_size_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0);
    let mut wal_os = paths.db_path.as_os_str().to_os_string();
    wal_os.push("-wal");
    let wal_size_bytes = fs::metadata(std::path::PathBuf::from(wal_os))
        .map(|m| m.len())
        .unwrap_or(0);
    let freelist_count: u64 = conn
        .query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(0) as u64;
    let page_size: u64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))
        .unwrap_or(4096)
        .max(0) as u64;
    let reclaimable_bytes = freelist_count.saturating_mul(page_size);

    let attachments_bytes = dir_size_bytes(&paths.attachments_dir);
    let backups_bytes = dir_size_bytes(&paths.backups_dir);
    let temp_bytes = measure_temp_bytes(paths);
    let total_storage_bytes = db_size_bytes
        .saturating_add(wal_size_bytes)
        .saturating_add(attachments_bytes)
        .saturating_add(backups_bytes)
        .saturating_add(temp_bytes);

    let scalar = |sql: &str| -> i64 {
        conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
    };
    let counts = ModuleRecordCounts {
        customers: scalar("SELECT COUNT(*) FROM customers"),
        zero_balance_parties: scalar("SELECT COUNT(*) FROM customers WHERE current_due_paise = 0"),
        products: scalar("SELECT COUNT(*) FROM product_catalog"),
        transactions: scalar("SELECT COUNT(*) FROM transactions"),
        transaction_items: scalar("SELECT COUNT(*) FROM transaction_items"),
        expenses: scalar("SELECT COUNT(*) FROM expenses"),
        invoices: scalar("SELECT COUNT(*) FROM invoices"),
        attachments: scalar("SELECT COUNT(*) FROM attachments"),
        labour_staff: scalar("SELECT COUNT(*) FROM labour_staff"),
        labour_attendance: scalar("SELECT COUNT(*) FROM labour_attendance"),
        labour_payments: scalar("SELECT COUNT(*) FROM labour_payments"),
        journal_entries: scalar("SELECT COUNT(*) FROM journal_entries"),
        historical_tx_summaries: scalar("SELECT COUNT(*) FROM historical_tx_daily_summaries"),
        historical_expense_summaries: scalar("SELECT COUNT(*) FROM historical_expense_daily_summaries"),
        closed_periods: scalar("SELECT COUNT(*) FROM closed_financial_periods"),
    };

    let (oldest_tx_date, newest_tx_date): (Option<String>, Option<String>) = conn.query_row(
        "SELECT MIN(tx_date), MAX(tx_date) FROM transactions WHERE category != 'OPENING'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let (oldest_expense_date, newest_expense_date): (Option<String>, Option<String>) =
        conn.query_row(
            "SELECT MIN(expense_date), MAX(expense_date) FROM expenses",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;

    let protected_gst_invoices_count = if let Some(cutoff) = statutory_invoice_cutoff_date(conn)? {
        conn.query_row(
            "SELECT COUNT(*) FROM invoices WHERE is_gst_invoice = 1 AND invoice_date >= ?1",
            [&cutoff],
            |r| r.get(0),
        )?
    } else {
        0
    };
    let legal_hold_parties_count = scalar("SELECT COUNT(*) FROM customers WHERE legal_hold = 1");

    let one_year_ago = (Utc::now().with_timezone(&Kolkata).date_naive() - Duration::days(365))
        .format("%Y-%m-%d")
        .to_string();
    let policy = get_retention_policy_snapshot(conn)?;
    let overview_cutoff = policy.effective_statutory_cutoff_date.as_deref().map_or(one_year_ago.as_str(), |date| date.min(one_year_ago.as_str()));
    let protected_ids = protected_invoice_tx_ids(conn)?;
    let mut est_tx = 0i64;
    {
        let mut st = conn.prepare(
            "SELECT t.id FROM transactions t
             JOIN customers c ON c.id = t.customer_id
             WHERE t.tx_date < ?1 AND t.category != 'OPENING' AND c.legal_hold = 0",
        )?;
        for id in st.query_map([overview_cutoff], |r| r.get::<_, String>(0))?.flatten() {
            if !protected_ids.contains(&id) {
                est_tx += 1;
            }
        }
    }
    let estimated_removable_expense_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM expenses WHERE expense_date < ?1",
        [overview_cutoff],
        |r| r.get(0),
    )?;

    let meta_opt = |k: &str| -> Option<String> {
        conn.query_row(
            "SELECT value FROM app_metadata WHERE key = ?1",
            [k],
            |r| r.get::<_, String>(0),
        )
        .ok()
    };

    let mut cp_stmt = conn.prepare(
        "SELECT id, period_key, label, start_date, end_date, closed_at, cleanup_audit_id,
                closing_receivables_paise, closing_payables_paise, closing_wages_due_paise,
                closing_worker_advances_paise, total_sales_paise, total_expenses_paise, notes
         FROM closed_financial_periods
         ORDER BY end_date DESC",
    )?;
    let closed_periods = cp_stmt
        .query_map([], |r| {
            Ok(ClosedFinancialPeriodRecord {
                id: r.get(0)?,
                period_key: r.get(1)?,
                label: r.get(2)?,
                start_date: r.get(3)?,
                end_date: r.get(4)?,
                closed_at: r.get(5)?,
                cleanup_audit_id: r.get(6)?,
                closing_receivables_paise: r.get(7)?,
                closing_payables_paise: r.get(8)?,
                closing_wages_due_paise: r.get(9)?,
                closing_worker_advances_paise: r.get(10)?,
                total_sales_paise: r.get(11)?,
                total_expenses_paise: r.get(12)?,
                notes: r.get(13)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut au_stmt = conn.prepare(
        "SELECT id, operation, scope_label, target_party_id, cutoff_date, period_key,
                records_deleted, records_protected, attachments_deleted, summary_amount_paise,
                opening_balance_before_paise, opening_balance_after_paise,
                cleanup_generation, bytes_before, bytes_after, status, notes, executed_at
         FROM data_cleanup_audit
         ORDER BY executed_at DESC
         LIMIT 50",
    )?;
    let recent_audits = au_stmt
        .query_map([], |r| {
            Ok(DataCleanupAuditRecord {
                id: r.get(0)?,
                operation: r.get(1)?,
                scope_label: r.get(2)?,
                target_party_id: r.get(3)?,
                cutoff_date: r.get(4)?,
                period_key: r.get(5)?,
                records_deleted: r.get(6)?,
                records_protected: r.get(7)?,
                attachments_deleted: r.get(8)?,
                summary_amount_paise: r.get(9)?,
                opening_balance_before_paise: r.get(10)?,
                opening_balance_after_paise: r.get(11)?,
                cleanup_generation: r.get(12)?,
                bytes_before: r.get(13)?,
                bytes_after: r.get(14)?,
                status: r.get(15)?,
                notes: r.get(16)?,
                executed_at: r.get(17)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(DataManagementOverview {
        db_size_bytes,
        wal_size_bytes,
        reclaimable_bytes,
        attachments_bytes,
        backups_bytes,
        temp_bytes,
        total_storage_bytes,
        counts,
        oldest_tx_date,
        newest_tx_date,
        oldest_expense_date,
        newest_expense_date,
        protected_gst_invoices_count,
        legal_hold_parties_count,
        estimated_removable_tx_count: est_tx,
        estimated_removable_expense_count,
        cleanup_generation: get_cleanup_generation(conn)?,
        last_cleanup_at: meta_opt("last_cleanup_at"),
        last_optimized_at: meta_opt("last_optimized_at"),
        last_housekeeping_at: meta_opt("last_housekeeping_at"),
        closed_periods,
        recent_audits,
    })
}

pub fn toggle_customer_legal_hold(
    conn: &mut Connection,
    customer_id: &str,
    legal_hold: bool,
    reason: &str,
) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let updated = conn.execute(
        "UPDATE customers SET legal_hold = ?1, legal_hold_reason = ?2, updated_at = ?3, revision = revision + 1 WHERE id = ?4",
        params![i64::from(legal_hold), reason.trim(), now, customer_id],
    )?;
    if updated == 0 {
        return Err(AppError::NotFound("Customer/Supplier not found".into()));
    }
    Ok(())
}

pub fn toggle_worker_legal_hold(
    conn: &mut Connection,
    labour_id: &str,
    legal_hold: bool,
    reason: &str,
) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    let updated = conn.execute(
        "UPDATE labour_staff SET legal_hold = ?1, legal_hold_reason = ?2, updated_at = ?3 WHERE id = ?4",
        params![i64::from(legal_hold), reason.trim(), now, labour_id],
    )?;
    if updated == 0 {
        return Err(AppError::NotFound("Worker not found".into()));
    }
    Ok(())
}

pub fn get_worker_data_status(conn: &Connection, labour_id: &str) -> AppResult<WorkerDataStatus> {
    let (worker_name, wage_type, hold_int, hold_reason): (String, String, i64, String) = conn
        .query_row(
            "SELECT name, wage_type, legal_hold, legal_hold_reason FROM labour_staff WHERE id = ?1",
            [labour_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound("Worker not found".into()))?;
    let legal_hold = hold_int != 0;
    let ledger = compute_worker_ledger_totals(conn, labour_id)?;

    let payment_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM labour_payments WHERE labour_id = ?1",
        [labour_id],
        |r| r.get(0),
    )?;
    let advance_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM labour_advance_entries WHERE staff_id = ?1",
        [labour_id],
        |r| r.get(0),
    )?;
    let attendance_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM labour_attendance WHERE labour_id = ?1",
        [labour_id],
        |r| r.get(0),
    )?;

    let mut blockers = Vec::new();
    if legal_hold {
        blockers.push(format!(
            "Legal Hold is active{}",
            if hold_reason.is_empty() {
                String::new()
            } else {
                format!(": {}", hold_reason)
            }
        ));
    }
    if ledger.outstanding_wages_paise > 0 {
        blockers.push("Worker has unpaid outstanding wages; settle or use Reset Worker Ledger instead.".into());
    }
    if ledger.available_advance_paise > 0 {
        blockers.push("Worker has an unadjusted advance balance; recover or use Reset Worker Ledger instead.".into());
    }

    let policy = get_retention_policy_snapshot(conn)?;
    if let Some(cutoff) = policy.effective_statutory_cutoff_date {
        if worker_has_retained_payroll(conn, labour_id, &cutoff)? {
            blockers.push(format!("Worker has payroll records within the configured retention period beginning {cutoff}."));
        }
    }

    Ok(WorkerDataStatus {
        labour_id: labour_id.to_string(),
        worker_name,
        wage_type,
        outstanding_wages_paise: ledger.outstanding_wages_paise,
        available_advance_paise: ledger.available_advance_paise,
        legal_hold,
        legal_hold_reason: hold_reason,
        payment_count,
        advance_count,
        attendance_count,
        can_permanent_delete: blockers.is_empty(),
        blockers,
    })
}

fn customer_cleanup_identity(
    conn: &Connection,
    customer_id: &str,
) -> AppResult<(String, i64, bool, String)> {
    conn.query_row(
        "SELECT name, current_due_paise, legal_hold, legal_hold_reason FROM customers WHERE id = ?1",
        [customer_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound("Customer/Supplier not found".into()))
}

pub fn get_customer_data_status(
    conn: &Connection,
    customer_id: &str,
) -> AppResult<CustomerDataStatus> {
    let (name, current_due_paise, legal_hold, legal_hold_reason) =
        customer_cleanup_identity(conn, customer_id)?;

    let (active_tx_count, oldest_tx_date, newest_tx_date): (i64, Option<String>, Option<String>) =
        conn.query_row(
            "SELECT COUNT(*), MIN(tx_date), MAX(tx_date) FROM transactions WHERE customer_id = ?1",
            [customer_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    let gst_cutoff = get_retention_policy_snapshot(conn)?.gst_earliest_deletable_date;
    let protected_gst_tx_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM invoices WHERE customer_id = ?1 AND is_gst_invoice = 1
         AND linked_sale_tx_id IS NOT NULL AND invoice_date >= ?2",
        params![customer_id, gst_cutoff],
        |row| row.get(0),
    )?;

    let mut blockers = Vec::new();
    if legal_hold {
        blockers.push(format!(
            "Legal Hold is active{}",
            if legal_hold_reason.is_empty() {
                String::new()
            } else {
                format!(": {}", legal_hold_reason)
            }
        ));
    }
    if current_due_paise != 0 {
        blockers.push("Outstanding balance is non-zero; settle or carry balance forward first.".into());
    }
    let policy = get_retention_policy_snapshot(conn)?;
    if protected_gst_tx_count > 0 || party_has_retained_invoice(conn, customer_id, &policy)? {
        blockers.push("Customer has invoice records within the configured retention period.".into());
    }
    if matches!((&newest_tx_date, &policy.effective_statutory_cutoff_date), (Some(date), Some(cutoff)) if date >= cutoff) {
        blockers.push("Customer has transactions within the configured retention period.".into());
    }

    Ok(CustomerDataStatus {
        customer_id: customer_id.to_string(),
        customer_name: name,
        current_due_paise,
        legal_hold,
        legal_hold_reason,
        active_tx_count,
        oldest_tx_date,
        newest_tx_date,
        protected_gst_tx_count,
        can_fresh_zero_reset: !legal_hold && current_due_paise == 0,
        can_permanent_delete: blockers.is_empty(),
        blockers,
    })
}

struct TxEvalResult {
    eligible_tx_ids: Vec<String>,
    statutory_archive_tx_ids: Vec<String>,
    attachment_ids: HashSet<String>,
    protected_skipped: i64,
    items_count: i64,
    summary_amount_paise: i64,
}

/// Evaluates customer/supplier non-opening transactions for **Carry Forward Balance**
/// and **Delete Records Before Date**: separates permanently deletable records from
/// statutorily required records (moved to `statutory_archived_transactions` without
/// blocking active ledger reset), while preserving paired reversal integrity across cutoffs.
fn evaluate_party_ledger_scope(
    conn: &Connection,
    customer_id: &str,
    cutoff_exclusive: Option<&str>,
) -> AppResult<TxEvalResult> {
    let protected_invoice_rows = protected_invoice_tx_ids(conn)?;
    let statutory_cutoff = get_retention_policy_snapshot(conn)?.effective_statutory_cutoff_date;
    let mut clauses = vec![
        "t.category != 'OPENING'".to_string(),
        "t.customer_id = ?1".to_string(),
    ];
    let mut binds: Vec<String> = vec![customer_id.to_string()];
    if let Some(c) = cutoff_exclusive {
        binds.push(c.to_string());
        clauses.push(format!("t.tx_date < ?{}", binds.len()));
    }

    let sql = format!(
        "SELECT t.id, t.amount_paise, t.is_reversed, t.receipt_attachment_id, t.tx_date
         FROM transactions t INDEXED BY idx_tx_cust_date
         WHERE {}",
        clauses.join(" AND ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut all_in_scope = stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // Do not orphan one half of a reversal pair across an active cutoff date
    let mut protected_skipped = 0i64;
    if cutoff_exclusive.is_some() && !all_in_scope.is_empty() {
        let mut links = conn.prepare(
            "SELECT id, reversal_of_tx_id FROM transactions INDEXED BY idx_tx_cust_date WHERE customer_id = ?1 AND reversal_of_tx_id IS NOT NULL",
        )?;
        let pairs = links
            .query_map([customer_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if !pairs.is_empty() {
            let in_scope: HashSet<_> = all_in_scope.iter().map(|(id, ..)| id.as_str()).collect();
            let split: HashSet<_> = pairs
                .iter()
                .filter_map(|(reversal, original)| {
                    match (in_scope.contains(reversal.as_str()), in_scope.contains(original.as_str())) {
                        (true, false) => Some(reversal.as_str()),
                        (false, true) => Some(original.as_str()),
                        _ => None,
                    }
                })
                .collect();
            if !split.is_empty() {
                protected_skipped += split.len() as i64;
                all_in_scope.retain(|(id, ..)| !split.contains(id.as_str()));
            }
        }
    }

    let mut eligible_tx_ids = Vec::new();
    let mut statutory_archive_tx_ids = Vec::new();
    let mut attachment_ids = HashSet::new();
    let mut statutory_attachment_ids = HashSet::new();
    let mut summary_amount_paise = 0i64;

    for (id, amt, is_rev, att_opt, date) in all_in_scope {
        let is_statutory = protected_invoice_rows.contains(&id)
            || statutory_cutoff
                .as_deref()
                .is_some_and(|cutoff| date.as_str() >= cutoff);
        if is_rev == 0 {
            summary_amount_paise = summary_amount_paise.saturating_add(amt);
        }
        if is_statutory {
            statutory_archive_tx_ids.push(id);
            if let Some(aid) = att_opt {
                if !aid.trim().is_empty() {
                    statutory_attachment_ids.insert(aid);
                }
            }
        } else {
            eligible_tx_ids.push(id);
            if let Some(aid) = att_opt {
                if !aid.trim().is_empty() {
                    attachment_ids.insert(aid);
                }
            }
        }
    }
    attachment_ids.retain(|aid| !statutory_attachment_ids.contains(aid));

    let items_count: i64 = if eligible_tx_ids.is_empty() {
        0
    } else {
        let mut item_stmt = conn.prepare(
            "SELECT COUNT(*) FROM json_each(?1) ids
             CROSS JOIN transaction_items ti INDEXED BY idx_tx_items_tx ON ti.transaction_id = ids.value",
        )?;
        let mut count = 0i64;
        for batch in eligible_tx_ids.chunks(512) {
            let json = serde_json::to_string(batch)
                .map_err(|e| AppError::Internal(format!("Failed to encode cleanup scope: {e}")))?;
            count += item_stmt.query_row([json], |row| row.get::<_, i64>(0))?;
        }
        count
    };

    Ok(TxEvalResult {
        eligible_tx_ids,
        statutory_archive_tx_ids,
        attachment_ids,
        protected_skipped,
        items_count,
        summary_amount_paise,
    })
}

fn evaluate_tx_scope(
    conn: &Connection,
    customer_id: Option<&str>,
    start_date: Option<&str>,
    cutoff_exclusive: Option<&str>,
    end_inclusive: Option<&str>,
    respect_customer_legal_hold: bool,
) -> AppResult<TxEvalResult> {
    let protected_invoice_rows = protected_invoice_tx_ids(conn)?;
    let statutory_cutoff = get_retention_policy_snapshot(conn)?.effective_statutory_cutoff_date;
    let mut clauses = vec!["t.category != 'OPENING'".to_string()];
    let mut binds: Vec<String> = Vec::new();
    if let Some(cid) = customer_id {
        binds.push(cid.to_string());
        clauses.push(format!("t.customer_id = ?{}", binds.len()));
    }
    if let Some(s) = start_date {
        binds.push(s.to_string());
        clauses.push(format!("t.tx_date >= ?{}", binds.len()));
    }
    if let Some(c) = cutoff_exclusive {
        binds.push(c.to_string());
        clauses.push(format!("t.tx_date < ?{}", binds.len()));
    }
    if let Some(e) = end_inclusive {
        binds.push(e.to_string());
        clauses.push(format!("t.tx_date <= ?{}", binds.len()));
    }

    let transactions = if customer_id.is_some() {
        "transactions t INDEXED BY idx_tx_cust_date"
    } else {
        "transactions t"
    };
    let sql = format!(
        "SELECT t.id, t.amount_paise, t.is_reversed, c.legal_hold, t.receipt_attachment_id, t.tx_date
         FROM {transactions}
         CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
         WHERE {}",
        clauses.join(" AND ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut candidates = Vec::new();
    let mut protected_skipped = 0i64;

    for row in stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .flatten()
    {
        let (id, amt, is_rev, hold, att_opt, date) = row;
        if (respect_customer_legal_hold && hold != 0) || protected_invoice_rows.contains(&id)
            || statutory_cutoff.as_deref().is_some_and(|cutoff| date.as_str() >= cutoff) {
            protected_skipped += 1;
            continue;
        }
        candidates.push((id, amt, is_rev, att_opt));
    }

    // If one half is outside this cleanup, keep the other half so the retained
    // reversal still points to its original record.
    let mut links = conn.prepare("SELECT id, reversal_of_tx_id FROM transactions INDEXED BY idx_tx_reversal_of WHERE reversal_of_tx_id IS NOT NULL")?;
    let pairs = links.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    if !pairs.is_empty() {
        let eligible: HashSet<_> = candidates.iter().map(|(id, ..)| id.as_str()).collect();
        let bound: HashSet<_> = pairs.iter().filter_map(|(reversal, original)| {
            match (eligible.contains(reversal.as_str()), eligible.contains(original.as_str())) {
                (true, false) => Some(reversal.as_str()),
                (false, true) => Some(original.as_str()),
                _ => None,
            }
        }).collect();
        protected_skipped += bound.len() as i64;
        candidates.retain(|(id, ..)| !bound.contains(id.as_str()));
    }

    let mut eligible_tx_ids = Vec::with_capacity(candidates.len());
    let mut attachment_ids = HashSet::new();
    let mut summary_amount_paise = 0i64;
    for (id, amt, is_rev, att_opt) in candidates {
        eligible_tx_ids.push(id);
        if let Some(aid) = att_opt {
            if !aid.is_empty() {
                attachment_ids.insert(aid);
            }
        }
        if is_rev == 0 {
            summary_amount_paise = summary_amount_paise.saturating_add(amt);
        }
    }

    let items_count: i64 = if eligible_tx_ids.is_empty() {
        0
    } else if protected_skipped == 0 {
        conn.query_row(
            &format!(
                "SELECT COUNT(*)
                 FROM transaction_items ti
                 JOIN transactions t ON t.id = ti.transaction_id
                 JOIN customers c ON c.id = t.customer_id
                 WHERE {}",
                clauses.join(" AND ")
            ),
            rusqlite::params_from_iter(binds.iter()),
            |r| r.get(0),
        )
        .unwrap_or(0)
    } else {
        let mut item_stmt =
            conn.prepare("SELECT COUNT(*) FROM transaction_items WHERE transaction_id = ?1")?;
        let mut cnt = 0i64;
        for tid in &eligible_tx_ids {
            cnt += item_stmt.query_row([tid], |r| r.get::<_, i64>(0)).unwrap_or(0);
        }
        cnt
    };

    Ok(TxEvalResult {
        eligible_tx_ids,
        statutory_archive_tx_ids: Vec::new(),
        attachment_ids,
        protected_skipped,
        items_count,
        summary_amount_paise,
    })
}

fn evaluate_expense_scope(
    conn: &Connection,
    start_date: Option<&str>,
    cutoff_exclusive: Option<&str>,
    end_inclusive: Option<&str>,
) -> AppResult<(Vec<String>, i64)> {
    // Keep open payables actionable. Daily history has no expense ID to settle.
    let mut clauses = vec!["(is_paid = 1 OR is_reversed = 1)".to_string()];
    let mut binds: Vec<String> = Vec::new();
    if let Some(s) = start_date {
        binds.push(s.to_string());
        clauses.push(format!("expense_date >= ?{}", binds.len()));
    }
    let policy = get_retention_policy_snapshot(conn)?;
    let eligible_cutoff = match (cutoff_exclusive, policy.effective_statutory_cutoff_date.as_deref()) {
        (Some(requested), Some(statutory)) => Some(requested.min(statutory)),
        (requested, statutory) => requested.or(statutory),
    };
    if let Some(c) = eligible_cutoff {
        binds.push(c.to_string());
        clauses.push(format!("expense_date < ?{}", binds.len()));
    }
    if let Some(e) = end_inclusive {
        binds.push(e.to_string());
        clauses.push(format!("expense_date <= ?{}", binds.len()));
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT id, amount_paise, is_reversed FROM expenses WHERE {}",
        clauses.join(" AND ")
    ))?;
    let mut ids = Vec::new();
    let mut total_amt = 0i64;
    for r in stmt
        .query_map(rusqlite::params_from_iter(binds.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?
        .flatten()
    {
        ids.push(r.0);
        if r.2 == 0 {
            total_amt = total_amt.saturating_add(r.1);
        }
    }
    Ok((ids, total_amt))
}

fn find_settled_deletable_parties(
    conn: &Connection,
    cutoff_exclusive: Option<&str>,
) -> AppResult<(Vec<String>, i64)> {
    let protected_invoice_rows = protected_invoice_tx_ids(conn)?;
    let policy = get_retention_policy_snapshot(conn)?;
    let mut stmt = conn.prepare(
        "SELECT id FROM customers WHERE current_due_paise = 0 AND legal_hold = 0",
    )?;
    let candidates: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut deletable = Vec::new();
    let mut skipped = 0i64;
    for cid in candidates {
        let mut has_protected = false;
        let mut tx_stmt = conn.prepare("SELECT id, tx_date FROM transactions WHERE customer_id = ?1")?;
        for r in tx_stmt
            .query_map([&cid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .flatten()
        {
            if protected_invoice_rows.contains(&r.0) || policy.effective_statutory_cutoff_date.as_deref().is_some_and(|cutoff| r.1.as_str() >= cutoff) {
                has_protected = true;
                break;
            }
            if let Some(cut) = cutoff_exclusive {
                if r.1.as_str() >= cut {
                    has_protected = true;
                    break;
                }
            }
        }
        if has_protected || party_has_retained_invoice(conn, &cid, &policy)? {
            skipped += 1;
        } else {
            deletable.push(cid);
        }
    }
    Ok((deletable, skipped))
}

pub fn preview_cleanup(
    conn: &Connection,
    req: CleanupPreviewRequest,
) -> AppResult<CleanupPreviewResult> {
    let preview = prepare_cleanup_preview(conn, &req)?;
    persist_cleanup_preview(conn, &req, &preview)?;
    Ok(preview)
}

pub(crate) fn persist_cleanup_preview(
    conn: &Connection,
    req: &CleanupPreviewRequest,
    preview: &CleanupPreviewResult,
) -> AppResult<()> {
    if compute_snapshot_hash(conn)? != preview.snapshot_hash {
        return Err(AppError::Conflict("Database state changed while preparing the preview. Please try again.".into()));
    }
    let payload_json = serde_json::to_string(req)
        .map_err(|e| AppError::Internal(format!("Failed to serialize preview: {e}")))?;
    conn.execute(
        "INSERT INTO data_cleanup_previews (preview_id, operation, payload_json, snapshot_hash, expires_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![preview.preview_id, preview.operation, payload_json, preview.snapshot_hash,
                preview.expires_at, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub(crate) fn prepare_cleanup_preview(
    conn: &Connection,
    req: &CleanupPreviewRequest,
) -> AppResult<CleanupPreviewResult> {
    let op = req.operation.trim().to_uppercase();
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut target_customer_name = None;
    let mut before_balance_paise = 0i64;
    let mut after_balance_paise = 0i64;
    let mut transactions_to_delete = 0i64;
    let mut transaction_items_to_delete = 0i64;
    let mut expenses_to_delete = 0i64;
    let mut parties_to_delete = 0i64;
    let protected_tx_skipped: i64;
    let mut statutory_records_to_archive = 0i64;
    let mut summary_amount_paise = 0i64;
    let mut attachment_ids: HashSet<String> = HashSet::new();
    let mut tx_ids_for_att: Vec<String> = Vec::new();
    let mut exp_ids_for_att: Vec<String> = Vec::new();

    let scope_label: String;
    let report_impact_note: String;

    match op.as_str() {
        "RESET_CUSTOMER_WITH_BALANCE" | "RESET_CUSTOMER_FRESH_ZERO" | "DELETE_CUSTOMER_BEFORE_DATE" | "PERMANENT_DELETE_CUSTOMER" => {
            let cid = req
                .customer_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("customerId is required".into()))?;
            let (customer_name, current_due_paise, legal_hold, _) =
                customer_cleanup_identity(conn, cid)?;
            target_customer_name = Some(customer_name.clone());
            before_balance_paise = current_due_paise;
            after_balance_paise = current_due_paise;
            if legal_hold {
                blockers.push(format!(
                    "Legal Hold is enabled for '{}'. Disable Legal Hold before deleting records.",
                    customer_name
                ));
            }

            if op == "RESET_CUSTOMER_FRESH_ZERO" && current_due_paise != 0 {
                blockers.push(
                    "Fresh Start With Zero Balance requires a ₹0.00 outstanding balance. Use 'Reset Ledger With Current Balance' instead.".into(),
                );
            }
            if op == "PERMANENT_DELETE_CUSTOMER" {
                for b in get_customer_data_status(conn, cid)?.blockers {
                    if !blockers.contains(&b) {
                        blockers.push(b);
                    }
                }
                parties_to_delete = 1;
            }

            let cutoff = if op == "DELETE_CUSTOMER_BEFORE_DATE" {
                let c = req
                    .cutoff_date
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| AppError::Validation("cutoffDate is required".into()))?;
                parse_date_key(c)?;
                Some(c.to_string())
            } else {
                None
            };

            if op == "PERMANENT_DELETE_CUSTOMER" {
                let eval = evaluate_tx_scope(conn, Some(cid), None, cutoff.as_deref(), None, false)?;
                transactions_to_delete = eval.eligible_tx_ids.len() as i64;
                transaction_items_to_delete = eval.items_count;
                protected_tx_skipped = eval.protected_skipped;
                summary_amount_paise = eval.summary_amount_paise;
                tx_ids_for_att = eval.eligible_tx_ids;

                if protected_tx_skipped > 0 {
                    blockers.push(format!(
                        "{} protected transaction(s) cannot be deleted.",
                        protected_tx_skipped
                    ));
                }
            } else {
                let eval = evaluate_party_ledger_scope(conn, cid, cutoff.as_deref())?;
                transactions_to_delete = eval.eligible_tx_ids.len() as i64;
                statutory_records_to_archive = eval.statutory_archive_tx_ids.len() as i64;
                transaction_items_to_delete = eval.items_count;
                protected_tx_skipped = eval.protected_skipped;
                summary_amount_paise = eval.summary_amount_paise;
                tx_ids_for_att = eval.eligible_tx_ids;
                attachment_ids.extend(eval.attachment_ids);

                if transactions_to_delete == 0 && statutory_records_to_archive == 0 {
                    if protected_tx_skipped > 0 {
                        blockers.push(format!(
                            "Cannot delete {} pre-cutoff reversal record(s) whose paired entry remains on or after {}.",
                            protected_tx_skipped,
                            cutoff.as_deref().unwrap_or("")
                        ));
                    } else {
                        warnings.push(match cutoff.as_deref() {
                            Some(c) => format!(
                                "No detailed transactions before {} for '{}'; carry-forward balance will be reconciled cleanly.",
                                c, customer_name
                            ),
                            None => format!(
                                "No detailed transactions found for '{}'; carry-forward balance will be reconciled cleanly.",
                                customer_name
                            ),
                        });
                    }
                } else if statutory_records_to_archive > 0 {
                    if transactions_to_delete > 0 {
                        warnings.push(format!(
                            "{} record(s) will be permanently deleted and storage reclaimed; {} statutorily required record(s) will be moved to the separate statutory archive and removed from the active ledger (attachments preserved).",
                            transactions_to_delete, statutory_records_to_archive
                        ));
                    } else {
                        warnings.push(format!(
                            "{} statutorily required record(s) will be moved to the separate statutory archive and removed from the active ledger (original details and attachments preserved; active ledger starts fresh).",
                            statutory_records_to_archive
                        ));
                    }
                }
            }

            scope_label = match op.as_str() {
                "RESET_CUSTOMER_WITH_BALANCE" => format!("Carry Forward Balance — {customer_name}"),
                "RESET_CUSTOMER_FRESH_ZERO" => format!("Fresh Zero-Balance Reset — {customer_name}"),
                "DELETE_CUSTOMER_BEFORE_DATE" => format!("Delete Before {} — {customer_name}", cutoff.as_deref().unwrap_or("")),
                _ => format!("Permanently Delete Party — {customer_name}"),
            };
            report_impact_note = "Eligible records are permanently deleted while statutorily required records move to a separate statutory archive. Dashboard, Business Analysis, P&L, Cash Flow, and Trial Balance remain unchanged to ₹0.00.".into();
        }
        "CLEAN_SETTLED_PARTIES" => {
            if let Some(ref c) = req.cutoff_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                parse_date_key(c)?;
            }
            let (party_ids, skipped) = find_settled_deletable_parties(
                conn,
                req.cutoff_date.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            )?;
            parties_to_delete = party_ids.len() as i64;
            protected_tx_skipped = skipped;
            for cid in &party_ids {
                let eval = evaluate_tx_scope(conn, Some(cid), None, None, None, false)?;
                transactions_to_delete += eval.eligible_tx_ids.len() as i64;
                transaction_items_to_delete += eval.items_count;
                summary_amount_paise = summary_amount_paise.saturating_add(eval.summary_amount_paise);
                tx_ids_for_att.extend(eval.eligible_tx_ids);
            }
            if parties_to_delete == 0 {
                blockers.push("No settled zero-balance parties without statutory holds matched the criteria.".into());
            }
            scope_label = "Clean Settled Zero-Balance Customers & Suppliers".to_string();
            report_impact_note = "Zero-balance parties with no active post-cutoff activity or GST retention holds are permanently removed; their historical sales/payments are preserved in daily summaries.".into();
        }
        "DELETE_RECORDS_BEFORE_DATE" => {
            let cutoff = req
                .cutoff_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("cutoffDate is required".into()))?;
            parse_date_key(cutoff)?;
            let eval = evaluate_tx_scope(conn, None, None, Some(cutoff), None, true)?;
            let (exp_ids, exp_amt) = evaluate_expense_scope(conn, None, Some(cutoff), None)?;
            transactions_to_delete = eval.eligible_tx_ids.len() as i64;
            transaction_items_to_delete = eval.items_count;
            expenses_to_delete = exp_ids.len() as i64;
            protected_tx_skipped = eval.protected_skipped;
            summary_amount_paise = eval.summary_amount_paise.saturating_add(exp_amt);
            attachment_ids.extend(eval.attachment_ids);
            tx_ids_for_att = eval.eligible_tx_ids;
            exp_ids_for_att = exp_ids;
            if transactions_to_delete == 0 && expenses_to_delete == 0 {
                blockers.push(format!("No eligible transactions or expenses found before {}.", cutoff));
            }
            if protected_tx_skipped > 0 {
                warnings.push(format!(
                    "{} transaction(s) skipped due to Legal Hold or the configured retention period.",
                    protected_tx_skipped
                ));
            }
            scope_label = format!("Delete All Eligible Records Before {}", cutoff);
            report_impact_note = "All eligible pre-cutoff sales, purchases, payments, and expenses are permanently deleted from registers and replaced by daily summaries and customer carry-forward balances.".into();
        }
        "CLOSE_FINANCIAL_PERIOD" => {
            let pkey = req
                .period_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("periodKey is required".into()))?;
            let start = req
                .start_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("startDate is required".into()))?;
            let end = req
                .end_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("endDate is required".into()))?;
            parse_date_key(start)?;
            parse_date_key(end)?;
            if start > end {
                return Err(AppError::Validation("Period startDate cannot be after endDate".into()));
            }
            let already_closed: bool = conn.query_row(
                "SELECT COUNT(*) > 0 FROM closed_financial_periods WHERE period_key = ?1",
                [pkey],
                |r| r.get(0),
            )?;
            if already_closed {
                blockers.push(format!("Financial period '{}' is already closed.", pkey));
            }
            let eval = evaluate_tx_scope(conn, None, Some(start), None, Some(end), true)?;
            let (exp_ids, exp_amt) = evaluate_expense_scope(conn, Some(start), None, Some(end))?;
            transactions_to_delete = eval.eligible_tx_ids.len() as i64;
            transaction_items_to_delete = eval.items_count;
            expenses_to_delete = exp_ids.len() as i64;
            protected_tx_skipped = eval.protected_skipped;
            summary_amount_paise = eval.summary_amount_paise.saturating_add(exp_amt);
            tx_ids_for_att = eval.eligible_tx_ids;
            exp_ids_for_att = exp_ids;
            let lbl = req
                .period_label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(pkey);
            scope_label = format!("Close Financial Period {} ({} to {})", lbl, start, end);
            report_impact_note = "Period will be locked against backdated edits. Eligible detail is summarized and deleted. Unpaid expenses stay available for settlement.".into();
        }
        "RESET_WORKER_LEDGER" | "DELETE_WORKER_BEFORE_DATE" | "PERMANENT_DELETE_WORKER" => {
            let wid = req
                .customer_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::Validation("workerId (customerId) is required".into()))?;
            let status = get_worker_data_status(conn, wid)?;
            target_customer_name = Some(status.worker_name.clone());
            let net_bal = status.outstanding_wages_paise - status.available_advance_paise;
            before_balance_paise = net_bal;
            after_balance_paise = net_bal;
            if status.legal_hold {
                blockers.push(format!(
                    "Legal Hold is enabled for '{}'. Disable Legal Hold first.",
                    status.worker_name
                ));
            }
            if op == "PERMANENT_DELETE_WORKER" {
                for b in &status.blockers {
                    if !blockers.contains(b) {
                        blockers.push(b.clone());
                    }
                }
                parties_to_delete = 1;
            }
            let cutoff = if op == "DELETE_WORKER_BEFORE_DATE" {
                let c = req
                    .cutoff_date
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| AppError::Validation("cutoffDate is required".into()))?;
                parse_date_key(c)?;
                Some(c.to_string())
            } else {
                None
            };
            if op != "PERMANENT_DELETE_WORKER" {
                let policy = get_retention_policy_snapshot(conn)?;
                if let Some(statutory_cutoff) = policy.effective_statutory_cutoff_date {
                    if cutoff.as_ref().is_none_or(|requested| requested > &statutory_cutoff)
                        && worker_has_retained_payroll(conn, wid, &statutory_cutoff)?
                    {
                        blockers.push(format!("Payroll records are protected. Use a cutoff no later than {statutory_cutoff}."));
                    }
                }
            }
            let pay_cnt: i64 = match cutoff.as_deref() {
                Some(c) => conn.query_row(
                    "SELECT COUNT(*) FROM labour_payments WHERE labour_id = ?1 AND payment_date < ?2",
                    params![wid, c],
                    |r| r.get(0),
                )?,
                None => status.payment_count,
            };
            let adv_cnt: i64 = match cutoff.as_deref() {
                Some(c) => conn.query_row(
                    "SELECT COUNT(*) FROM labour_advance_entries WHERE staff_id = ?1 AND entry_date < ?2",
                    params![wid, c],
                    |r| r.get(0),
                )?,
                None => status.advance_count,
            };
            transactions_to_delete = pay_cnt + adv_cnt;
            protected_tx_skipped = 0;
            scope_label = match op.as_str() {
                "RESET_WORKER_LEDGER" => format!("Reset Worker Ledger — {}", status.worker_name),
                "DELETE_WORKER_BEFORE_DATE" => format!("Delete Worker Records Before {} — {}", cutoff.as_deref().unwrap_or(""), status.worker_name),
                _ => format!("Permanently Delete Worker — {}", status.worker_name),
            };
            report_impact_note = "Worker wage/advance balances are preserved via opening_net_balance_paise, historical payroll expenses & cash flow are preserved in historical_payroll_daily_summaries, and linked journals are consolidated.".into();
        }
        other => {
            return Err(AppError::Validation(format!(
                "Unsupported cleanup operation: {}",
                other
            )));
        }
    }

    // Estimate attachment unreferencing & bytes (excluding attachments still referenced elsewhere or in statutory archive)
    if attachment_ids.is_empty() && tx_ids_for_att.len() <= 2000 {
        for tid in &tx_ids_for_att {
            if let Some(aid) = conn
                .query_row(
                    "SELECT receipt_attachment_id FROM transactions WHERE id = ?1",
                    [tid],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()
                ?.flatten()
            {
                attachment_ids.insert(aid);
            }
        }
    }
    for eid in &exp_ids_for_att {
        if let Some(aid) = conn
            .query_row(
                "SELECT receipt_attachment_id FROM expenses WHERE id = ?1",
                [eid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            ?.flatten()
        {
            attachment_ids.insert(aid);
        }
    }
    if !attachment_ids.is_empty() {
        let tx_set: HashSet<&str> = tx_ids_for_att.iter().map(String::as_str).collect();
        let exp_set: HashSet<&str> = exp_ids_for_att.iter().map(String::as_str).collect();
        let mut removable = HashSet::new();
        'candidate: for aid in &attachment_ids {
            if protected_attachment(conn, aid)? { continue; }
            for (sql, removed) in [
                ("SELECT id FROM transactions WHERE receipt_attachment_id = ?1", &tx_set),
                ("SELECT id FROM expenses WHERE receipt_attachment_id = ?1", &exp_set),
            ] {
                let mut stmt = conn.prepare(sql)?;
                for id in stmt.query_map([aid], |r| r.get::<_, String>(0))? {
                    if !removed.contains(id?.as_str()) { continue 'candidate; }
                }
            }
            removable.insert(aid.clone());
        }
        attachment_ids = removable;
    }
    let mut est_att_bytes = 0u64;
    for aid in &attachment_ids {
        let sz: i64 = conn
            .query_row(
                "SELECT size_bytes FROM attachments WHERE id = ?1",
                [aid],
                |r| r.get(0),
            )?;
        est_att_bytes = est_att_bytes.saturating_add(sz.max(0) as u64);
    }

    let estimated_db_bytes_reclaimable = (transactions_to_delete as u64)
        .saturating_mul(420)
        .saturating_add((transaction_items_to_delete as u64).saturating_mul(160))
        .saturating_add((expenses_to_delete as u64).saturating_mul(280));

    let preview_id = Uuid::new_v4().to_string();
    let snapshot_hash = compute_snapshot_hash(conn)?;
    let now = Utc::now();
    let expires_at = (now + Duration::minutes(15)).to_rfc3339();
    Ok(CleanupPreviewResult {
        preview_id,
        snapshot_hash,
        expires_at,
        operation: op,
        scope_label,
        can_execute: blockers.is_empty(),
        blockers,
        warnings,
        target_customer_name,
        before_balance_paise,
        after_balance_paise,
        transactions_to_delete,
        transaction_items_to_delete,
        expenses_to_delete,
        attachments_to_unreference: attachment_ids.len() as i64,
        parties_to_delete,
        protected_tx_skipped,
        statutory_records_to_archive,
        summary_amount_paise,
        estimated_db_bytes_reclaimable,
        estimated_attachment_bytes_reclaimable: est_att_bytes,
        report_impact_note,
    })
}

/// Summarizes eligible non-reversed, non-opening transactions into `historical_tx_daily_summaries`
/// and `historical_party_daily_summaries`, returns per-customer deleted counter deltas
/// `(product_sent, product_received, payment_received, payment_given)`,
/// and deletes all `tx_ids` safely (clearing `reversal_of_tx_id` self-FKs first).
fn summarize_and_delete_transactions(
    tx: &Connection,
    tx_ids: &[String],
    now_str: &str,
) -> AppResult<(i64, Vec<String>, BTreeMap<String, (i64, i64, i64, i64)>)> {
    if tx_ids.is_empty() {
        return Ok((0, Vec::new(), BTreeMap::new()));
    }

    let fingerprint_expiry = (chrono::DateTime::parse_from_rfc3339(now_str)
        .map_err(|err| AppError::Internal(format!("Invalid cleanup timestamp: {err}")))? + Duration::days(730))
        .to_rfc3339();

    #[derive(Default)]
    struct DayBucket {
        sales_sent_count: i64,
        sales_sent_amount_paise: i64,
        sales_sent_subtotal_paise: i64,
        sales_sent_freight_paise: i64,
        sales_sent_paid_paise: i64,
        sales_sent_direct_cost_paise: i64,
        sales_returns_subtotal_paise: i64,
        sales_returns_freight_paise: i64,
        sales_returns_direct_cost_paise: i64,
        sales_returns_costed_count: i64,
        sales_returns_uncosted_count: i64,
        costed_lines_count: i64,
        uncosted_lines_count: i64,
        products_received_count: i64,
        products_received_amount_paise: i64,
        products_received_paid_paise: i64,
        payments_received_paise: i64,
        payments_given_paise: i64,
        adj_receivable_paise: i64,
        adj_payable_paise: i64,
        cgst_paise: i64,
        sgst_paise: i64,
        igst_paise: i64,
    }

    #[derive(Default)]
    struct PartyDayBucket {
        customer_name: String,
        sales_sent_amount_paise: i64,
        products_received_amount_paise: i64,
        payments_received_paise: i64,
        payments_given_paise: i64,
        adj_receivable_paise: i64,
        adj_payable_paise: i64,
    }

    let mut buckets: BTreeMap<(String, String), DayBucket> = BTreeMap::new();
    let mut party_buckets: BTreeMap<(String, String), PartyDayBucket> = BTreeMap::new();
    let mut party_deltas: BTreeMap<String, (i64, i64, i64, i64)> = BTreeMap::new();
    let mut attachment_ids = Vec::new();
    let mut total_summary_amount = 0i64;

    let mut st_tx = tx.prepare_cached(
        "SELECT t.customer_id, c.name, t.tx_date, t.category, t.transaction_type, t.doc_kind,
                t.amount_paise, t.paid_amount_paise, t.outward_freight_paise,
                t.cgst_paise, t.sgst_paise, t.igst_paise, t.subtotal_paise,
                t.payment_method, t.receipt_attachment_id, t.is_reversed,
                t.total_direct_cost_paise, t.reference_no, t.received_kind
         FROM transactions t INDEXED BY sqlite_autoindex_transactions_1
         CROSS JOIN customers c INDEXED BY sqlite_autoindex_customers_1 ON c.id = t.customer_id
         WHERE t.id = ?1",
    )?;
    let mut st_items = tx.prepare_cached(
        "SELECT
            COALESCE(SUM(CASE WHEN direct_cost_paise IS NOT NULL THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN direct_cost_paise IS NULL THEN 1 ELSE 0 END), 0)
         FROM transaction_items INDEXED BY idx_tx_items_tx WHERE transaction_id = ?1",
    )?;

    for tid in tx_ids {
        let row: Option<(
            String,
            String,
            String,
            String,
            String,
            String,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            Option<String>,
            Option<String>,
            i64,
            i64,
            String,
            Option<String>,
        )> = st_tx
            .query_row(
                [tid],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                        r.get(13)?,
                        r.get(14)?,
                        r.get(15)?,
                        r.get(16)?,
                        r.get(17)?,
                        r.get(18)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            cid,
            cname,
            tx_date,
            cat,
            ttype,
            doc_kind,
            amt,
            paid,
            freight,
            cgst,
            sgst,
            igst,
            subtotal,
            pm,
            att_id,
            is_rev,
            direct_cost,
            ref_no,
            received_kind,
        )) = row
        else {
            continue;
        };
        if let Some(aid) = att_id {
            attachment_ids.push(aid);
        }
        if is_rev != 0 || doc_kind == "REVERSAL" || cat == "OPENING" {
            continue;
        }
        total_summary_amount = total_summary_amount.saturating_add(amt);
        let pm_key = pm.unwrap_or_default().trim().to_lowercase();
        let fp_date = tx_date.clone();
        let pb = party_buckets
            .entry((cid.clone(), tx_date.clone()))
            .or_insert_with(|| PartyDayBucket {
                customer_name: cname.clone(),
                ..Default::default()
            });
        let pd = party_deltas.entry(cid.clone()).or_insert((0, 0, 0, 0));
        let b = buckets.entry((tx_date, pm_key)).or_default();
        match (cat.as_str(), ttype.as_str(), doc_kind.as_str()) {
            ("SALE", "sent", _) => {
                b.sales_sent_count += 1;
                b.sales_sent_amount_paise += amt;
                b.sales_sent_subtotal_paise += subtotal;
                b.sales_sent_freight_paise += freight;
                b.sales_sent_paid_paise += paid;
                b.sales_sent_direct_cost_paise += direct_cost;
                b.cgst_paise += cgst;
                b.sgst_paise += sgst;
                b.igst_paise += igst;
                pb.sales_sent_amount_paise += amt;
                pb.payments_received_paise += paid;
                pd.0 += amt;
                pd.2 += paid;
                let (costed, uncosted): (i64, i64) = st_items.query_row(
                    [tid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                b.costed_lines_count += costed;
                b.uncosted_lines_count += uncosted;
            }
            ("SALE", "received", _) => {
                b.products_received_count += 1;
                b.products_received_amount_paise += amt;
                b.products_received_paid_paise += paid;
                if received_kind.as_deref() == Some("SALES_RETURN") {
                    b.sales_returns_subtotal_paise += subtotal;
                    b.sales_returns_freight_paise += freight;
                    b.sales_returns_direct_cost_paise += direct_cost;
                    b.cgst_paise -= cgst;
                    b.sgst_paise -= sgst;
                    b.igst_paise -= igst;
                    let (costed, uncosted): (i64, i64) = st_items.query_row(
                        [tid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    b.sales_returns_costed_count += costed;
                    b.sales_returns_uncosted_count += uncosted;
                }
                pb.products_received_amount_paise += amt;
                pb.payments_given_paise += paid;
                pd.1 += amt;
                pd.3 += paid;
            }
            ("PAYMENT", "received", _) => {
                b.payments_received_paise += amt;
                pb.payments_received_paise += amt;
                pd.2 += amt;
                let fp = crate::storage::compute_payment_fingerprint(&cid, amt, &fp_date, &ref_no);
                crate::storage::store_historical_payment_fingerprint(
                    tx, &fp, &fp_date, amt, now_str, &fingerprint_expiry,
                )?;
            }
            ("PAYMENT", "paid" | "sent", _) => {
                b.payments_given_paise += amt;
                pb.payments_given_paise += amt;
                pd.3 += amt;
                let fp = crate::storage::compute_payment_fingerprint(&cid, amt, &fp_date, &ref_no);
                crate::storage::store_historical_payment_fingerprint(
                    tx, &fp, &fp_date, amt, now_str, &fingerprint_expiry,
                )?;
            }
            (_, _, "ADJ_RECEIVABLE") => {
                b.adj_receivable_paise += amt;
                pb.adj_receivable_paise += amt;
            }
            (_, _, "ADJ_PAYABLE") => {
                b.adj_payable_paise += amt;
                pb.adj_payable_paise += amt;
            }
            _ => {}
        }
    }

    for ((sdate, pm), b) in buckets {
        let epoch = ist_start_of_day_epoch_ms(&sdate)?;
        let sid = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO historical_tx_daily_summaries (
                id, summary_date, summary_date_epoch_ms, payment_method,
                sales_sent_count, sales_sent_amount_paise, sales_sent_subtotal_paise,
                sales_sent_freight_paise, sales_sent_paid_paise, sales_sent_direct_cost_paise,
                sales_returns_subtotal_paise, sales_returns_freight_paise, sales_returns_direct_cost_paise,
                sales_returns_costed_count, sales_returns_uncosted_count,
                costed_lines_count, uncosted_lines_count,
                products_received_count, products_received_amount_paise, products_received_paid_paise,
                payments_received_paise, payments_given_paise,
                adj_receivable_paise, adj_payable_paise,
                cgst_paise, sgst_paise, igst_paise,
                created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4,
                ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?28
             )
             ON CONFLICT(summary_date, payment_method) DO UPDATE SET
                sales_sent_count = sales_sent_count + excluded.sales_sent_count,
                sales_sent_amount_paise = sales_sent_amount_paise + excluded.sales_sent_amount_paise,
                sales_sent_subtotal_paise = sales_sent_subtotal_paise + excluded.sales_sent_subtotal_paise,
                sales_sent_freight_paise = sales_sent_freight_paise + excluded.sales_sent_freight_paise,
                sales_sent_paid_paise = sales_sent_paid_paise + excluded.sales_sent_paid_paise,
                sales_sent_direct_cost_paise = sales_sent_direct_cost_paise + excluded.sales_sent_direct_cost_paise,
                sales_returns_subtotal_paise = sales_returns_subtotal_paise + excluded.sales_returns_subtotal_paise,
                sales_returns_freight_paise = sales_returns_freight_paise + excluded.sales_returns_freight_paise,
                sales_returns_direct_cost_paise = sales_returns_direct_cost_paise + excluded.sales_returns_direct_cost_paise,
                sales_returns_costed_count = sales_returns_costed_count + excluded.sales_returns_costed_count,
                sales_returns_uncosted_count = sales_returns_uncosted_count + excluded.sales_returns_uncosted_count,
                costed_lines_count = costed_lines_count + excluded.costed_lines_count,
                uncosted_lines_count = uncosted_lines_count + excluded.uncosted_lines_count,
                products_received_count = products_received_count + excluded.products_received_count,
                products_received_amount_paise = products_received_amount_paise + excluded.products_received_amount_paise,
                products_received_paid_paise = products_received_paid_paise + excluded.products_received_paid_paise,
                payments_received_paise = payments_received_paise + excluded.payments_received_paise,
                payments_given_paise = payments_given_paise + excluded.payments_given_paise,
                adj_receivable_paise = adj_receivable_paise + excluded.adj_receivable_paise,
                adj_payable_paise = adj_payable_paise + excluded.adj_payable_paise,
                cgst_paise = cgst_paise + excluded.cgst_paise,
                sgst_paise = sgst_paise + excluded.sgst_paise,
                igst_paise = igst_paise + excluded.igst_paise,
                updated_at = excluded.updated_at",
            params![
                sid,
                sdate,
                epoch,
                pm,
                b.sales_sent_count,
                b.sales_sent_amount_paise,
                b.sales_sent_subtotal_paise,
                b.sales_sent_freight_paise,
                b.sales_sent_paid_paise,
                b.sales_sent_direct_cost_paise,
                b.sales_returns_subtotal_paise,
                b.sales_returns_freight_paise,
                b.sales_returns_direct_cost_paise,
                b.sales_returns_costed_count,
                b.sales_returns_uncosted_count,
                b.costed_lines_count,
                b.uncosted_lines_count,
                b.products_received_count,
                b.products_received_amount_paise,
                b.products_received_paid_paise,
                b.payments_received_paise,
                b.payments_given_paise,
                b.adj_receivable_paise,
                b.adj_payable_paise,
                b.cgst_paise,
                b.sgst_paise,
                b.igst_paise,
                now_str
            ],
        )?;
    }

    for ((cid, sdate), pb) in party_buckets {
        let epoch = ist_start_of_day_epoch_ms(&sdate)?;
        tx.execute(
            "INSERT INTO historical_party_daily_summaries (
                customer_id, customer_name, summary_date, summary_date_epoch_ms,
                sales_sent_amount_paise, products_received_amount_paise,
                payments_received_paise, payments_given_paise,
                adj_receivable_paise, adj_payable_paise,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(customer_id, summary_date) DO UPDATE SET
                customer_name = excluded.customer_name,
                sales_sent_amount_paise = sales_sent_amount_paise + excluded.sales_sent_amount_paise,
                products_received_amount_paise = products_received_amount_paise + excluded.products_received_amount_paise,
                payments_received_paise = payments_received_paise + excluded.payments_received_paise,
                payments_given_paise = payments_given_paise + excluded.payments_given_paise,
                adj_receivable_paise = adj_receivable_paise + excluded.adj_receivable_paise,
                adj_payable_paise = adj_payable_paise + excluded.adj_payable_paise,
                updated_at = excluded.updated_at",
            params![
                cid,
                pb.customer_name,
                sdate,
                epoch,
                pb.sales_sent_amount_paise,
                pb.products_received_amount_paise,
                pb.payments_received_paise,
                pb.payments_given_paise,
                pb.adj_receivable_paise,
                pb.adj_payable_paise,
                now_str
            ],
        )?;
    }

    // Consolidate linked accounting journals BEFORE deleting operational rows
    let _jcons = consolidate_journals_for_sources_in_tx(tx, tx_ids, now_str)?;

    // Clear reversal self-FKs and non-protected invoice links in O(N) via temp table
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _cleanup_tx_ids (id TEXT PRIMARY KEY);
         DELETE FROM _cleanup_tx_ids;",
    )?;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO _cleanup_tx_ids (id) VALUES (?1)")?;
        for tid in tx_ids {
            ins.execute([tid])?;
        }
    }
    tx.execute_batch(
        "UPDATE transactions SET reversal_of_tx_id = NULL
         WHERE reversal_of_tx_id IN (SELECT id FROM _cleanup_tx_ids);
         UPDATE transactions SET reversal_of_tx_id = NULL
         WHERE id IN (SELECT id FROM _cleanup_tx_ids) AND reversal_of_tx_id IS NOT NULL;
         UPDATE invoices SET linked_sale_tx_id = NULL
         WHERE linked_sale_tx_id IS NOT NULL
           AND linked_sale_tx_id IN (SELECT id FROM _cleanup_tx_ids);
         DELETE FROM transactions WHERE id IN (SELECT id FROM _cleanup_tx_ids);
         DELETE FROM audit_log WHERE entity_type = 'transaction' AND entity_id IN (SELECT id FROM _cleanup_tx_ids);
         DELETE FROM _cleanup_tx_ids;",
    )?;

    Ok((total_summary_amount, attachment_ids, party_deltas))
}

fn summarize_and_delete_expenses(
    tx: &Connection,
    exp_ids: &[String],
    now_str: &str,
) -> AppResult<(i64, Vec<String>)> {
    if exp_ids.is_empty() {
        return Ok((0, Vec::new()));
    }
    let mut buckets: BTreeMap<(String, String), (i64, i64, i64)> = BTreeMap::new();
    let mut att_ids = Vec::new();
    let mut total_amt = 0i64;

    for eid in exp_ids {
        let row: Option<(String, String, i64, i64, i64, Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT expense_date, category, amount_paise, is_paid, is_reversed, receipt_attachment_id, paid_date
                 FROM expenses WHERE id = ?1",
                [eid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((edate, cat, amt, is_paid, is_rev, aid, paid_date)) = row else {
            continue;
        };
        if let Some(a) = aid {
            att_ids.push(a);
        }
        if is_rev != 0 {
            continue;
        }
        total_amt = total_amt.saturating_add(amt);
        let entry = buckets.entry((edate.clone(), cat.clone())).or_default();
        entry.0 += amt;
        entry.2 += 1;
        if is_paid != 0 {
            let settlement_day = paid_date.unwrap_or(edate);
            buckets.entry((settlement_day, cat)).or_default().1 += amt;
        }
    }

    for ((sdate, cat), (tot, paid, cnt)) in buckets {
        let epoch = ist_start_of_day_epoch_ms(&sdate)?;
        let sid = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO historical_expense_daily_summaries (
                id, summary_date, summary_date_epoch_ms, category,
                total_amount_paise, paid_amount_paise, expense_count, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(summary_date, category) DO UPDATE SET
                total_amount_paise = total_amount_paise + excluded.total_amount_paise,
                paid_amount_paise = paid_amount_paise + excluded.paid_amount_paise,
                expense_count = expense_count + excluded.expense_count,
                updated_at = excluded.updated_at",
            params![sid, sdate, epoch, cat, tot, paid, cnt, now_str],
        )?;
    }

    // Consolidate linked accounting journals BEFORE deleting operational expense rows
    let _jcons = consolidate_journals_for_sources_in_tx(tx, exp_ids, now_str)?;

    for eid in exp_ids {
        tx.execute(
            "UPDATE expenses SET reversal_of_id = NULL WHERE reversal_of_id = ?1 OR id = ?1",
            [eid],
        )?;
    }
    for eid in exp_ids {
        tx.execute("DELETE FROM expenses WHERE id = ?1", [eid])?;
    }

    Ok((total_amt, att_ids))
}

fn reconcile_customer_carry_forward(
    tx: &Connection,
    customer_id: &str,
    carry_date: &str,
    now_str: &str,
) -> AppResult<i64> {
    let target_due: i64 = tx.query_row(
        "SELECT current_due_paise FROM customers WHERE id = ?1",
        [customer_id],
        |r| r.get(0),
    )?;

    let opening_ids = tx
        .prepare_cached("SELECT id FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'")?
        .query_map([customer_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    consolidate_journals_for_sources_in_tx(tx, &opening_ids, now_str)?;
    tx.execute(
        "DELETE FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'",
        [customer_id],
    )?;

    let remaining_fin = compute_customer_financials(tx, customer_id)?.current_balance_paise;
    let needed_opening = target_due - remaining_fin;

    if needed_opening != 0 {
        let doc_kind = if needed_opening > 0 {
            "OPENING_RECEIVABLE"
        } else {
            "OPENING_PAYABLE"
        };
        let tx_id = Uuid::new_v4().to_string();
        let epoch = ist_start_of_day_epoch_ms(carry_date)?;
        tx.execute(
            "INSERT INTO transactions (
                id, customer_id, tx_date, tx_date_epoch_ms,
                category, transaction_type, amount_paise, paid_amount_paise,
                transportation_cost_paise, outward_freight_paise, discount_paise,
                cgst_paise, sgst_paise, igst_paise, subtotal_paise,
                payment_method, reference_no, notes, receipt_attachment_id,
                idempotency_key, doc_kind, is_reversed, reversal_of_tx_id,
                total_direct_cost_paise, gross_profit_paise, cost_status,
                created_at, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4,
                'OPENING', 'opening', ?5, 0,
                0, 0, 0,
                0, 0, 0, 0,
                NULL, '', 'Balance Carried Forward', NULL,
                ?6, ?7, 0, NULL,
                0, 0, 'NOT_APPLICABLE',
                ?8, ?8
            )",
            params![
                tx_id,
                customer_id,
                carry_date,
                epoch,
                needed_opening.abs(),
                format!("carry_opening_{}", tx_id),
                doc_kind,
                now_str
            ],
        )?;
    }

    let (retained_purchase, retained_paid): (i64, i64) = tx.query_row(
        "SELECT retained_product_sent_paise, retained_payment_received_paise
         FROM customers WHERE id = ?1",
        [customer_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let (tot_purchase, tot_paid): (i64, i64) = tx.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE
                WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise
                WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise
                ELSE 0 END), 0)
         FROM transactions
         WHERE customer_id = ?1 AND is_reversed = 0 AND doc_kind != 'REVERSAL'",
        [customer_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    tx.execute(
        "UPDATE customers
         SET opening_balance_paise = ?1,
             total_purchase_paise = ?2,
             total_paid_paise = ?3,
             updated_at = ?4
         WHERE id = ?5",
        params![
            needed_opening,
            retained_purchase + tot_purchase,
            retained_paid + tot_paid,
            now_str,
            customer_id
        ],
    )?;

    let post_fin = compute_customer_financials(tx, customer_id)?.current_balance_paise;
    if post_fin != target_due {
        return Err(AppError::Internal(format!(
            "Carry-forward balance verification failed for customer {}: expected {}, got {}",
            customer_id, target_due, post_fin
        )));
    }
    Ok(needed_opening)
}

pub(super) fn protected_attachment(conn: &Connection, id: &str) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM statutory_archived_transactions WHERE receipt_attachment_id=?1)
         OR EXISTS(SELECT 1 FROM business_profile WHERE logo_attachment_id=?1)",
        [id], |r| r.get(0))?)
}

fn queue_unreferenced_attachments(
    tx: &Connection,
    candidate_att_ids: &[String],
    reason: &str,
    now_str: &str,
) -> AppResult<i64> {
    let mut queued = 0i64;
    let unique: HashSet<&String> = candidate_att_ids.iter().collect();
    for aid in unique {
        let ref_tx: i64 = tx.query_row(
            "SELECT COUNT(*) FROM transactions WHERE receipt_attachment_id = ?1",
            [aid],
            |r| r.get(0),
        )?;
        let ref_exp: i64 = tx.query_row(
            "SELECT COUNT(*) FROM expenses WHERE receipt_attachment_id = ?1",
            [aid],
            |r| r.get(0),
        )?;
        if ref_tx > 0 || ref_exp > 0 || protected_attachment(tx, aid)? {
            continue;
        }
        let paths_row: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT relative_path, thumbnail_path FROM attachments WHERE id = ?1",
                [aid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((rel, thumb)) = paths_row {
            tx.execute("DELETE FROM attachments WHERE id = ?1", [aid])?;
            tx.execute(
                "INSERT INTO pending_file_deletions (id, relative_path, reason, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![Uuid::new_v4().to_string(), rel, reason, now_str],
            )?;
            queued += 1;
            if let Some(t) = thumb {
                if !t.trim().is_empty() {
                    tx.execute(
                        "INSERT INTO pending_file_deletions (id, relative_path, reason, created_at)
                         VALUES (?1, ?2, ?3, ?4)",
                        params![Uuid::new_v4().to_string(), t, reason, now_str],
                    )?;
                }
            }
        }
    }
    Ok(queued)
}

/// Copies statutorily required transactions and their line items into the separate
/// `statutory_archived_transactions` / `statutory_archived_transaction_items` archive
/// so the active customer/supplier ledger can reset without losing statutory records.
fn archive_statutory_transactions(
    tx: &Connection,
    tx_ids: &[String],
    audit_id: &str,
    cleanup_generation: i64,
    archived_at: &str,
) -> AppResult<i64> {
    if tx_ids.is_empty() {
        return Ok(0);
    }
    let policy = get_retention_policy_snapshot(tx)?;
    let mut reasons = Vec::new();
    if policy.gst_earliest_deletable_date.is_some() {
        reasons.push("GST 72-month retention");
    }
    if policy.companies_act_earliest_deletable_date.is_some() {
        reasons.push("Companies Act 8-FY retention");
    }
    if reasons.is_empty() {
        reasons.push("Statutory invoice retention");
    }
    let default_reason = reasons.join(" + ");

    let mut archived_cnt = 0i64;
    let mut fetch_tx_date = tx.prepare_cached("SELECT tx_date FROM transactions WHERE id = ?1")?;
    let mut ins_tx = tx.prepare_cached(
        "INSERT OR REPLACE INTO statutory_archived_transactions (
            id, customer_id, tx_date, tx_date_epoch_ms,
            category, transaction_type, doc_kind, received_kind,
            amount_paise, paid_amount_paise,
            transportation_cost_paise, outward_freight_paise, discount_paise,
            cgst_paise, sgst_paise, igst_paise, subtotal_paise,
            payment_method, reference_no, notes, receipt_attachment_id,
            is_reversed, reversal_of_tx_id,
            total_direct_cost_paise, gross_profit_paise, cost_status,
            linked_invoice_id, linked_invoice_number,
            retention_reason, retention_until_date,
            cleanup_audit_id, cleanup_generation,
            original_created_at, archived_at
         )
         SELECT
            t.id, t.customer_id, t.tx_date, t.tx_date_epoch_ms,
            t.category, t.transaction_type, t.doc_kind, t.received_kind,
            t.amount_paise, t.paid_amount_paise,
            t.transportation_cost_paise, t.outward_freight_paise, t.discount_paise,
            t.cgst_paise, t.sgst_paise, t.igst_paise, t.subtotal_paise,
            t.payment_method, t.reference_no, t.notes, t.receipt_attachment_id,
            t.is_reversed, t.reversal_of_tx_id,
            t.total_direct_cost_paise, t.gross_profit_paise, t.cost_status,
            (SELECT i.id FROM invoices i WHERE i.linked_sale_tx_id = t.id ORDER BY i.created_at DESC LIMIT 1),
            (SELECT i.invoice_number FROM invoices i WHERE i.linked_sale_tx_id = t.id ORDER BY i.created_at DESC LIMIT 1),
            ?1, ?2, ?3, ?4, t.created_at, ?5
         FROM transactions t
         WHERE t.id = ?6",
    )?;
    for tid in tx_ids {
        let tx_date: Option<String> = fetch_tx_date.query_row([tid], |r| r.get(0)).optional()?;
        let Some(tdate) = tx_date else {
            continue;
        };
        let retention_until = crate::services::retention_policy::statutory_retention_until_for_tx_date(
            &tdate,
            &policy.entity_type,
            &policy.gst_registration_type,
        );
        archived_cnt += ins_tx.execute(params![
            default_reason,
            retention_until,
            audit_id,
            cleanup_generation,
            archived_at,
            tid
        ])? as i64;
    }

    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _archive_tx_ids (id TEXT PRIMARY KEY);
         DELETE FROM _archive_tx_ids;",
    )?;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO _archive_tx_ids (id) VALUES (?1)")?;
        for tid in tx_ids {
            ins.execute([tid])?;
        }
    }

    tx.execute(
        "INSERT OR REPLACE INTO statutory_archived_transaction_items (
            id, archived_tx_id, line_order, product_id, name, unit,
            qty_milli, price_paise, discount_paise, tax_bps, hsn_code, direct_cost_paise
         )
         SELECT
            CAST(ti.transaction_id || ':' || ti.id AS TEXT),
            ti.transaction_id, ti.line_order, ti.product_id, ti.name, ti.unit,
            ti.qty_milli, ti.price_paise, ti.discount_paise, ti.tax_bps, ti.hsn_code, ti.direct_cost_paise
         FROM transaction_items ti
         WHERE ti.transaction_id IN (SELECT id FROM _archive_tx_ids)",
        [],
    )?;

    tx.execute("DELETE FROM _archive_tx_ids", [])?;
    Ok(archived_cnt as i64)
}

pub fn execute_cleanup(
    conn: &mut Connection,
    paths: &DbPaths,
    account_id: &str,
    req: CleanupExecuteRequest,
) -> AppResult<CleanupExecuteResult> {
    execute_cleanup_with_progress(conn, paths, account_id, req, |_| {})
}

pub(crate) fn execute_cleanup_with_progress(
    conn: &mut Connection,
    paths: &DbPaths,
    account_id: &str,
    req: CleanupExecuteRequest,
    progress: impl Fn(&'static str),
) -> AppResult<CleanupExecuteResult> {
    progress("validating");
    let preview_op_hint: Option<String> = conn
        .query_row(
            "SELECT operation FROM data_cleanup_previews WHERE preview_id = ?1",
            [&req.preview_id],
            |r| r.get(0),
        )
        .optional()?;
    let expected_phrase = expected_confirmation_phrase(preview_op_hint.as_deref().unwrap_or(""));
    if req.confirmation_phrase.trim() != expected_phrase {
        return Err(AppError::Validation(format!(
            "Confirmation phrase must be exactly '{}'",
            expected_phrase
        )));
    }
    if !req.acknowledge_backup_copies {
        return Err(AppError::Validation(
            "You must acknowledge that older local/cloud backups may still retain deleted records until replaced.".into(),
        ));
    }

    let before_db_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0) as i64;
    let now_dt = Utc::now();
    let now_str = now_dt.to_rfc3339();
    let today_ist = now_dt
        .with_timezone(&Kolkata)
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();

    let (
        audit_id,
        operation,
        new_gen,
        deleted_transactions,
        deleted_expenses,
        deleted_parties,
        protected_records_retained,
        archived_statutory_records,
        attachments_queued_for_deletion,
        before_balance_paise,
        after_balance_paise,
        balance_mismatches,
        trial_balance_ok,
    ) = {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        auth::verify_account_password(&tx, account_id, req.pin)?;
        let audit_id = Uuid::new_v4().to_string();
        let new_gen = get_cleanup_generation(&tx)?.checked_add(1).ok_or_else(|| AppError::Validation("Cleanup generation exhausted".into()))?;

        let preview_row: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT operation, payload_json, snapshot_hash, expires_at
                 FROM data_cleanup_previews WHERE preview_id = ?1",
                [&req.preview_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((op, payload_json, preview_hash, expires_at)) = preview_row else {
            return Err(AppError::NotFound(
                "Cleanup preview not found or already consumed. Generate a new preview.".into(),
            ));
        };
        if expires_at < now_str {
            return Err(AppError::Conflict(
                "Cleanup preview has expired. Please generate a fresh preview.".into(),
            ));
        }
        let parsed_req: CleanupPreviewRequest = serde_json::from_str(&payload_json)
            .map_err(|e| AppError::Internal(format!("Invalid preview payload: {e}")))?;

        if compute_snapshot_hash(&tx)? != preview_hash {
            return Err(AppError::Conflict(
                "Database state changed since preview was generated. Please generate a fresh preview.".into(),
            ));
        }
        let preview_check = prepare_cleanup_preview(&tx, &parsed_req)?;
        if !preview_check.can_execute {
            return Err(AppError::Conflict(preview_check.blockers.join(" ")));
        }

        progress("snapshot");
        let scoped_customer = match op.as_str() {
            "RESET_CUSTOMER_WITH_BALANCE" | "DELETE_CUSTOMER_BEFORE_DATE" => {
                Some(parsed_req.customer_id.as_deref().ok_or_else(|| {
                    AppError::Validation("A customer is required for ledger cleanup.".into())
                })?)
            }
            _ => None,
        };
        let scoped_report = scoped_customer
            .map(|customer_id| customer_cleanup_report_snapshot(&tx, customer_id))
            .transpose()?;
        let workspace_report = if scoped_customer.is_none() {
            Some((
                get_trial_balance(&tx, None)?,
                get_profit_and_loss(&tx, None, None)?,
                get_cash_flow(&tx, None, None)?,
                snapshot_worker_balances(&tx)?,
            ))
        } else {
            None
        };
        let pre_customer_balances = snapshot_customer_balances(&tx)?;

        let mut del_tx_count = 0i64;
        let mut del_exp_count = 0i64;
        let mut del_party_count = 0i64;
        let mut prot_count = 0i64;
        let mut arch_stat_count = 0i64;
        let mut sum_amt = 0i64;
        let mut all_att_ids = Vec::new();
        let mut affected_customers: HashSet<String> = HashSet::new();
        let mut before_bal = 0i64;
        let mut after_bal = 0i64;
        let carry_date = parsed_req
            .cutoff_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&today_ist)
            .to_string();

        progress("applying");
        match op.as_str() {
            "RESET_CUSTOMER_WITH_BALANCE"
            | "RESET_CUSTOMER_FRESH_ZERO"
            | "DELETE_CUSTOMER_BEFORE_DATE" => {
                let cid = parsed_req.customer_id.as_deref().unwrap();
                before_bal = tx.query_row(
                    "SELECT current_due_paise FROM customers WHERE id = ?1",
                    [cid],
                    |r| r.get(0),
                )?;
                let cutoff = if op == "DELETE_CUSTOMER_BEFORE_DATE" {
                    parsed_req.cutoff_date.as_deref()
                } else {
                    None
                };
                let eval = evaluate_party_ledger_scope(&tx, cid, cutoff)?;
                prot_count = eval.protected_skipped;
                del_tx_count = eval.eligible_tx_ids.len() as i64;
                arch_stat_count = archive_statutory_transactions(
                    &tx,
                    &eval.statutory_archive_tx_ids,
                    &audit_id,
                    new_gen,
                    &now_str,
                )?;
                if arch_stat_count != eval.statutory_archive_tx_ids.len() as i64 {
                    return Err(AppError::Internal(
                        "Cleanup aborted: statutory archive is incomplete".into(),
                    ));
                }
                let mut all_removed_ids = eval.eligible_tx_ids;
                all_removed_ids.extend(eval.statutory_archive_tx_ids);
                let (sa, atts, party_deltas) =
                    summarize_and_delete_transactions(&tx, &all_removed_ids, &now_str)?;
                sum_amt = sa;
                all_att_ids.extend(atts);
                if op == "DELETE_CUSTOMER_BEFORE_DATE" {
                    let (ds, dr, dpi, dpo) = party_deltas.get(cid).copied().unwrap_or((0, 0, 0, 0));
                    tx.execute(
                        "UPDATE customers
                         SET retained_product_sent_paise = retained_product_sent_paise + ?1,
                             retained_product_received_paise = retained_product_received_paise + ?2,
                             retained_payment_received_paise = retained_payment_received_paise + ?3,
                             retained_payment_given_paise = retained_payment_given_paise + ?4
                         WHERE id = ?5",
                        params![ds, dr, dpi, dpo, cid],
                    )?;
                } else {
                    // Complete ledger reset zeroes customer page counters while Business Analysis
                    // retains full totals via historical_tx_daily_summaries & historical_party_daily_summaries.
                    tx.execute(
                        "UPDATE customers
                         SET retained_product_sent_paise = 0,
                             retained_product_received_paise = 0,
                             retained_payment_received_paise = 0,
                             retained_payment_given_paise = 0
                         WHERE id = ?1",
                        [cid],
                    )?;
                }
                reconcile_customer_carry_forward(&tx, cid, &carry_date, &now_str)?;
                after_bal = tx.query_row(
                    "SELECT current_due_paise FROM customers WHERE id = ?1",
                    [cid],
                    |r| r.get(0),
                )?;
            }
            "PERMANENT_DELETE_CUSTOMER" => {
                let cid = parsed_req.customer_id.as_deref().unwrap();
                let eval = evaluate_tx_scope(&tx, Some(cid), None, None, None, false)?;
                del_tx_count = eval.eligible_tx_ids.len() as i64;
                let (sa, atts, _) =
                    summarize_and_delete_transactions(&tx, &eval.eligible_tx_ids, &now_str)?;
                sum_amt = sa;
                all_att_ids.extend(atts);
                let mut opening_ids = Vec::new();
                {
                    let mut st_op = tx.prepare_cached(
                        "SELECT id FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'",
                    )?;
                    for oid in st_op.query_map([cid], |r| r.get::<_, String>(0))?.flatten() {
                        opening_ids.push(oid);
                    }
                }
                if !opening_ids.is_empty() {
                    let _ = consolidate_journals_for_sources_in_tx(&tx, &opening_ids, &now_str)?;
                }
                tx.execute(
                    "DELETE FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'",
                    [cid],
                )?;
                tx.execute(
                    "DELETE FROM historical_party_daily_summaries WHERE customer_id = ?1",
                    [cid],
                )?;
                tx.execute("DELETE FROM app_metadata WHERE key IN
                    (SELECT 'issued_pdf_v1:' || id FROM invoices WHERE customer_id=?1)", [cid])?;
                tx.execute("DELETE FROM invoices WHERE customer_id = ?1", [cid])?;
                tx.execute("DELETE FROM customers WHERE id = ?1", [cid])?;
                tx.execute(
                    "UPDATE data_cleanup_audit
                     SET scope_label = operation || ' — Deleted Party',
                         target_party_id = NULL,
                         notes = ''
                     WHERE target_party_id = ?1",
                    [cid],
                )?;
                tx.execute(
                    "DELETE FROM audit_log
                     WHERE entity_type = 'transaction'
                       AND log_category = 'OPERATIONAL'
                       AND action = 'TX_EDITED'
                       AND entity_id IS NOT NULL
                       AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.id = audit_log.entity_id)
                       AND NOT EXISTS (SELECT 1 FROM statutory_archived_transactions s WHERE s.id = audit_log.entity_id)",
                    [],
                )?;
                del_party_count = 1;
            }
            "CLEAN_SETTLED_PARTIES" => {
                let (party_ids, skipped) = find_settled_deletable_parties(
                    &tx,
                    parsed_req
                        .cutoff_date
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                )?;
                prot_count = skipped;
                for cid in party_ids {
                    let eval = evaluate_tx_scope(&tx, Some(&cid), None, None, None, false)?;
                    del_tx_count += eval.eligible_tx_ids.len() as i64;
                    let (sa, atts, _) =
                        summarize_and_delete_transactions(&tx, &eval.eligible_tx_ids, &now_str)?;
                    sum_amt = sum_amt.saturating_add(sa);
                    all_att_ids.extend(atts);
                    let mut opening_ids = Vec::new();
                    {
                        let mut st_op = tx.prepare_cached(
                            "SELECT id FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'",
                        )?;
                        for oid in st_op.query_map([&cid], |r| r.get::<_, String>(0))?.flatten() {
                            opening_ids.push(oid);
                        }
                    }
                    if !opening_ids.is_empty() {
                        let _ = consolidate_journals_for_sources_in_tx(&tx, &opening_ids, &now_str)?;
                    }
                    tx.execute(
                        "DELETE FROM transactions WHERE customer_id = ?1 AND category = 'OPENING'",
                        [&cid],
                    )?;
                    tx.execute(
                        "DELETE FROM historical_party_daily_summaries WHERE customer_id = ?1",
                        [&cid],
                    )?;
                    tx.execute("DELETE FROM app_metadata WHERE key IN
                    (SELECT 'issued_pdf_v1:' || id FROM invoices WHERE customer_id=?1)", [&cid])?;
                tx.execute("DELETE FROM invoices WHERE customer_id = ?1", [&cid])?;
                    tx.execute("DELETE FROM customers WHERE id = ?1", [&cid])?;
                    tx.execute(
                        "UPDATE data_cleanup_audit
                         SET scope_label = operation || ' — Deleted Party',
                             target_party_id = NULL,
                             notes = ''
                         WHERE target_party_id = ?1",
                        [&cid],
                    )?;
                    del_party_count += 1;
                }
                tx.execute(
                    "DELETE FROM audit_log
                     WHERE entity_type = 'transaction'
                       AND log_category = 'OPERATIONAL'
                       AND action = 'TX_EDITED'
                       AND entity_id IS NOT NULL
                       AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.id = audit_log.entity_id)
                       AND NOT EXISTS (SELECT 1 FROM statutory_archived_transactions s WHERE s.id = audit_log.entity_id)",
                    [],
                )?;
            }
            "DELETE_RECORDS_BEFORE_DATE" => {
                let cutoff = parsed_req.cutoff_date.as_deref().unwrap();
                let eval = evaluate_tx_scope(&tx, None, None, Some(cutoff), None, true)?;
                prot_count = eval.protected_skipped;
                {
                    let mut party_for_transaction = tx.prepare_cached(
                        "SELECT customer_id FROM transactions WHERE id = ?1",
                    )?;
                    for tid in &eval.eligible_tx_ids {
                        affected_customers.insert(party_for_transaction.query_row([tid], |r| r.get::<_, String>(0))?);
                    }
                }
                del_tx_count = eval.eligible_tx_ids.len() as i64;
                let (sa, atts, party_deltas) =
                    summarize_and_delete_transactions(&tx, &eval.eligible_tx_ids, &now_str)?;
                sum_amt = sum_amt.saturating_add(sa);
                all_att_ids.extend(atts);

                let (exp_ids, _) = evaluate_expense_scope(&tx, None, Some(cutoff), None)?;
                del_exp_count = exp_ids.len() as i64;
                let (ea, eatts) = summarize_and_delete_expenses(&tx, &exp_ids, &now_str)?;
                sum_amt = sum_amt.saturating_add(ea);
                all_att_ids.extend(eatts);

                for cid in &affected_customers {
                    let (ds, dr, dpi, dpo) = party_deltas.get(cid).copied().unwrap_or((0, 0, 0, 0));
                    tx.execute(
                        "UPDATE customers
                         SET retained_product_sent_paise = retained_product_sent_paise + ?1,
                             retained_product_received_paise = retained_product_received_paise + ?2,
                             retained_payment_received_paise = retained_payment_received_paise + ?3,
                             retained_payment_given_paise = retained_payment_given_paise + ?4
                         WHERE id = ?5",
                        params![ds, dr, dpi, dpo, cid],
                    )?;
                    reconcile_customer_carry_forward(&tx, cid, cutoff, &now_str)?;
                }
            }
            "CLOSE_FINANCIAL_PERIOD" => {
                let pkey = parsed_req.period_key.as_deref().unwrap().trim();
                let start = parsed_req.start_date.as_deref().unwrap().trim();
                let end = parsed_req.end_date.as_deref().unwrap().trim();
                let label = parsed_req
                    .period_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(pkey);

                let eval =
                    evaluate_tx_scope(&tx, None, Some(start), None, Some(end), true)?;
                prot_count = eval.protected_skipped;
                {
                    let mut party_for_transaction = tx.prepare_cached(
                        "SELECT customer_id FROM transactions WHERE id = ?1",
                    )?;
                    for tid in &eval.eligible_tx_ids {
                        affected_customers.insert(party_for_transaction.query_row([tid], |r| r.get::<_, String>(0))?);
                    }
                }
                del_tx_count = eval.eligible_tx_ids.len() as i64;
                let (sa, atts, party_deltas) =
                    summarize_and_delete_transactions(&tx, &eval.eligible_tx_ids, &now_str)?;
                sum_amt = sum_amt.saturating_add(sa);
                all_att_ids.extend(atts);

                let (exp_ids, _) =
                    evaluate_expense_scope(&tx, Some(start), None, Some(end))?;
                del_exp_count = exp_ids.len() as i64;
                let (ea, eatts) = summarize_and_delete_expenses(&tx, &exp_ids, &now_str)?;
                sum_amt = sum_amt.saturating_add(ea);
                all_att_ids.extend(eatts);

                for cid in &affected_customers {
                    let (ds, dr, dpi, dpo) = party_deltas.get(cid).copied().unwrap_or((0, 0, 0, 0));
                    tx.execute(
                        "UPDATE customers
                         SET retained_product_sent_paise = retained_product_sent_paise + ?1,
                             retained_product_received_paise = retained_product_received_paise + ?2,
                             retained_payment_received_paise = retained_payment_received_paise + ?3,
                             retained_payment_given_paise = retained_payment_given_paise + ?4
                         WHERE id = ?5",
                        params![ds, dr, dpi, dpo, cid],
                    )?;
                    reconcile_customer_carry_forward(&tx, cid, end, &now_str)?;
                }

                let (rec, pay): (i64, i64) = tx.query_row(
                    "SELECT
                        COALESCE(SUM(CASE WHEN current_due_paise > 0 THEN current_due_paise ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN current_due_paise < 0 THEN -current_due_paise ELSE 0 END), 0)
                     FROM customers",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let start_ms = ist_start_of_day_epoch_ms(start)?;
                let end_ex_ms = ist_end_exclusive_epoch_ms(end)?;
                tx.execute(
                    "INSERT INTO closed_financial_periods (
                        id, period_key, label, start_date, end_date,
                        start_epoch_ms, end_exclusive_epoch_ms, closed_at,
                        closing_receivables_paise, closing_payables_paise,
                        total_sales_paise, total_expenses_paise, notes
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        Uuid::new_v4().to_string(),
                        pkey,
                        label,
                        start,
                        end,
                        start_ms,
                        end_ex_ms,
                        now_str,
                        rec,
                        pay,
                        sa,
                        ea,
                        parsed_req.notes.as_deref().unwrap_or("")
                    ],
                )?;
            }
            "RESET_WORKER_LEDGER" | "DELETE_WORKER_BEFORE_DATE" | "PERMANENT_DELETE_WORKER" => {
                let wid = parsed_req.customer_id.as_deref().unwrap();
                let before_ledger = compute_worker_ledger_totals(&tx, wid)?;
                before_bal = before_ledger.outstanding_wages_paise - before_ledger.available_advance_paise;

                let cutoff = if op == "DELETE_WORKER_BEFORE_DATE" {
                    parsed_req.cutoff_date.as_deref()
                } else {
                    None
                };

                let wage_type: String = tx.query_row(
                    "SELECT wage_type FROM labour_staff WHERE id = ?1",
                    [wid],
                    |r| r.get(0),
                )?;

                let mut pay_ids = Vec::new();
                let mut daily_buckets: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
                {
                    let sql = if cutoff.is_some() {
                        "SELECT id, payment_date, base_earned_paise, overtime_paise, bonus_paise, deduction_paise, net_paid_paise, is_reversed
                         FROM labour_payments WHERE labour_id = ?1 AND payment_date < ?2"
                    } else {
                        "SELECT id, payment_date, base_earned_paise, overtime_paise, bonus_paise, deduction_paise, net_paid_paise, is_reversed
                         FROM labour_payments WHERE labour_id = ?1"
                    };
                    let mut st = tx.prepare(sql)?;
                    let rows = if let Some(c) = cutoff {
                        st.query_map(params![wid, c], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, i64>(7)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    } else {
                        st.query_map([wid], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, i64>(7)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    };
                    for (pid, pdate, base, ot, bonus, ded, net_paid, is_rev) in rows {
                        pay_ids.push(pid);
                        if is_rev == 0 {
                            let extra = if wage_type == "MONTHLY" { base } else { 0 } + ot + bonus - ded;
                            let b = daily_buckets.entry(pdate).or_insert((0, 0, 0));
                            b.0 += extra;
                            b.1 += net_paid;
                            sum_amt = sum_amt.saturating_add(net_paid);
                        }
                    }
                }

                let mut adv_ids = Vec::new();
                {
                    let sql = if cutoff.is_some() {
                        "SELECT id, entry_date, amount_paise, is_reversed
                         FROM labour_advance_entries WHERE staff_id = ?1 AND entry_date < ?2"
                    } else {
                        "SELECT id, entry_date, amount_paise, is_reversed
                         FROM labour_advance_entries WHERE staff_id = ?1"
                    };
                    let mut st = tx.prepare(sql)?;
                    let rows = if let Some(c) = cutoff {
                        st.query_map(params![wid, c], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    } else {
                        st.query_map([wid], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    };
                    for (aid, edate, amt, is_rev) in rows {
                        adv_ids.push(aid);
                        if is_rev == 0 {
                            let b = daily_buckets.entry(edate).or_insert((0, 0, 0));
                            b.2 += amt;
                            sum_amt = sum_amt.saturating_add(amt);
                        }
                    }
                }

                {
                    let att_sql = if cutoff.is_some() {
                        "SELECT la.att_date, la.status, COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise), la.overtime_paise
                         FROM labour_attendance la JOIN labour_staff ls ON ls.id = la.labour_id
                         WHERE la.labour_id = ?1 AND la.att_date < ?2"
                    } else {
                        "SELECT la.att_date, la.status, COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise), la.overtime_paise
                         FROM labour_attendance la JOIN labour_staff ls ON ls.id = la.labour_id
                         WHERE la.labour_id = ?1"
                    };
                    let mut st = tx.prepare(att_sql)?;
                    let rows = if let Some(c) = cutoff {
                        st.query_map(params![wid, c], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    } else {
                        st.query_map([wid], |r| {
                            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                    };
                    for (adate, status, rate, ot) in rows {
                        let earned = compute_attendance_day_earned(&wage_type, &status, rate, ot);
                        if earned != 0 {
                            daily_buckets.entry(adate).or_insert((0, 0, 0)).0 += earned;
                        }
                    }
                }
                {
                    if let Some(c) = cutoff {
                        let ym = &c[..7];
                        let mut st = tx.prepare(
                            "SELECT year_month, earned_wages_paise, overtime_paise
                             FROM labour_monthly_summaries
                             WHERE labour_id = ?1 AND retention_purged_at IS NOT NULL AND year_month < ?2",
                        )?;
                        let rows = st
                            .query_map(params![wid, ym], |r| {
                                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
                            })?
                            .collect::<Result<Vec<_>, _>>()?;
                        for (ym_row, ew, ot) in rows {
                            let d = format!("{ym_row}-01");
                            daily_buckets.entry(d).or_insert((0, 0, 0)).0 += ew + ot;
                        }
                    } else {
                        let mut st = tx.prepare(
                            "SELECT year_month, earned_wages_paise, overtime_paise
                             FROM labour_monthly_summaries
                             WHERE labour_id = ?1 AND retention_purged_at IS NOT NULL",
                        )?;
                        let rows = st
                            .query_map([wid], |r| {
                                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
                            })?
                            .collect::<Result<Vec<_>, _>>()?;
                        for (ym_row, ew, ot) in rows {
                            let d = format!("{ym_row}-01");
                            daily_buckets.entry(d).or_insert((0, 0, 0)).0 += ew + ot;
                        }
                    }
                }

                for (sdate, (earned, pnet, adv)) in daily_buckets {
                    let epoch = ist_start_of_day_epoch_ms(&sdate)?;
                    tx.execute(
                        "INSERT INTO historical_payroll_daily_summaries (
                            id, summary_date, summary_date_epoch_ms,
                            earned_wages_paise, payments_net_paise, advances_given_paise,
                            created_at, updated_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                         ON CONFLICT(summary_date) DO UPDATE SET
                            earned_wages_paise = earned_wages_paise + excluded.earned_wages_paise,
                            payments_net_paise = payments_net_paise + excluded.payments_net_paise,
                            advances_given_paise = advances_given_paise + excluded.advances_given_paise,
                            updated_at = excluded.updated_at",
                        params![Uuid::new_v4().to_string(), sdate, epoch, earned, pnet, adv, now_str],
                    )?;
                }

                let mut all_source_ids = pay_ids.clone();
                all_source_ids.extend(adv_ids.clone());
                let _ = consolidate_journals_for_sources_in_tx(&tx, &all_source_ids, &now_str)?;

                del_tx_count = (pay_ids.len() + adv_ids.len()) as i64;
                for pid in &pay_ids {
                    tx.execute("UPDATE labour_payments SET reversal_of_id = NULL WHERE reversal_of_id = ?1 OR id = ?1", [pid])?;
                }
                for pid in &pay_ids {
                    tx.execute("DELETE FROM labour_payments WHERE id = ?1", [pid])?;
                }
                for aid in &adv_ids {
                    tx.execute("UPDATE labour_advance_entries SET reversal_of_id = NULL WHERE reversal_of_id = ?1 OR id = ?1", [aid])?;
                }
                for aid in &adv_ids {
                    tx.execute("DELETE FROM labour_advance_entries WHERE id = ?1", [aid])?;
                }
                if let Some(c) = cutoff {
                    tx.execute("DELETE FROM labour_attendance WHERE labour_id = ?1 AND att_date < ?2", params![wid, c])?;
                    tx.execute("DELETE FROM labour_monthly_summaries WHERE labour_id = ?1 AND year_month < ?2", params![wid, &c[..7]])?;
                } else {
                    tx.execute("DELETE FROM labour_attendance WHERE labour_id = ?1", [wid])?;
                    tx.execute("DELETE FROM labour_monthly_summaries WHERE labour_id = ?1", [wid])?;
                }

                if op == "PERMANENT_DELETE_WORKER" {
                    tx.execute("DELETE FROM labour_wage_history WHERE labour_id = ?1", [wid])?;
                    tx.execute("DELETE FROM labour_staff WHERE id = ?1", [wid])?;
                    del_party_count = 1;
                    after_bal = 0;
                } else {
                    tx.execute("UPDATE labour_staff SET opening_net_balance_paise = 0 WHERE id = ?1", [wid])?;
                    let rem_ledger = compute_worker_ledger_totals(&tx, wid)?;
                    let rem_net = rem_ledger.outstanding_wages_paise - rem_ledger.available_advance_paise;
                    let needed_opening = before_bal - rem_net;
                    tx.execute(
                        "UPDATE labour_staff SET opening_net_balance_paise = ?1, updated_at = ?2 WHERE id = ?3",
                        params![needed_opening, now_str, wid],
                    )?;
                    let final_ledger = compute_worker_ledger_totals(&tx, wid)?;
                    after_bal = final_ledger.outstanding_wages_paise - final_ledger.available_advance_paise;
                    if after_bal != before_bal {
                        return Err(AppError::Internal("Worker carry-forward balance mismatch".into()));
                    }
                }
            }
            _ => unreachable!(),
        }

        if scoped_customer.is_none() {
            consolidate_orphaned_v5_journals_in_tx(&tx, &now_str)?;
        }
        let att_queued = queue_unreferenced_attachments(&tx, &all_att_ids, &op, &now_str)?;
        tx.execute(
            "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('cleanup_generation', ?1)",
            [new_gen.to_string()],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO app_metadata (key, value) VALUES ('last_cleanup_at', ?1)",
            [&now_str],
        )?;

        progress("reconciling");
        verify_balance_snapshot("customer", &pre_customer_balances, &snapshot_customer_balances(&tx)?, 0)?;
        if let (Some(customer_id), Some(before)) = (scoped_customer, scoped_report) {
            // The consolidation checks each changed journal bucket before commit,
            // and carry-forward independently recalculates the affected ledger.
            // Keep SQLite's FK enforcement on for every scoped write.
            if !tx.pragma_query_value(None, "foreign_keys", |row| row.get::<_, bool>(0))? {
                return Err(AppError::Internal("Cleanup requires foreign-key enforcement".into()));
            }
            if before != customer_cleanup_report_snapshot(&tx, customer_id)? {
                return Err(AppError::Internal(
                    "Cleanup aborted: affected daily financial totals changed".into(),
                ));
            }
            // Each changed journal bucket has equal debits and credits and
            // exact before/after gross amounts per account. Untouched
            // journals therefore contribute the same totals after commit.
        }
        if let Some((pre_tb, pre_pnl, pre_cf, pre_worker_balances)) = workspace_report {
            let mismatches = count_balance_mismatches(&tx)?;
            if mismatches > 0 {
                return Err(AppError::Internal(format!(
                    "Cleanup aborted: {mismatches} customer balance mismatch(es) detected"
                )));
            }
            verify_balance_snapshot("worker", &pre_worker_balances, &snapshot_worker_balances(&tx)?, (0, 0))?;
            verify_exact_financial_parity(
                &pre_tb,
                &get_trial_balance(&tx, None)?,
                &pre_pnl,
                &get_profit_and_loss(&tx, None, None)?,
                &pre_cf,
                &get_cash_flow(&tx, None, None)?,
            )?;
            if !crate::db::verify_foreign_keys(&tx)? {
                return Err(AppError::Internal("Cleanup aborted: foreign key violation detected".into()));
            }
        }

        let audit_scope_label = if op == "PERMANENT_DELETE_CUSTOMER" {
            "Permanently Delete Party — Deleted Party".to_string()
        } else {
            preview_check.scope_label.clone()
        };
        let audit_target_party_id = if op == "PERMANENT_DELETE_CUSTOMER" {
            None
        } else {
            parsed_req.customer_id.clone()
        };
        tx.execute(
            "INSERT INTO data_cleanup_audit (
                id, operation, scope_label, target_party_id, cutoff_date, period_key,
                records_deleted, records_protected, attachments_deleted, summary_amount_paise,
                opening_balance_before_paise, opening_balance_after_paise,
                cleanup_generation, bytes_before, bytes_after, status, notes, executed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14, 'COMMITTED', ?15, ?16)",
            params![
                audit_id,
                op,
                audit_scope_label,
                audit_target_party_id,
                parsed_req.cutoff_date,
                parsed_req.period_key,
                del_tx_count + del_exp_count + del_party_count,
                prot_count + arch_stat_count,
                att_queued,
                sum_amt,
                before_bal,
                after_bal,
                new_gen,
                before_db_bytes,
                parsed_req.notes.as_deref().unwrap_or(""),
                now_str
            ],
        )?;
        if op == "CLOSE_FINANCIAL_PERIOD" {
            if let Some(ref pkey) = parsed_req.period_key {
                tx.execute(
                    "UPDATE closed_financial_periods SET cleanup_audit_id = ?1 WHERE period_key = ?2",
                    params![audit_id, pkey.trim()],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM data_cleanup_previews WHERE preview_id = ?1",
            [&req.preview_id],
        )?;

        // Persist automatic maintenance state atomically with the deletion commit so
        // interrupted attachment cleanup, DB optimization, or backup replacement resumes on restart.
        let (gd_enabled, r2_enabled): (i64, i64) = tx
            .query_row(
                "SELECT google_drive_enabled, r2_enabled FROM cloud_backup_settings WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        let any_cloud_enabled = gd_enabled != 0 || r2_enabled != 0;
        if gd_enabled != 0 {
            tx.execute(
                "UPDATE cloud_provider_state
                 SET sanitized_cleanup_pending = 1,
                     sanitized_target_generation = ?1,
                     pending_upload = 1,
                     pending_reason = 'sanitized_cleanup',
                     updated_at = ?2
                 WHERE provider = 'google_drive'",
                params![new_gen, now_str],
            )?;
        }
        if r2_enabled != 0 {
            tx.execute(
                "UPDATE cloud_provider_state
                 SET sanitized_cleanup_pending = 1,
                     sanitized_target_generation = ?1,
                     pending_upload = 1,
                     pending_reason = 'sanitized_cleanup',
                     updated_at = ?2
                 WHERE provider = 'cloudflare_r2'",
                params![new_gen, now_str],
            )?;
        }
        tx.execute(
            "INSERT INTO maintenance_job_state (
                id, phase, status_label, target_cleanup_generation,
                pending_attachments, pending_optimize, pending_local_backup,
                pending_cloud_backup, cloud_cleanup_pending, last_error,
                started_at, updated_at, completed_at
             ) VALUES (
                1, 'CLEANING_ATTACHMENTS', 'Cleaning unused attachments', ?1,
                1, 1, 1, ?2, ?2, NULL, ?3, ?3, NULL
             )
             ON CONFLICT(id) DO UPDATE SET
                phase = 'CLEANING_ATTACHMENTS',
                status_label = 'Cleaning unused attachments',
                target_cleanup_generation = excluded.target_cleanup_generation,
                pending_attachments = 1,
                pending_optimize = 1,
                pending_local_backup = 1,
                pending_cloud_backup = excluded.pending_cloud_backup,
                cloud_cleanup_pending = excluded.cloud_cleanup_pending,
                last_error = NULL,
                started_at = excluded.started_at,
                updated_at = excluded.updated_at,
                completed_at = NULL",
            params![new_gen, i64::from(any_cloud_enabled), now_str],
        )?;

        #[cfg(test)]
        crate::crash_recovery_tests::before_commit("cleanup-before-commit", &tx)?;
        tx.commit()?;
        #[cfg(test)]
        crate::crash_recovery_tests::pause_at("cleanup-after-commit-before-housekeeping")?;
        (
            audit_id,
            op,
            new_gen,
            del_tx_count,
            del_exp_count,
            del_party_count,
            prot_count,
            arch_stat_count,
            att_queued,
            before_bal,
            after_bal,
            0,
            true,
        )
    };

    progress("finalizing");
    // Post-commit crash-safe file deletion
    let housekeeping = run_automatic_housekeeping(conn, paths);
    let housekeeping_warning = housekeeping.as_ref().err().map(|err|
        format!("Records were saved. Unused receipt cleanup needs a retry: {err}"));
    let hk = housekeeping.unwrap_or(
        crate::services::housekeeping::HousekeepingSummary {
            expired_sessions_deleted: 0,
            expired_previews_deleted: 0,
            stale_staging_attachments_deleted: 0,
            pending_files_deleted: 0,
            orphan_files_deleted: 0,
            abandoned_temp_dirs_deleted: 0,
            bytes_reclaimed: 0,
            ran_at: now_str,
        },
    );

    let after_db_bytes = fs::metadata(&paths.db_path).map(|m| m.len()).unwrap_or(0) as i64;
    let _ = conn.execute(
        "UPDATE data_cleanup_audit SET bytes_after = ?1 WHERE id = ?2",
        params![after_db_bytes, audit_id],
    );

    Ok(CleanupExecuteResult {
        housekeeping_warning,
        audit_id,
        operation,
        cleanup_generation: new_gen,
        deleted_transactions,
        deleted_expenses,
        deleted_parties,
        protected_records_retained,
        archived_statutory_records,
        attachments_queued_for_deletion,
        attachments_files_removed: hk.pending_files_deleted,
        bytes_reclaimed: hk.bytes_reclaimed,
        before_balance_paise,
        after_balance_paise,
        integrity_verified: true,
        trial_balance_ok,
        balance_mismatches,
    })
}

/// Convenience helper for UI/IPC to run both storage overview + housekeeping stats cleanly.
pub fn run_startup_housekeeping(state: &AppState) {
    let _ = state.with_conn(|conn| {
        let _ = run_automatic_housekeeping(conn, &state.paths)?;
        Ok(())
    });
}

fn snapshot_customer_balances(conn: &Connection) -> AppResult<BTreeMap<String, i64>> {
    let mut stmt = conn.prepare("SELECT id, current_due_paise FROM customers")?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn customer_cleanup_report_snapshot(
    conn: &Connection,
    customer_id: &str,
) -> AppResult<BTreeMap<String, [i64; 20]>> {
    let mut statement = conn.prepare_cached(include_str!("customer_cleanup_report_parity.sql"))?;
    let rows = statement.query_map([customer_id], |row| {
        let mut amounts = [0; 20];
        for (index, amount) in amounts.iter_mut().enumerate() {
            *amount = row.get(index + 1)?;
        }
        Ok((row.get(0)?, amounts))
    })?;
    let mut daily_totals = BTreeMap::new();
    for row in rows {
        let (day, amounts) = row?;
        if amounts.iter().any(|amount| *amount != 0) {
            daily_totals.insert(day, amounts);
        }
    }
    Ok(daily_totals)
}

fn snapshot_worker_balances(conn: &Connection) -> AppResult<BTreeMap<String, (i64, i64)>> {
    let mut stmt = conn.prepare("SELECT id FROM labour_staff")?;
    let ids = stmt.query_map([], |row| row.get::<_, String>(0))?;
    ids.map(|id| {
        let id = id?;
        let ledger = compute_worker_ledger_totals(conn, &id)?;
        Ok((id, (ledger.outstanding_wages_paise, ledger.available_advance_paise)))
    })
    .collect()
}

fn verify_balance_snapshot<T: Eq>(
    entity: &str,
    before: &BTreeMap<String, T>,
    after: &BTreeMap<String, T>,
    zero: T,
) -> AppResult<()> {
    for (id, balance) in before {
        // Permanent deletion is allowed for settled parties and workers only.
        if after.get(id).unwrap_or(&zero) != balance {
            return Err(AppError::Internal(format!(
                "Cleanup aborted: {entity} {id} balance changed"
            )));
        }
    }
    if after.keys().any(|id| !before.contains_key(id)) {
        return Err(AppError::Internal(format!(
            "Cleanup aborted: unexpected new {entity}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod balance_snapshot_tests {
    use super::verify_balance_snapshot;
    use std::collections::BTreeMap;

    #[test]
    fn cleanup_rejects_offsetting_individual_balance_changes() {
        let before = BTreeMap::from([("retailer".into(), 500), ("supplier".into(), -500)]);
        let after = BTreeMap::from([("retailer".into(), 501), ("supplier".into(), -501)]);
        assert!(verify_balance_snapshot("customer", &before, &after, 0).is_err());
    }

    #[test]
    fn cleanup_preserves_each_workers_wages_and_advance() {
        let before = BTreeMap::from([("worker".into(), (500, 500))]);
        let after = BTreeMap::from([("worker".into(), (0, 0))]);
        assert!(verify_balance_snapshot("worker", &before, &after, (0, 0)).is_err());
        assert!(verify_balance_snapshot("worker", &before, &BTreeMap::new(), (0, 0)).is_err());
        assert!(verify_balance_snapshot("worker", &after, &BTreeMap::new(), (0, 0)).is_ok());
    }
}

fn verify_exact_financial_parity(
    pre_tb: &TrialBalanceResponse,
    post_tb: &TrialBalanceResponse,
    pre_pnl: &ProfitAndLossReport,
    post_pnl: &ProfitAndLossReport,
    pre_cf: &CashFlowReport,
    post_cf: &CashFlowReport,
) -> AppResult<()> {
    if !post_tb.is_balanced {
        return Err(AppError::Internal(
            "Cleanup aborted: Trial Balance is no longer balanced".into(),
        ));
    }
    if pre_tb.total_debit_paise != post_tb.total_debit_paise
        || pre_tb.total_credit_paise != post_tb.total_credit_paise
    {
        return Err(AppError::Internal(format!(
            "Cleanup aborted: Trial Balance totals drifted (dr {} -> {}, cr {} -> {})",
            pre_tb.total_debit_paise,
            post_tb.total_debit_paise,
            pre_tb.total_credit_paise,
            post_tb.total_credit_paise
        )));
    }
    let pre_map: BTreeMap<&str, (i64, i64)> = pre_tb
        .rows
        .iter()
        .map(|r| (r.account_id.as_str(), (r.debit_paise, r.credit_paise)))
        .collect();
    let post_map: BTreeMap<&str, (i64, i64)> = post_tb
        .rows
        .iter()
        .map(|r| (r.account_id.as_str(), (r.debit_paise, r.credit_paise)))
        .collect();
    for (acc, (dr, cr)) in &pre_map {
        let (p_dr, p_cr) = post_map.get(acc).copied().unwrap_or((0, 0));
        if *dr != p_dr || *cr != p_cr {
            return Err(AppError::Internal(format!(
                "Cleanup aborted: account {} drifted (dr {} -> {}, cr {} -> {})",
                acc, dr, p_dr, cr, p_cr
            )));
        }
    }
    for (acc, (p_dr, p_cr)) in &post_map {
        if !pre_map.contains_key(acc) && (*p_dr != 0 || *p_cr != 0) {
            return Err(AppError::Internal(format!(
                "Cleanup aborted: unexpected non-zero account {} ({}, {})",
                acc, p_dr, p_cr
            )));
        }
    }

    if pre_pnl.sales_revenue_paise != post_pnl.sales_revenue_paise
        || pre_pnl.freight_recovered_paise != post_pnl.freight_recovered_paise
        || pre_pnl.adjustments_income_paise != post_pnl.adjustments_income_paise
        || pre_pnl.net_revenue_paise != post_pnl.net_revenue_paise
        || pre_pnl.recorded_direct_cost_paise != post_pnl.recorded_direct_cost_paise
        || pre_pnl.gross_profit_paise != post_pnl.gross_profit_paise
        || pre_pnl.operating_expenses_paise != post_pnl.operating_expenses_paise
        || pre_pnl.payroll_expenses_paise != post_pnl.payroll_expenses_paise
        || pre_pnl.net_profit_paise != post_pnl.net_profit_paise
    {
        return Err(AppError::Internal(format!(
            "Cleanup aborted: Profit & Loss drifted (net_profit {} -> {}, sales {} -> {})",
            pre_pnl.net_profit_paise,
            post_pnl.net_profit_paise,
            pre_pnl.sales_revenue_paise,
            post_pnl.sales_revenue_paise
        )));
    }

    if pre_cf.customer_payments_received_paise != post_cf.customer_payments_received_paise
        || pre_cf.sale_inline_payments_received_paise != post_cf.sale_inline_payments_received_paise
        || pre_cf.total_cash_in_paise != post_cf.total_cash_in_paise
        || pre_cf.customer_payments_given_paise != post_cf.customer_payments_given_paise
        || pre_cf.received_goods_inline_paid_paise != post_cf.received_goods_inline_paid_paise
        || pre_cf.expense_payments_paise != post_cf.expense_payments_paise
        || pre_cf.payroll_payments_paise != post_cf.payroll_payments_paise
        || pre_cf.payroll_advances_paise != post_cf.payroll_advances_paise
        || pre_cf.total_cash_out_paise != post_cf.total_cash_out_paise
        || pre_cf.net_cash_flow_paise != post_cf.net_cash_flow_paise
    {
        return Err(AppError::Internal(format!(
            "Cleanup aborted: Cash Flow drifted (in {} -> {}, out {} -> {})",
            pre_cf.total_cash_in_paise,
            post_cf.total_cash_in_paise,
            pre_cf.total_cash_out_paise,
            post_cf.total_cash_out_paise
        )));
    }
    Ok(())
}
