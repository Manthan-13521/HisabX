//! Analytics service — Dashboard KPIs and Advanced Business Intelligence (V1.2).
//!
//! All currency values are integer `i64` paise; all IST boundaries use `chrono_tz::Asia::Kolkata`.
//! Uses single-pass covering-index queries and partial indexes so 3.325M+ rows stay fast.
//! Excludes reversed rows (`is_reversed = 1 OR doc_kind = 'REVERSAL'`) from revenue/COGS/top-N.

use crate::error::{AppError, AppResult};
use crate::models::{
    AdvancedAnalyticsResponse, CustomerInsightPoint, DashboardStatsResponse, MethodBreakdownPoint,
    ProductStatPoint, TransactionItemDto, TransactionRecord, TrendPoint, YearlyMonthPoint,
};
use crate::services::{ist_month_range_ms, ist_today_range_ms, ist_year_range_ms};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{params, Connection};
use std::collections::HashMap;

fn fetch_recent_limit(conn: &Connection, sql: &str, load_items: bool) -> AppResult<Vec<TransactionRecord>> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt
        .query_map([], |r| {
            Ok(TransactionRecord {
                id: r.get(0)?,
                customer_id: r.get(1)?,
                customer_name: r.get(2)?,
                tx_date: r.get(3)?,
                category: r.get(4)?,
                transaction_type: r.get(5)?,
                amount_paise: r.get(6)?,
                paid_amount_paise: r.get(7)?,
                transportation_cost_paise: r.get(8)?,
                payment_method: r.get(9)?,
                notes: r.get(10)?,
                receipt_attachment_id: r.get(11)?,
                items: Vec::new(),
                created_at: r.get(12)?,
                doc_kind: r.get(13)?,
                is_reversed: r.get::<_, i64>(14)? != 0,
                reversal_of_tx_id: r.get(15)?,
                linked_sale_tx_id: r.get(16)?,
                subtotal_paise: r.get(17)?,
                discount_paise: r.get(18)?,
                outward_freight_paise: r.get(19)?,
                inward_freight_paise: r.get(20)?,
                total_cogs_paise: r.get(21)?,
                gross_profit_paise: r.get(22)?,
                cost_status: r.get(23)?,
                item_links: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if load_items {
        let mut item_stmt = conn.prepare(
            "SELECT name, qty_milli, price_paise FROM transaction_items WHERE transaction_id = ?1 ORDER BY line_order ASC",
        )?;
        for rec in &mut rows {
            if rec.category != "PAYMENT" {
                rec.items = item_stmt
                    .query_map([&rec.id], |ir| {
                        Ok(TransactionItemDto {
                            name: ir.get(0)?,
                            qty_milli: ir.get(1)?,
                            price_paise: ir.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
            }
        }
    }
    Ok(rows)
}

pub fn get_dashboard_stats(conn: &Connection) -> AppResult<DashboardStatsResponse> {
    let now = Utc::now();
    let (day_start, now_ms) = ist_today_range_ms(now);
    let (month_start, _) = ist_month_range_ms(now);
    let (year_start, _) = ist_year_range_ms(now);

    let (daily_sales_paise, monthly_sales_paise, yearly_sales_paise): (i64, i64, i64) =
        conn.query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms >= ?1 THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms >= ?2 THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(amount_paise), 0)
             FROM transactions
             WHERE category = 'SALE' AND transaction_type = 'sent'
               AND is_reversed = 0 AND doc_kind != 'REVERSAL'
               AND tx_date_epoch_ms BETWEEN ?3 AND ?4",
            params![day_start, month_start, year_start, now_ms],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    // Subtract sales returns in current month for net COGS & GP on dashboard
    let (month_cogs_sales, month_gp_sales, uncosted_sales_count): (i64, i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(total_cogs_paise), 0),
            COALESCE(SUM(gross_profit_paise), 0),
            COALESCE(SUM(CASE WHEN cost_status IN ('MISSING_COST','LEGACY_UNTRACKED','PARTIAL_COST') THEN 1 ELSE 0 END), 0)
         FROM transactions
         WHERE category = 'SALE' AND transaction_type = 'sent'
           AND is_reversed = 0 AND doc_kind != 'REVERSAL'
           AND tx_date_epoch_ms BETWEEN ?1 AND ?2",
        params![month_start, now_ms],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;

    let (month_ret_cogs, month_ret_gp): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(total_cogs_paise), 0), COALESCE(SUM(gross_profit_paise), 0)
             FROM transactions
             WHERE category = 'SALES_RETURN' AND is_reversed = 0
               AND tx_date_epoch_ms BETWEEN ?1 AND ?2",
            params![month_start, now_ms],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    let total_cogs_paise = (month_cogs_sales - month_ret_cogs).max(0);
    let gross_profit_paise = month_gp_sales + month_ret_gp;

    let (total_receivables_paise, total_supplier_payables_paise): (i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN current_due_paise > 0 THEN current_due_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN supplier_payable_paise > 0 THEN supplier_payable_paise ELSE 0 END), 0)
         FROM customers",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let (low_stock_alert_count, total_stock_value_paise): (i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN (minimum_stock_milli > 0 AND current_stock_milli <= minimum_stock_milli) OR current_stock_milli <= 0 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(total_stock_value_paise), 0)
         FROM inventory_items
         WHERE is_archived = 0",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    let monthly_expenses_paise: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(amount_paise), 0) FROM expenses WHERE is_reversed = 0 AND expense_date_epoch_ms BETWEEN ?1 AND ?2",
            params![month_start, now_ms],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let recent_sales = fetch_recent_limit(
        conn,
        "SELECT t.id, t.customer_id, c.name, t.tx_date, t.category, t.transaction_type,
                t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                t.payment_method, t.notes, t.receipt_attachment_id, t.created_at,
                t.doc_kind, t.is_reversed, t.reversal_of_tx_id, t.linked_sale_tx_id,
                t.subtotal_paise, t.discount_paise, t.outward_freight_paise,
                t.inward_freight_paise, t.total_cogs_paise, t.gross_profit_paise, t.cost_status
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         WHERE t.category = 'SALE' AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC
         LIMIT 5",
        true,
    )?;

    let recent_payments = fetch_recent_limit(
        conn,
        "SELECT t.id, t.customer_id, c.name, t.tx_date, t.category, t.transaction_type,
                t.amount_paise, t.paid_amount_paise, t.transportation_cost_paise,
                t.payment_method, t.notes, t.receipt_attachment_id, t.created_at,
                t.doc_kind, t.is_reversed, t.reversal_of_tx_id, t.linked_sale_tx_id,
                t.subtotal_paise, t.discount_paise, t.outward_freight_paise,
                t.inward_freight_paise, t.total_cogs_paise, t.gross_profit_paise, t.cost_status
         FROM transactions t
         JOIN customers c ON c.id = t.customer_id
         WHERE (t.category = 'PAYMENT' OR (t.category = 'SALE' AND t.paid_amount_paise > 0))
           AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
         ORDER BY t.tx_date_epoch_ms DESC, t.created_at DESC, t.id DESC
         LIMIT 5",
        false,
    )?;

    Ok(DashboardStatsResponse {
        daily_sales_paise,
        monthly_sales_paise,
        yearly_sales_paise,
        total_receivables_paise,
        low_stock_alert_count,
        recent_sales,
        recent_payments,
        total_cogs_paise,
        gross_profit_paise,
        total_stock_value_paise,
        total_supplier_payables_paise,
        monthly_expenses_paise,
        uncosted_sales_count,
    })
}

fn ist_day_bounds_ms(date: NaiveDate) -> AppResult<(i64, i64)> {
    let start = Kolkata
        .from_local_datetime(&date.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Internal("Invalid IST date".into()))?
        .with_timezone(&Utc)
        .timestamp_millis();
    let end = Kolkata
        .from_local_datetime(&(date + Duration::days(1)).and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Internal("Invalid IST date".into()))?
        .with_timezone(&Utc)
        .timestamp_millis()
        - 1;
    Ok((start, end))
}

fn ist_year_bounds_ms(year: i32) -> AppResult<(i64, i64)> {
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
    let next_jan1 = NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap();
    let start = Kolkata
        .from_local_datetime(&jan1.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Internal("Invalid year start".into()))?
        .with_timezone(&Utc)
        .timestamp_millis();
    let end = Kolkata
        .from_local_datetime(&next_jan1.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Internal("Invalid year end".into()))?
        .with_timezone(&Utc)
        .timestamp_millis()
        - 1;
    Ok((start, end))
}

#[derive(Default)]
struct AnalyticsAggregates {
    total_revenue_paise: i64,
    costed_revenue_paise: i64,
    total_cogs_paise: i64,
    gross_profit_paise: i64,
    purchase_in_paise: i64,
    sale_paid_in_paise: i64,
    sale_paid_out_paise: i64,
    labour_paid_paise: i64,
    labour_advances_paise: i64,
    operating_expenses_paise: i64,
    // bucket tuple: (revenue, expenses, profit_contribution)
    year_buckets: HashMap<String, (i64, i64)>,
    day_buckets: HashMap<String, (i64, i64)>,
}

fn query_analytics_aggregates(
    conn: &Connection,
    range_start_ms: i64,
    range_end_ms: i64,
    yr_start_ms: i64,
    yr_end_ms: i64,
    start_date_str: &str,
    end_date_str: &str,
    yr_start_str: &str,
    yr_end_str: &str,
    max_scan_next_date: &str,
    include_daily: bool,
) -> AppResult<AnalyticsAggregates> {
    let mut agg = AnalyticsAggregates::default();
    let scan_start_ms = range_start_ms.min(yr_start_ms);
    let scan_end_ms = range_end_ms.max(yr_end_ms);

    // 1. Scan transactions (excluding reversed rows & REVERSAL docs)
    let mut stmt = conn.prepare(
        "SELECT tx_date,
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='sent' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='received' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='sent' THEN paid_amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='received' THEN paid_amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='sent' AND cost_status='COSTED' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='sent' THEN total_cogs_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALE' AND transaction_type='sent' THEN gross_profit_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALES_RETURN' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALES_RETURN' THEN total_cogs_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?3 AND ?4 AND category='SALES_RETURN' THEN gross_profit_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?5 AND ?6 AND category='SALE' AND transaction_type='sent' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?5 AND ?6 AND category='SALES_RETURN' THEN amount_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?5 AND ?6 AND category='SALE' AND transaction_type='sent' THEN total_cogs_paise ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN tx_date_epoch_ms BETWEEN ?5 AND ?6 AND category='SALES_RETURN' THEN total_cogs_paise ELSE 0 END), 0)
         FROM transactions
         WHERE category IN ('SALE', 'SALES_RETURN')
           AND is_reversed = 0 AND doc_kind != 'REVERSAL'
           AND tx_date_epoch_ms BETWEEN ?1 AND ?2
         GROUP BY tx_date",
    )?;
    let rows = stmt.query_map(
        params![
            scan_start_ms,
            scan_end_ms,
            range_start_ms,
            range_end_ms,
            yr_start_ms,
            yr_end_ms
        ],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
                r.get::<_, i64>(13)?,
                r.get::<_, i64>(14)?,
            ))
        },
    )?;
    for r in rows {
        let (
            tx_date,
            r_rev,
            r_pur,
            r_pin,
            r_pout,
            r_costed_rev,
            r_cogs,
            r_gp,
            ret_rev,
            ret_cogs,
            ret_gp,
            y_rev,
            y_ret_rev,
            y_cogs,
            y_ret_cogs,
        ) = r?;

        let net_rev = r_rev - ret_rev;
        let net_cogs = r_cogs - ret_cogs;
        agg.total_revenue_paise += net_rev;
        agg.costed_revenue_paise += r_costed_rev;
        agg.total_cogs_paise += net_cogs;
        agg.gross_profit_paise += r_gp + ret_gp;
        agg.purchase_in_paise += r_pur;
        agg.sale_paid_in_paise += r_pin;
        agg.sale_paid_out_paise += r_pout;

        if include_daily && (net_rev != 0 || r_pur != 0 || net_cogs != 0) {
            let de = agg.day_buckets.entry(tx_date.clone()).or_insert((0, 0));
            de.0 += net_rev;
            de.1 += net_cogs + r_pur;
        }
        let y_net_rev = y_rev - y_ret_rev;
        let y_net_cogs = y_cogs - y_ret_cogs;
        if (y_net_rev != 0 || y_net_cogs != 0) && tx_date.len() >= 7 {
            let ye = agg.year_buckets.entry(tx_date[..7].to_string()).or_insert((0, 0));
            ye.0 += y_net_rev;
            ye.1 += y_net_cogs;
        }
    }

    // 2. Scan labour_payments (active non-reversed)
    let min_date_str = if start_date_str < yr_start_str {
        start_date_str
    } else {
        yr_start_str
    };
    let mut lab_stmt = conn.prepare(
        "SELECT substr(paid_at, 1, 10) AS dy, COALESCE(SUM(amount_paise), 0)
         FROM labour_payments
         WHERE is_reversed = 0 AND paid_at >= ?1 AND paid_at < ?2
         GROUP BY dy",
    )?;
    for r in lab_stmt.query_map(params![min_date_str, max_scan_next_date], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (dy, amt) = r?;
        if dy.as_str() >= start_date_str && dy.as_str() <= end_date_str {
            agg.labour_paid_paise += amt;
            if include_daily {
                let de = agg.day_buckets.entry(dy.clone()).or_insert((0, 0));
                de.1 += amt;
            }
        }
        if dy.as_str() >= yr_start_str && dy.as_str() <= yr_end_str && dy.len() >= 7 {
            let ye = agg.year_buckets.entry(dy[..7].to_string()).or_insert((0, 0));
            ye.1 += amt;
        }
    }

    // 3. Scan labour_advance_entries (included in cash out)
    let mut adv_stmt = conn.prepare(
        "SELECT entry_date, COALESCE(SUM(amount_paise), 0)
         FROM labour_advance_entries
         WHERE entry_date >= ?1 AND entry_date < ?2
         GROUP BY entry_date",
    )?;
    for r in adv_stmt.query_map(params![min_date_str, max_scan_next_date], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (dy, amt) = r?;
        if dy.as_str() >= start_date_str && dy.as_str() <= end_date_str {
            agg.labour_advances_paise += amt;
        }
    }

    // 4. Scan operating expenses (V1.2/V1.3 active non-reversed expenses)
    let mut exp_stmt = conn.prepare(
        "SELECT expense_date, COALESCE(SUM(amount_paise), 0)
         FROM expenses
         WHERE is_reversed = 0 AND expense_date >= ?1 AND expense_date < ?2
         GROUP BY expense_date",
    )?;
    for r in exp_stmt.query_map(params![min_date_str, max_scan_next_date], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (dy, amt) = r?;
        if dy.as_str() >= start_date_str && dy.as_str() <= end_date_str {
            agg.operating_expenses_paise += amt;
            if include_daily {
                let de = agg.day_buckets.entry(dy.clone()).or_insert((0, 0));
                de.1 += amt;
            }
        }
        if dy.as_str() >= yr_start_str && dy.as_str() <= yr_end_str && dy.len() >= 7 {
            let ye = agg.year_buckets.entry(dy[..7].to_string()).or_insert((0, 0));
            ye.1 += amt;
        }
    }

    Ok(agg)
}

pub fn get_advanced_analytics(
    conn: &Connection,
    timeframe: &str,
) -> AppResult<AdvancedAnalyticsResponse> {
    let now = Utc::now();
    let now_ist = now.with_timezone(&Kolkata);
    let today = now_ist.date_naive();
    let end_date_str = today.format("%Y-%m-%d").to_string();
    let (_, now_end_ms) = ist_day_bounds_ms(today)?;

    let fy_start_month: u32 = conn
        .query_row(
            "SELECT financial_year_start_month FROM business_profile WHERE id = 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(4)
        .clamp(1, 12) as u32;

    let (range_start_ms, start_date_str, days_count, use_monthly_trend) = match timeframe {
        "7d" => {
            let start_date = today - Duration::days(6);
            let (s_ms, _) = ist_day_bounds_ms(start_date)?;
            (s_ms, start_date.format("%Y-%m-%d").to_string(), 7i64, false)
        }
        "fy" => {
            let fy_year = if today.month() >= fy_start_month {
                today.year()
            } else {
                today.year() - 1
            };
            let fy_start = NaiveDate::from_ymd_opt(fy_year, fy_start_month, 1).unwrap();
            let (s_ms, _) = ist_day_bounds_ms(fy_start)?;
            (s_ms, fy_start.format("%Y-%m-%d").to_string(), 12i64, true)
        }
        "yearly" | "12m" => {
            let jan1 = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap();
            let (s_ms, _) = ist_day_bounds_ms(jan1)?;
            (s_ms, jan1.format("%Y-%m-%d").to_string(), 12i64, true)
        }
        _ => {
            let start_date = today - Duration::days(29);
            let (s_ms, _) = ist_day_bounds_ms(start_date)?;
            (s_ms, start_date.format("%Y-%m-%d").to_string(), 30i64, false)
        }
    };

    let (yr_start_ms, yr_end_ms) = ist_year_bounds_ms(today.year())?;
    let yr_start_str = format!("{:04}-01-01", today.year());
    let yr_end_str = format!("{:04}-12-31", today.year());
    let max_scan_next_date = format!("{:04}-01-01", today.year() + 1);

    let agg = query_analytics_aggregates(
        conn,
        range_start_ms,
        now_end_ms,
        yr_start_ms,
        yr_end_ms,
        &start_date_str,
        &end_date_str,
        &yr_start_str,
        &yr_end_str,
        &max_scan_next_date,
        !use_monthly_trend,
    )?;

    let total_revenue_paise = agg.total_revenue_paise;
    let total_cogs_paise = agg.total_cogs_paise;
    let gross_profit_paise = agg.gross_profit_paise;
    let costed_revenue_paise = agg.costed_revenue_paise;
    let uncosted_revenue_paise = total_revenue_paise.saturating_sub(costed_revenue_paise);
    let operating_expenses_paise = agg.operating_expenses_paise;
    let labour_paid = agg.labour_paid_paise;
    let labour_advances_paise = agg.labour_advances_paise;
    let purchase_in = agg.purchase_in_paise;
    let sale_paid_in = agg.sale_paid_in_paise;
    let sale_paid_out = agg.sale_paid_out_paise;

    let (pay_in, pay_out, pur_paid_in_cash): (i64, i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type='received' THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category='PURCHASE' AND transaction_type='purchase_in' THEN paid_amount_paise
                              WHEN category='PURCHASE' AND transaction_type='purchase_out' THEN amount_paise ELSE 0 END), 0)
         FROM transactions
         WHERE category IN ('PAYMENT','PURCHASE')
           AND is_reversed = 0 AND doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')
           AND tx_date_epoch_ms BETWEEN ?1 AND ?2",
        params![range_start_ms, now_end_ms],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let ord_adv_in: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(advance_paid_paise), 0)
             FROM orders
             WHERE advance_paid_paise > 0
               AND order_date_epoch_ms BETWEEN ?1 AND ?2",
            params![range_start_ms, now_end_ms],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let ord_adv_refund_out: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(jl.credit_paise), 0)
             FROM journal_lines jl
             JOIN journal_entries je ON je.id = jl.entry_id
             WHERE je.source_type = 'ORDER_ADVANCE_REFUND'
               AND je.is_reversed = 0
               AND jl.account_id IN ('acc_cash', 'acc_bank')
               AND je.entry_date_epoch_ms BETWEEN ?1 AND ?2",
            params![range_start_ms, now_end_ms],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let total_expenses_paise = purchase_in + labour_paid + operating_expenses_paise + total_cogs_paise;
    let net_profit_paise = gross_profit_paise - labour_paid - operating_expenses_paise;
    let cash_in_paise = pay_in + sale_paid_in + ord_adv_in;
    let cash_out_paise =
        pay_out + sale_paid_out + pur_paid_in_cash + labour_paid + labour_advances_paise + operating_expenses_paise + ord_adv_refund_out;
    let current_cash_flow_paise = cash_in_paise - cash_out_paise;

    let (total_receivables_paise, legacy_cust_payables_paise, supplier_payables_paise): (i64, i64, i64) = conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN current_due_paise > 0 THEN current_due_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN current_due_paise < 0 THEN -current_due_paise ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN supplier_payable_paise > 0 THEN supplier_payable_paise ELSE 0 END), 0)
         FROM customers",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let total_payables_paise = legacy_cust_payables_paise + supplier_payables_paise;

    let mut yearly_report = Vec::with_capacity(12);
    let mut prev_rev: Option<i64> = None;
    for m in 1..=12u32 {
        let first = NaiveDate::from_ymd_opt(today.year(), m, 1).unwrap();
        let m_key = format!("{:04}-{:02}", today.year(), m);
        let (rev, exp) = agg.year_buckets.get(&m_key).copied().unwrap_or((0, 0));
        let growth_pct = match prev_rev {
            Some(pr) if pr > 0 => ((rev - pr) as f64 / pr as f64) * 100.0,
            _ => 0.0,
        };
        prev_rev = Some(rev);
        yearly_report.push(YearlyMonthPoint {
            month: first.format("%b").to_string(),
            revenue_paise: rev,
            profit_paise: rev - exp,
            growth_pct: (growth_pct * 10.0).round() / 10.0,
        });
    }

    let trend_data = if use_monthly_trend {
        yearly_report
            .iter()
            .map(|r| TrendPoint {
                date: r.month.clone(),
                revenue_paise: r.revenue_paise,
                expenses_paise: r.revenue_paise - r.profit_paise,
                profit_paise: r.profit_paise,
            })
            .collect()
    } else {
        let mut pts = Vec::with_capacity(days_count as usize);
        for i in (0..days_count).rev() {
            let d = today - Duration::days(i);
            let d_str = d.format("%Y-%m-%d").to_string();
            let (rev, exp) = agg.day_buckets.get(&d_str).copied().unwrap_or((0, 0));
            pts.push(TrendPoint {
                date: d.format("%d %b").to_string(),
                revenue_paise: rev,
                expenses_paise: exp,
                profit_paise: rev - exp,
            });
        }
        pts
    };

    // Strict range Top 5 Customers (never falls back to all-time on empty timeframe!)
    let mut stmt_top_c = conn.prepare(
        "WITH range_cust AS (
            SELECT customer_id, SUM(amount_paise) AS range_rev
            FROM transactions
            WHERE category = 'SALE' AND transaction_type = 'sent'
              AND is_reversed = 0 AND doc_kind != 'REVERSAL'
              AND tx_date_epoch_ms BETWEEN ?1 AND ?2
            GROUP BY customer_id
            ORDER BY range_rev DESC
            LIMIT 5
         )
         SELECT c.id, c.name, rc.range_rev, c.current_due_paise
         FROM range_cust rc
         JOIN customers c ON c.id = rc.customer_id
         ORDER BY rc.range_rev DESC",
    )?;
    let top_customers = stmt_top_c
        .query_map(params![range_start_ms, now_end_ms], |r| {
            Ok(CustomerInsightPoint {
                id: r.get(0)?,
                name: r.get(1)?,
                total_purchase_paise: r.get(2)?,
                current_due_paise: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut stmt_pending = conn.prepare(
        "SELECT id, name, total_purchase_paise, current_due_paise
         FROM customers
         WHERE current_due_paise > 0
         ORDER BY current_due_paise DESC
         LIMIT 5",
    )?;
    let highest_pending = stmt_pending
        .query_map([], |r| {
            Ok(CustomerInsightPoint {
                id: r.get(0)?,
                name: r.get(1)?,
                total_purchase_paise: r.get(2)?,
                current_due_paise: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut stmt_prod = conn.prepare(
        "SELECT ti.name,
                COALESCE(SUM((ti.qty_milli * ti.price_paise + 500) / 1000 - ti.discount_paise), 0) AS rev,
                COALESCE(SUM(ti.qty_milli), 0) AS sold_milli
         FROM transactions t
         JOIN transaction_items ti ON ti.transaction_id = t.id
         WHERE t.category = 'SALE' AND t.transaction_type = 'sent'
           AND t.is_reversed = 0 AND t.doc_kind != 'REVERSAL'
           AND t.tx_date_epoch_ms BETWEEN ?1 AND ?2
         GROUP BY LOWER(ti.name)
         ORDER BY rev DESC",
    )?;
    let all_products = stmt_prod
        .query_map(params![range_start_ms, now_end_ms], |r| {
            Ok(ProductStatPoint {
                name: r.get(0)?,
                total_revenue_paise: r.get(1)?,
                total_sold_milli: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let top_products: Vec<ProductStatPoint> = all_products.iter().take(6).cloned().collect();
    let least_performing_products: Vec<ProductStatPoint> = if all_products.len() > 6 {
        all_products.iter().rev().take(5).cloned().collect()
    } else {
        all_products.iter().rev().cloned().collect()
    };

    let total_payments_received_paise = cash_in_paise;
    let total_payments_given_paise = pay_out + sale_paid_out + pur_paid_in_cash + ord_adv_refund_out;

    let mut stmt_methods = conn.prepare(
        "SELECT method, COALESCE(SUM(amt), 0) AS total
         FROM (
             SELECT COALESCE(payment_method, 'cash') AS method,
                    CASE WHEN category='PAYMENT' THEN amount_paise ELSE paid_amount_paise END AS amt
             FROM transactions
             WHERE ((category = 'PAYMENT' AND transaction_type = 'received')
                 OR (category = 'SALE' AND transaction_type = 'sent' AND paid_amount_paise > 0))
               AND is_reversed = 0 AND doc_kind NOT IN ('REVERSAL', 'CLEARING_SETTLEMENT')
               AND tx_date_epoch_ms BETWEEN ?1 AND ?2
             UNION ALL
             SELECT COALESCE(advance_payment_method, 'cash') AS method,
                    advance_paid_paise AS amt
             FROM orders
             WHERE advance_paid_paise > 0
               AND order_date_epoch_ms BETWEEN ?1 AND ?2
         )
         GROUP BY method
         ORDER BY total DESC",
    )?;
    let methods_breakdown = stmt_methods
        .query_map(params![range_start_ms, now_end_ms], |r| {
            Ok(MethodBreakdownPoint {
                method: r.get(0)?,
                total_paise: r.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let gross_margin_pct = if total_revenue_paise > 0 {
        ((gross_profit_paise as f64 / total_revenue_paise as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let profit_margin_pct = if total_revenue_paise > 0 {
        ((net_profit_paise as f64 / total_revenue_paise as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let receivable_ratio_pct = if total_revenue_paise > 0 {
        ((total_receivables_paise as f64 / total_revenue_paise as f64) * 1000.0)
            .round()
            .min(1000.0)
            / 10.0
    } else if total_receivables_paise > 0 {
        100.0
    } else {
        0.0
    };
    let cash_flow_status = if current_cash_flow_paise > 0 {
        "Positive".to_string()
    } else if current_cash_flow_paise == 0 {
        "Neutral".to_string()
    } else {
        "Negative".to_string()
    };

    let mut stmt_pp = conn.prepare(
        "SELECT ti.item_id,
                MAX(ti.name) AS pname,
                COALESCE(SUM(CASE WHEN t.category = 'SALES_RETURN' THEN -ti.qty_milli ELSE ti.qty_milli END), 0) AS sold_milli,
                COALESCE(SUM(CASE WHEN t.category = 'SALES_RETURN'
                    THEN -(CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise)
                    ELSE (CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise) END), 0) AS rev,
                COALESCE(SUM(CASE WHEN ti.cogs_paise IS NOT NULL THEN
                    CASE WHEN t.category = 'SALES_RETURN'
                        THEN -(CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise)
                        ELSE (CAST((ti.qty_milli * ti.price_paise + 500) / 1000 AS INTEGER) - ti.discount_paise) END
                    ELSE 0 END), 0) AS costed_rev,
                COALESCE(SUM(CASE WHEN ti.cogs_paise IS NOT NULL THEN
                    CASE WHEN t.category = 'SALES_RETURN' THEN -ti.cogs_paise ELSE ti.cogs_paise END
                    ELSE 0 END), 0) AS cogs,
                COALESCE(SUM(CASE WHEN t.category = 'SALE' AND ti.cogs_paise IS NULL THEN 1 ELSE 0 END), 0) AS uncosted_cnt,
                COALESCE(MAX(ii.default_sell_price_paise), 0) AS def_sell,
                COALESCE(MAX(ii.avg_cost_paise), 0) AS avg_c
         FROM transactions t
         JOIN transaction_items ti ON ti.transaction_id = t.id
         LEFT JOIN inventory_items ii ON ii.id = ti.item_id
         WHERE t.is_reversed = 0
           AND ((t.category = 'SALE' AND t.transaction_type = 'sent' AND t.doc_kind IN ('SALE', 'LEGACY'))
                OR t.category = 'SALES_RETURN')
           AND t.tx_date_epoch_ms BETWEEN ?1 AND ?2
         GROUP BY COALESCE(ti.item_id, LOWER(ti.name))
         ORDER BY rev DESC
         LIMIT 50",
    )?;
    let product_profitability = stmt_pp
        .query_map(params![range_start_ms, now_end_ms], |r| {
            let rev: i64 = r.get(3)?;
            let costed_rev: i64 = r.get(4)?;
            let cogs: i64 = r.get(5)?;
            let gp = costed_rev - cogs;
            let margin_bps = if costed_rev > 0 {
                let num = gp as i128 * 10_000;
                let adj = if num >= 0 { costed_rev as i128 / 2 } else { -(costed_rev as i128 / 2) };
                ((num + adj) / costed_rev as i128) as i64
            } else {
                0
            };
            Ok(crate::models::ProductProfitabilityRow {
                item_id: r.get(0)?,
                name: r.get(1)?,
                sold_qty_milli: r.get(2)?,
                revenue_paise: rev,
                cogs_paise: cogs,
                gross_profit_paise: gp,
                gross_margin_bps: margin_bps,
                uncosted_lines: r.get(6)?,
                default_sell_price_paise: r.get(7)?,
                current_avg_cost_paise: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(AdvancedAnalyticsResponse {
        total_revenue_paise,
        total_expenses_paise,
        net_profit_paise,
        total_receivables_paise,
        total_payables_paise,
        current_cash_flow_paise,
        cash_in_paise,
        cash_out_paise,
        trend_data,
        yearly_report,
        top_customers,
        highest_pending,
        top_products,
        least_performing_products,
        total_payments_received_paise,
        total_payments_given_paise,
        methods_breakdown,
        profit_margin_pct,
        receivable_ratio_pct,
        cash_flow_status,
        total_cogs_paise,
        gross_profit_paise,
        gross_margin_pct,
        costed_revenue_paise,
        uncosted_revenue_paise,
        operating_expenses_paise,
        labour_advances_paise,
        supplier_payables_paise,
        product_profitability,
    })
}
