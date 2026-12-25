pub mod accounting;
pub mod analytics;
pub mod business;
pub mod customer_export;
pub(crate) mod customer_codes;
pub mod customers;
pub mod data_management;
pub mod downloads;
pub mod engine;
pub mod expenses;
pub mod exports;
pub mod health;
pub mod housekeeping;
pub mod labour;
pub mod ledger;
pub mod maintenance;
pub mod pdf;
pub mod product_catalog;
pub mod report_exports;
pub mod report_layout;
pub mod retention_policy;
pub mod system_health;

use crate::error::{AppError, AppResult};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Asia::Kolkata;

pub fn validate_gst_number(raw: &str) -> AppResult<String> {
    let normalized: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if normalized.is_empty() {
        return Ok(String::new());
    }
    if normalized.len() != 15 {
        return Err(AppError::Validation(
            "GST number must be exactly 15 characters".into(),
        ));
    }
    let bytes = normalized.as_bytes();
    let valid = bytes[0..2].iter().all(|b| b.is_ascii_digit())
        && bytes[2..7].iter().all(|b| b.is_ascii_uppercase())
        && bytes[7..11].iter().all(|b| b.is_ascii_digit())
        && bytes[11].is_ascii_uppercase()
        && (bytes[12].is_ascii_uppercase() || (b'1'..=b'9').contains(&bytes[12]))
        && bytes[13] == b'Z'
        && (bytes[14].is_ascii_uppercase() || bytes[14].is_ascii_digit());
    if !valid {
        return Err(AppError::Validation(
            "Invalid GST format. Expected: 22AAAAA0000A1Z5".into(),
        ));
    }
    Ok(normalized)
}

pub fn parse_date_key(date_str: &str) -> AppResult<NaiveDate> {
    let trimmed = date_str.trim();
    if trimmed.len() != 10 {
        return Err(AppError::Validation(
            "Invalid date format. Expected YYYY-MM-DD".into(),
        ));
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("Invalid calendar date. Expected YYYY-MM-DD".into()))
}

/// Converts a YYYY-MM-DD IST calendar date into the UTC epoch milliseconds of its 00:00:00.000 start.
pub fn ist_start_of_day_epoch_ms(date_str: &str) -> AppResult<i64> {
    let d = parse_date_key(date_str)?;
    let dt = Kolkata
        .from_local_datetime(&d.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Validation("Invalid IST date".into()))?;
    Ok(dt.with_timezone(&Utc).timestamp_millis())
}

/// Converts a YYYY-MM-DD IST calendar date into the exclusive UTC epoch ms of the NEXT day's 00:00:00.000.
pub fn ist_end_exclusive_epoch_ms(date_str: &str) -> AppResult<i64> {
    let d = parse_date_key(date_str)? + Duration::days(1);
    let dt = Kolkata
        .from_local_datetime(&d.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Validation("Invalid IST date".into()))?;
    Ok(dt.with_timezone(&Utc).timestamp_millis())
}

/// Parses either YYYY-MM-DD or full RFC3339 timestamp into canonical (YYYY-MM-DD in IST, epoch_ms).
pub fn parse_tx_date(input: Option<&str>) -> AppResult<(String, i64)> {
    match input.map(str::trim).filter(|s| !s.is_empty()) {
        None => {
            let now_ist = Utc::now().with_timezone(&Kolkata);
            let date_key = now_ist.format("%Y-%m-%d").to_string();
            let epoch_ms = now_ist.with_timezone(&Utc).timestamp_millis();
            Ok((date_key, epoch_ms))
        }
        Some(raw) if raw.len() == 10 => {
            let d = parse_date_key(raw)?;
            let now_utc = Utc::now();
            if d == now_utc.with_timezone(&Kolkata).date_naive() {
                return Ok((d.format("%Y-%m-%d").to_string(), now_utc.timestamp_millis()));
            }
            // Anchor mid-day IST (12:00:00) for historical/future date-only entries
            let noon = NaiveTime::from_hms_opt(12, 0, 0).unwrap();
            let dt = Kolkata
                .from_local_datetime(&d.and_time(noon))
                .earliest()
                .ok_or_else(|| AppError::Validation("Invalid date".into()))?;
            Ok((d.format("%Y-%m-%d").to_string(), dt.with_timezone(&Utc).timestamp_millis()))
        }
        Some(raw) => {
            let dt = DateTime::parse_from_rfc3339(raw)
                .map_err(|_| AppError::Validation("Invalid date format".into()))?;
            let ist = dt.with_timezone(&Kolkata);
            Ok((
                ist.format("%Y-%m-%d").to_string(),
                dt.with_timezone(&Utc).timestamp_millis(),
            ))
        }
    }
}

fn ist_end_of_day_ms(today: NaiveDate) -> i64 {
    Kolkata
        .from_local_datetime(&(today + Duration::days(1)).and_time(NaiveTime::MIN))
        .earliest()
        .unwrap()
        .with_timezone(&Utc)
        .timestamp_millis()
        - 1
}

pub fn ist_today_range_ms(now: DateTime<Utc>) -> (i64, i64) {
    let ist = now.with_timezone(&Kolkata);
    let today = ist.date_naive();
    let start = Kolkata
        .from_local_datetime(&today.and_time(NaiveTime::MIN))
        .earliest()
        .unwrap()
        .with_timezone(&Utc)
        .timestamp_millis();
    (start, ist_end_of_day_ms(today))
}

pub fn ist_month_range_ms(now: DateTime<Utc>) -> (i64, i64) {
    let ist = now.with_timezone(&Kolkata);
    let today = ist.date_naive();
    let first = NaiveDate::from_ymd_opt(ist.year(), ist.month(), 1).unwrap();
    let start = Kolkata
        .from_local_datetime(&first.and_time(NaiveTime::MIN))
        .earliest()
        .unwrap()
        .with_timezone(&Utc)
        .timestamp_millis();
    (start, ist_end_of_day_ms(today))
}

pub fn ist_year_range_ms(now: DateTime<Utc>) -> (i64, i64) {
    let ist = now.with_timezone(&Kolkata);
    let today = ist.date_naive();
    let jan1 = NaiveDate::from_ymd_opt(ist.year(), 1, 1).unwrap();
    let start = Kolkata
        .from_local_datetime(&jan1.and_time(NaiveTime::MIN))
        .earliest()
        .unwrap()
        .with_timezone(&Utc)
        .timestamp_millis();
    (start, ist_end_of_day_ms(today))
}

pub fn format_inr_plain(paise: i64) -> String {
    let neg = paise < 0;
    let abs = paise.unsigned_abs();
    let rupees = abs / 100;
    let rem = abs % 100;
    let formatted_rupees = format_indian_integer(rupees);
    if neg {
        format!("-Rs. {}.{:02}", formatted_rupees, rem)
    } else {
        format!("Rs. {}.{:02}", formatted_rupees, rem)
    }
}

pub fn format_indian_integer(n: u64) -> String {
    let s = n.to_string();
    if s.len() <= 3 {
        return s;
    }
    let last3 = &s[s.len() - 3..];
    let rest = &s[..s.len() - 3];
    let mut parts = Vec::new();
    let mut i = rest.len();
    while i > 2 {
        parts.push(&rest[i - 2..i]);
        i -= 2;
    }
    if i > 0 {
        parts.push(&rest[..i]);
    }
    parts.reverse();
    format!("{},{}", parts.join(","), last3)
}

pub fn number_to_words_indian(paise_total: i64) -> String {
    if paise_total <= 0 {
        return "ZERO RUPEES ONLY".to_string();
    }
    let rupees = (paise_total / 100) as u64;
    let paise = (paise_total % 100) as u64;

    fn convert(num: u64) -> String {
        const ONES: &[&str] = &[
            "", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE", "TEN",
            "ELEVEN", "TWELVE", "THIRTEEN", "FOURTEEN", "FIFTEEN", "SIXTEEN", "SEVENTEEN",
            "EIGHTEEN", "NINETEEN",
        ];
        const TENS: &[&str] = &[
            "", "", "TWENTY", "THIRTY", "FORTY", "FIFTY", "SIXTY", "SEVENTY", "EIGHTY", "NINETY",
        ];
        if num == 0 {
            return String::new();
        }
        if num < 20 {
            return ONES[num as usize].to_string();
        }
        if num < 100 {
            let r = num % 10;
            return if r > 0 {
                format!("{} {}", TENS[(num / 10) as usize], ONES[r as usize])
            } else {
                TENS[(num / 10) as usize].to_string()
            };
        }
        if num < 1000 {
            let r = num % 100;
            return if r > 0 {
                format!("{} HUNDRED AND {}", ONES[(num / 100) as usize], convert(r))
            } else {
                format!("{} HUNDRED", ONES[(num / 100) as usize])
            };
        }
        if num < 100_000 {
            let r = num % 1000;
            return if r > 0 {
                format!("{} THOUSAND {}", convert(num / 1000), convert(r))
            } else {
                format!("{} THOUSAND", convert(num / 1000))
            };
        }
        if num < 10_000_000 {
            let r = num % 100_000;
            return if r > 0 {
                format!("{} LAKH {}", convert(num / 100_000), convert(r))
            } else {
                format!("{} LAKH", convert(num / 100_000))
            };
        }
        let r = num % 10_000_000;
        if r > 0 {
            format!("{} CRORE {}", convert(num / 10_000_000), convert(r))
        } else {
            format!("{} CRORE", convert(num / 10_000_000))
        }
    }

    let mut out = if rupees > 0 {
        format!("{} RUPEES", convert(rupees))
    } else {
        "ZERO RUPEES".to_string()
    };
    if paise > 0 {
        out.push_str(&format!(" AND {} PAISE", convert(paise)));
    }
    out.push_str(" ONLY");
    out
}

pub fn calc_line_amount_paise(qty_milli: i64, price_paise: i64) -> AppResult<i64> {
    if qty_milli < 0 || price_paise < 0 {
        return Err(AppError::Validation(
            "Quantity and price must be non-negative".into(),
        ));
    }
    let prod = (qty_milli as i128)
        .checked_mul(price_paise as i128)
        .ok_or_else(|| AppError::Validation("Line item value overflow".into()))?;
    let rounded = (prod + 500) / 1000;
    i64::try_from(rounded).map_err(|_| AppError::Validation("Line item amount overflow".into()))
}

pub fn calc_tax_paise(subtotal_paise: i64, rate_bps: i64) -> AppResult<i64> {
    if subtotal_paise < 0 || rate_bps < 0 {
        return Err(AppError::Validation("Subtotal and tax rate must be non-negative".into()));
    }
    let prod = (subtotal_paise as i128)
        .checked_mul(rate_bps as i128)
        .ok_or_else(|| AppError::Validation("Tax calculation overflow".into()))?;
    let rounded = (prod + 5000) / 10_000;
    i64::try_from(rounded).map_err(|_| AppError::Validation("Tax amount overflow".into()))
}

// ─── Additional IST helpers ────────────────────────────────────────────────

/// Returns epoch ms of 23:59:59.999 IST for a given YYYY-MM-DD date.
pub fn ist_end_of_day_epoch_ms(date_str: &str) -> AppResult<i64> {
    Ok(ist_end_exclusive_epoch_ms(date_str)? - 1)
}

/// Returns epoch ms of 00:00:00.000 IST for the first day of a month (date_str = "YYYY-MM-01").
pub fn ist_start_of_month_epoch_ms(date_str: &str) -> AppResult<i64> {
    ist_start_of_day_epoch_ms(date_str)
}

/// Returns epoch ms of 00:00:00.000 IST for the first day of a year (date_str = "YYYY-01-01").
pub fn ist_start_of_year_epoch_ms(date_str: &str) -> AppResult<i64> {
    ist_start_of_day_epoch_ms(date_str)
}

/// Non-Result version of calc_line_amount_paise — returns 0 on invalid input.
pub fn calc_line_amount_paise_safe(qty_milli: i64, price_paise: i64) -> i64 {
    if qty_milli < 0 || price_paise < 0 { return 0; }
    let prod = (qty_milli as i128) * (price_paise as i128);
    i64::try_from((prod + 500) / 1000).unwrap_or(0)
}

/// Non-Result version of calc_tax_paise — returns 0 on invalid input.
pub fn calc_tax_paise_safe(subtotal_paise: i64, rate_bps: i64) -> i64 {
    if subtotal_paise < 0 || rate_bps < 0 { return 0; }
    let prod = (subtotal_paise as i128) * (rate_bps as i128);
    i64::try_from((prod + 5000) / 10_000).unwrap_or(0)
}

/// Checked unit cost calculation: `((total_paise * 1000) + denom/2) / denom`, failing on `i64` overflow.
pub fn i128_to_unit_cost_paise(total_paise: i64, qty_milli: i64) -> AppResult<i64> {
    if qty_milli <= 0 || total_paise <= 0 {
        return Ok(0);
    }
    let denom = qty_milli as i128;
    let num = (total_paise as i128)
        .checked_mul(1000)
        .and_then(|v| v.checked_add(denom / 2))
        .ok_or_else(|| AppError::Validation("Unit cost calculation overflow".into()))?;
    i64::try_from(num / denom).map_err(|_| AppError::Validation("Unit cost exceeds maximum range".into()))
}

/// Checked SQL pagination offset `(page - 1) * limit`.
pub fn calc_page_offset(page: i64, limit: i64) -> AppResult<i64> {
    let p = page.max(1);
    let l = limit.max(1);
    (p - 1)
        .checked_mul(l)
        .ok_or_else(|| AppError::Validation("Pagination page number out of range".into()))
}

/// Blocks backdated writes/reversals inside a closed financial period, directing users
/// to record an adjustment on a current open date instead.
pub fn ensure_date_not_in_closed_period(
    conn: &rusqlite::Connection,
    date_str: &str,
) -> AppResult<()> {
    use rusqlite::OptionalExtension;
    let label: Option<String> = conn
        .query_row(
            "SELECT label FROM closed_financial_periods
             WHERE ?1 >= start_date AND ?1 <= end_date
             ORDER BY end_date DESC LIMIT 1",
            [date_str],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(period_label) = label {
        return Err(AppError::Conflict(format!(
            "Date {} falls inside closed financial period '{}'. Backdated entries or reversals are locked; record an adjustment on a current open date instead.",
            date_str, period_label
        )));
    }
    Ok(())
}
