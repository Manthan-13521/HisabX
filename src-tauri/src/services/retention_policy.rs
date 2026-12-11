//! Centralized Retention Policy & Statutory Eligibility Registry.
//!
//! No module may bypass these centralized rules when evaluating permanent deletion
//! or accounting consolidation.

use crate::error::AppResult;
use chrono::{Datelike, Months, NaiveDate, Utc};
use chrono_tz::Asia::Kolkata;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

pub const LOCAL_COMBINED_BACKUP_RETENTION: usize = 3;
pub const CLOUD_PROVIDER_BACKUP_RETENTION: usize = 2;

pub const TECH_DEBUG_LOG_RETENTION_DAYS: i64 = 7;
pub const TECH_SYNC_LOG_RETENTION_DAYS: i64 = 30;
pub const TECH_ERROR_LOG_RETENTION_DAYS: i64 = 90;
pub const SECURITY_LOG_RETENTION_MONTHS: u32 = 12;

pub const VACUUM_MIN_RECLAIMABLE_BYTES: u64 = 100 * 1024 * 1024; // 100 MiB
pub const VACUUM_MIN_RECLAIMABLE_PCT: u64 = 20;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPolicySnapshot {
    pub entity_type: String,
    pub gst_registration_type: String,
    pub gst_earliest_deletable_date: Option<String>,
    pub companies_act_earliest_deletable_date: Option<String>,
    pub effective_statutory_cutoff_date: Option<String>,
    pub local_backup_limit_combined: usize,
    pub google_drive_backup_limit: usize,
    pub r2_backup_limit: usize,
    pub payroll_active_months: usize,
}

/// Computes the Indian Financial Year end date (March 31) for a given calendar date.
/// E.g., 2024-06-15 -> FY 2024-25 -> 2025-03-31.
fn indian_fy_end_for_date(d: NaiveDate) -> NaiveDate {
    let fy_end_year = if d.month() >= 4 { d.year() + 1 } else { d.year() };
    NaiveDate::from_ymd_opt(fy_end_year, 3, 31).unwrap_or(d)
}

/// GST retention: 72 months from the due date of the annual return (Dec 31 following the FY end).
/// Returns the earliest `YYYY-MM-DD` date that is STILL protected (i.e. any record `< cutoff`
/// is past the 72-month-from-annual-return window).
pub fn gst_annual_return_cutoff_date(today_ist: NaiveDate) -> String {
    // Annual return for FY ending 31-Mar-Y is due 31-Dec-Y (9 months after FY end).
    // A transaction in FY ending 31-Mar-Y is retained until 31-Dec-(Y+6).
    // Equivalently, today - 72 months gives the latest annual return due date that has expired;
    // any FY whose Dec 31 due date is > (today - 72 months) is still protected.
    let threshold_due = today_ist
        .checked_sub_months(Months::new(72))
        .unwrap_or(today_ist);
    // Keep the record through the last day. The first FY still under the ordinary
    // deadline is the one whose December 31 falls in the threshold year.
    let protected_fy_end_year = threshold_due.year();
    let fy_start_year = protected_fy_end_year - 1;
    NaiveDate::from_ymd_opt(fy_start_year, 4, 1)
        .unwrap_or(today_ist)
        .format("%Y-%m-%d")
        .to_string()
}

/// Companies Act Section 128: 8 financial years immediately preceding the current FY.
/// Returns the earliest `YYYY-MM-DD` still protected for Company / LLP entities.
pub fn companies_act_eight_fy_cutoff_date(today_ist: NaiveDate) -> String {
    let cur_fy_end = indian_fy_end_for_date(today_ist);
    // Current FY starts April 1 of (cur_fy_end.year() - 1); 8 preceding FYs start 8 years earlier.
    let protected_start_year = cur_fy_end.year() - 1 - 8;
    NaiveDate::from_ymd_opt(protected_start_year, 4, 1)
        .unwrap_or(today_ist)
        .format("%Y-%m-%d")
        .to_string()
}

/// Estimates the inclusive retention date for a statutory transaction under the
/// configured entity/GST policy. This is metadata, not authorization to purge.
pub fn statutory_retention_until_for_tx_date(
    tx_date: &str,
    entity_type: &str,
    gst_reg: &str,
) -> Option<String> {
    let d = NaiveDate::parse_from_str(tx_date.trim(), "%Y-%m-%d").ok()?;
    let fy_end_year = indian_fy_end_for_date(d).year();
    let gst_until = if !gst_reg.eq_ignore_ascii_case("UNREGISTERED") {
        NaiveDate::from_ymd_opt(fy_end_year + 6, 12, 31).map(|dt| dt.format("%Y-%m-%d").to_string())
    } else {
        None
    };
    let comp_until = if matches!(entity_type, "PRIVATE_LIMITED" | "COMPANY" | "LLP") {
        NaiveDate::from_ymd_opt(fy_end_year + 8, 3, 31).map(|dt| dt.format("%Y-%m-%d").to_string())
    } else {
        None
    };
    let combined = match (gst_until, comp_until) {
        (Some(g), Some(c)) => Some(if g > c { g } else { c }),
        (Some(g), None) => Some(g),
        (None, Some(c)) => Some(c),
        (None, None) => None,
    };
    combined.or_else(|| {
        NaiveDate::from_ymd_opt(fy_end_year + 6, 12, 31).map(|dt| dt.format("%Y-%m-%d").to_string())
    })
}

pub fn get_retention_policy_snapshot(conn: &Connection) -> AppResult<RetentionPolicySnapshot> {
    let (entity_type, gst_reg): (String, String) = conn
        .query_row(
            "SELECT entity_type, gst_registration_type FROM business_profile WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_else(|| ("PROPRIETORSHIP".to_string(), "UNREGISTERED".to_string()));

    let today_ist = Utc::now().with_timezone(&Kolkata).date_naive();

    let gst_cutoff = if !gst_reg.eq_ignore_ascii_case("UNREGISTERED") {
        Some(gst_annual_return_cutoff_date(today_ist))
    } else {
        None
    };

    let comp_cutoff = if matches!(
        entity_type.as_str(),
        "PRIVATE_LIMITED" | "COMPANY" | "LLP"
    ) {
        Some(companies_act_eight_fy_cutoff_date(today_ist))
    } else {
        None
    };

    let effective_statutory_cutoff_date = match (&gst_cutoff, &comp_cutoff) {
        (Some(g), Some(c)) => Some(if g < c { g.clone() } else { c.clone() }),
        (Some(g), None) => Some(g.clone()),
        (None, Some(c)) => Some(c.clone()),
        (None, None) => None,
    };

    Ok(RetentionPolicySnapshot {
        entity_type,
        gst_registration_type: gst_reg,
        gst_earliest_deletable_date: gst_cutoff,
        companies_act_earliest_deletable_date: comp_cutoff,
        effective_statutory_cutoff_date,
        local_backup_limit_combined: LOCAL_COMBINED_BACKUP_RETENTION,
        google_drive_backup_limit: CLOUD_PROVIDER_BACKUP_RETENTION,
        r2_backup_limit: CLOUD_PROVIDER_BACKUP_RETENTION,
        payroll_active_months: 3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_gst_cutoff_keeps_records_through_the_last_day() {
        let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        assert_eq!(gst_annual_return_cutoff_date(date(2026, 12, 31)), "2019-04-01");
        assert_eq!(gst_annual_return_cutoff_date(date(2027, 1, 1)), "2020-04-01");
        assert_eq!(companies_act_eight_fy_cutoff_date(date(2027, 3, 31)), "2018-04-01");
        assert_eq!(companies_act_eight_fy_cutoff_date(date(2027, 4, 1)), "2019-04-01");
    }
}
