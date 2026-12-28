//! Hisab Internal Double-Entry Accounting Engine.
//! Ensures Trial Balance = 0 and keeps Profit & Loss (accrual) strictly separate from Cash Flow.

use crate::error::{AppError, AppResult};
use crate::financial_projection::read_amount as read_projected_amount;
use crate::models::{CashFlowReport, MethodBreakdownPoint, ProfitAndLossReport};
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const ACC_CASH: &str = "acc_cash";
pub const ACC_BANK: &str = "acc_bank";
pub const ACC_AR: &str = "acc_ar";
pub const ACC_STAFF_ADVANCE: &str = "acc_staff_advance";
pub const ACC_EXPENSES_PAYABLE: &str = "acc_expenses_payable";
pub const ACC_WAGES_PAYABLE: &str = "acc_wages_payable";
pub const ACC_OUTPUT_CGST: &str = "acc_output_cgst";
pub const ACC_OUTPUT_SGST: &str = "acc_output_sgst";
pub const ACC_OUTPUT_IGST: &str = "acc_output_igst";
pub const ACC_OWNER_CAPITAL: &str = "acc_owner_capital";
pub const ACC_OPENING_EQUITY: &str = "acc_opening_equity";
pub const ACC_SALES: &str = "acc_sales";
pub const ACC_FREIGHT_RECOVERED: &str = "acc_freight_recovered";
pub const ACC_ADJ_INCOME: &str = "acc_adj_income";
pub const ACC_DIRECT_COST: &str = "acc_direct_cost";
pub const ACC_PRODUCTS_RECEIVED: &str = "acc_products_received";
pub const ACC_DIRECT_LABOUR: &str = "acc_direct_labour";
pub const ACC_OPEX_TRANSPORT: &str = "acc_opex_transport";
pub const ACC_OPEX_ELECTRICITY: &str = "acc_opex_electricity";
pub const ACC_OPEX_RENT: &str = "acc_opex_rent";
pub const ACC_OPEX_OFFICE: &str = "acc_opex_office";
pub const ACC_OPEX_MAINTENANCE: &str = "acc_opex_maintenance";
pub const ACC_OPEX_FUEL: &str = "acc_opex_fuel";
pub const ACC_OPEX_TELECOM: &str = "acc_opex_telecom";
pub const ACC_OPEX_OTHER: &str = "acc_opex_other";

const SYSTEM_ACCOUNTS: &[(&str, &str, &str, &str, &str)] = &[
    (ACC_CASH, "1000", "Cash in Hand", "ASSET", "CASH"),
    (ACC_BANK, "1010", "Bank, UPI & Cheque", "ASSET", "BANK"),
    (ACC_AR, "1100", "Customer Receivables & Payables", "ASSET", "AR"),
    (ACC_STAFF_ADVANCE, "1300", "Worker Advances Given", "ASSET", "STAFF_ADVANCE"),
    (ACC_EXPENSES_PAYABLE, "2010", "Unpaid Expenses Payable", "LIABILITY", "EXPENSE_PAYABLE"),
    (ACC_WAGES_PAYABLE, "2200", "Worker Wages Payable", "LIABILITY", "WAGES_PAYABLE"),
    (ACC_OUTPUT_CGST, "2300", "Output CGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OUTPUT_SGST, "2310", "Output SGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OUTPUT_IGST, "2320", "Output IGST Payable", "LIABILITY", "GST_PAYABLE"),
    (ACC_OWNER_CAPITAL, "3000", "Owner Capital", "EQUITY", "CAPITAL"),
    (ACC_OPENING_EQUITY, "3100", "Opening Balance Equity", "EQUITY", "OPENING_EQUITY"),
    (ACC_SALES, "4000", "Sales Revenue", "INCOME", "SALES"),
    (ACC_FREIGHT_RECOVERED, "4100", "Transport Charges Recovered", "INCOME", "OTHER_INCOME"),
    (ACC_ADJ_INCOME, "4200", "Customer Adjustments", "INCOME", "OTHER_INCOME"),
    (ACC_DIRECT_COST, "5000", "Recorded Direct Product Cost", "EXPENSE", "COGS"),
    (ACC_PRODUCTS_RECEIVED, "5010", "Products Received from Customers", "EXPENSE", "PURCHASES"),
    (ACC_DIRECT_LABOUR, "5100", "Payroll & Worker Wages", "EXPENSE", "LABOUR_EXPENSE"),
    (ACC_OPEX_TRANSPORT, "5200", "Transport", "EXPENSE", "OPEX"),
    (ACC_OPEX_ELECTRICITY, "5210", "Electricity", "EXPENSE", "OPEX"),
    (ACC_OPEX_RENT, "5220", "Rent", "EXPENSE", "OPEX"),
    (ACC_OPEX_OFFICE, "5230", "Office Expenses", "EXPENSE", "OPEX"),
    (ACC_OPEX_MAINTENANCE, "5240", "Maintenance", "EXPENSE", "OPEX"),
    (ACC_OPEX_FUEL, "5250", "Fuel", "EXPENSE", "OPEX"),
    (ACC_OPEX_TELECOM, "5260", "Telephone & Internet", "EXPENSE", "OPEX"),
    (ACC_OPEX_OTHER, "5290", "Miscellaneous Expenses", "EXPENSE", "OPEX"),
];

pub fn cash_or_bank_account(method: Option<&str>) -> &'static str {
    match method.unwrap_or("cash").trim().to_ascii_lowercase().as_str() {
        "upi" | "bank" | "cheque" => ACC_BANK,
        _ => ACC_CASH,
    }
}

pub fn opex_account_for_category(category: &str) -> &'static str {
    match category.trim().to_ascii_uppercase().as_str() {
        "TRANSPORT" | "PURCHASE_FREIGHT" => ACC_OPEX_TRANSPORT,
        "ELECTRICITY" => ACC_OPEX_ELECTRICITY,
        "RENT" => ACC_OPEX_RENT,
        "OFFICE" | "OFFICE_EXPENSES" | "OFFICE EXPENSES" => ACC_OPEX_OFFICE,
        "MAINTENANCE" => ACC_OPEX_MAINTENANCE,
        "FUEL" => ACC_OPEX_FUEL,
        "TELEPHONE" | "TELEPHONE_INTERNET" | "TELEPHONE & INTERNET" => ACC_OPEX_TELECOM,
        _ => ACC_OPEX_OTHER,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalLineInput {
    pub account_id: String,
    pub party_id: Option<String>,
    pub debit_paise: i64,
    pub credit_paise: i64,
}

impl JournalLineInput {
    pub fn debit(account_id: impl Into<String>, party_id: Option<String>, amount_paise: i64) -> Self {
        Self {
            account_id: account_id.into(),
            party_id,
            debit_paise: amount_paise,
            credit_paise: 0,
        }
    }

    pub fn credit(account_id: impl Into<String>, party_id: Option<String>, amount_paise: i64) -> Self {
        Self {
            account_id: account_id.into(),
            party_id,
            debit_paise: 0,
            credit_paise: amount_paise,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialBalanceRow {
    pub account_id: String,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub debit_paise: i64,
    pub credit_paise: i64,
    pub net_debit_paise: i64,
    pub net_credit_paise: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialBalanceResponse {
    pub rows: Vec<TrialBalanceRow>,
    pub total_debit_paise: i64,
    pub total_credit_paise: i64,
    pub is_balanced: bool,
}

pub fn ensure_system_accounts_in_tx(conn: &Connection) -> AppResult<()> {
    let now = Utc::now().to_rfc3339();
    for (id, code, name, acc_type, sub_type) in SYSTEM_ACCOUNTS {
        conn.execute(
            "INSERT OR IGNORE INTO accounts (id, code, name, account_type, sub_type, is_system, is_active, opening_balance_paise, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 1, 0, ?6, ?6)",
            params![id, code, name, acc_type, sub_type, now],
        )?;
    }
    Ok(())
}

pub fn post_journal_entry_in_tx(tx: &Connection, input: PostJournalInput) -> AppResult<String> {
    ensure_system_accounts_in_tx(tx)?;

    if let Some(ref key) = input.idempotency_key {
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM journal_entries WHERE idempotency_key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(id);
        }
    }

    let non_zero: Vec<JournalLineInput> = input
        .lines
        .into_iter()
        .filter(|l| l.debit_paise > 0 || l.credit_paise > 0)
        .collect();

    if non_zero.len() < 2 {
        return Err(AppError::Validation(
            "A journal entry requires at least 2 non-zero lines".into(),
        ));
    }

    let mut total_dr: i128 = 0;
    let mut total_cr: i128 = 0;
    for l in &non_zero {
        if l.debit_paise < 0 || l.credit_paise < 0 || (l.debit_paise > 0 && l.credit_paise > 0) {
            return Err(AppError::Validation("Invalid journal line amounts".into()));
        }
        total_dr += l.debit_paise as i128;
        total_cr += l.credit_paise as i128;
    }
    if total_dr != total_cr || total_dr <= 0 {
        return Err(AppError::Validation(format!(
            "Unbalanced journal entry: Debits ({}) != Credits ({})",
            total_dr, total_cr
        )));
    }

    let entry_no: i64 = tx.query_row(
        "SELECT COALESCE(MAX(entry_no), 0) + 1 FROM journal_entries",
        [],
        |r| r.get(0),
    )?;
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
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, NULL, ?8, ?9, ?10)",
        params![
            entry_id,
            entry_no,
            input.entry_date,
            input.entry_date_epoch_ms,
            input.source_type,
            input.source_id,
            input.narration,
            i64::from(input.is_complete_cost),
            input.idempotency_key,
            now
        ],
    )?;

    for l in non_zero {
        tx.execute(
            "INSERT INTO journal_lines (id, entry_id, account_id, party_id, debit_paise, credit_paise)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                entry_id,
                l.account_id,
                l.party_id,
                l.debit_paise,
                l.credit_paise
            ],
        )?;
    }

    Ok(entry_id)
}

#[derive(Debug, Clone, Default)]
pub struct JournalConsolidationStats {
    pub journals_removed: i64,
    pub lines_removed: i64,
    pub consolidated_journals_touched: i64,
}

/// Safely consolidates individual `journal_entries` & `journal_lines` linked to deleted
/// operational records (`source_id IN (...)`) into daily `(entry_date, source_type, is_complete_cost)`
/// consolidated journals, preserving separate gross debit and credit totals per account.
pub fn consolidate_journals_for_sources_in_tx(
    tx: &Connection,
    source_ids: &[String],
    now_str: &str,
) -> AppResult<JournalConsolidationStats> {
    use std::collections::HashSet;

    if source_ids.is_empty() {
        return Ok(JournalConsolidationStats::default());
    }

    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _cleanup_src_ids (id TEXT PRIMARY KEY);
         DELETE FROM _cleanup_src_ids;",
    )?;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO _cleanup_src_ids (id) VALUES (?1)")?;
        for sid in source_ids {
            ins.execute([sid])?;
        }
    }
    let mut candidate_je_ids = HashSet::<String>::new();
    {
        let mut st = tx.prepare(
            "WITH RECURSIVE source_types(source_type) AS (
                 SELECT MIN(source_type) FROM journal_entries INDEXED BY idx_je_source
                 UNION ALL
                 SELECT (SELECT MIN(je.source_type) FROM journal_entries je INDEXED BY idx_je_source
                         WHERE je.source_type > source_types.source_type)
                 FROM source_types WHERE source_type IS NOT NULL
             )
             SELECT je.id
             FROM _cleanup_src_ids scope
             CROSS JOIN source_types sources
             CROSS JOIN journal_entries je INDEXED BY idx_je_source
             WHERE sources.source_type IS NOT NULL
               AND je.source_type = sources.source_type AND je.source_id = scope.id
               AND je.consolidation_key IS NULL",
        )?;
        for je_id in st.query_map([], |r| r.get::<_, String>(0))? {
            candidate_je_ids.insert(je_id?);
        }
    }
    tx.execute_batch("DELETE FROM _cleanup_src_ids;")?;
    consolidate_candidate_journals_in_tx(tx, candidate_je_ids, now_str)
}

/// Consolidates historical `journal_entries` left behind by pre-Schema-v6 cleanups
/// whose operational `source_id` rows no longer exist, without altering `historical_*` summaries.
pub fn consolidate_orphaned_v5_journals_in_tx(
    tx: &Connection,
    now_str: &str,
) -> AppResult<JournalConsolidationStats> {
    use std::collections::HashSet;

    let mut candidate_je_ids = HashSet::<String>::new();
    {
        let mut st = tx.prepare(
            "SELECT id FROM journal_entries je
             WHERE je.consolidation_key IS NULL
               AND je.source_id IS NOT NULL
               AND (
                 (je.source_type IN ('OPENING','SALE','PRODUCT_RECEIVED','PAYMENT','ADJ_RECEIVABLE','ADJ_PAYABLE')
                   AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.id = je.source_id))
                 OR (je.source_type IN ('EXPENSE','EXPENSE_SETTLE')
                   AND NOT EXISTS (SELECT 1 FROM expenses e WHERE e.id = je.source_id))
                 OR (je.source_type = 'LABOUR_PAY'
                   AND NOT EXISTS (SELECT 1 FROM labour_payments lp WHERE lp.id = je.source_id))
                 OR (je.source_type = 'LABOUR_ADVANCE'
                   AND NOT EXISTS (SELECT 1 FROM labour_advance_entries la WHERE la.id = je.source_id))
               )",
        )?;
        for je_id in st.query_map([], |r| r.get::<_, String>(0))?.flatten() {
            candidate_je_ids.insert(je_id);
        }
    }
    consolidate_candidate_journals_in_tx(tx, candidate_je_ids, now_str)
}

fn consolidate_candidate_journals_in_tx(
    tx: &Connection,
    mut candidate_je_ids: std::collections::HashSet<String>,
    now_str: &str,
) -> AppResult<JournalConsolidationStats> {
    use std::collections::BTreeMap;

    if candidate_je_ids.is_empty() {
        return Ok(JournalConsolidationStats::default());
    }

    // Load all reversal links once in O(R) instead of O(N^2) per-row queries
    let mut parent_by_child = std::collections::HashMap::<String, String>::new();
    let mut children_by_parent = std::collections::HashMap::<String, Vec<String>>::new();
    {
        let mut st = tx.prepare(
            "SELECT id, reversal_of_entry_id FROM journal_entries WHERE reversal_of_entry_id IS NOT NULL",
        )?;
        for r in st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .flatten()
        {
            parent_by_child.insert(r.0.clone(), r.1.clone());
            children_by_parent.entry(r.1).or_default().push(r.0);
        }
    }

    for eid in &candidate_je_ids.clone() {
        if let Some(children) = children_by_parent.get(eid) {
            for ch in children {
                candidate_je_ids.insert(ch.clone());
            }
        }
    }

    // Do not delete any journal whose reversal_of_entry_id points to a NON-candidate (or vice versa)
    let mut safe_je_ids = Vec::new();
    for eid in &candidate_je_ids {
        if let Some(target) = parent_by_child.get(eid) {
            if !candidate_je_ids.contains(target) {
                continue;
            }
        }
        if let Some(children) = children_by_parent.get(eid) {
            if children.iter().any(|c| !candidate_je_ids.contains(c)) {
                continue;
            }
        }
        safe_je_ids.push(eid.clone());
    }

    if safe_je_ids.is_empty() {
        return Ok(JournalConsolidationStats::default());
    }

    // Aggregate (entry_date, entry_date_epoch_ms, source_type, is_complete_cost) -> (account_id, is_debit) -> amount_paise
    #[derive(Default)]
    struct ConsGroup {
        epoch_ms: i64,
        // account_id -> (debit_sum, credit_sum)
        acc_totals: BTreeMap<String, (i64, i64)>,
        merged_count: i64,
    }
    let mut groups: BTreeMap<(String, String, i64), ConsGroup> = BTreeMap::new();
    let mut lines_removed = 0i64;

    let mut st_je = tx.prepare_cached(
        "SELECT entry_date, entry_date_epoch_ms, source_type, is_complete_cost
         FROM journal_entries WHERE id = ?1",
    )?;
    let mut l_st = tx.prepare_cached(
        "SELECT account_id, debit_paise, credit_paise FROM journal_lines WHERE entry_id = ?1",
    )?;
    for eid in &safe_je_ids {
        let (edate, eepoch, stype, comp): (String, i64, String, i64) =
            st_je.query_row([eid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        let g = groups.entry((edate, stype, comp)).or_insert_with(|| ConsGroup {
            epoch_ms: eepoch,
            acc_totals: BTreeMap::new(),
            merged_count: 0,
        });
        g.merged_count += 1;

        for r in l_st.query_map([eid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })? {
            let r = r?;
            lines_removed += 1;
            let entry = g.acc_totals.entry(r.0).or_insert((0, 0));
            entry.0 += r.1;
            entry.1 += r.2;
        }
    }

    let mut touched_journals = 0i64;
    let mut next_entry_no: i64 = tx.query_row(
        "SELECT COALESCE(MAX(entry_no), 0) + 1 FROM journal_entries",
        [],
        |r| r.get(0),
    )?;
    let mut st_find_cons = tx.prepare_cached(
        "SELECT id FROM journal_entries WHERE consolidation_key = ?1 AND consolidation_key IS NOT NULL",
    )?;
    let mut st_ins_cons = tx.prepare_cached(
        "INSERT INTO journal_entries (
            id, entry_no, entry_date, entry_date_epoch_ms, source_type, source_id,
            narration, is_reversed, reversal_of_entry_id, is_complete_cost,
            idempotency_key, consolidation_key, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, 0, NULL, ?7, ?8, ?8, ?9)",
    )?;
    let mut st_existing_lines = tx.prepare_cached(
        "SELECT id, account_id, debit_paise, credit_paise FROM journal_lines WHERE entry_id = ?1",
    )?;
    let mut st_upd_dr = tx.prepare_cached("UPDATE journal_lines SET debit_paise = debit_paise + ?1 WHERE id = ?2")?;
    let mut st_upd_cr = tx.prepare_cached("UPDATE journal_lines SET credit_paise = credit_paise + ?1 WHERE id = ?2")?;
    let mut st_ins_line = tx.prepare_cached(
        "INSERT INTO journal_lines (id, entry_id, account_id, party_id, debit_paise, credit_paise)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
    )?;

    for ((edate, stype, comp), g) in groups {
        let cons_key = format!("CONS:{}:{}:{}", edate, stype, comp);
        let existing_id: Option<String> = st_find_cons.query_row([&cons_key], |r| r.get(0)).optional()?;

        let mut existing_lines = BTreeMap::new();
        let mut expected = g.acc_totals.clone();
        let cons_entry_id = if let Some(eid) = existing_id {
            // Load this entry's few lines once. Filtering by account here can make SQLite
            // scan all lines in that account for every consolidated journal.
            let rows = st_existing_lines.query_map([&eid], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?, row.get::<_, i64>(3)?))
            })?;
            for row in rows {
                let (id, account, debit, credit) = row?;
                let balance = expected.entry(account.clone()).or_default();
                balance.0 += debit;
                balance.1 += credit;
                existing_lines.entry((account, debit > 0)).or_insert(id);
            }
            eid
        } else {
            let entry_no = next_entry_no;
            next_entry_no += 1;
            let new_id = Uuid::new_v4().to_string();
            let cons_stype = if stype.starts_with("CONS_") {
                stype.clone()
            } else {
                format!("CONS_{}", stype)
            };
            st_ins_cons.execute(params![
                new_id,
                entry_no,
                edate,
                g.epoch_ms,
                cons_stype,
                format!("Consolidated {} entries for {}", stype, edate),
                comp,
                cons_key,
                now_str
            ])?;
            new_id
        };
        touched_journals += 1;

        for (acc_id, (dr_add, cr_add)) in g.acc_totals {
            for (is_debit, amount) in [(true, dr_add), (false, cr_add)] {
                if amount == 0 {
                    continue;
                }
                let key = (acc_id.clone(), is_debit);
                if let Some(id) = existing_lines.get(&key) {
                    let update = if is_debit { &mut st_upd_dr } else { &mut st_upd_cr };
                    update.execute(params![amount, id])?;
                } else {
                    let (dr, cr) = if is_debit { (amount, 0) } else { (0, amount) };
                    st_ins_line.execute(params![Uuid::new_v4().to_string(), cons_entry_id, acc_id, dr, cr])?;
                }
            }
        }
        let mut actual = BTreeMap::<String, (i64, i64)>::new();
        let rows = l_st.query_map([&cons_entry_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?))
        })?;
        for row in rows {
            let (account, debit, credit) = row?;
            let balance = actual.entry(account).or_default();
            balance.0 += debit;
            balance.1 += credit;
        }
        let net: i128 = actual.values()
            .map(|&(debit, credit)| i128::from(debit) - i128::from(credit))
            .sum();
        if actual != expected || net != 0 {
            return Err(AppError::Internal(format!(
                "Cleanup aborted: gross journal amounts changed for {cons_key}"
            )));
        }
    }
    tx.execute(
        "UPDATE business_profile SET gl_next_entry_seq = ?1 WHERE id = 1",
        params![next_entry_no],
    )?;

    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _cleanup_je_ids (id TEXT PRIMARY KEY);
         DELETE FROM _cleanup_je_ids;",
    )?;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO _cleanup_je_ids (id) VALUES (?1)")?;
        for eid in &safe_je_ids {
            ins.execute([eid])?;
        }
    }
    tx.execute_batch(
        "UPDATE journal_entries SET reversal_of_entry_id = NULL
         WHERE reversal_of_entry_id IN (SELECT id FROM _cleanup_je_ids);
         UPDATE journal_entries SET reversal_of_entry_id = NULL
         WHERE id IN (SELECT id FROM _cleanup_je_ids) AND reversal_of_entry_id IS NOT NULL;
         DELETE FROM journal_entries WHERE id IN (SELECT id FROM _cleanup_je_ids);
         DELETE FROM _cleanup_je_ids;",
    )?;

    Ok(JournalConsolidationStats {
        journals_removed: safe_je_ids.len() as i64,
        lines_removed,
        consolidated_journals_touched: touched_journals,
    })
}

pub fn reverse_journal_by_source_in_tx(
    tx: &Connection,
    source_type: &str,
    source_id: &str,
    rev_date: &str,
    rev_epoch_ms: i64,
    reason: &str,
) -> AppResult<Option<String>> {
    let orig: Option<(String, i64, String)> = tx
        .query_row(
            "SELECT id, is_reversed, narration FROM journal_entries
             WHERE source_type = ?1 AND source_id = ?2 AND is_reversed = 0
             ORDER BY entry_no ASC LIMIT 1",
            params![source_type, source_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let Some((orig_id, is_rev, orig_narration)) = orig else {
        return Ok(None);
    };
    if is_rev != 0 {
        return Ok(None);
    }

    let mut stmt = tx.prepare(
        "SELECT account_id, party_id, debit_paise, credit_paise
         FROM journal_lines WHERE entry_id = ?1",
    )?;
    let rev_lines: Vec<JournalLineInput> = stmt
        .query_map([&orig_id], |r| {
            Ok(JournalLineInput {
                account_id: r.get(0)?,
                party_id: r.get(1)?,
                debit_paise: r.get(3)?,
                credit_paise: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    if rev_lines.is_empty() {
        return Ok(None);
    }

    let entry_no: i64 = tx.query_row(
        "SELECT COALESCE(MAX(entry_no), 0) + 1 FROM journal_entries",
        [],
        |r| r.get(0),
    )?;
    tx.execute(
        "UPDATE business_profile SET gl_next_entry_seq = ?1 WHERE id = 1",
        params![entry_no + 1],
    )?;

    let rev_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    tx.execute(
        "INSERT INTO journal_entries (
            id, entry_no, entry_date, entry_date_epoch_ms, source_type, source_id,
            narration, is_reversed, reversal_of_entry_id, is_complete_cost, idempotency_key, created_at
        ) VALUES (?1, ?2, ?3, ?4, 'REVERSAL', ?5, ?6, 1, ?7, 1, ?8, ?9)",
        params![
            rev_id,
            entry_no,
            rev_date,
            rev_epoch_ms,
            source_id,
            format!("Reversal ({}): {}", reason.trim(), orig_narration),
            orig_id,
            format!("rev_gl_{}", orig_id),
            now
        ],
    )?;

    for l in rev_lines {
        tx.execute(
            "INSERT INTO journal_lines (id, entry_id, account_id, party_id, debit_paise, credit_paise)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                rev_id,
                l.account_id,
                l.party_id,
                l.debit_paise,
                l.credit_paise
            ],
        )?;
    }

    tx.execute(
        "UPDATE journal_entries SET is_reversed = 1 WHERE id = ?1",
        params![orig_id],
    )?;

    Ok(Some(rev_id))
}

/// Safely reverses any prior active GL journal linked to `(old_source_type, tx_id)` on its
/// original accounting date and posts the updated balanced GL entry so historical journal
/// lines remain immutable, Trial Balance stays balanced on every as-of date, and future
/// reversals/consolidations continue to resolve against the active `(source_type, source_id)`.
pub fn supersede_and_post_journal_for_edit_in_tx(
    tx: &Connection,
    old_source_type: &str,
    tx_id: &str,
    old_date: &str,
    old_epoch_ms: i64,
    new_input: Option<PostJournalInput>,
) -> AppResult<Option<String>> {
    reverse_journal_by_source_in_tx(
        tx,
        old_source_type,
        tx_id,
        old_date,
        old_epoch_ms,
        "Transaction edited",
    )?;
    if let Some(mut input) = new_input {
        if input.lines.iter().filter(|l| l.debit_paise > 0 || l.credit_paise > 0).count() >= 2 {
            input.idempotency_key = Some(format!("gl_edit_{}_{}", tx_id, Uuid::new_v4()));
            let new_id = post_journal_entry_in_tx(tx, input)?;
            return Ok(Some(new_id));
        }
    }
    Ok(None)
}

pub fn get_trial_balance(conn: &Connection, as_of_date: Option<&str>) -> AppResult<TrialBalanceResponse> {
    let snapshot = conn.is_autocommit().then(|| conn.unchecked_transaction()).transpose()?;
    let result = read_trial_balance(snapshot.as_deref().unwrap_or(conn), as_of_date)?;
    if let Some(snapshot) = snapshot {
        snapshot.commit()?;
    }
    Ok(result)
}

fn read_trial_balance(conn: &Connection, as_of_date: Option<&str>) -> AppResult<TrialBalanceResponse> {
    // Workspace initialization and posting create system accounts. Reports also
    // run on query-only connections and should never write to the ledger.
    let end_ms = match as_of_date.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => Some(ist_end_exclusive_epoch_ms(d)?),
        None => None,
    };

    let day_filter = if end_ms.is_some() {
        "WHERE day_ms < ?1"
    } else {
        ""
    };
    let mut stmt = conn.prepare(&format!(
        "WITH totals AS (
             SELECT account_id, SUM(debit_billions) db, SUM(debit_remainder) dr,
                    SUM(credit_billions) cb, SUM(credit_remainder) cr
             FROM journal_daily_totals {day_filter} GROUP BY account_id
         )
         SELECT a.id, a.code, a.name, a.account_type,
                COALESCE(t.db, 0), COALESCE(t.dr, 0), COALESCE(t.cb, 0), COALESCE(t.cr, 0)
         FROM accounts a LEFT JOIN totals t ON t.account_id = a.id ORDER BY a.code"
    ))?;
    let map_row = |r: &rusqlite::Row| -> rusqlite::Result<TrialBalanceRow> {
        let dr = read_projected_amount(r, 4)?;
        let cr = read_projected_amount(r, 6)?;
        let net = dr - cr;
        Ok(TrialBalanceRow {
            account_id: r.get(0)?,
            code: r.get(1)?,
            name: r.get(2)?,
            account_type: r.get(3)?,
            debit_paise: dr,
            credit_paise: cr,
            net_debit_paise: if net > 0 { net } else { 0 },
            net_credit_paise: if net < 0 { -net } else { 0 },
        })
    };

    let rows: Vec<TrialBalanceRow> = if let Some(ems) = end_ms {
        stmt.query_map([ems], map_row)?.collect::<Result<_, _>>()?
    } else {
        stmt.query_map([], map_row)?.collect::<Result<_, _>>()?
    };

    let total_debit_paise: i64 = rows.iter().map(|r| r.net_debit_paise).sum();
    let total_credit_paise: i64 = rows.iter().map(|r| r.net_credit_paise).sum();
    Ok(TrialBalanceResponse {
        rows,
        total_debit_paise,
        total_credit_paise,
        is_balanced: total_debit_paise == total_credit_paise,
    })
}

fn date_bounds(start: Option<&str>, end: Option<&str>) -> AppResult<(Option<i64>, Option<i64>)> {
    let s = start.map(str::trim).filter(|v| !v.is_empty());
    let e = end.map(str::trim).filter(|v| !v.is_empty());
    if let (Some(sv), Some(ev)) = (s, e) {
        if sv > ev {
            return Err(AppError::Validation("Start date cannot be after end date".into()));
        }
    }
    let sms = match s {
        Some(v) => Some(ist_start_of_day_epoch_ms(v)?),
        None => None,
    };
    let ems = match e {
        Some(v) => Some(ist_end_exclusive_epoch_ms(v)?),
        None => None,
    };
    Ok((sms, ems))
}

pub(super) struct ExpenseAccrual {
    pub(super) operating_expenses_paise: i64,
    pub(super) payroll_expenses_paise: i64,
    expense_breakdown: Vec<(String, i64)>,
}

pub(super) fn get_expense_accrual(
    conn: &Connection,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<ExpenseAccrual> {
    let (sms, ems) = date_bounds(start_date, end_date)?;
    // Operating expenses (accrual: both paid and unpaid non-reversed expenses)
    let mut exp_clauses = vec!["is_reversed = 0".to_string()];
    let mut exp_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        exp_binds.push(s);
        exp_clauses.push(format!("expense_date_epoch_ms >= ?{}", exp_binds.len()));
    }
    if let Some(e) = ems {
        exp_binds.push(e);
        exp_clauses.push(format!("expense_date_epoch_ms < ?{}", exp_binds.len()));
    }
    let exp_where = exp_clauses.join(" AND ");
    let mut exp_stmt = conn.prepare(&format!(
        "SELECT category, COALESCE(SUM(amount_paise), 0)
         FROM expenses WHERE {exp_where}
         GROUP BY category ORDER BY SUM(amount_paise) DESC"
    ))?;
    let active_breakdown: Vec<(String, i64)> = exp_stmt
        .query_map(rusqlite::params_from_iter(exp_binds.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut hist_exp_clauses = vec!["1=1".to_string()];
    let mut hist_exp_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        hist_exp_binds.push(s);
        hist_exp_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_exp_binds.len()));
    }
    if let Some(e) = ems {
        hist_exp_binds.push(e);
        hist_exp_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_exp_binds.len()));
    }
    let mut hist_exp_stmt = conn.prepare(&format!(
        "SELECT category, COALESCE(SUM(total_amount_paise), 0)
         FROM historical_expense_daily_summaries
         WHERE {} AND total_amount_paise <> 0
         GROUP BY category",
        hist_exp_clauses.join(" AND ")
    ))?;
    let mut cat_map = std::collections::BTreeMap::<String, i64>::new();
    for (cat, amt) in active_breakdown {
        *cat_map.entry(cat).or_insert(0) += amt;
    }
    for r in hist_exp_stmt.query_map(rusqlite::params_from_iter(hist_exp_binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (cat, amt) = r?;
        *cat_map.entry(cat).or_insert(0) += amt;
    }
    let mut expense_breakdown: Vec<(String, i64)> = cat_map.into_iter().collect();
    expense_breakdown.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let operating_expenses_paise: i64 = expense_breakdown.iter().map(|(_, amt)| *amt).sum();

    // Payroll expense: earned attendance wages + attendance overtime + salary payment overtime/bonus - deduction
    let mut att_clauses = vec!["1=1".to_string()];
    let mut att_binds: Vec<String> = Vec::new();
    if let Some(s) = start_date.map(str::trim).filter(|v| !v.is_empty()) {
        att_binds.push(s.to_string());
        att_clauses.push(format!("la.att_date >= ?{}", att_binds.len()));
    }
    if let Some(e) = end_date.map(str::trim).filter(|v| !v.is_empty()) {
        att_binds.push(e.to_string());
        att_clauses.push(format!("la.att_date <= ?{}", att_binds.len()));
    }
    let att_earned_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(
                CASE WHEN ls.wage_type = 'MONTHLY' THEN 0
                     WHEN la.status = 'present' THEN COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise)
                     WHEN la.status = 'half_day' THEN (COALESCE(la.daily_rate_snapshot_paise, ls.salary_paise) + 1) / 2
                     ELSE 0 END + la.overtime_paise
             ), 0)
             FROM labour_attendance la
             JOIN labour_staff ls ON ls.id = la.labour_id
             WHERE {}",
            att_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(att_binds.iter()),
        |r| r.get(0),
    )?;

    let mut lp_clauses = vec!["is_reversed = 0".to_string()];
    let mut lp_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        lp_binds.push(s);
        lp_clauses.push(format!("payment_date_epoch_ms >= ?{}", lp_binds.len()));
    }
    if let Some(e) = ems {
        lp_binds.push(e);
        lp_clauses.push(format!("payment_date_epoch_ms < ?{}", lp_binds.len()));
    }
    // For monthly staff or direct salary payments where no attendance days were logged, include net wage expense cleanly
    let (monthly_or_extra_payroll, pay_adjustments): (i64, i64) = conn.query_row(
        &format!(
            "SELECT
                COALESCE(SUM(CASE WHEN ls.wage_type = 'MONTHLY' THEN lp.base_earned_paise ELSE 0 END), 0),
                COALESCE(SUM(lp.overtime_paise + lp.bonus_paise - lp.deduction_paise), 0)
             FROM labour_payments lp
             JOIN labour_staff ls ON ls.id = lp.labour_id
             WHERE {}",
            lp_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(lp_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Also include finalized + retention-purged monthly attendance summaries whose daily rows were pruned
    let mut sum_clauses = vec!["retention_purged_at IS NOT NULL".to_string()];
    let mut sum_binds: Vec<String> = Vec::new();
    if let Some(s) = start_date.map(str::trim).filter(|v| !v.is_empty()) {
        if s.len() >= 7 {
            sum_binds.push(s[..7].to_string());
            sum_clauses.push(format!("year_month >= ?{}", sum_binds.len()));
        }
    }
    if let Some(e) = end_date.map(str::trim).filter(|v| !v.is_empty()) {
        if e.len() >= 7 {
            sum_binds.push(e[..7].to_string());
            sum_clauses.push(format!("year_month <= ?{}", sum_binds.len()));
        }
    }
    let purged_summary_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(earned_wages_paise + overtime_paise), 0)
             FROM labour_monthly_summaries WHERE {}",
            sum_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(sum_binds.iter()),
        |r| r.get(0),
    )?;

    let mut hist_pay_clauses = vec!["1=1".to_string()];
    let mut hist_pay_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        hist_pay_binds.push(s);
        hist_pay_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_pay_binds.len()));
    }
    if let Some(e) = ems {
        hist_pay_binds.push(e);
        hist_pay_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_pay_binds.len()));
    }
    let hist_payroll_earned_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(earned_wages_paise), 0)
             FROM historical_payroll_daily_summaries WHERE {}",
            hist_pay_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(hist_pay_binds.iter()),
        |r| r.get(0),
    )?;

    let payroll_expenses_paise =
        (att_earned_paise + purged_summary_paise + monthly_or_extra_payroll + pay_adjustments + hist_payroll_earned_paise)
            .max(0);

    Ok(ExpenseAccrual {
        operating_expenses_paise,
        payroll_expenses_paise,
        expense_breakdown,
    })
}

pub fn get_profit_and_loss(
    conn: &Connection,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<ProfitAndLossReport> {
    let (sms, ems) = date_bounds(start_date, end_date)?;
    let mut daily_clauses = Vec::new();
    let mut binds = Vec::new();
    if let Some(start) = sms {
        binds.push(start);
        daily_clauses.push("day_ms >= ?1".to_string());
    }
    if let Some(end) = ems {
        binds.push(end);
        daily_clauses.push(format!("day_ms < ?{}", binds.len()));
    }
    let day_filter = if daily_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", daily_clauses.join(" AND "))
    };
    let (active_gross_sales, active_sales_returns, active_freight, active_adj_income,
        active_direct_cost, active_costed, active_uncosted): (i64, i64, i64, i64, i64, i64, i64) =
        conn.query_row(
            &format!(
                "SELECT COALESCE(SUM(gross_billions), 0), COALESCE(SUM(gross_remainder), 0),
                        COALESCE(SUM(returns_billions), 0), COALESCE(SUM(returns_remainder), 0),
                        COALESCE(SUM(freight_billions), 0), COALESCE(SUM(freight_remainder), 0),
                        COALESCE(SUM(adjustments_billions), 0), COALESCE(SUM(adjustments_remainder), 0),
                        COALESCE(SUM(cost_billions), 0), COALESCE(SUM(cost_remainder), 0),
                        COALESCE(SUM(costed_count), 0), COALESCE(SUM(uncosted_count), 0)
                 FROM pnl_daily_totals {day_filter}"
            ),
            rusqlite::params_from_iter(binds.iter()),
            |r| Ok((read_projected_amount(r, 0)?, read_projected_amount(r, 2)?,
                    read_projected_amount(r, 4)?, read_projected_amount(r, 6)?,
                    read_projected_amount(r, 8)?, r.get(10)?, r.get(11)?)),
        )?;

    let mut hist_clauses = vec!["1=1".to_string()];
    let mut hist_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        hist_binds.push(s);
        hist_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_binds.len()));
    }
    if let Some(e) = ems {
        hist_binds.push(e);
        hist_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_binds.len()));
    }
    let hist_where = hist_clauses.join(" AND ");
    let (
        hist_gross_sales,
        hist_sales_returns,
        hist_freight,
        hist_adj_income,
        hist_direct_cost,
        hist_costed,
        hist_uncosted,
    ): (i64, i64, i64, i64, i64, i64, i64) = conn.query_row(
        &format!(
            "SELECT
                COALESCE(SUM(sales_sent_subtotal_paise), 0),
                COALESCE(SUM(sales_returns_subtotal_paise), 0),
                COALESCE(SUM(sales_sent_freight_paise - sales_returns_freight_paise), 0),
                COALESCE(SUM(adj_receivable_paise - adj_payable_paise), 0),
                COALESCE(SUM(sales_sent_direct_cost_paise - sales_returns_direct_cost_paise), 0),
                COALESCE(SUM(costed_lines_count + sales_returns_costed_count), 0),
                COALESCE(SUM(uncosted_lines_count + sales_returns_uncosted_count), 0)
             FROM historical_tx_daily_summaries WHERE {hist_where}"
        ),
        rusqlite::params_from_iter(hist_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
    )?;

    let gross_sales_paise = active_gross_sales + hist_gross_sales;
    let sales_returns_paise = active_sales_returns + hist_sales_returns;
    let sales_revenue_paise = gross_sales_paise - sales_returns_paise;
    let freight_recovered_paise = active_freight + hist_freight;
    let adjustments_income_paise = active_adj_income + hist_adj_income;

    let net_revenue_paise = sales_revenue_paise + freight_recovered_paise;

    let recorded_direct_cost_paise = active_direct_cost + hist_direct_cost;
    let costed_lines_count = active_costed + hist_costed;
    let uncosted_lines_count = active_uncosted + hist_uncosted;

    let has_complete_cost_data = uncosted_lines_count == 0;
    let gross_profit_paise = net_revenue_paise - recorded_direct_cost_paise;
    let gross_margin_pct = if net_revenue_paise > 0 {
        ((gross_profit_paise as f64) / (net_revenue_paise as f64)) * 100.0
    } else {
        0.0
    };

    let ExpenseAccrual {
        operating_expenses_paise,
        payroll_expenses_paise,
        expense_breakdown,
    } = get_expense_accrual(conn, start_date, end_date)?;

    let net_profit_paise = gross_profit_paise + adjustments_income_paise - operating_expenses_paise - payroll_expenses_paise;
    let profit_margin_pct = if net_revenue_paise > 0 {
        ((net_profit_paise as f64) / (net_revenue_paise as f64)) * 100.0
    } else {
        0.0
    };

    Ok(ProfitAndLossReport {
        gross_sales_paise,
        sales_returns_paise,
        sales_revenue_paise,
        freight_recovered_paise,
        adjustments_income_paise,
        net_revenue_paise,
        recorded_direct_cost_paise,
        gross_profit_paise,
        gross_margin_pct,
        has_complete_cost_data,
        costed_lines_count,
        uncosted_lines_count,
        operating_expenses_paise,
        payroll_expenses_paise,
        net_profit_paise,
        profit_margin_pct,
        expense_breakdown,
    })
}

pub(super) struct CashDisbursements {
    expense_payments_paise: i64,
    payroll_payments_paise: i64,
    payroll_advances_paise: i64,
}

impl CashDisbursements {
    pub(super) fn total(&self) -> i64 {
        self.expense_payments_paise + self.payroll_payments_paise + self.payroll_advances_paise
    }
}

pub(super) fn get_cash_disbursements(
    conn: &Connection,
    start_ms: Option<i64>,
    end_exclusive_ms: Option<i64>,
) -> AppResult<CashDisbursements> {
    cash_disbursements_by_method(conn, start_ms, end_exclusive_ms, None)
}

type MethodTotals = std::collections::BTreeMap<String, i64>;

fn add_movement(totals: &mut MethodTotals, method: String, amount: i64) -> AppResult<()> {
    let total = totals.entry(method).or_default();
    *total = total.checked_add(amount)
        .ok_or_else(|| AppError::Internal("Payment method total overflow".into()))?;
    Ok(())
}

// Overview only needs the scalar sum. Cash Flow also needs the same rows by method.
fn sum_outflow(
    conn: &Connection,
    column: &str,
    table: &str,
    conditions: &str,
    binds: impl rusqlite::Params,
    methods: &mut Option<&mut MethodTotals>,
) -> AppResult<i64> {
    let Some(totals) = methods else {
        return Ok(conn.query_row(
            &format!("SELECT COALESCE(SUM({column}), 0) FROM {table} WHERE {conditions}"),
            binds, |r| r.get(0),
        )?);
    };
    let mut statement = conn.prepare(&format!(
        "SELECT payment_method, SUM({column}) FROM {table} WHERE {conditions} GROUP BY payment_method"
    ))?;
    let mut rows = statement.query(binds)?;
    let mut sum = 0i64;
    while let Some(row) = rows.next()? {
        let amount: i64 = row.get(1)?;
        sum = sum.checked_add(amount).ok_or_else(|| AppError::Internal("Cash outflow overflow".into()))?;
        add_movement(totals, row.get(0)?, -amount)?;
    }
    Ok(sum)
}

fn cash_disbursements_by_method(
    conn: &Connection,
    start_ms: Option<i64>,
    end_exclusive_ms: Option<i64>,
    mut methods: Option<&mut MethodTotals>,
) -> AppResult<CashDisbursements> {
    // Use the settlement date for cash. Legacy paid rows without a paid date
    // use their posting date, as they did before settlement was tracked.
    let mut exp_clauses = vec!["is_reversed = 0", "is_paid = 1"];
    let mut exp_binds = Vec::new();
    let ist_day = |ms| -> AppResult<String> {
        let instant = chrono::DateTime::<Utc>::from_timestamp_millis(ms)
            .ok_or_else(|| AppError::Validation("Invalid cash flow date".into()))?;
        Ok(instant.with_timezone(&chrono_tz::Asia::Kolkata).format("%Y-%m-%d").to_string())
    };
    if let Some(s) = start_ms {
        exp_binds.push(ist_day(s)?);
        exp_clauses.push("COALESCE(NULLIF(TRIM(paid_date), ''), expense_date) >= ?");
    }
    if let Some(e) = end_exclusive_ms {
        exp_binds.push(ist_day(e)?);
        exp_clauses.push("COALESCE(NULLIF(TRIM(paid_date), ''), expense_date) < ?");
    }
    let active_expense_payments_paise = sum_outflow(
        conn, "amount_paise", "expenses", &exp_clauses.join(" AND "),
        rusqlite::params_from_iter(exp_binds.iter()), &mut methods,
    )?;
    let mut hist_exp_clauses = vec!["1=1".to_string()];
    let mut hist_exp_binds: Vec<i64> = Vec::new();
    if let Some(s) = start_ms {
        hist_exp_binds.push(s);
        hist_exp_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_exp_binds.len()));
    }
    if let Some(e) = end_exclusive_ms {
        hist_exp_binds.push(e);
        hist_exp_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_exp_binds.len()));
    }
    let hist_expense_payments_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(paid_amount_paise), 0) FROM historical_expense_daily_summaries WHERE {}",
            hist_exp_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(hist_exp_binds.iter()),
        |r| r.get(0),
    )?;
    let expense_payments_paise = active_expense_payments_paise + hist_expense_payments_paise;

    let mut lp_clauses = vec!["is_reversed = 0".to_string()];
    let mut lp_binds: Vec<i64> = Vec::new();
    if let Some(s) = start_ms {
        lp_binds.push(s);
        lp_clauses.push(format!("payment_date_epoch_ms >= ?{}", lp_binds.len()));
    }
    if let Some(e) = end_exclusive_ms {
        lp_binds.push(e);
        lp_clauses.push(format!("payment_date_epoch_ms < ?{}", lp_binds.len()));
    }
    let payroll_payments_paise = sum_outflow(
        conn, "net_paid_paise", "labour_payments", &lp_clauses.join(" AND "),
        rusqlite::params_from_iter(lp_binds.iter()), &mut methods,
    )?;

    let mut adv_clauses = vec!["is_reversed = 0".to_string()];
    let mut adv_binds: Vec<i64> = Vec::new();
    if let Some(s) = start_ms {
        adv_binds.push(s);
        adv_clauses.push(format!("entry_date_epoch_ms >= ?{}", adv_binds.len()));
    }
    if let Some(e) = end_exclusive_ms {
        adv_binds.push(e);
        adv_clauses.push(format!("entry_date_epoch_ms < ?{}", adv_binds.len()));
    }
    let payroll_advances_paise = sum_outflow(
        conn, "amount_paise", "labour_advance_entries", &adv_clauses.join(" AND "),
        rusqlite::params_from_iter(adv_binds.iter()), &mut methods,
    )?;

    let mut hist_pay_clauses = vec!["1=1".to_string()];
    let mut hist_pay_binds: Vec<i64> = Vec::new();
    if let Some(s) = start_ms {
        hist_pay_binds.push(s);
        hist_pay_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_pay_binds.len()));
    }
    if let Some(e) = end_exclusive_ms {
        hist_pay_binds.push(e);
        hist_pay_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_pay_binds.len()));
    }
    let (hist_pay_net, hist_adv_given): (i64, i64) = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(payments_net_paise), 0), COALESCE(SUM(advances_given_paise), 0)
             FROM historical_payroll_daily_summaries WHERE {}",
            hist_pay_clauses.join(" AND ")
        ),
        rusqlite::params_from_iter(hist_pay_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    // Expense and payroll summaries do not retain the original payment method.
    if let Some(totals) = methods {
        for amount in [hist_expense_payments_paise, hist_pay_net, hist_adv_given] {
            if amount != 0 {
                add_movement(totals, "archived (method unavailable)".into(), -amount)?;
            }
        }
    }
    Ok(CashDisbursements {
        expense_payments_paise,
        payroll_payments_paise: payroll_payments_paise + hist_pay_net,
        payroll_advances_paise: payroll_advances_paise + hist_adv_given,
    })
}

pub fn get_cash_flow(
    conn: &Connection,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> AppResult<CashFlowReport> {
    let (sms, ems) = date_bounds(start_date, end_date)?;
    let mut tx_clauses = vec![
        "is_reversed = 0".to_string(),
        "doc_kind != 'REVERSAL'".to_string(),
    ];
    let mut binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        binds.push(s);
        tx_clauses.push(format!("tx_date_epoch_ms >= ?{}", binds.len()));
    }
    if let Some(e) = ems {
        binds.push(e);
        tx_clauses.push(format!("tx_date_epoch_ms < ?{}", binds.len()));
    }
    let tx_where = tx_clauses.join(" AND ");
    let tx_access = if binds.is_empty() { "NOT INDEXED" } else { "INDEXED BY idx_tx_date" };

    // Accumulate method totals and cash components in one streaming pass.
    let mut pm_map = MethodTotals::new();
    let (mut active_cust_pay_recv, mut active_sale_inline_recv,
         mut active_cust_pay_given, mut active_recv_inline_paid) = (0i64,0i64,0i64,0i64);
    // Rollups have an IST midnight key. Historical offset transitions can
    // split a bucket, in which case use the exact transaction boundaries.
    let aligned = [sms, ems].into_iter().flatten()
        .all(|epoch| epoch.rem_euclid(86_400_000) == 66_600_000);
    let sql = if aligned {
        let mut bounds = vec!["row_count > 0".to_owned()];
        if sms.is_some() { bounds.push("bucket_epoch_ms >= ?1".to_owned()); }
        if ems.is_some() { bounds.push(format!("bucket_epoch_ms < ?{}", binds.len())); }
        format!("SELECT category, transaction_type,
                        CASE WHEN transaction_type='received' THEN receipt_paise ELSE disbursement_paise END,
                        CASE WHEN transaction_type='sent' THEN receipt_paise ELSE disbursement_paise END,
                        COALESCE(NULLIF(payment_method,''),'cash')
                 FROM payment_daily_rollups WHERE {}", bounds.join(" AND "))
    } else {
        format!("SELECT category, transaction_type, amount_paise, paid_amount_paise, COALESCE(payment_method, 'cash')
                 FROM transactions {tx_access} WHERE {tx_where}
                 AND (category='PAYMENT' OR (category='SALE' AND paid_amount_paise<>0))")
    };
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(binds.iter()))?;
    while let Some(row) = rows.next()? {
        let category = row.get_ref(0)?.as_str().map_err(|_| AppError::Internal("Invalid category".into()))?;
        let direction = row.get_ref(1)?.as_str().map_err(|_| AppError::Internal("Invalid direction".into()))?;
        let (target, amount, incoming) = match (category, direction) {
            ("PAYMENT","received") => (&mut active_cust_pay_recv, row.get::<_,i64>(2)?, true),
            ("PAYMENT","paid" | "sent") => (&mut active_cust_pay_given, row.get(2)?, false),
            ("SALE","sent") => (&mut active_sale_inline_recv, row.get(3)?, true),
            ("SALE","received") => (&mut active_recv_inline_paid, row.get(3)?, false),
            _ => continue,
        };
        *target = target.checked_add(amount).ok_or_else(|| AppError::Internal("Cash flow overflow".into()))?;
        add_movement(&mut pm_map, row.get(4)?, if incoming { amount } else { -amount })?;
    }

    let mut hist_clauses = vec!["1=1".to_string()];
    let mut hist_binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        hist_binds.push(s);
        hist_clauses.push(format!("summary_date_epoch_ms >= ?{}", hist_binds.len()));
    }
    if let Some(e) = ems {
        hist_binds.push(e);
        hist_clauses.push(format!("summary_date_epoch_ms < ?{}", hist_binds.len()));
    }
    let hist_where = hist_clauses.join(" AND ");
    let (
        hist_cust_pay_recv,
        hist_sale_inline_recv,
        hist_cust_pay_given,
        hist_recv_inline_paid,
    ): (i64, i64, i64, i64) = conn.query_row(
        &format!(
            "SELECT
                COALESCE(SUM(payments_received_paise), 0),
                COALESCE(SUM(sales_sent_paid_paise), 0),
                COALESCE(SUM(payments_given_paise), 0),
                COALESCE(SUM(products_received_paid_paise), 0)
             FROM historical_tx_daily_summaries WHERE {hist_where}"
        ),
        rusqlite::params_from_iter(hist_binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;

    let customer_payments_received_paise = active_cust_pay_recv + hist_cust_pay_recv;
    let sale_inline_payments_received_paise = active_sale_inline_recv + hist_sale_inline_recv;
    let customer_payments_given_paise = active_cust_pay_given + hist_cust_pay_given;
    let received_goods_inline_paid_paise = active_recv_inline_paid + hist_recv_inline_paid;

    let disbursements = cash_disbursements_by_method(conn, sms, ems, Some(&mut pm_map))?;

    // Historical transaction summaries retain both directions by method.
    let mut hist_pm_stmt = conn.prepare(&format!(
        "SELECT COALESCE(NULLIF(payment_method, ''), 'cash'),
                SUM(payments_received_paise + sales_sent_paid_paise - payments_given_paise - products_received_paid_paise) AS total
         FROM historical_tx_daily_summaries
         WHERE {hist_where} AND (payments_received_paise > 0 OR sales_sent_paid_paise > 0
                                  OR payments_given_paise > 0 OR products_received_paid_paise > 0)
         GROUP BY COALESCE(NULLIF(payment_method, ''), 'cash')"
    ))?;
    for r in hist_pm_stmt.query_map(rusqlite::params_from_iter(hist_binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (m, t) = r?;
        add_movement(&mut pm_map, m, t)?;
    }
    let mut methods_breakdown: Vec<MethodBreakdownPoint> = pm_map
        .into_iter()
        .map(|(method, total_paise)| MethodBreakdownPoint { method, total_paise })
        .collect();
    methods_breakdown.sort_by(|a, b| b.total_paise.cmp(&a.total_paise).then_with(|| a.method.cmp(&b.method)));

    let total_cash_in_paise = customer_payments_received_paise + sale_inline_payments_received_paise;
    let total_cash_out_paise =
        customer_payments_given_paise + received_goods_inline_paid_paise + disbursements.total();
    let net_cash_flow_paise = total_cash_in_paise - total_cash_out_paise;

    Ok(CashFlowReport {
        customer_payments_received_paise,
        sale_inline_payments_received_paise,
        total_cash_in_paise,
        customer_payments_given_paise,
        received_goods_inline_paid_paise,
        expense_payments_paise: disbursements.expense_payments_paise,
        payroll_payments_paise: disbursements.payroll_payments_paise,
        payroll_advances_paise: disbursements.payroll_advances_paise,
        total_cash_out_paise,
        net_cash_flow_paise,
        methods_breakdown,
    })
}
