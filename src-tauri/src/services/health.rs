// ============================================================
// src-tauri/src/services/health.rs
// Deterministic Offline Business Health Auditing Engine (V1.3)
// Pure SQL + invariant rules — zero AI/LLM/network calls.
// ============================================================

use crate::error::{AppError, AppResult};
use crate::services::accounting::count_unbalanced_journal_entries;
use crate::services::customers::count_balance_mismatches;
use crate::services::parse_tx_date;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthRulesConfig {
    pub unusual_expense_multiplier_bps: i64,
    pub unusual_expense_abs_paise: i64,
    pub low_margin_threshold_bps: i64,
    pub duplicate_window_days: i64,
    pub scan_on_startup: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHealthRulesInput {
    pub unusual_expense_multiplier_bps: i64,
    pub unusual_expense_abs_paise: i64,
    pub low_margin_threshold_bps: i64,
    pub duplicate_window_days: i64,
    pub scan_on_startup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessHealthIssue {
    pub id: String,
    pub scan_id: String,
    pub rule_code: String,
    pub severity: String,
    pub title: String,
    pub what_happened: String,
    pub why_it_matters: String,
    pub how_to_resolve: String,
    pub entity_type: String,
    pub entity_id: String,
    pub nav_route: String,
    pub status: String,
    pub detected_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessHealthScanResult {
    pub scan_id: String,
    pub scanned_at: String,
    pub health_score: i64,
    pub critical_count: i64,
    pub warning_count: i64,
    pub info_count: i64,
    pub open_count: i64,
    pub issues: Vec<BusinessHealthIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickHealthPulse {
    pub critical_count: i64,
    pub warning_count: i64,
    pub info_count: i64,
    pub balance_mismatches: i64,
    pub unbalanced_journals: i64,
    pub gst_policy_pending: bool,
}

struct CandidateIssue {
    rule_code: &'static str,
    severity: &'static str,
    title: String,
    what_happened: String,
    why_it_matters: String,
    how_to_resolve: String,
    entity_type: String,
    entity_id: String,
    nav_route: String,
}

pub fn get_health_rules(conn: &Connection) -> AppResult<HealthRulesConfig> {
    conn.query_row(
        "SELECT unusual_expense_multiplier_bps, unusual_expense_abs_paise,
                low_margin_threshold_bps, duplicate_window_days, scan_on_startup, updated_at
         FROM business_health_rules WHERE id = 1",
        [],
        |r| {
            Ok(HealthRulesConfig {
                unusual_expense_multiplier_bps: r.get(0)?,
                unusual_expense_abs_paise: r.get(1)?,
                low_margin_threshold_bps: r.get(2)?,
                duplicate_window_days: r.get(3)?,
                scan_on_startup: r.get::<_, i64>(4)? != 0,
                updated_at: r.get(5)?,
            })
        },
    )
    .map_err(|e| AppError::Database(format!("Failed to load health rules: {e}")))
}

pub fn update_health_rules(
    conn: &Connection,
    input: UpdateHealthRulesInput,
) -> AppResult<HealthRulesConfig> {
    if input.unusual_expense_multiplier_bps < 10_000
        || input.unusual_expense_abs_paise < 0
        || input.duplicate_window_days < 0
    {
        return Err(AppError::Validation(
            "Thresholds must be positive (multiplier >= 1.0x).".into(),
        ));
    }
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "UPDATE business_health_rules
         SET unusual_expense_multiplier_bps = ?1,
             unusual_expense_abs_paise = ?2,
             low_margin_threshold_bps = ?3,
             duplicate_window_days = ?4,
             scan_on_startup = ?5,
             updated_at = ?6
         WHERE id = 1",
        params![
            input.unusual_expense_multiplier_bps,
            input.unusual_expense_abs_paise,
            input.low_margin_threshold_bps,
            input.duplicate_window_days,
            if input.scan_on_startup { 1 } else { 0 },
            now
        ],
    )?;
    get_health_rules(conn)
}

pub fn run_quick_post_write_checks(conn: &Connection) -> AppResult<QuickHealthPulse> {
    let bal_mm = count_balance_mismatches(conn)?;
    let unbal_gl = count_unbalanced_journal_entries(conn)?;
    let gst_pending: bool = conn
        .query_row(
            "SELECT gst_registration_type = 'PENDING_CONFIRMATION' OR gst_price_mode = 'PENDING_CONFIRMATION'
             FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    let (crit, warn, info): (i64, i64, i64) = conn
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN status = 'OPEN' AND severity = 'CRITICAL' AND rule_code NOT IN ('BALANCE_MISMATCH', 'UNBALANCED_GL') THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'OPEN' AND severity = 'WARNING' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN status = 'OPEN' AND severity = 'INFO' THEN 1 ELSE 0 END), 0)
             FROM business_health_issues",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((0, 0, 0));
    Ok(QuickHealthPulse {
        critical_count: crit + bal_mm + i64::from(unbal_gl > 0),
        warning_count: warn,
        info_count: info,
        balance_mismatches: bal_mm,
        unbalanced_journals: unbal_gl,
        gst_policy_pending: gst_pending,
    })
}

pub fn run_business_health_scan(
    conn: &mut Connection,
    backups_dir: Option<&Path>,
) -> AppResult<BusinessHealthScanResult> {
    let rules = get_health_rules(conn)?;
    let findings = collect_health_findings(conn, backups_dir, &rules)?;

    // Persist scan atomically, preserving ACKNOWLEDGED status on still-active issues
    let scan_id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;

    persist_scan_results_in_tx(&tx, &scan_id, &now, &findings)?;
    tx.commit()?;

    build_health_scan_result(conn, &scan_id, &now)
}

fn collect_health_findings(
    conn: &Connection,
    backups_dir: Option<&Path>,
    rules: &HealthRulesConfig,
) -> AppResult<Vec<CandidateIssue>> {
    let mut findings: Vec<CandidateIssue> = Vec::new();
    let (today_ist, _) = parse_tx_date(None)?;

    // 1. Customer/Supplier balance integrity check
    let bal_mm = count_balance_mismatches(conn)?;
    if bal_mm > 0 {
        findings.push(CandidateIssue {
            rule_code: "BALANCE_MISMATCH",
            severity: "CRITICAL",
            title: format!("{} party ledger balance mismatch(es)", bal_mm),
            what_happened: format!(
                "{} customer or supplier account balances do not match the sum of active non-reversed transactions.",
                bal_mm
            ),
            why_it_matters: "Receivables or Payables totals could misstate money to receive or pay.".into(),
            how_to_resolve: "Inspect recent reversals or run database diagnostics in Settings.".into(),
            entity_type: "system".into(),
            entity_id: "balances".into(),
            nav_route: "/settings".into(),
        });
    }

    // 2. General Ledger double-entry balance check
    let unbal_gl = count_unbalanced_journal_entries(conn)?;
    if unbal_gl > 0 {
        findings.push(CandidateIssue {
            rule_code: "UNBALANCED_GL",
            severity: "CRITICAL",
            title: format!("{} unbalanced journal entry(s)", unbal_gl),
            what_happened: format!(
                "{} General Ledger entries have unequal Debit and Credit totals.",
                unbal_gl
            ),
            why_it_matters: "Your Trial Balance and Balance Sheet will not balance until repaired.".into(),
            how_to_resolve: "Inspect the Day Book in Accounts and reverse/repost any corrupt voucher.".into(),
            entity_type: "accounts".into(),
            entity_id: "trial_balance".into(),
            nav_route: "/accounts".into(),
        });
    }

    // 3. Negative physical stock or reserved > physical
    let mut stk_stmt = conn.prepare(
        "SELECT id, name, current_stock_milli, COALESCE(reserved_stock_milli, 0)
         FROM inventory_items
         WHERE is_archived = 0
           AND (current_stock_milli < 0 OR COALESCE(reserved_stock_milli, 0) > current_stock_milli)",
    )?;
    for r in stk_stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })? {
        let (iid, name, phy, res) = r?;
        findings.push(CandidateIssue {
            rule_code: "NEGATIVE_OR_OVER_RESERVED_STOCK",
            severity: "CRITICAL",
            title: format!("Stock conflict on {}", name),
            what_happened: format!(
                "{} has {:.3} physical units and {:.3} reserved units.",
                name,
                phy as f64 / 1000.0,
                res as f64 / 1000.0
            ),
            why_it_matters: "Negative or over-reserved stock prevents accurate order fulfillment and costing.".into(),
            how_to_resolve: "Post a Purchase or perform a Physical Stock Verification in Stock.".into(),
            entity_type: "inventory".into(),
            entity_id: iid,
            nav_route: "/stock".into(),
        });
    }

    // 4. GST accounting policy still pending confirmation
    let (gst_reg, gst_mode): (String, String) = conn
        .query_row(
            "SELECT gst_registration_type, gst_price_mode FROM business_profile WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| ("PENDING_CONFIRMATION".into(), "PENDING_CONFIRMATION".into()));
    if gst_reg == "PENDING_CONFIRMATION" || gst_mode == "PENDING_CONFIRMATION" {
        findings.push(CandidateIssue {
            rule_code: "GST_POLICY_PENDING",
            severity: "WARNING",
            title: "GST Accounting Policy not confirmed".into(),
            what_happened: "Your business GST registration type or tax-inclusive/exclusive policy is still pending confirmation.".into(),
            why_it_matters: "Invoices and P&L tax treatment depend on whether your prices include GST or not.".into(),
            how_to_resolve: "Open Settings and confirm your GST registration & pricing rule.".into(),
            entity_type: "business_profile".into(),
            entity_id: "gst_policy".into(),
            nav_route: "/settings".into(),
        });
    }

    // 5. Default login PIN still active
    let default_pin: bool = conn
        .query_row(
            "SELECT COALESCE(must_change_password, 0) = 1 FROM auth_account WHERE username = 'business'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if default_pin {
        findings.push(CandidateIssue {
            rule_code: "DEFAULT_PIN_ACTIVE",
            severity: "WARNING",
            title: "Default login PIN is still active".into(),
            what_happened: "The owner account is still using the initial bootstrap PIN.".into(),
            why_it_matters: "Anyone with access to this PC can sign in and authorize stock adjustments or agent batches.".into(),
            how_to_resolve: "Change your PIN in Settings -> Security.".into(),
            entity_type: "auth".into(),
            entity_id: "default_pin".into(),
            nav_route: "/settings".into(),
        });
    }

    // 6. Loss-making or below-margin sales
    let mut loss_stmt = conn.prepare(
        "SELECT t.id, c.name, t.tx_date, t.subtotal_paise, t.total_cogs_paise, t.gross_profit_paise
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         WHERE t.category = 'SALE' AND t.transaction_type = 'sent'
           AND t.is_reversed = 0 AND t.doc_kind IN ('SALE', 'LEGACY')
           AND t.cost_status = 'COSTED'
           AND t.subtotal_paise > 0
           AND t.gross_profit_paise < (t.subtotal_paise * ?1 / 10000)
         ORDER BY t.tx_date_epoch_ms DESC LIMIT 20",
    )?;
    for r in loss_stmt.query_map(params![rules.low_margin_threshold_bps], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })? {
        let (tid, cname, tdate, sub, cogs, gp) = r?;
        findings.push(CandidateIssue {
            rule_code: "LOSS_MAKING_SALE",
            severity: "WARNING",
            title: format!("Low/negative margin sale to {}", cname),
            what_happened: format!(
                "Sale on {} billed ₹{:.2} against cost ₹{:.2} (profit ₹{:.2}).",
                tdate,
                sub as f64 / 100.0,
                cogs as f64 / 100.0,
                gp as f64 / 100.0
            ),
            why_it_matters: "Selling below product cost erodes working capital and reduces net profit.".into(),
            how_to_resolve: "Review selling price or reverse and re-enter if the rate was a typo.".into(),
            entity_type: "transaction".into(),
            entity_id: tid,
            nav_route: "/sales".into(),
        });
    }

    // 7. Uncosted sales affecting profit accuracy
    let uncosted_sales: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions
             WHERE category = 'SALE' AND transaction_type = 'sent'
               AND is_reversed = 0 AND doc_kind IN ('SALE','LEGACY')
               AND cost_status IN ('MISSING_COST','LEGACY_UNTRACKED','PARTIAL_COST')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if uncosted_sales > 0 {
        findings.push(CandidateIssue {
            rule_code: "UNCOSTED_SALES",
            severity: "WARNING",
            title: format!("{} sale(s) missing product cost", uncosted_sales),
            what_happened: format!(
                "{} outgoing sales cannot compute exact profit because product cost was not assigned when sold.",
                uncosted_sales
            ),
            why_it_matters: "Monthly Gross Profit is understated until missing costs are entered.".into(),
            how_to_resolve: "Open Stock -> Uncosted Items & Purchases to confirm opening product costs.".into(),
            entity_type: "transactions".into(),
            entity_id: "uncosted_sales".into(),
            nav_route: "/stock".into(),
        });
    }

    // 8. Inventory items with stock > 0 but value == 0
    let mut uncost_inv = conn.prepare(
        "SELECT id, name, current_stock_milli
         FROM inventory_items
         WHERE is_archived = 0 AND current_stock_milli > 0 AND total_stock_value_paise = 0
         LIMIT 25",
    )?;
    for r in uncost_inv.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
    })? {
        let (iid, name, phy) = r?;
        findings.push(CandidateIssue {
            rule_code: "UNCOSTED_INVENTORY",
            severity: "WARNING",
            title: format!("Missing cost price for {}", name),
            what_happened: format!(
                "{} has {:.3} units in stock with ₹0.00 recorded inventory value.",
                name,
                phy as f64 / 1000.0
            ),
            why_it_matters: "Future sales and production batches using this item will show ₹0 cost.".into(),
            how_to_resolve: "Set Opening Cost for this item on the Stock page.".into(),
            entity_type: "inventory".into(),
            entity_id: iid,
            nav_route: "/stock".into(),
        });
    }

    // 9. Possible duplicate sales/purchases/payments within duplicate window
    let win_ms = rules.duplicate_window_days.max(0) * 86_400_000;
    let mut dup_stmt = conn.prepare(
        "SELECT a.id, c.name, a.category, a.amount_paise, a.tx_date
         FROM transactions a
         JOIN customers c ON c.id = a.customer_id
         WHERE a.is_reversed = 0
           AND a.doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')
           AND a.amount_paise > 0
           AND EXISTS (
               SELECT 1 FROM transactions b
               WHERE b.customer_id = a.customer_id
                 AND b.category = a.category
                 AND b.transaction_type = a.transaction_type
                 AND b.amount_paise = a.amount_paise
                 AND b.id > a.id
                 AND b.is_reversed = 0
                 AND b.doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')
                 AND ABS(a.tx_date_epoch_ms - b.tx_date_epoch_ms) <= ?1
           )
         LIMIT 15",
    )?;
    for r in dup_stmt.query_map(params![win_ms], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
        ))
    })? {
        let (tid, cname, cat, amt, tdate) = r?;
        findings.push(CandidateIssue {
            rule_code: "DUPLICATE_SUSPECT_TX",
            severity: "WARNING",
            title: format!("Possible duplicate {} for {}", cat.to_lowercase(), cname),
            what_happened: format!(
                "Two {} entries of ₹{:.2} for {} appeared within {} days around {}.",
                cat,
                amt as f64 / 100.0,
                cname,
                rules.duplicate_window_days,
                tdate
            ),
            why_it_matters: "Duplicate entries double-bill customers, double-deduct stock, or overstate revenue.".into(),
            how_to_resolve: "Review the ledger for this party; reverse one if entered twice.".into(),
            entity_type: "transaction".into(),
            entity_id: tid,
            nav_route: "/sales".into(),
        });
    }

    // 10. Unusually large expenses
    let avg_exp: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(AVG(amount_paise) AS INTEGER), 0) FROM expenses WHERE is_reversed = 0",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let dyn_limit = (avg_exp as i128 * rules.unusual_expense_multiplier_bps as i128 / 10_000) as i64;
    let exp_threshold = dyn_limit.max(rules.unusual_expense_abs_paise);
    if exp_threshold > 0 {
        let mut exp_stmt = conn.prepare(
            "SELECT id, category, description, amount_paise, expense_date
             FROM expenses WHERE is_reversed = 0 AND amount_paise > ?1
             ORDER BY expense_date_epoch_ms DESC LIMIT 15",
        )?;
        for r in exp_stmt.query_map(params![exp_threshold], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })? {
            let (eid, cat, desc, amt, edate) = r?;
            findings.push(CandidateIssue {
                rule_code: "UNUSUAL_EXPENSE",
                severity: "WARNING",
                title: format!("Unusually high {} expense (₹{:.2})", cat.to_lowercase(), amt as f64 / 100.0),
                what_happened: format!("Expense '{}' on {} is ₹{:.2}, above your alert threshold.", desc, edate, amt as f64 / 100.0),
                why_it_matters: "A mistaken extra zero in an expense entry distorts monthly net profit.".into(),
                how_to_resolve: "Verify receipt on the Expenses page or reverse & re-enter if wrong.".into(),
                entity_type: "expense".into(),
                entity_id: eid,
                nav_route: "/expenses".into(),
            });
        }
    }

    // 11. Low or Out of Stock products
    let mut low_stmt = conn.prepare(
        "SELECT id, name, current_stock_milli, minimum_stock_milli
         FROM inventory_items
         WHERE is_archived = 0
           AND ((minimum_stock_milli > 0 AND current_stock_milli <= minimum_stock_milli) OR current_stock_milli <= 0)
         ORDER BY current_stock_milli ASC LIMIT 20",
    )?;
    for r in low_stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })? {
        let (iid, name, phy, min_q) = r?;
        findings.push(CandidateIssue {
            rule_code: "LOW_OR_OUT_OF_STOCK",
            severity: if phy <= 0 { "WARNING" } else { "INFO" },
            title: if phy <= 0 {
                format!("Out of stock: {}", name)
            } else {
                format!("Low stock: {}", name)
            },
            what_happened: format!(
                "{} has {:.3} units in stock (minimum {:.3}).",
                name,
                phy as f64 / 1000.0,
                min_q as f64 / 1000.0
            ),
            why_it_matters: "Running out can delay customer orders or production batches.".into(),
            how_to_resolve: "Purchase materials or manufacture a new batch.".into(),
            entity_type: "inventory".into(),
            entity_id: iid,
            nav_route: "/stock".into(),
        });
    }

    // 12. Overdue pending customer orders
    let mut ord_stmt = conn.prepare(
        "SELECT o.id, o.order_no, c.name, o.expected_delivery_date
         FROM orders o
         JOIN customers c ON c.id = o.customer_id
         WHERE o.status IN ('PENDING', 'CONFIRMED', 'PARTIALLY_DISPATCHED')
           AND o.expected_delivery_date != ''
           AND o.expected_delivery_date < ?1
         LIMIT 20",
    )?;
    for r in ord_stmt.query_map(params![today_ist], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (oid, ono, cname, exp_d) = r?;
        findings.push(CandidateIssue {
            rule_code: "OVERDUE_PENDING_ORDERS",
            severity: "WARNING",
            title: format!("Overdue order {} ({})", ono, cname),
            what_happened: format!("Order {} for {} was expected on {} and is not fully dispatched.", ono, cname, exp_d),
            why_it_matters: "Reserved stock stays locked and customer delivery is delayed.".into(),
            how_to_resolve: "Dispatch remaining items or cancel the order in Orders.".into(),
            entity_type: "order".into(),
            entity_id: oid,
            nav_route: "/orders".into(),
        });
    }

    // 13. Production batches stuck in WIP
    let stale_batches: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM production_batches WHERE status = 'IN_PROGRESS' AND batch_date_epoch_ms < ?1",
            params![Utc::now().timestamp_millis() - 7 * 86_400_000],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if stale_batches > 0 {
        findings.push(CandidateIssue {
            rule_code: "STALE_IN_PROGRESS_BATCHES",
            severity: "INFO",
            title: format!("{} production batch(es) still In Progress > 7 days", stale_batches),
            what_happened: format!("{} manufacturing batches started over 7 days ago remain uncompleted in Work-in-Progress.", stale_batches),
            why_it_matters: "Raw materials have been consumed but finished products are not yet in sellable stock.".into(),
            how_to_resolve: "Complete or reverse old batches in Manufacturing.".into(),
            entity_type: "manufacturing".into(),
            entity_id: "stale_wip".into(),
            nav_route: "/manufacturing".into(),
        });
    }

    // 14. Missing recent backup
    if let Some(bdir) = backups_dir {
        let has_recent_backup = std::fs::read_dir(bdir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|ent| {
                let p = ent.path();
                let name = ent.file_name().to_string_lossy().to_string();
                let is_backup_artifact = name.ends_with(".zip")
                    || (name.starts_with("backup_") && p.is_dir() && p.join("manifest.json").exists());
                is_backup_artifact
                    && ent
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .map(|d| d.as_secs() < 7 * 86400)
                        .unwrap_or(false)
            });
        if !has_recent_backup {
            findings.push(CandidateIssue {
                rule_code: "MISSING_BACKUP",
                severity: "INFO",
                title: "No backup created in the last 7 days".into(),
                what_happened: "Your local backups folder has no backup archive newer than 7 days.".into(),
                why_it_matters: "Regular encrypted backups protect against hardware failure.".into(),
                how_to_resolve: "Create a backup now from Settings -> Backup & Restore.".into(),
                entity_type: "system".into(),
                entity_id: "backup_freshness".into(),
                nav_route: "/settings".into(),
            });
        }
    }

    // 15. Pending AI proposal batches waiting review
    let pending_props: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM proposal_batches WHERE status IN ('PENDING_APPROVAL','PARTIALLY_APPROVED')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if pending_props > 0 {
        findings.push(CandidateIssue {
            rule_code: "PENDING_PROPOSALS",
            severity: "INFO",
            title: format!("{} agent proposal batch(es) awaiting review", pending_props),
            what_happened: "External assistant proposals are waiting for owner confirmation.".into(),
            why_it_matters: "Proposed records do not update accounts or stock until approved.".into(),
            how_to_resolve: "Review and approve or reject them on the Approvals page.".into(),
            entity_type: "approvals".into(),
            entity_id: "pending_batches".into(),
            nav_route: "/approvals".into(),
        });
    }

    Ok(findings)
}

fn persist_scan_results_in_tx(
    tx: &rusqlite::Transaction<'_>,
    scan_id: &str,
    now: &str,
    findings: &[CandidateIssue],
) -> AppResult<()> {
    let mut existing_status: HashMap<(String, String, String), String> = HashMap::new();
    {
        let mut ex_stmt = tx.prepare(
            "SELECT id, rule_code, entity_type, entity_id, status
             FROM business_health_issues
             WHERE status IN ('OPEN', 'ACKNOWLEDGED')",
        )?;
        let rows = ex_stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, rc, et, eid, st) in rows {
            if st == "ACKNOWLEDGED" {
                existing_status.insert((rc, et, eid), id);
            }
        }
    }

    let mut active_keys = HashSet::new();
    for f in findings {
        active_keys.insert((
            f.rule_code.to_string(),
            f.entity_type.clone(),
            f.entity_id.clone(),
        ));
    }

    // Resolve old issues that no longer fire; clear stale OPEN entries before inserting fresh snapshot
    tx.execute(
        "DELETE FROM business_health_issues WHERE status = 'OPEN'",
        [],
    )?;
    let mut ack_stmt = tx.prepare(
        "SELECT id, rule_code, entity_type, entity_id FROM business_health_issues WHERE status = 'ACKNOWLEDGED'",
    )?;
    let acks = ack_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(ack_stmt);
    for (id, rc, et, eid) in acks {
        if !active_keys.contains(&(rc, et, eid)) {
            tx.execute(
                "UPDATE business_health_issues SET status = 'RESOLVED', resolved_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
        }
    }

    for f in findings {
        let key = (
            f.rule_code.to_string(),
            f.entity_type.clone(),
            f.entity_id.clone(),
        );
        if existing_status.contains_key(&key) {
            continue;
        }
        tx.execute(
            "INSERT INTO business_health_issues (
                id, scan_id, rule_code, severity, title, what_happened, why_it_matters,
                how_to_resolve, entity_type, entity_id, nav_route, status, detected_at
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'OPEN',?12)",
            params![
                Uuid::new_v4().to_string(),
                scan_id,
                f.rule_code,
                f.severity,
                f.title,
                f.what_happened,
                f.why_it_matters,
                f.how_to_resolve,
                f.entity_type,
                f.entity_id,
                f.nav_route,
                now
            ],
        )?;
    }

    Ok(())
}

fn build_health_scan_result(
    conn: &Connection,
    scan_id: &str,
    scanned_at: &str,
) -> AppResult<BusinessHealthScanResult> {
    let issues = list_health_issues(conn, None)?;
    let mut critical = 0i64;
    let mut warning = 0i64;
    let mut info = 0i64;
    let mut open = 0i64;
    for iss in &issues {
        if iss.status == "OPEN" {
            open += 1;
            match iss.severity.as_str() {
                "CRITICAL" => critical += 1,
                "WARNING" => warning += 1,
                _ => info += 1,
            }
        }
    }
    let score = (100 - (critical * 20) - (warning * 5) - info).clamp(0, 100);
    Ok(BusinessHealthScanResult {
        scan_id: scan_id.to_string(),
        scanned_at: scanned_at.to_string(),
        health_score: score,
        critical_count: critical,
        warning_count: warning,
        info_count: info,
        open_count: open,
        issues,
    })
}

pub fn list_health_issues(
    conn: &Connection,
    status_filter: Option<&str>,
) -> AppResult<Vec<BusinessHealthIssue>> {
    fn map_issue(r: &rusqlite::Row<'_>) -> rusqlite::Result<BusinessHealthIssue> {
        Ok(BusinessHealthIssue {
            id: r.get(0)?,
            scan_id: r.get(1)?,
            rule_code: r.get(2)?,
            severity: r.get(3)?,
            title: r.get(4)?,
            what_happened: r.get(5)?,
            why_it_matters: r.get(6)?,
            how_to_resolve: r.get(7)?,
            entity_type: r.get(8)?,
            entity_id: r.get(9)?,
            nav_route: r.get(10)?,
            status: r.get(11)?,
            detected_at: r.get(12)?,
            resolved_at: r.get(13)?,
        })
    }
    let rows = if let Some(st) = status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        let mut stmt = conn.prepare(
            "SELECT id, scan_id, rule_code, severity, title, what_happened, why_it_matters,
                    how_to_resolve, entity_type, entity_id, nav_route, status, detected_at, resolved_at
             FROM business_health_issues WHERE status = ?1
             ORDER BY CASE severity WHEN 'CRITICAL' THEN 0 WHEN 'WARNING' THEN 1 ELSE 2 END, detected_at DESC",
        )?;
        let out = stmt
            .query_map(params![st.to_uppercase()], map_issue)?
            .collect::<Result<Vec<_>, _>>()?;
        out
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, scan_id, rule_code, severity, title, what_happened, why_it_matters,
                    how_to_resolve, entity_type, entity_id, nav_route, status, detected_at, resolved_at
             FROM business_health_issues
             WHERE status != 'RESOLVED'
             ORDER BY CASE severity WHEN 'CRITICAL' THEN 0 WHEN 'WARNING' THEN 1 ELSE 2 END, detected_at DESC",
        )?;
        let out = stmt
            .query_map([], map_issue)?
            .collect::<Result<Vec<_>, _>>()?;
        out
    };
    Ok(rows)
}

pub fn update_health_issue_status(
    conn: &Connection,
    issue_id: &str,
    status: &str,
) -> AppResult<BusinessHealthIssue> {
    let norm = status.trim().to_uppercase();
    if !matches!(norm.as_str(), "OPEN" | "ACKNOWLEDGED" | "RESOLVED") {
        return Err(AppError::Validation(
            "Status must be OPEN, ACKNOWLEDGED, or RESOLVED.".into(),
        ));
    }
    let resolved_at = if norm == "RESOLVED" {
        Some(Utc::now().to_rfc3339())
    } else {
        None
    };
    let changed = conn.execute(
        "UPDATE business_health_issues SET status = ?1, resolved_at = ?2 WHERE id = ?3",
        params![norm, resolved_at, issue_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("Health issue not found.".into()));
    }
    conn.query_row(
        "SELECT id, scan_id, rule_code, severity, title, what_happened, why_it_matters,
                how_to_resolve, entity_type, entity_id, nav_route, status, detected_at, resolved_at
         FROM business_health_issues WHERE id = ?1",
        params![issue_id],
        |r| {
            Ok(BusinessHealthIssue {
                id: r.get(0)?,
                scan_id: r.get(1)?,
                rule_code: r.get(2)?,
                severity: r.get(3)?,
                title: r.get(4)?,
                what_happened: r.get(5)?,
                why_it_matters: r.get(6)?,
                how_to_resolve: r.get(7)?,
                entity_type: r.get(8)?,
                entity_id: r.get(9)?,
                nav_route: r.get(10)?,
                status: r.get(11)?,
                detected_at: r.get(12)?,
                resolved_at: r.get(13)?,
            })
        },
    )
    .map_err(|e| AppError::Database(format!("Failed to reload health issue: {e}")))
}
