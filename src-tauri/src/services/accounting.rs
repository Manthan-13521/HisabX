// ============================================================
// src-tauri/src/services/accounting.rs
// Double-Entry Chart of Accounts, General Ledger, Trial Balance,
// Profit & Loss, Balance Sheet, Cash Flow & Day Book (V1.3)
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::{ist_end_of_day_epoch_ms, ist_start_of_day_epoch_ms, parse_tx_date};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const ACC_CASH: &str = "acc_cash";
pub const ACC_BANK: &str = "acc_bank";
pub const ACC_AR: &str = "acc_ar";
pub const ACC_INVENTORY: &str = "acc_inventory";
pub const ACC_WIP: &str = "acc_wip";
pub const ACC_STAFF_ADVANCE: &str = "acc_staff_advance";
pub const ACC_INPUT_GST: &str = "acc_input_gst";
pub const ACC_AP: &str = "acc_ap";
pub const ACC_ORDER_ADVANCE: &str = "acc_order_advances";
pub const ACC_WAGES_PAYABLE: &str = "acc_wages_payable";
pub const ACC_OUTPUT_CGST: &str = "acc_output_cgst";
pub const ACC_OUTPUT_SGST: &str = "acc_output_sgst";
pub const ACC_OUTPUT_IGST: &str = "acc_output_igst";
pub const ACC_OWNER_CAPITAL: &str = "acc_owner_capital";
pub const ACC_OPENING_EQUITY: &str = "acc_opening_equity";
pub const ACC_SALES: &str = "acc_sales";
pub const ACC_SALES_RETURNS: &str = "acc_sales_returns";
pub const ACC_FREIGHT_RECOVERED: &str = "acc_freight_recovered";
pub const ACC_SCRAP_RECOVERY: &str = "acc_scrap_recovery";
pub const ACC_COGS: &str = "acc_cogs";
pub const ACC_MFG_ABSORBED: &str = "acc_mfg_absorbed";
pub const ACC_DIRECT_LABOUR: &str = "acc_direct_labour";
pub const ACC_OPEX_RENT: &str = "acc_opex_rent";
pub const ACC_OPEX_ELECTRICITY: &str = "acc_opex_electricity";
pub const ACC_OPEX_TRANSPORT: &str = "acc_opex_transport";
pub const ACC_OPEX_MAINTENANCE: &str = "acc_opex_maintenance";
pub const ACC_OPEX_MARKETING: &str = "acc_opex_marketing";
pub const ACC_OPEX_BANK: &str = "acc_opex_bank";
pub const ACC_OPEX_OTHER: &str = "acc_opex_other";
pub const ACC_DAMAGED_LOSS: &str = "acc_damaged_loss";
pub const ACC_INV_ADJ: &str = "acc_inv_adj";

const SYSTEM_ACCOUNTS: &[(&str, &str, &str, &str, &str)] = &[
    (ACC_CASH, "1000", "Cash in Hand", "ASSET", "CASH"),
    (ACC_BANK, "1010", "Bank & UPI Balance", "ASSET", "BANK"),
    (ACC_AR, "1100", "Customer Receivables (Money to Receive)", "ASSET", "AR"),
    (ACC_INVENTORY, "1200", "Inventory Stock Asset", "ASSET", "INVENTORY"),
    (ACC_WIP, "1210", "Work in Progress Inventory", "ASSET", "WIP"),
    (ACC_STAFF_ADVANCE, "1300", "Worker Advances Given", "ASSET", "STAFF_ADVANCE"),
    (ACC_INPUT_GST, "1400", "Input GST Credit", "ASSET", "GST_INPUT"),
    (ACC_AP, "2000", "Supplier Payables (Money to Pay)", "LIABILITY", "AP"),
    (ACC_ORDER_ADVANCE, "2100", "Customer Order Advances", "LIABILITY", "ORDER_ADVANCE"),
    (ACC_WAGES_PAYABLE, "2200", "Worker Wages Payable", "LIABILITY", "WAGES_PAYABLE"),
    (ACC_OUTPUT_CGST, "2300", "Output CGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OUTPUT_SGST, "2310", "Output SGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OUTPUT_IGST, "2320", "Output IGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OWNER_CAPITAL, "3000", "Owner Capital", "EQUITY", "CAPITAL"),
    (ACC_OPENING_EQUITY, "3100", "Opening Balance Equity", "EQUITY", "OPENING_EQUITY"),
    (ACC_SALES, "4000", "Sales Revenue", "INCOME", "SALES"),
    (ACC_SALES_RETURNS, "4010", "Sales Returns & Allowances", "INCOME", "SALES_RETURNS"),
    (ACC_FREIGHT_RECOVERED, "4100", "Outward Freight Recovered", "INCOME", "OTHER_INCOME"),
    (ACC_SCRAP_RECOVERY, "4200", "Production Scrap Recovery", "INCOME", "OTHER_INCOME"),
    (ACC_COGS, "5000", "Cost of Goods Sold (COGS)", "EXPENSE", "COGS"),
    (ACC_MFG_ABSORBED, "5050", "Mfg Labour & Overhead Absorbed", "EXPENSE", "MFG_ABSORBED"),
    (ACC_DIRECT_LABOUR, "5100", "Direct Worker Wages", "EXPENSE", "LABOUR_EXPENSE"),
    (ACC_OPEX_RENT, "5200", "Rent & Facility", "EXPENSE", "OPEX"),
    (ACC_OPEX_ELECTRICITY, "5210", "Electricity & Power", "EXPENSE", "OPEX"),
    (ACC_OPEX_TRANSPORT, "5220", "Freight & Delivery Expenses", "EXPENSE", "OPEX"),
    (ACC_OPEX_MAINTENANCE, "5230", "Machine Repairs & Maintenance", "EXPENSE", "OPEX"),
    (ACC_OPEX_MARKETING, "5240", "Marketing & Printing", "EXPENSE", "OPEX"),
    (ACC_OPEX_BANK, "5250", "Bank & UPI Charges", "EXPENSE", "OPEX"),
    (ACC_OPEX_OTHER, "5290", "Other Business Expenses", "EXPENSE", "OPEX"),
    (ACC_DAMAGED_LOSS, "5300", "Damaged Stock & Scrap Loss", "EXPENSE", "LOSS_DAMAGE"),
    (ACC_INV_ADJ, "5310", "Physical Stock Adjustment", "EXPENSE", "VARIANCE"),
];

pub fn cash_or_bank_account(method: Option<&str>) -> &'static str {
    match method.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("upi") | Some("bank") | Some("cheque") => ACC_BANK,
        _ => ACC_CASH,
    }
}

pub fn opex_account_for_category(cat: &str) -> &'static str {
    match cat.trim().to_ascii_uppercase().as_str() {
        "RENT" => ACC_OPEX_RENT,
        "ELECTRICITY" => ACC_OPEX_ELECTRICITY,
        "TRANSPORT" | "PURCHASE_FREIGHT" => ACC_OPEX_TRANSPORT,
        "MAINTENANCE" => ACC_OPEX_MAINTENANCE,
        "WAGES" => ACC_DIRECT_LABOUR,
        "MARKETING" => ACC_OPEX_MARKETING,
        "BANK_CHARGES" => ACC_OPEX_BANK,
        _ => ACC_OPEX_OTHER,
    }
}

#[derive(Debug, Clone)]
pub struct JournalLineInput {
    pub account_id: String,
    pub party_id: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

impl JournalLineInput {
    pub fn debit(account_id: impl Into<String>, party_id: Option<String>, paise: i64) -> Self {
        Self {
            account_id: account_id.into(),
            party_id,
            debit_paise: paise,
            credit_paise: 0,
        }
    }
    pub fn credit(account_id: impl Into<String>, party_id: Option<String>, paise: i64) -> Self {
        Self {
            account_id: account_id.into(),
            party_id,
            debit_paise: 0,
            credit_paise: paise,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PostJournalInput {
    pub entry_date: String,
    pub entry_date_epoch_ms: i64,
    pub source_type: String,
    pub source_id: Option<String>,
    pub narration: String,
    pub is_complete_cost: bool,
    pub idempotency_key: Option<String>,
    pub lines: Vec<JournalLineInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRecord {
    pub id: String,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub sub_type: String,
    pub is_system: bool,
    pub is_active: bool,
    pub debit_total_paise: i64,
    pub credit_total_paise: i64,
    pub balance_paise: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccountInput {
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub sub_type: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalLineView {
    pub id: String,
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub account_type: String,
    pub party_id: Option<String>,
    pub party_name: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntryView {
    pub id: String,
    pub entry_no: i64,
    pub entry_date: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub narration: String,
    pub is_reversed: bool,
    pub is_complete_cost: bool,
    pub total_paise: i64,
    pub created_at: String,
    pub lines: Vec<JournalLineView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayBookResponse {
    pub data: Vec<JournalEntryView>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayBookFilter {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub source_type: Option<String>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralLedgerLine {
    pub entry_id: String,
    pub entry_no: i64,
    pub entry_date: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub narration: String,
    pub party_name: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
    pub running_balance_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralLedgerResponse {
    pub account: AccountRecord,
    pub lines: Vec<GeneralLedgerLine>,
    pub opening_balance_paise: i64,
    pub closing_balance_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialBalanceRow {
    pub account_id: String,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialBalanceResponse {
    pub as_of_date: String,
    pub rows: Vec<TrialBalanceRow>,
    pub total_debits_paise: i64,
    pub total_credits_paise: i64,
    pub is_balanced: bool,
    pub difference_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitAndLossLine {
    pub account_id: String,
    pub name: String,
    pub amount_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitAndLossStatement {
    pub start_date: String,
    pub end_date: String,
    pub sales_revenue_paise: i64,
    pub sales_returns_paise: i64,
    pub other_income_paise: i64,
    pub net_revenue_paise: i64,
    pub cogs_paise: i64,
    pub gross_profit_paise: i64,
    pub operating_expenses: Vec<ProfitAndLossLine>,
    pub total_operating_expenses_paise: i64,
    pub net_profit_paise: i64,
    pub uncosted_entries_count: i64,
    pub gst_policy_pending: bool,
    pub completeness_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceSheetSectionRow {
    pub account_id: String,
    pub name: String,
    pub amount_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceSheetStatement {
    pub as_of_date: String,
    pub assets: Vec<BalanceSheetSectionRow>,
    pub total_assets_paise: i64,
    pub liabilities: Vec<BalanceSheetSectionRow>,
    pub total_liabilities_paise: i64,
    pub equity: Vec<BalanceSheetSectionRow>,
    pub current_net_profit_paise: i64,
    pub total_equity_and_profit_paise: i64,
    pub is_balanced: bool,
    pub difference_paise: i64,
    pub completeness_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowStatement {
    pub start_date: String,
    pub end_date: String,
    pub cash_inflows_paise: i64,
    pub cash_outflows_paise: i64,
    pub net_cash_flow_paise: i64,
    pub cash_in_hand_paise: i64,
    pub bank_and_upi_paise: i64,
    pub total_cash_and_bank_paise: i64,
    pub breakdown: Vec<ProfitAndLossLine>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualJournalLineInput {
    pub account_id: String,
    pub party_id: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualJournalInput {
    pub entry_date: Option<String>,
    pub narration: String,
    pub idempotency_key: String,
    pub lines: Vec<ManualJournalLineInput>,
}

pub fn ensure_accounts_seeded_in_tx(tx: &Connection) -> AppResult<()> {
    let existing_cnt: i64 = tx
        .query_row("SELECT COUNT(*) FROM accounts WHERE is_system = 1", [], |r| r.get(0))
        .unwrap_or(0);
    if existing_cnt >= SYSTEM_ACCOUNTS.len() as i64 {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    for (id, code, name, acc_type, sub_type) in SYSTEM_ACCOUNTS {
        tx.execute(
            "INSERT OR IGNORE INTO accounts (id, code, name, account_type, sub_type, is_system, is_active, opening_balance_paise, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 1, 0, ?6, ?6)",
            params![id, code, name, acc_type, sub_type, now],
        )?;
    }
    Ok(())
}

pub fn post_journal_entry_in_tx(tx: &Connection, input: PostJournalInput) -> AppResult<String> {
    ensure_accounts_seeded_in_tx(tx)?;

    if let Some(ref ik) = input.idempotency_key {
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM journal_entries WHERE idempotency_key = ?1",
                params![ik],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(eid) = existing {
            return Ok(eid);
        }
    }

    let non_zero: Vec<JournalLineInput> = input
        .lines
        .into_iter()
        .filter(|l| l.debit_paise > 0 || l.credit_paise > 0)
        .collect();
    if non_zero.len() < 2 {
        return Err(AppError::Validation(
            "Journal entry must have at least 2 non-zero lines".into(),
        ));
    }

    let mut sum_dr = 0i64;
    let mut sum_cr = 0i64;
    for l in &non_zero {
        if l.debit_paise < 0 || l.credit_paise < 0 || (l.debit_paise > 0 && l.credit_paise > 0) {
            return Err(AppError::Validation(
                "Each journal line must have either positive debit OR positive credit".into(),
            ));
        }
        sum_dr = sum_dr
            .checked_add(l.debit_paise)
            .ok_or_else(|| AppError::Validation("Journal debit overflow".into()))?;
        sum_cr = sum_cr
            .checked_add(l.credit_paise)
            .ok_or_else(|| AppError::Validation("Journal credit overflow".into()))?;
    }
    if sum_dr != sum_cr || sum_dr <= 0 {
        return Err(AppError::Internal(format!(
            "Unbalanced journal entry blocked ({} DR vs {} CR): {}",
            sum_dr, sum_cr, input.narration
        )));
    }

    let entry_no: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(gl_next_entry_seq), 1) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1)
        .max(1);
    tx.execute(
        "UPDATE business_profile SET gl_next_entry_seq = ?1 WHERE id = 1",
        params![entry_no + 1],
    )?;

    let entry_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO journal_entries (
            id, entry_no, entry_date, entry_date_epoch_ms, source_type, source_id,
            narration, is_reversed, reversal_of_entry_id, is_complete_cost, idempotency_key, created_at
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,0,NULL,?8,?9,?10)",
        params![
            entry_id,
            entry_no,
            input.entry_date,
            input.entry_date_epoch_ms,
            input.source_type,
            input.source_id,
            input.narration,
            if input.is_complete_cost { 1 } else { 0 },
            input.idempotency_key,
            now
        ],
    )?;

    for l in non_zero {
        let lid = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO journal_lines (id, entry_id, account_id, party_id, debit_paise, credit_paise)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![lid, entry_id, l.account_id, l.party_id, l.debit_paise, l.credit_paise],
        )?;
    }

    Ok(entry_id)
}

pub fn reverse_journal_by_source_in_tx(
    tx: &Connection,
    source_type: &str,
    source_id: &str,
    rev_date: &str,
    rev_epoch_ms: i64,
    reason: &str,
    idempotency_key: &str,
) -> AppResult<Option<String>> {
    ensure_accounts_seeded_in_tx(tx)?;

    let orig: Option<(String, String, i64)> = tx
        .query_row(
            "SELECT id, narration, is_complete_cost
             FROM journal_entries
             WHERE source_type = ?1 AND source_id = ?2 AND is_reversed = 0
             ORDER BY entry_no DESC LIMIT 1",
            params![source_type, source_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let Some((orig_id, orig_narr, is_comp)) = orig else {
        return Ok(None);
    };

    let mut stmt = tx.prepare(
        "SELECT account_id, party_id, debit_paise, credit_paise FROM journal_lines WHERE entry_id = ?1",
    )?;
    let rev_lines = stmt
        .query_map(params![orig_id], |r| {
            Ok(JournalLineInput {
                account_id: r.get(0)?,
                party_id: r.get(1)?,
                debit_paise: r.get(3)?,
                credit_paise: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    tx.execute(
        "UPDATE journal_entries SET is_reversed = 1 WHERE id = ?1",
        params![orig_id],
    )?;

    let rev_entry_id = post_journal_entry_in_tx(
        tx,
        PostJournalInput {
            entry_date: rev_date.to_string(),
            entry_date_epoch_ms: rev_epoch_ms,
            source_type: "REVERSAL".to_string(),
            source_id: Some(orig_id.clone()),
            narration: format!("Reversal ({}): {}", reason, orig_narr),
            is_complete_cost: is_comp != 0,
            idempotency_key: Some(format!("gl_rev_{}", idempotency_key)),
            lines: rev_lines,
        },
    )?;

    tx.execute(
        "UPDATE journal_entries SET reversal_of_entry_id = ?1 WHERE id = ?2",
        params![orig_id, rev_entry_id],
    )?;

    Ok(Some(rev_entry_id))
}

pub fn count_unbalanced_journal_entries(conn: &Connection) -> AppResult<i64> {
    let bad: i64 = conn.query_row(
        "SELECT COUNT(*) FROM (
            SELECT entry_id
            FROM journal_lines
            GROUP BY entry_id
            HAVING SUM(debit_paise) != SUM(credit_paise)
        )",
        [],
        |r| r.get(0),
    )?;
    Ok(bad)
}

/// Ensures pre-V1.3 historical transactions/expenses/labour/opening-stock have deterministic,
/// balanced GL entries on v5->v6 upgrade so Trial Balance, P&L, Balance Sheet and Day Book
/// immediately reconcile without changing V1-V1.2 sub-ledgers.
pub fn ensure_gl_backfilled_in_tx(tx: &Connection) -> AppResult<()> {
    ensure_accounts_seeded_in_tx(tx)?;

    let backfilled: i64 = tx
        .query_row(
            "SELECT COALESCE(gl_backfilled, 0) FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(1);
    if backfilled != 0 {
        return Ok(());
    }

    // 1. Backfill non-reversed historical transactions
    let mut tx_stmt = tx.prepare(
        "SELECT id, customer_id, tx_date, tx_date_epoch_ms, category, transaction_type, doc_kind,
                amount_paise, paid_amount_paise, outward_freight_paise, inward_freight_paise,
                total_cogs_paise, cost_status, payment_method, subtotal_paise, discount_paise,
                cgst_paise, sgst_paise, igst_paise
         FROM transactions
         WHERE is_reversed = 0 AND doc_kind != 'REVERSAL'
         ORDER BY tx_date_epoch_ms ASC, created_at ASC",
    )?;
    let txs = tx_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, Option<String>>(13)?,
                r.get::<_, i64>(14)?,
                r.get::<_, i64>(15)?,
                r.get::<_, i64>(16)?,
                r.get::<_, i64>(17)?,
                r.get::<_, i64>(18)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(tx_stmt);

    for (
        tid,
        cid,
        tdate,
        tepoch,
        cat,
        ttype,
        doc_kind,
        amt,
        paid,
        out_f,
        _in_f,
        cogs,
        cost_st,
        pm,
        sub,
        _disc,
        cgst,
        sgst,
        igst,
    ) in txs
    {
        let mut lines = Vec::new();
        let cash_acc = cash_or_bank_account(pm.as_deref());
        let mut src = cat.clone();
        let complete = cost_st != "LEGACY_UNTRACKED" && cost_st != "MISSING_COST" && cost_st != "PARTIAL_COST";

        match (cat.as_str(), ttype.as_str()) {
            ("SALE", "sent") => {
                if matches!(doc_kind.as_str(), "FREE_SAMPLE" | "REPAIR_OUT" | "WARRANTY_SWAP") {
                    src = doc_kind.clone();
                    if cogs > 0 {
                        let dr_acc = if doc_kind == "FREE_SAMPLE" {
                            ACC_OPEX_MARKETING
                        } else {
                            ACC_DAMAGED_LOSS
                        };
                        lines.push(JournalLineInput::debit(dr_acc, Some(cid.clone()), cogs));
                        lines.push(JournalLineInput::credit(ACC_INVENTORY, None, cogs));
                    }
                } else {
                    let ar_delta = (amt - paid).max(0);
                    if paid > 0 {
                        lines.push(JournalLineInput::debit(cash_acc, Some(cid.clone()), paid));
                    }
                    if ar_delta > 0 {
                        lines.push(JournalLineInput::debit(ACC_AR, Some(cid.clone()), ar_delta));
                    }
                    // `transactions.subtotal_paise` already stores post-discount net goods total.
                    let net_goods = if sub > 0 {
                        sub.max(0)
                    } else {
                        (amt - out_f - cgst - sgst - igst).max(0)
                    };
                    if net_goods > 0 {
                        lines.push(JournalLineInput::credit(ACC_SALES, None, net_goods));
                    }
                    if out_f > 0 {
                        lines.push(JournalLineInput::credit(ACC_FREIGHT_RECOVERED, None, out_f));
                    }
                    if cgst > 0 {
                        lines.push(JournalLineInput::credit(ACC_OUTPUT_CGST, None, cgst));
                    }
                    if sgst > 0 {
                        lines.push(JournalLineInput::credit(ACC_OUTPUT_SGST, None, sgst));
                    }
                    if igst > 0 {
                        lines.push(JournalLineInput::credit(ACC_OUTPUT_IGST, None, igst));
                    }
                    if cogs > 0 {
                        lines.push(JournalLineInput::debit(ACC_COGS, None, cogs));
                        lines.push(JournalLineInput::credit(ACC_INVENTORY, None, cogs));
                    }
                }
            }
            ("SALE", "received") => {
                // Legacy incoming purchase-like transaction on customer ledger
                src = "PURCHASE".to_string();
                let ar_delta = (amt - paid).max(0);
                lines.push(JournalLineInput::debit(ACC_INVENTORY, None, amt));
                if paid > 0 {
                    lines.push(JournalLineInput::credit(cash_acc, Some(cid.clone()), paid));
                }
                if ar_delta > 0 {
                    lines.push(JournalLineInput::credit(ACC_AR, Some(cid.clone()), ar_delta));
                }
            }
            ("PAYMENT", "received") => {
                if doc_kind == "CLEARING_SETTLEMENT" {
                    src = "ORDER_ADVANCE_APPLY".to_string();
                    lines.push(JournalLineInput::debit(ACC_ORDER_ADVANCE, Some(cid.clone()), amt));
                    lines.push(JournalLineInput::credit(ACC_AR, Some(cid.clone()), amt));
                } else {
                    lines.push(JournalLineInput::debit(cash_acc, Some(cid.clone()), amt));
                    lines.push(JournalLineInput::credit(ACC_AR, Some(cid.clone()), amt));
                }
            }
            ("PAYMENT", "paid") | ("PAYMENT", "sent") => {
                lines.push(JournalLineInput::debit(ACC_AR, Some(cid.clone()), amt));
                lines.push(JournalLineInput::credit(cash_acc, Some(cid.clone()), amt));
            }
            ("PURCHASE", "purchase_in") => {
                let ap_delta = (amt - paid).max(0);
                lines.push(JournalLineInput::debit(ACC_INVENTORY, None, amt));
                if paid > 0 {
                    lines.push(JournalLineInput::credit(cash_acc, Some(cid.clone()), paid));
                }
                if ap_delta > 0 {
                    lines.push(JournalLineInput::credit(ACC_AP, Some(cid.clone()), ap_delta));
                }
            }
            ("PURCHASE", "purchase_out") => {
                lines.push(JournalLineInput::debit(ACC_AP, Some(cid.clone()), amt));
                lines.push(JournalLineInput::credit(cash_acc, Some(cid.clone()), amt));
            }
            ("SALES_RETURN", "return_in") => {
                lines.push(JournalLineInput::debit(ACC_SALES_RETURNS, None, amt));
                lines.push(JournalLineInput::credit(ACC_AR, Some(cid.clone()), amt));
                if cogs > 0 && doc_kind != "SALES_RETURN_DAMAGED" {
                    lines.push(JournalLineInput::debit(ACC_INVENTORY, None, cogs));
                    lines.push(JournalLineInput::credit(ACC_COGS, None, cogs));
                } else if cogs > 0 && doc_kind == "SALES_RETURN_DAMAGED" {
                    lines.push(JournalLineInput::debit(ACC_DAMAGED_LOSS, None, cogs));
                    lines.push(JournalLineInput::credit(ACC_COGS, None, cogs));
                }
            }
            ("PURCHASE_RETURN", "return_out") => {
                let inv_val = if cogs > 0 { cogs } else { amt };
                lines.push(JournalLineInput::debit(ACC_AP, Some(cid.clone()), amt));
                lines.push(JournalLineInput::credit(ACC_INVENTORY, None, inv_val));
                if amt > inv_val {
                    lines.push(JournalLineInput::credit(ACC_INV_ADJ, None, amt - inv_val));
                } else if inv_val > amt {
                    lines.push(JournalLineInput::debit(ACC_INV_ADJ, None, inv_val - amt));
                }
            }
            _ => {}
        }

        if lines.len() >= 2 {
            let _ = post_journal_entry_in_tx(
                tx,
                PostJournalInput {
                    entry_date: tdate,
                    entry_date_epoch_ms: tepoch,
                    source_type: src,
                    source_id: Some(tid.clone()),
                    narration: format!("Historical {} ({})", cat, doc_kind),
                    is_complete_cost: complete,
                    idempotency_key: Some(format!("backfill_tx_{}", tid)),
                    lines,
                },
            )?;
        }
    }

    // 2. Backfill historical operating expenses
    let mut exp_stmt = tx.prepare(
        "SELECT id, expense_date, expense_date_epoch_ms, category, description, amount_paise, payment_method
         FROM expenses WHERE is_reversed = 0",
    )?;
    let exps = exp_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(exp_stmt);

    for (eid, edate, eepoch, cat, desc, amt, pm) in exps {
        if amt <= 0 {
            continue;
        }
        let op_acc = opex_account_for_category(&cat);
        let cash_acc = cash_or_bank_account(Some(&pm));
        let _ = post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: edate,
                entry_date_epoch_ms: eepoch,
                source_type: "EXPENSE".to_string(),
                source_id: Some(eid.clone()),
                narration: format!("{} — {}", cat, desc),
                is_complete_cost: true,
                idempotency_key: Some(format!("backfill_exp_{}", eid)),
                lines: vec![
                    JournalLineInput::debit(op_acc, None, amt),
                    JournalLineInput::credit(cash_acc, None, amt),
                ],
            },
        )?;
    }

    // 3. Backfill historical labour payments & advances
    let mut lp_stmt = tx.prepare(
        "SELECT id, amount_paise, substr(paid_at, 1, 10), payment_method FROM labour_payments WHERE is_reversed = 0",
    )?;
    let lps = lp_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(lp_stmt);

    for (lpid, amt, pdate, pm) in lps {
        if amt <= 0 {
            continue;
        }
        let (d, ep) = parse_tx_date(Some(&pdate)).unwrap_or_else(|_| parse_tx_date(None).unwrap());
        let cash_acc = cash_or_bank_account(Some(&pm));
        let _ = post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: d,
                entry_date_epoch_ms: ep,
                source_type: "LABOUR_PAYMENT".to_string(),
                source_id: Some(lpid.clone()),
                narration: "Historical worker wage payment".to_string(),
                is_complete_cost: true,
                idempotency_key: Some(format!("backfill_lpay_{}", lpid)),
                lines: vec![
                    JournalLineInput::debit(ACC_DIRECT_LABOUR, None, amt),
                    JournalLineInput::credit(cash_acc, None, amt),
                ],
            },
        )?;
    }

    let mut la_stmt = tx.prepare(
        "SELECT id, entry_date, entry_date_epoch_ms, amount_paise, payment_method FROM labour_advance_entries",
    )?;
    let las = la_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(la_stmt);

    for (laid, adate, aepoch, amt, pm) in las {
        if amt <= 0 {
            continue;
        }
        let cash_acc = cash_or_bank_account(Some(&pm));
        let _ = post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: adate,
                entry_date_epoch_ms: aepoch,
                source_type: "LABOUR_ADVANCE".to_string(),
                source_id: Some(laid.clone()),
                narration: "Historical worker advance".to_string(),
                is_complete_cost: true,
                idempotency_key: Some(format!("backfill_ladv_{}", laid)),
                lines: vec![
                    JournalLineInput::debit(ACC_STAFF_ADVANCE, None, amt),
                    JournalLineInput::credit(cash_acc, None, amt),
                ],
            },
        )?;
    }

    // 4. Bridge any existing opening inventory valuation delta not yet represented on ACC_INVENTORY
    let live_inv_val: i64 = tx.query_row(
        "SELECT COALESCE(SUM(total_stock_value_paise), 0) FROM inventory_items WHERE is_archived = 0",
        [],
        |r| r.get(0),
    )?;
    let gl_inv_val: i64 = tx.query_row(
        "SELECT COALESCE(SUM(debit_paise - credit_paise), 0) FROM journal_lines WHERE account_id = ?1",
        params![ACC_INVENTORY],
        |r| r.get(0),
    )?;
    let inv_bridge = live_inv_val - gl_inv_val;
    if inv_bridge != 0 {
        let (d, ep) = parse_tx_date(None)?;
        let lines = if inv_bridge > 0 {
            vec![
                JournalLineInput::debit(ACC_INVENTORY, None, inv_bridge),
                JournalLineInput::credit(ACC_OPENING_EQUITY, None, inv_bridge),
            ]
        } else {
            vec![
                JournalLineInput::debit(ACC_OPENING_EQUITY, None, -inv_bridge),
                JournalLineInput::credit(ACC_INVENTORY, None, -inv_bridge),
            ]
        };
        let _ = post_journal_entry_in_tx(
            tx,
            PostJournalInput {
                entry_date: d,
                entry_date_epoch_ms: ep,
                source_type: "OPENING_BRIDGE".to_string(),
                source_id: None,
                narration: "Pre-V1.3 inventory valuation opening bridge".to_string(),
                is_complete_cost: true,
                idempotency_key: Some("gl_opening_inv_bridge".to_string()),
                lines,
            },
        )?;
    }

    tx.execute("UPDATE business_profile SET gl_backfilled = 1 WHERE id = 1", [])?;
    Ok(())
}

pub fn list_accounts(conn: &Connection) -> AppResult<Vec<AccountRecord>> {
    ensure_accounts_seeded_in_tx(conn)?;
    let mut stmt = conn.prepare(
        "SELECT a.id, a.code, a.name, a.account_type, a.sub_type, a.is_system, a.is_active,
                COALESCE(SUM(jl.debit_paise), 0) AS dr,
                COALESCE(SUM(jl.credit_paise), 0) AS cr
         FROM accounts a
         LEFT JOIN journal_lines jl ON jl.account_id = a.id
         GROUP BY a.id
         ORDER BY a.code ASC, a.name ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let acc_type: String = r.get(3)?;
            let dr: i64 = r.get(7)?;
            let cr: i64 = r.get(8)?;
            let bal = if acc_type == "ASSET" || acc_type == "EXPENSE" {
                dr - cr
            } else {
                cr - dr
            };
            Ok(AccountRecord {
                id: r.get(0)?,
                code: r.get(1)?,
                name: r.get(2)?,
                account_type: acc_type,
                sub_type: r.get(4)?,
                is_system: r.get::<_, i64>(5)? != 0,
                is_active: r.get::<_, i64>(6)? != 0,
                debit_total_paise: dr,
                credit_total_paise: cr,
                balance_paise: bal,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create_account(conn: &mut Connection, input: CreateAccountInput) -> AppResult<AccountRecord> {
    let tx = conn.transaction()?;
    ensure_accounts_seeded_in_tx(&tx)?;

    let code = input.code.trim().to_ascii_uppercase();
    let name = input.name.trim().to_string();
    let acc_type = input.account_type.trim().to_ascii_uppercase();
    if code.is_empty() || code.len() > 20 {
        return Err(AppError::Validation("Account code must be 1-20 characters".into()));
    }
    if name.is_empty() || name.len() > 120 {
        return Err(AppError::Validation("Account name must be 1-120 characters".into()));
    }
    if !matches!(acc_type.as_str(), "ASSET" | "LIABILITY" | "EQUITY" | "INCOME" | "EXPENSE") {
        return Err(AppError::Validation(
            "accountType must be ASSET, LIABILITY, EQUITY, INCOME, or EXPENSE".into(),
        ));
    }
    let sub_type = input
        .sub_type
        .unwrap_or_else(|| "CUSTOM".into())
        .trim()
        .to_ascii_uppercase();

    let id = format!("acc_{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO accounts (id, code, name, account_type, sub_type, is_system, is_active, opening_balance_paise, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, 1, 0, ?6, ?6)",
        params![id, code, name, acc_type, sub_type, now],
    )
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            AppError::Conflict(format!("Account code '{}' already exists", code))
        } else {
            AppError::Database(e.to_string())
        }
    })?;
    tx.commit()?;

    Ok(AccountRecord {
        id,
        code,
        name,
        account_type: acc_type,
        sub_type,
        is_system: false,
        is_active: true,
        debit_total_paise: 0,
        credit_total_paise: 0,
        balance_paise: 0,
    })
}

pub fn post_manual_journal(conn: &mut Connection, input: ManualJournalInput) -> AppResult<String> {
    if input.narration.trim().is_empty() {
        return Err(AppError::Validation("Description/narration is required".into()));
    }
    if input.idempotency_key.trim().len() < 8 {
        return Err(AppError::Validation(
            "Valid idempotencyKey (8+ chars) is required".into(),
        ));
    }
    let (edate, eepoch) = parse_tx_date(input.entry_date.as_deref())?;
    let tx = conn.transaction()?;
    let lines = input
        .lines
        .into_iter()
        .map(|l| JournalLineInput {
            account_id: l.account_id,
            party_id: l.party_id,
            debit_paise: l.debit_paise,
            credit_paise: l.credit_paise,
        })
        .collect();
    let eid = post_journal_entry_in_tx(
        &tx,
        PostJournalInput {
            entry_date: edate,
            entry_date_epoch_ms: eepoch,
            source_type: "MANUAL_JOURNAL".to_string(),
            source_id: None,
            narration: input.narration.trim().to_string(),
            is_complete_cost: true,
            idempotency_key: Some(input.idempotency_key),
            lines,
        },
    )?;
    tx.commit()?;
    Ok(eid)
}

pub fn get_day_book(conn: &Connection, filter: &DayBookFilter) -> AppResult<DayBookResponse> {
    let page = filter.page.unwrap_or(1).max(1);
    let limit = filter.limit.unwrap_or(25).clamp(1, 100);
    let offset = crate::services::calc_page_offset(page, limit)?;

    let mut clauses = Vec::new();
    let mut dyn_params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    if let Some(ref s) = filter.start_date {
        if !s.trim().is_empty() {
            let ms = ist_start_of_day_epoch_ms(s)?;
            clauses.push(format!("je.entry_date_epoch_ms >= ?{}", dyn_params.len() + 1));
            dyn_params.push(Box::new(ms));
        }
    }
    if let Some(ref e) = filter.end_date {
        if !e.trim().is_empty() {
            let ms = ist_end_of_day_epoch_ms(e)?;
            clauses.push(format!("je.entry_date_epoch_ms <= ?{}", dyn_params.len() + 1));
            dyn_params.push(Box::new(ms));
        }
    }
    if let Some(ref st) = filter.source_type {
        if !st.trim().is_empty() {
            clauses.push(format!("je.source_type = ?{}", dyn_params.len() + 1));
            dyn_params.push(Box::new(st.trim().to_ascii_uppercase()));
        }
    }
    if let Some(ref q) = filter.search {
        if !q.trim().is_empty() {
            let pat = format!("%{}%", q.trim().to_lowercase());
            clauses.push(format!("LOWER(je.narration) LIKE ?{}", dyn_params.len() + 1));
            dyn_params.push(Box::new(pat));
        }
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let count_sql = format!("SELECT COUNT(*) FROM journal_entries je {where_sql}");
    let total: i64 = {
        let mut stmt = conn.prepare(&count_sql)?;
        let refs: Vec<&dyn rusqlite::ToSql> = dyn_params.iter().map(|b| b.as_ref()).collect();
        stmt.query_row(refs.as_slice(), |r| r.get(0))?
    };

    let list_sql = format!(
        "SELECT je.id, je.entry_no, je.entry_date, je.source_type, je.source_id, je.narration,
                je.is_reversed, je.is_complete_cost, je.created_at
         FROM journal_entries je
         {where_sql}
         ORDER BY je.entry_date_epoch_ms DESC, je.entry_no DESC
         LIMIT ?{} OFFSET ?{}",
        dyn_params.len() + 1,
        dyn_params.len() + 2
    );
    dyn_params.push(Box::new(limit));
    dyn_params.push(Box::new(offset));
    let refs: Vec<&dyn rusqlite::ToSql> = dyn_params.iter().map(|b| b.as_ref()).collect();
    let mut stmt = conn.prepare(&list_sql)?;
    let headers = stmt
        .query_map(refs.as_slice(), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut line_stmt = conn.prepare(
        "SELECT jl.id, jl.account_id, a.code, a.name, a.account_type, jl.party_id, c.name,
                jl.debit_paise, jl.credit_paise
         FROM journal_lines jl
         JOIN accounts a ON a.id = jl.account_id
         LEFT JOIN customers c ON c.id = jl.party_id
         WHERE jl.entry_id = ?1
         ORDER BY jl.debit_paise DESC, a.code ASC",
    )?;
    let mut data = Vec::with_capacity(headers.len());
    for (id, entry_no, entry_date, source_type, source_id, narration, is_reversed, is_complete_cost, created_at) in headers {
        let lines = line_stmt
            .query_map(params![id], |r| {
                Ok(JournalLineView {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    account_code: r.get(2)?,
                    account_name: r.get(3)?,
                    account_type: r.get(4)?,
                    party_id: r.get(5)?,
                    party_name: r.get(6)?,
                    debit_paise: r.get(7)?,
                    credit_paise: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let total_paise = lines.iter().map(|l| l.debit_paise).sum();
        data.push(JournalEntryView {
            id,
            entry_no,
            entry_date,
            source_type,
            source_id,
            narration,
            is_reversed,
            is_complete_cost,
            total_paise,
            created_at,
            lines,
        });
    }

    let total_pages = ((total + limit - 1) / limit).max(1);
    Ok(DayBookResponse {
        data,
        total,
        page,
        limit,
        total_pages,
    })
}

pub fn get_general_ledger(
    conn: &Connection,
    account_id: &str,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<GeneralLedgerResponse> {
    let acc = list_accounts(conn)?
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::NotFound("Account not found".into()))?;
    let debit_normal = acc.account_type == "ASSET" || acc.account_type == "EXPENSE";

    let start_ms = match start_date.filter(|s| !s.trim().is_empty()) {
        Some(s) => ist_start_of_day_epoch_ms(s)?,
        None => i64::MIN,
    };
    let end_ms = match end_date.filter(|s| !s.trim().is_empty()) {
        Some(s) => ist_end_of_day_epoch_ms(s)?,
        None => i64::MAX,
    };

    let opening_balance_paise: i64 = if start_ms > i64::MIN {
        let (dr, cr): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(jl.debit_paise), 0), COALESCE(SUM(jl.credit_paise), 0)
             FROM journal_lines jl
             JOIN journal_entries je ON je.id = jl.entry_id
             WHERE jl.account_id = ?1 AND je.entry_date_epoch_ms < ?2",
            params![account_id, start_ms],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if debit_normal { dr - cr } else { cr - dr }
    } else {
        0
    };

    let mut stmt = conn.prepare(
        "SELECT je.id, je.entry_no, je.entry_date, je.source_type, je.source_id, je.narration,
                c.name, jl.debit_paise, jl.credit_paise
         FROM journal_lines jl
         JOIN journal_entries je ON je.id = jl.entry_id
         LEFT JOIN customers c ON c.id = jl.party_id
         WHERE jl.account_id = ?1
           AND je.entry_date_epoch_ms >= ?2
           AND je.entry_date_epoch_ms <= ?3
         ORDER BY je.entry_date_epoch_ms ASC, je.entry_no ASC",
    )?;
    let mut running = opening_balance_paise;
    let mut lines = Vec::new();
    let iter = stmt.query_map(params![account_id, start_ms, end_ms], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, i64>(8)?,
        ))
    })?;
    for row in iter {
        let (entry_id, entry_no, entry_date, source_type, source_id, narration, party_name, dr, cr) = row?;
        running += if debit_normal { dr - cr } else { cr - dr };
        lines.push(GeneralLedgerLine {
            entry_id,
            entry_no,
            entry_date,
            source_type,
            source_id,
            narration,
            party_name,
            debit_paise: dr,
            credit_paise: cr,
            running_balance_paise: running,
        });
    }

    Ok(GeneralLedgerResponse {
        account: acc,
        lines,
        opening_balance_paise,
        closing_balance_paise: running,
    })
}

pub fn get_trial_balance(conn: &Connection, as_of_date: Option<&str>) -> AppResult<TrialBalanceResponse> {
    ensure_accounts_seeded_in_tx(conn)?;
    let (as_of_str, end_ms) = match as_of_date.filter(|s| !s.trim().is_empty()) {
        Some(s) => (s.trim().to_string(), ist_end_of_day_epoch_ms(s)?),
        None => {
            let (d, _) = parse_tx_date(None)?;
            (d, i64::MAX)
        }
    };

    let mut stmt = conn.prepare(
        "SELECT a.id, a.code, a.name, a.account_type,
                COALESCE(SUM(CASE WHEN je.entry_date_epoch_ms <= ?1 THEN jl.debit_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN je.entry_date_epoch_ms <= ?1 THEN jl.credit_paise ELSE 0 END), 0)
         FROM accounts a
         LEFT JOIN journal_lines jl ON jl.account_id = a.id
         LEFT JOIN journal_entries je ON je.id = jl.entry_id
         GROUP BY a.id
         HAVING COALESCE(SUM(CASE WHEN je.entry_date_epoch_ms <= ?1 THEN jl.debit_paise ELSE 0 END), 0) != 0
             OR COALESCE(SUM(CASE WHEN je.entry_date_epoch_ms <= ?1 THEN jl.credit_paise ELSE 0 END), 0) != 0
         ORDER BY a.code ASC",
    )?;
    let mut rows = Vec::new();
    let mut total_dr = 0i64;
    let mut total_cr = 0i64;
    for r in stmt.query_map(params![end_ms], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })? {
        let (account_id, code, name, account_type, dr_sum, cr_sum) = r?;
        let net = dr_sum - cr_sum;
        let (debit_paise, credit_paise) = if net >= 0 { (net, 0) } else { (0, -net) };
        total_dr += debit_paise;
        total_cr += credit_paise;
        rows.push(TrialBalanceRow {
            account_id,
            code,
            name,
            account_type,
            debit_paise,
            credit_paise,
        });
    }

    Ok(TrialBalanceResponse {
        as_of_date: as_of_str,
        rows,
        total_debits_paise: total_dr,
        total_credits_paise: total_cr,
        is_balanced: total_dr == total_cr,
        difference_paise: total_dr - total_cr,
    })
}

pub fn get_profit_and_loss(
    conn: &Connection,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<ProfitAndLossStatement> {
    ensure_accounts_seeded_in_tx(conn)?;
    let s_str = start_date.filter(|s| !s.trim().is_empty()).unwrap_or("2000-01-01").to_string();
    let e_str = match end_date.filter(|s| !s.trim().is_empty()) {
        Some(s) => s.trim().to_string(),
        None => parse_tx_date(None)?.0,
    };
    let start_ms = ist_start_of_day_epoch_ms(&s_str)?;
    let end_ms = ist_end_of_day_epoch_ms(&e_str)?;

    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.account_type, a.sub_type,
                COALESCE(SUM(jl.debit_paise), 0), COALESCE(SUM(jl.credit_paise), 0)
         FROM accounts a
         JOIN journal_lines jl ON jl.account_id = a.id
         JOIN journal_entries je ON je.id = jl.entry_id
         WHERE a.account_type IN ('INCOME', 'EXPENSE')
           AND je.entry_date_epoch_ms >= ?1 AND je.entry_date_epoch_ms <= ?2
         GROUP BY a.id
         ORDER BY a.code ASC",
    )?;

    let mut sales_rev = 0i64;
    let mut sales_ret = 0i64;
    let mut other_inc = 0i64;
    let mut cogs = 0i64;
    let mut opex_lines = Vec::new();
    let mut total_opex = 0i64;

    for r in stmt.query_map(params![start_ms, end_ms], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })? {
        let (id, name, acc_type, sub_type, dr, cr) = r?;
        if acc_type == "INCOME" {
            let bal = cr - dr;
            if sub_type == "SALES" {
                sales_rev += bal;
            } else if sub_type == "SALES_RETURNS" {
                sales_ret += -bal;
            } else {
                other_inc += bal;
            }
        } else {
            let bal = dr - cr;
            if sub_type == "COGS" {
                cogs += bal;
            } else if bal != 0 {
                total_opex += bal;
                opex_lines.push(ProfitAndLossLine {
                    account_id: id,
                    name,
                    amount_paise: bal,
                });
            }
        }
    }

    let net_revenue_paise = sales_rev - sales_ret + other_inc;
    let gross_profit_paise = net_revenue_paise - cogs;
    let net_profit_paise = gross_profit_paise - total_opex;

    let uncosted_entries_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM journal_entries
         WHERE is_complete_cost = 0 AND is_reversed = 0
           AND entry_date_epoch_ms >= ?1 AND entry_date_epoch_ms <= ?2",
        params![start_ms, end_ms],
        |r| r.get(0),
    )?;
    let gst_pending: bool = conn
        .query_row(
            "SELECT gst_registration_type = 'PENDING_CONFIRMATION' OR gst_price_mode = 'PENDING_CONFIRMATION'
             FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(true);

    let mut warns = Vec::new();
    if uncosted_entries_count > 0 {
        warns.push(format!(
            "{} legacy or uncosted entry(s) lack unit cost data — assign opening costs in Stock to complete profit accuracy",
            uncosted_entries_count
        ));
    }
    if gst_pending {
        warns.push("GST tax policy is pending owner confirmation in Settings".to_string());
    }

    Ok(ProfitAndLossStatement {
        start_date: s_str,
        end_date: e_str,
        sales_revenue_paise: sales_rev,
        sales_returns_paise: sales_ret,
        other_income_paise: other_inc,
        net_revenue_paise,
        cogs_paise: cogs,
        gross_profit_paise,
        operating_expenses: opex_lines,
        total_operating_expenses_paise: total_opex,
        net_profit_paise,
        uncosted_entries_count,
        gst_policy_pending: gst_pending,
        completeness_warning: if warns.is_empty() { None } else { Some(warns.join("; ")) },
    })
}

pub fn get_balance_sheet(conn: &Connection, as_of_date: Option<&str>) -> AppResult<BalanceSheetStatement> {
    let tb = get_trial_balance(conn, as_of_date)?;
    let mut assets = Vec::new();
    let mut total_assets = 0i64;
    let mut liabilities = Vec::new();
    let mut total_liab = 0i64;
    let mut equity = Vec::new();
    let mut total_eq = 0i64;
    let mut net_profit = 0i64;

    for row in &tb.rows {
        let net_dr = row.debit_paise - row.credit_paise;
        match row.account_type.as_str() {
            "ASSET" => {
                total_assets += net_dr;
                assets.push(BalanceSheetSectionRow {
                    account_id: row.account_id.clone(),
                    name: row.name.clone(),
                    amount_paise: net_dr,
                });
            }
            "LIABILITY" => {
                let amt = -net_dr;
                total_liab += amt;
                liabilities.push(BalanceSheetSectionRow {
                    account_id: row.account_id.clone(),
                    name: row.name.clone(),
                    amount_paise: amt,
                });
            }
            "EQUITY" => {
                let amt = -net_dr;
                total_eq += amt;
                equity.push(BalanceSheetSectionRow {
                    account_id: row.account_id.clone(),
                    name: row.name.clone(),
                    amount_paise: amt,
                });
            }
            "INCOME" => net_profit += -net_dr,
            "EXPENSE" => net_profit -= net_dr,
            _ => {}
        }
    }

    let total_eq_and_profit = total_eq + net_profit;
    let diff = total_assets - (total_liab + total_eq_and_profit);

    let pnl = get_profit_and_loss(conn, None, Some(&tb.as_of_date))?;

    Ok(BalanceSheetStatement {
        as_of_date: tb.as_of_date,
        assets,
        total_assets_paise: total_assets,
        liabilities,
        total_liabilities_paise: total_liab,
        equity,
        current_net_profit_paise: net_profit,
        total_equity_and_profit_paise: total_eq_and_profit,
        is_balanced: diff == 0,
        difference_paise: diff,
        completeness_warning: pnl.completeness_warning,
    })
}

pub fn get_cash_flow_statement(
    conn: &Connection,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<CashFlowStatement> {
    let s_str = start_date.filter(|s| !s.trim().is_empty()).unwrap_or("2000-01-01").to_string();
    let e_str = match end_date.filter(|s| !s.trim().is_empty()) {
        Some(s) => s.trim().to_string(),
        None => parse_tx_date(None)?.0,
    };
    let start_ms = ist_start_of_day_epoch_ms(&s_str)?;
    let end_ms = ist_end_of_day_epoch_ms(&e_str)?;

    let mut stmt = conn.prepare(
        "SELECT je.source_type,
                COALESCE(SUM(jl.debit_paise), 0) AS cash_in,
                COALESCE(SUM(jl.credit_paise), 0) AS cash_out
         FROM journal_lines jl
         JOIN journal_entries je ON je.id = jl.entry_id
         WHERE jl.account_id IN (?1, ?2)
           AND je.entry_date_epoch_ms >= ?3 AND je.entry_date_epoch_ms <= ?4
         GROUP BY je.source_type
         ORDER BY je.source_type ASC",
    )?;
    let mut inflows = 0i64;
    let mut outflows = 0i64;
    let mut breakdown = Vec::new();
    for r in stmt.query_map(params![ACC_CASH, ACC_BANK, start_ms, end_ms], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })? {
        let (st, dr, cr) = r?;
        inflows += dr;
        outflows += cr;
        breakdown.push(ProfitAndLossLine {
            account_id: st.clone(),
            name: st,
            amount_paise: dr - cr,
        });
    }

    let (cash_bal, bank_bal): (i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN jl.account_id = ?1 THEN jl.debit_paise - jl.credit_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN jl.account_id = ?2 THEN jl.debit_paise - jl.credit_paise ELSE 0 END), 0)
         FROM journal_lines jl
         JOIN journal_entries je ON je.id = jl.entry_id
         WHERE je.entry_date_epoch_ms <= ?3",
        params![ACC_CASH, ACC_BANK, end_ms],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    Ok(CashFlowStatement {
        start_date: s_str,
        end_date: e_str,
        cash_inflows_paise: inflows,
        cash_outflows_paise: outflows,
        net_cash_flow_paise: inflows - outflows,
        cash_in_hand_paise: cash_bal,
        bank_and_upi_paise: bank_bal,
        total_cash_and_bank_paise: cash_bal + bank_bal,
        breakdown,
    })
}
