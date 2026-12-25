//! Hisab Dashboard & Unified Analysis service.

use crate::error::{AppError, AppResult};
use crate::models::{
    AnalysisOverviewResponse, AnalysisResponse, CustomerBalancePoint, DashboardStatsResponse, DateRangeFilter,
    ExpenseFilter, ProductStatPoint, SalesTrendBucket, SalesTrendsResponse, TransactionFilter,
    TrendPoint,
};
use crate::services::accounting::{
    get_cash_disbursements, get_cash_flow, get_expense_accrual, get_profit_and_loss,
};
use crate::services::expenses::list_expenses;
use crate::services::labour::get_labour_list;
use crate::services::{ist_end_exclusive_epoch_ms, ist_start_of_day_epoch_ms};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::time::Instant;

fn date_bounds(filter: &DateRangeFilter) -> AppResult<(Option<i64>, Option<i64>)> {
    let s = filter.start_date.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let e = filter.end_date.as_deref().map(str::trim).filter(|v| !v.is_empty());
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

fn dashboard_daily_posting_totals(
    conn: &Connection,
    sms: Option<i64>,
    ems: Option<i64>,
) -> AppResult<(i64, i64, i64, i64)> {
    let mut bounds = Vec::new();
    let mut binds = Vec::new();
    if let Some(s) = sms {
        bounds.push(">=");
        binds.push(s);
    }
    if let Some(e) = ems {
        bounds.push("<");
        binds.push(e);
    }
    let where_for = |column: &str| {
        if bounds.is_empty() {
            String::new()
        } else {
            let clauses = bounds.iter().enumerate()
                .map(|(index, op)| format!("{column} {op} ?{}", index + 1))
                .collect::<Vec<_>>();
            format!("WHERE {}", clauses.join(" AND "))
        }
    };
    let active_where = where_for("bucket_epoch_ms");
    let historical_where = where_for("summary_date_epoch_ms");
    conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(sent), 0), COALESCE(SUM(received), 0),
                    COALESCE(SUM(paid_in), 0), COALESCE(SUM(paid_out), 0)
             FROM (
                 SELECT SUM(sales_sent_paise) AS sent, SUM(products_received_paise) AS received,
                        SUM(payments_received_paise) AS paid_in, SUM(payments_given_paise) AS paid_out
                 FROM dashboard_daily_totals {active_where}
                 UNION ALL
                 SELECT SUM(sales_sent_subtotal_paise - sales_returns_subtotal_paise),
                        SUM(products_received_amount_paise),
                        SUM(payments_received_paise + sales_sent_paid_paise),
                        SUM(payments_given_paise + products_received_paid_paise)
                 FROM historical_tx_daily_summaries {historical_where}
             )"
        ),
        rusqlite::params_from_iter(binds.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).map_err(Into::into)

}

pub fn get_dashboard_stats(
    conn: &Connection,
    filter: &DateRangeFilter,
) -> AppResult<DashboardStatsResponse> {
    let (sms, ems) = date_bounds(filter)?;
    let (total_sales_sent_paise, total_products_received_paise, payments_received_paise, payments_given_paise) =
        dashboard_daily_posting_totals(conn, sms, ems)?;

    let (total_receivables_paise, total_payables_paise) = get_live_party_balances(conn)?;

    let expenses = get_expense_accrual(conn, filter.start_date.as_deref(), filter.end_date.as_deref())?;
    let other_cash_disbursements = get_cash_disbursements(conn, sms, ems)?.total();
    let net_cash_movement_paise =
        payments_received_paise - (payments_given_paise + other_cash_disbursements);

    let recent_transactions = super::ledger::recent_transactions(
        conn,
        &TransactionFilter {
            start_date: filter.start_date.clone(),
            end_date: filter.end_date.clone(),
            include_reversed: Some(false),
            page: Some(1),
            limit: Some(10),
            ..Default::default()
        },
    )?;

    Ok(DashboardStatsResponse {
        total_sales_sent_paise,
        total_products_received_paise,
        payments_received_paise,
        payments_given_paise,
        total_receivables_paise,
        total_payables_paise,
        business_expenses_paise: expenses.operating_expenses_paise,
        payroll_expenses_paise: expenses.payroll_expenses_paise,
        net_cash_movement_paise,
        recent_transactions,
    })
}

pub fn get_analysis_overview(
    conn: &Connection,
    filter: &DateRangeFilter,
) -> AppResult<AnalysisOverviewResponse> {
    let (sms, ems) = date_bounds(filter)?;
    let start = filter.start_date.as_deref();
    let end = filter.end_date.as_deref();
    let profit_and_loss = get_profit_and_loss(conn, start, end)?;
    let (_, _, payments_received, payments_given) = dashboard_daily_posting_totals(conn, sms, ems)?;
    let disbursements = get_cash_disbursements(conn, sms, ems)?;
    let (total_receivables_paise, total_payables_paise) = get_live_party_balances(conn)?;
    Ok(AnalysisOverviewResponse {
        profit_and_loss,
        net_cash_flow_paise: payments_received - payments_given - disbursements.total(),
        total_receivables_paise,
        total_payables_paise,
    })
}

fn get_live_party_balances(conn: &Connection) -> AppResult<(i64, i64)> {
    conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN current_due_paise > 0 THEN current_due_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN current_due_paise < 0 THEN -current_due_paise ELSE 0 END), 0)
         FROM customers",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).map_err(Into::into)
}


fn balance_rows(conn: &Connection, sms: Option<i64>, ems: Option<i64>) -> AppResult<Vec<CustomerBalancePoint>> {
    // Stream transaction rows once to avoid random table reads for each customer's index range.
    // Combines active transactions with permanent party-wise historical summaries scoped to
    // the requested analysis period so FY / Calendar Year / custom customer & supplier totals remain exact.
    let mut cb_binds: Vec<i64> = Vec::new();
    let mut cb_tx_clauses = vec![
        "is_reversed = 0".to_string(),
        "doc_kind != 'REVERSAL'".to_string(),
        "category IN ('SALE', 'PAYMENT')".to_string(),
    ];
    let mut cb_hist_clauses = vec!["1=1".to_string()];
    if let Some(s) = sms {
        cb_binds.push(s);
        let idx = cb_binds.len();
        cb_tx_clauses.push(format!("tx_date_epoch_ms >= ?{idx}"));
        cb_hist_clauses.push(format!("summary_date_epoch_ms >= ?{idx}"));
    }
    if let Some(e) = ems {
        cb_binds.push(e);
        let idx = cb_binds.len();
        cb_tx_clauses.push(format!("tx_date_epoch_ms < ?{idx}"));
        cb_hist_clauses.push(format!("summary_date_epoch_ms < ?{idx}"));
    }
    let cb_tx_access = if cb_binds.is_empty() { "NOT INDEXED" } else { "INDEXED BY idx_tx_date" };
    let cb_tx_where = cb_tx_clauses.join(" AND ");
    let cb_hist_where = cb_hist_clauses.join(" AND ");

    let active = if cb_binds.is_empty() {
        "SELECT customer_id, sent_paise AS sent, received_paise AS received,
                payment_in_paise AS paid_in, payment_out_paise AS paid_out
         FROM customer_active_postings".to_owned()
    } else {
        format!("SELECT customer_id,
                SUM(CASE WHEN category = 'SALE' AND transaction_type = 'sent' THEN amount_paise ELSE 0 END) AS sent,
                SUM(CASE WHEN category = 'SALE' AND transaction_type = 'received' THEN amount_paise ELSE 0 END) AS received,
                SUM(CASE WHEN category = 'PAYMENT' AND transaction_type = 'received' THEN amount_paise
                         WHEN category = 'SALE' AND transaction_type = 'sent' THEN paid_amount_paise ELSE 0 END) AS paid_in,
                SUM(CASE WHEN category = 'PAYMENT' AND transaction_type IN ('paid', 'sent') THEN amount_paise
                         WHEN category = 'SALE' AND transaction_type = 'received' THEN paid_amount_paise ELSE 0 END) AS paid_out
            FROM transactions {cb_tx_access}
            WHERE {cb_tx_where}
            GROUP BY customer_id")
    };
    let mut cust_stmt = conn.prepare(&format!(
        "WITH totals AS ({active}
         ),
         hist_totals AS (
            SELECT customer_id,
                SUM(sales_sent_amount_paise) AS sent,
                SUM(products_received_amount_paise) AS received,
                SUM(payments_received_paise) AS paid_in,
                SUM(payments_given_paise) AS paid_out
            FROM historical_party_daily_summaries
            WHERE {cb_hist_where}
            GROUP BY customer_id
         )
         SELECT c.id, c.name, c.business_name, c.phone, c.current_due_paise,
                COALESCE(t.sent, 0) + COALESCE(h.sent, 0),
                COALESCE(t.received, 0) + COALESCE(h.received, 0),
                COALESCE(t.paid_in, 0) + COALESCE(h.paid_in, 0),
                COALESCE(t.paid_out, 0) + COALESCE(h.paid_out, 0)
         FROM customers c
         LEFT JOIN totals t ON t.customer_id = c.id
         LEFT JOIN hist_totals h ON h.customer_id = c.id
         ORDER BY ABS(c.current_due_paise) DESC, c.name_lower ASC"
    ))?;
    let customer_balances: Vec<CustomerBalancePoint> = cust_stmt
        .query_map(rusqlite::params_from_iter(cb_binds.iter()), |r| {
            Ok(CustomerBalancePoint {
                id: r.get(0)?,
                name: r.get(1)?,
                business_name: r.get(2)?,
                phone: r.get(3)?,
                current_balance_paise: r.get(4)?,
                product_sent_paise: r.get(5)?,
                product_received_paise: r.get(6)?,
                payment_received_paise: r.get(7)?,
                payment_given_paise: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(customer_balances)
}

fn product_rows(conn: &Connection, sms: Option<i64>, ems: Option<i64>) -> AppResult<Vec<ProductStatPoint>> {
    if conn.is_autocommit() {
        let snapshot = conn.unchecked_transaction()?;
        let result = product_rows_inner(&snapshot, sms, ems, sms.is_none() && ems.is_none())?;
        snapshot.commit()?;
        return Ok(result);
    }
    product_rows_inner(conn, sms, ems, sms.is_none() && ems.is_none())
}

fn product_rows_inner(conn: &Connection, sms: Option<i64>, ems: Option<i64>, summarized: bool) -> AppResult<Vec<ProductStatPoint>> {
    let mut prod_agg = std::collections::BTreeMap::<String, (String, i64, i64)>::new();
    if summarized {
        let mut simple = conn.prepare("SELECT product,rev_hi,rev_lo,qty_hi,qty_lo FROM product_analysis_single")?;
        let mut rows = simple.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let revenue = crate::financial_projection::read_amount(row,1)?;
            let qty = crate::financial_projection::read_amount(row,3)?;
            if prod_agg.insert(name.to_lowercase(),(name,revenue,qty)).is_some() {
                // Preserve the spelling from the earliest transaction ID.
                return product_rows_inner(conn, sms, ems, false);
            }
        }
    }
    let mut spelling_conflict = false;
    let mut tx_clauses = vec![
        "t.is_reversed = 0".to_string(),
        "t.doc_kind != 'REVERSAL'".to_string(),
    ];
    let mut binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        binds.push(s);
        tx_clauses.push(format!("t.tx_date_epoch_ms >= ?{}", binds.len()));
    }
    if let Some(e) = ems {
        binds.push(e);
        tx_clauses.push(format!("t.tx_date_epoch_ms < ?{}", binds.len()));
    }
    let source = if summarized {
        "product_analysis_multi m CROSS JOIN transactions t INDEXED BY sqlite_autoindex_transactions_1 ON t.id=m.tx"
    } else if binds.is_empty() {
        "transactions t NOT INDEXED"
    } else {
        "transactions t INDEXED BY idx_tx_date"
    };
    let tx_where = tx_clauses.join(" AND ");

    // Net product sales breakdown: active sent minus sales returns, with bill-level discounts
    // distributed cleanly across each transaction's items so totals reconcile with Net Sales (ex-GST).
    let mut prod_stmt = conn.prepare(&format!(
        "SELECT t.id, t.transaction_type, t.subtotal_paise, ti.name,
                MAX((((ti.qty_milli * ti.price_paise) + 500) / 1000) - ti.discount_paise, 0) AS line_net,
                ti.qty_milli
         FROM {source}
         CROSS JOIN transaction_items ti INDEXED BY idx_tx_items_tx ON ti.transaction_id = t.id
         WHERE {tx_where}
           AND t.category = 'SALE'
           AND (t.transaction_type = 'sent' OR (t.transaction_type = 'received' AND t.received_kind = 'SALES_RETURN'))
         ORDER BY t.id ASC, ti.line_order ASC, ti.id ASC"
    ))?;
    struct TxItemRow {
        name: String,
        line_net: i64,
        qty_milli: i64,
    }
    let mut accumulate = |sign: i64, tx_subtotal: i64, items: Vec<TxItemRow>| {
        let lines_sum: i64 = items.iter().map(|i| i.line_net).sum();
        let mut allocated = 0i64;
        let len = items.len();
        for (idx, it) in items.into_iter().enumerate() {
            let net_rev = if lines_sum <= 0 || tx_subtotal == lines_sum {
                it.line_net
            } else if idx + 1 == len {
                tx_subtotal - allocated
            } else {
                let share = ((it.line_net as i128 * tx_subtotal as i128) + (lines_sum as i128 / 2))
                    / (lines_sum as i128);
                let share_i64 = share as i64;
                allocated += share_i64;
                share_i64
            };
            let key = it.name.to_lowercase();
            let entry = prod_agg
                .entry(key)
                .or_insert_with(|| (it.name.clone(), 0, 0));
            if summarized && entry.0 != it.name { spelling_conflict = true; }
            entry.1 += sign * net_rev;
            entry.2 += sign * it.qty_milli;
        }
    };
    // The SQL order groups all lines of one transaction. Round only within that group.
    let mut current: Option<(String, i64, i64, Vec<TxItemRow>)> = None;
    for r in prod_stmt.query_map(rusqlite::params_from_iter(binds.iter()), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })? {
        let (tx_id, ttype, subtotal_paise, name, line_net, qty_milli) = r?;
        let sign = if ttype == "received" { -1 } else { 1 };
        if current.as_ref().is_some_and(|group| group.0 != tx_id) {
            if let Some((_, direction, subtotal, items)) = current.take() {
                accumulate(direction, subtotal, items);
            }
        }
        current.get_or_insert_with(|| (tx_id, sign, subtotal_paise, Vec::new())).3.push(
            TxItemRow { name, line_net, qty_milli }
        );
    }
    if let Some((_, direction, subtotal, items)) = current {
        accumulate(direction, subtotal, items);
    }
    if spelling_conflict { return product_rows_inner(conn, sms, ems, false); }
    let mut top_products: Vec<ProductStatPoint> = prod_agg
        .into_values()
        .filter(|(_, rev, qty)| *rev != 0 || *qty != 0)
        .map(|(name, total_revenue_paise, total_sold_milli)| ProductStatPoint {
            name,
            total_revenue_paise,
            total_sold_milli,
        })
        .collect();
    top_products.sort_by(|a, b| {
        b.total_revenue_paise
            .cmp(&a.total_revenue_paise)
            .then_with(|| a.name.cmp(&b.name))
    });
    top_products.truncate(12);

    Ok(top_products)
}

pub fn analysis_section(conn: &Connection, filter: &DateRangeFilter, section: &str) -> AppResult<serde_json::Value> {
    let (sms, ems) = date_bounds(filter)?;
    let start = filter.start_date.as_deref();
    let end = filter.end_date.as_deref();
    // All sections display the cost completeness warning.
    let mut data = serde_json::json!({"profitAndLoss": get_profit_and_loss(conn, start, end)?});
    if matches!(section, "cashflow" | "payroll") {
        data["cashFlow"] = serde_json::json!(get_cash_flow(conn, start, end)?);
    }
    match section {
        "pnl" | "cashflow" => (),
        "balances" => data["customerBalances"] = serde_json::json!(balance_rows(conn, sms, ems)?),
        "sales" => data["topProducts"] = serde_json::json!(product_rows(conn, sms, ems)?),
        "expenses" => data["expenseSummary"] = serde_json::json!(list_expenses(conn, &ExpenseFilter {
            start_date: filter.start_date.clone(), end_date: filter.end_date.clone(),
            page: Some(1), limit: Some(1), ..Default::default()
        })?),
        "payroll" => data["payrollSummary"] = serde_json::json!(get_labour_list(conn, None, None, None, Some(1), Some(200))?.summary),
        _ => return Err(AppError::Validation("Unknown analysis section".into())),
    }
    Ok(data)
}

pub fn get_analysis(conn: &Connection, filter: &DateRangeFilter) -> AppResult<AnalysisResponse> {
    let (sms, ems) = date_bounds(filter)?;
    let start = filter.start_date.as_deref();
    let end = filter.end_date.as_deref();
    let profit_and_loss = get_profit_and_loss(conn, start, end)?;
    let cash_flow = get_cash_flow(conn, start, end)?;
    let (total_receivables_paise, total_payables_paise) = get_live_party_balances(conn)?;

    let customer_balances = balance_rows(conn, sms, ems)?;
    let mut tx_clauses = vec![
        "t.is_reversed = 0".to_string(),
        "t.doc_kind != 'REVERSAL'".to_string(),
    ];
    let mut binds: Vec<i64> = Vec::new();
    if let Some(s) = sms {
        binds.push(s);
        tx_clauses.push(format!("t.tx_date_epoch_ms >= ?{}", binds.len()));
    }
    if let Some(e) = ems {
        binds.push(e);
        tx_clauses.push(format!("t.tx_date_epoch_ms < ?{}", binds.len()));
    }
    let tx_access = if binds.is_empty() { "NOT INDEXED" } else { "INDEXED BY idx_tx_date" };
    let tx_where = tx_clauses.join(" AND ");

    let active_products_received_total_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(t.amount_paise), 0)
             FROM transactions t {tx_access}
             WHERE {tx_where} AND t.category = 'SALE' AND t.transaction_type = 'received'"
        ),
        rusqlite::params_from_iter(binds.iter()),
        |r| r.get(0),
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
    let hist_products_received_total_paise: i64 = conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(products_received_amount_paise), 0)
             FROM historical_tx_daily_summaries WHERE {hist_where}"
        ),
        rusqlite::params_from_iter(hist_binds.iter()),
        |r| r.get(0),
    )?;
    let products_received_total_paise = active_products_received_total_paise + hist_products_received_total_paise;

    let top_products = product_rows(conn, sms, ems)?;
    // Daily trend data (net sales excl. GST & returns, minus recorded COGS and operating expenses)
    let mut trend_stmt = conn.prepare(&format!(
        "SELECT t.tx_date,
                COALESCE(SUM(CASE
                    WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.subtotal_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'received' AND t.received_kind = 'SALES_RETURN' THEN -t.subtotal_paise
                    ELSE 0 END), 0) AS sales,
                COALESCE(SUM(CASE
                    WHEN t.category = 'SALE' AND t.transaction_type = 'sent' THEN t.total_direct_cost_paise
                    WHEN t.category = 'SALE' AND t.transaction_type = 'received' AND t.received_kind = 'SALES_RETURN' THEN -t.total_direct_cost_paise
                    ELSE 0 END), 0) AS cogs
         FROM transactions t {tx_access}
         WHERE {tx_where}
         GROUP BY t.tx_date
         ORDER BY t.tx_date ASC"
    ))?;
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
    let mut exp_day_stmt = conn.prepare(&format!(
        "SELECT expense_date, COALESCE(SUM(amount_paise), 0) FROM expenses WHERE {} GROUP BY expense_date",
        exp_clauses.join(" AND ")
    ))?;
    let mut exp_by_day = std::collections::HashMap::<String, i64>::new();
    for r in exp_day_stmt.query_map(rusqlite::params_from_iter(exp_binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (d, a) = r?;
        *exp_by_day.entry(d).or_insert(0) += a;
    }
    let mut hist_exp_day_stmt = conn.prepare(&format!(
        "SELECT summary_date, COALESCE(SUM(total_amount_paise), 0)
         FROM historical_expense_daily_summaries WHERE {hist_where} AND total_amount_paise <> 0 GROUP BY summary_date"
    ))?;
    for r in hist_exp_day_stmt.query_map(rusqlite::params_from_iter(hist_binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (d, a) = r?;
        *exp_by_day.entry(d).or_insert(0) += a;
    }

    let mut sales_by_day = std::collections::BTreeMap::<String, (i64, i64)>::new();
    for r in trend_stmt.query_map(rusqlite::params_from_iter(binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })? {
        let (d, s, c) = r?;
        let e = sales_by_day.entry(d).or_insert((0, 0));
        e.0 += s;
        e.1 += c;
    }
    let mut hist_sales_day_stmt = conn.prepare(&format!(
        "SELECT summary_date,
                COALESCE(SUM(sales_sent_subtotal_paise - sales_returns_subtotal_paise), 0),
                COALESCE(SUM(sales_sent_direct_cost_paise - sales_returns_direct_cost_paise), 0)
         FROM historical_tx_daily_summaries WHERE {hist_where} GROUP BY summary_date"
    ))?;
    for r in hist_sales_day_stmt.query_map(rusqlite::params_from_iter(hist_binds.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })? {
        let (d, s, c) = r?;
        let e = sales_by_day.entry(d).or_insert((0, 0));
        e.0 += s;
        e.1 += c;
    }

    let mut all_days: std::collections::BTreeSet<String> = sales_by_day.keys().cloned().collect();
    all_days.extend(exp_by_day.keys().cloned());
    let skip_n = all_days.len().saturating_sub(60);
    let trend_data: Vec<TrendPoint> = all_days
        .into_iter()
        .skip(skip_n)
        .map(|date| {
            let (sales_paise, cogs_paise) = sales_by_day.get(&date).copied().unwrap_or((0, 0));
            let expenses_paise = exp_by_day.get(&date).copied().unwrap_or(0);
            TrendPoint {
                date,
                sales_paise,
                expenses_paise,
                net_profit_paise: sales_paise - cogs_paise - expenses_paise,
            }
        })
        .collect();

    let expense_summary = list_expenses(
        conn,
        &ExpenseFilter {
            start_date: filter.start_date.clone(),
            end_date: filter.end_date.clone(),
            page: Some(1),
            limit: Some(500),
            ..Default::default()
        },
    )?;

    let payroll_summary = get_labour_list(conn, None, None, None, Some(1), Some(200))?.summary;

    Ok(AnalysisResponse {
        start_date: filter.start_date.clone(),
        end_date: filter.end_date.clone(),
        profit_and_loss,
        cash_flow,
        total_receivables_paise,
        total_payables_paise,
        net_outstanding_paise: total_receivables_paise - total_payables_paise,
        customer_balances,
        products_received_total_paise,
        trend_data,
        top_products,
        expense_summary,
        payroll_summary,
    })
}

fn shift_year_month(year: i32, month: i32, delta_months: i32) -> (i32, u32) {
    let total = year * 12 + (month - 1) + delta_months;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) + 1;
    (ny, nm as u32)
}

fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

fn month_full(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

fn last_day_of_month(year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = shift_year_month(year, month as i32, 1);
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .expect("valid next month")
        - Duration::days(1)
}

pub fn get_sales_trends(conn: &Connection, granularity: &str) -> AppResult<SalesTrendsResponse> {
    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();
    get_sales_trends_as_of(conn, granularity, today_ist)
}

pub fn get_sales_trends_as_of(
    conn: &Connection,
    granularity: &str,
    today: NaiveDate,
) -> AppResult<SalesTrendsResponse> {
    let t0 = Instant::now();
    let mode = granularity.trim().to_ascii_lowercase();
    let fy_start: i64 = conn
        .query_row(
            "SELECT financial_year_start_month FROM business_profile WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(4)
        .clamp(1, 12);

    let (period_label, start_date, end_date, buckets) = match mode.as_str() {
        "daily" => {
            let start = today - Duration::days(6);
            let end = today;
            let s_str = start.format("%Y-%m-%d").to_string();
            let e_str = end.format("%Y-%m-%d").to_string();
            let mut by_day: HashMap<String, (i64, i64, i64, i64, i64)> = HashMap::with_capacity(7);
            let mut stmt = conn.prepare(
                "SELECT summary_date, gross_sales_paise, sales_returns_paise, net_sales_paise, sales_count, returns_count
                 FROM sales_daily_summaries
                 WHERE summary_date >= ?1 AND summary_date <= ?2",
            )?;
            for r in stmt.query_map(params![&s_str, &e_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })? {
                let (d, g, sr, ns, sc, rc) = r?;
                by_day.insert(d, (g, sr, ns, sc, rc));
            }

            let mut out = Vec::with_capacity(7);
            for offset in 0..7 {
                let d = start + Duration::days(offset);
                let key = d.format("%Y-%m-%d").to_string();
                let (g, sr, ns, sc, rc) = by_day.get(&key).copied().unwrap_or((0, 0, 0, 0, 0));
                out.push(SalesTrendBucket {
                    key,
                    label: format!("{:02} {}", d.day(), month_short(d.month())),
                    range_label: d.format("%d-%m-%Y").to_string(),
                    gross_sales_paise: g,
                    sales_returns_paise: sr,
                    net_sales_paise: ns,
                    sales_count: sc,
                    returns_count: rc,
                });
            }
            ("Last 7 days".to_string(), s_str, e_str, out)
        }
        "weekly" => {
            let start = today - Duration::days(27);
            let end = today;
            let s_str = start.format("%Y-%m-%d").to_string();
            let e_str = end.format("%Y-%m-%d").to_string();
            let mut rows: Vec<(NaiveDate, i64, i64, i64, i64, i64)> = Vec::with_capacity(28);
            let mut stmt = conn.prepare(
                "SELECT summary_date, gross_sales_paise, sales_returns_paise, net_sales_paise, sales_count, returns_count
                 FROM sales_daily_summaries
                 WHERE summary_date >= ?1 AND summary_date <= ?2",
            )?;
            for r in stmt.query_map(params![&s_str, &e_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })? {
                let (d_str, g, sr, ns, sc, rc) = r?;
                if let Ok(d) = NaiveDate::parse_from_str(&d_str, "%Y-%m-%d") {
                    rows.push((d, g, sr, ns, sc, rc));
                }
            }

            let mut out = Vec::with_capacity(4);
            for w in 0..4 {
                let ws = start + Duration::days(w * 7);
                let we = ws + Duration::days(6);
                let (mut g, mut sr, mut ns, mut sc, mut rc) = (0i64, 0i64, 0i64, 0i64, 0i64);
                for (d, dg, dsr, dns, dsc, drc) in &rows {
                    if *d >= ws && *d <= we {
                        g += *dg;
                        sr += *dsr;
                        ns += *dns;
                        sc += *dsc;
                        rc += *drc;
                    }
                }
                let label = if ws.month() == we.month() {
                    format!("{:02}–{:02} {}", ws.day(), we.day(), month_short(we.month()))
                } else {
                    format!(
                        "{:02} {}–{:02} {}",
                        ws.day(),
                        month_short(ws.month()),
                        we.day(),
                        month_short(we.month())
                    )
                };
                out.push(SalesTrendBucket {
                    key: ws.format("%Y-%m-%d").to_string(),
                    label,
                    range_label: format!("{} to {}", ws.format("%d-%m-%Y"), we.format("%d-%m-%Y")),
                    gross_sales_paise: g,
                    sales_returns_paise: sr,
                    net_sales_paise: ns,
                    sales_count: sc,
                    returns_count: rc,
                });
            }
            ("Last 4 weeks".to_string(), s_str, e_str, out)
        }
        "monthly" => {
            let (sy, sm) = shift_year_month(today.year(), today.month() as i32, -11);
            let start = NaiveDate::from_ymd_opt(sy, sm, 1).expect("valid start month");
            let end = last_day_of_month(today.year(), today.month());
            let s_str = start.format("%Y-%m-%d").to_string();
            let e_str = end.format("%Y-%m-%d").to_string();
            let mut by_ym: HashMap<String, (i64, i64, i64, i64, i64)> = HashMap::with_capacity(12);
            let mut stmt = conn.prepare(
                "SELECT substr(summary_date, 1, 7) AS ym,
                        COALESCE(SUM(gross_sales_paise), 0),
                        COALESCE(SUM(sales_returns_paise), 0),
                        COALESCE(SUM(net_sales_paise), 0),
                        COALESCE(SUM(sales_count), 0),
                        COALESCE(SUM(returns_count), 0)
                 FROM sales_daily_summaries
                 WHERE summary_date >= ?1 AND summary_date <= ?2
                 GROUP BY ym",
            )?;
            for r in stmt.query_map(params![&s_str, &e_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })? {
                let (ym, g, sr, ns, sc, rc) = r?;
                by_ym.insert(ym, (g, sr, ns, sc, rc));
            }

            let mut out = Vec::with_capacity(12);
            for offset in 0..12 {
                let (my, mm) = shift_year_month(sy, sm as i32, offset);
                let key = format!("{my:04}-{mm:02}");
                let (g, sr, ns, sc, rc) = by_ym.get(&key).copied().unwrap_or((0, 0, 0, 0, 0));
                out.push(SalesTrendBucket {
                    key,
                    label: format!("{} '{:02}", month_short(mm), my.rem_euclid(100)),
                    range_label: format!("{} {:04}", month_full(mm), my),
                    gross_sales_paise: g,
                    sales_returns_paise: sr,
                    net_sales_paise: ns,
                    sales_count: sc,
                    returns_count: rc,
                });
            }
            ("Last 12 months".to_string(), s_str, e_str, out)
        }
        "yearly" => {
            let curr_fy = if i64::from(today.month()) >= fy_start {
                today.year()
            } else {
                today.year() - 1
            };
            let first_fy = curr_fy - 9;
            let start = NaiveDate::from_ymd_opt(first_fy, fy_start as u32, 1).expect("valid fy start");
            let end = NaiveDate::from_ymd_opt(curr_fy + 1, fy_start as u32, 1)
                .expect("valid fy end")
                - Duration::days(1);
            let s_str = start.format("%Y-%m-%d").to_string();
            let e_str = end.format("%Y-%m-%d").to_string();

            let mut by_fy: HashMap<i32, (i64, i64, i64, i64, i64)> = HashMap::with_capacity(10);
            let mut stmt = conn.prepare(
                "SELECT substr(summary_date, 1, 7) AS ym,
                        COALESCE(SUM(gross_sales_paise), 0),
                        COALESCE(SUM(sales_returns_paise), 0),
                        COALESCE(SUM(net_sales_paise), 0),
                        COALESCE(SUM(sales_count), 0),
                        COALESCE(SUM(returns_count), 0)
                 FROM sales_daily_summaries
                 WHERE summary_date >= ?1 AND summary_date <= ?2
                 GROUP BY ym",
            )?;
            for r in stmt.query_map(params![&s_str, &e_str], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })? {
                let (ym, g, sr, ns, sc, rc) = r?;
                if ym.len() == 7 {
                    if let (Ok(y), Ok(m)) = (ym[0..4].parse::<i32>(), ym[5..7].parse::<i64>()) {
                        let fy = if m >= fy_start { y } else { y - 1 };
                        let acc = by_fy.entry(fy).or_insert((0, 0, 0, 0, 0));
                        acc.0 += g;
                        acc.1 += sr;
                        acc.2 += ns;
                        acc.3 += sc;
                        acc.4 += rc;
                    }
                }
            }

            let mut out = Vec::with_capacity(10);
            for fy in first_fy..=curr_fy {
                let fs = NaiveDate::from_ymd_opt(fy, fy_start as u32, 1).expect("valid fy fs");
                let fe = NaiveDate::from_ymd_opt(fy + 1, fy_start as u32, 1)
                    .expect("valid fy fe")
                    - Duration::days(1);
                let (g, sr, ns, sc, rc) = by_fy.get(&fy).copied().unwrap_or((0, 0, 0, 0, 0));
                let (key, label) = if fy_start == 1 {
                    (format!("{fy:04}"), format!("{fy:04}"))
                } else {
                    (
                        format!("FY {fy:04}-{:02}", (fy + 1).rem_euclid(100)),
                        format!("FY '{:02}–{:02}", fy.rem_euclid(100), (fy + 1).rem_euclid(100)),
                    )
                };
                out.push(SalesTrendBucket {
                    key,
                    label,
                    range_label: format!("{} to {}", fs.format("%d-%m-%Y"), fe.format("%d-%m-%Y")),
                    gross_sales_paise: g,
                    sales_returns_paise: sr,
                    net_sales_paise: ns,
                    sales_count: sc,
                    returns_count: rc,
                });
            }
            ("Last 10 years".to_string(), s_str, e_str, out)
        }
        other => {
            return Err(AppError::Validation(format!(
                "Invalid sales trends granularity '{other}'. Expected daily, weekly, monthly, or yearly."
            )));
        }
    };

    let total_gross_sales_paise = buckets.iter().map(|b| b.gross_sales_paise).sum();
    let total_returns_paise = buckets.iter().map(|b| b.sales_returns_paise).sum();
    let total_net_sales_paise = buckets.iter().map(|b| b.net_sales_paise).sum();
    let total_sales_count = buckets.iter().map(|b| b.sales_count).sum();
    let total_returns_count = buckets.iter().map(|b| b.returns_count).sum();

    Ok(SalesTrendsResponse {
        granularity: mode,
        period_label,
        start_date,
        end_date,
        financial_year_start_month: fy_start,
        total_net_sales_paise,
        total_gross_sales_paise,
        total_returns_paise,
        total_sales_count,
        total_returns_count,
        query_duration_us: t0.elapsed().as_micros() as u64,
        buckets,
    })
}
