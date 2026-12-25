use crate::error::{AppError, AppResult};
use crate::models::{BusinessProfile, UpdateBusinessProfileInput};
use crate::services::validate_gst_number;
use chrono::Utc;
use rusqlite::{params, Connection};

pub fn get_business_profile(conn: &Connection) -> AppResult<BusinessProfile> {
    conn.query_row(
        "SELECT business_id, name, slug, phone, address, gst_number,
                invoice_description, invoice_terms, cgst_bps, sgst_bps, igst_bps,
                gst_registration_type, gst_price_mode,
                bank_name, bank_branch, bank_account, bank_ifsc,
                currency_symbol, financial_year_start_month, invoice_prefix, invoice_next_seq,
                logo_attachment_id, payment_methods_json, report_footer_note, show_gst_on_reports,
                theme, auto_backup_enabled, backup_dir, backup_retention_days, last_auto_backup_at,
                COALESCE((SELECT value FROM app_metadata WHERE key = 'daily_backup_time'), '10:00')
         FROM business_profile WHERE id = 1",
        [],
        |r| {
            let pm_json: String = r.get(22)?;
            let payment_methods: Vec<String> = serde_json::from_str(&pm_json)
                .unwrap_or_else(|_| vec!["cash".into(), "bank".into(), "upi".into(), "cheque".into(), "other".into()]);
            Ok(BusinessProfile {
                business_id: r.get(0)?,
                name: r.get(1)?,
                slug: r.get(2)?,
                phone: r.get(3)?,
                address: r.get(4)?,
                gst_number: r.get(5)?,
                invoice_description: r.get(6)?,
                invoice_terms: r.get(7)?,
                cgst_bps: r.get(8)?,
                sgst_bps: r.get(9)?,
                igst_bps: r.get(10)?,
                gst_registration_type: r.get(11)?,
                gst_price_mode: r.get(12)?,
                bank_name: r.get(13)?,
                bank_branch: r.get(14)?,
                bank_account: r.get(15)?,
                bank_ifsc: r.get(16)?,
                currency_symbol: r.get(17)?,
                financial_year_start_month: r.get(18)?,
                invoice_prefix: r.get(19)?,
                invoice_next_seq: r.get(20)?,
                logo_attachment_id: r.get(21)?,
                payment_methods,
                report_footer_note: r.get(23)?,
                show_gst_on_reports: r.get::<_, i64>(24)? != 0,
                theme: r.get(25)?,
                auto_backup_enabled: r.get::<_, i64>(26)? != 0,
                backup_dir: r.get(27)?,
                backup_retention_days: r.get(28)?,
                last_auto_backup_at: r.get(29)?,
                auto_backup_time: r.get(30)?,
            })
        },
    )
    .map_err(AppError::from)
}

pub fn update_business_profile(
    conn: &mut Connection,
    input: UpdateBusinessProfileInput,
) -> AppResult<(BusinessProfile, usize)> {
    let current = get_business_profile(conn)?;
    let mut changes = 0usize;

    let name = match input.name {
        Some(n) => {
            let trimmed: String = n.split_whitespace().collect::<Vec<_>>().join(" ");
            if trimmed.is_empty() {
                return Err(AppError::Validation("Business name cannot be empty".into()));
            }
            if trimmed.len() > 200 {
                return Err(AppError::Validation("Business name cannot exceed 200 characters".into()));
            }
            if trimmed != current.name {
                changes += 1;
            }
            trimmed
        }
        None => current.name.clone(),
    };

    let phone = match input.phone {
        Some(p) => {
            let cleaned: String = p
                .trim()
                .chars()
                .filter(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | ' ' | '(' | ')'))
                .collect();
            if cleaned.len() > 20 {
                return Err(AppError::Validation("Phone number cannot exceed 20 characters".into()));
            }
            if cleaned != current.phone {
                changes += 1;
            }
            cleaned
        }
        None => current.phone.clone(),
    };

    let address = match input.address {
        Some(a) => {
            let trimmed = a.trim().to_string();
            if trimmed.len() > 500 {
                return Err(AppError::Validation("Address cannot exceed 500 characters".into()));
            }
            if trimmed != current.address {
                changes += 1;
            }
            trimmed
        }
        None => current.address.clone(),
    };

    let gst_number = match input.gst_number {
        Some(g) => {
            let validated = validate_gst_number(&g)?;
            if validated != current.gst_number {
                changes += 1;
            }
            validated
        }
        None => current.gst_number.clone(),
    };

    let invoice_description = input
        .invoice_description
        .map(|s| s.trim().chars().take(200).collect())
        .unwrap_or(current.invoice_description);
    let invoice_terms = input
        .invoice_terms
        .map(|s| s.trim().chars().take(500).collect())
        .unwrap_or(current.invoice_terms);
    let cgst_bps = input.cgst_bps.unwrap_or(current.cgst_bps).clamp(0, 10_000);
    let sgst_bps = input.sgst_bps.unwrap_or(current.sgst_bps).clamp(0, 10_000);
    let igst_bps = input.igst_bps.unwrap_or(current.igst_bps).clamp(0, 10_000);
    if (cgst_bps > 0 || sgst_bps > 0) && igst_bps > 0 {
        return Err(AppError::Validation(
            "CGST/SGST and IGST cannot both be non-zero at the same time".into(),
        ));
    }

    let gst_registration_type = match input.gst_registration_type {
        Some(g) => {
            let norm = g.trim().to_uppercase();
            if !matches!(norm.as_str(), "REGULAR_ITC" | "COMPOSITION" | "UNREGISTERED") {
                return Err(AppError::Validation("Invalid GST registration type".into()));
            }
            if norm != current.gst_registration_type {
                changes += 1;
            }
            norm
        }
        None => current.gst_registration_type,
    };

    let gst_price_mode = match input.gst_price_mode {
        Some(p) => {
            let norm = p.trim().to_uppercase();
            if !matches!(norm.as_str(), "EXCLUSIVE" | "INCLUSIVE") {
                return Err(AppError::Validation("Invalid GST price mode".into()));
            }
            if norm != current.gst_price_mode {
                changes += 1;
            }
            norm
        }
        None => current.gst_price_mode,
    };

    let bank_name = input
        .bank_name
        .map(|s| s.trim().chars().take(120).collect())
        .unwrap_or(current.bank_name);
    let bank_branch = input
        .bank_branch
        .map(|s| s.trim().chars().take(120).collect())
        .unwrap_or(current.bank_branch);
    let bank_account = input
        .bank_account
        .map(|s| s.trim().chars().take(60).collect())
        .unwrap_or(current.bank_account);
    let bank_ifsc = input
        .bank_ifsc
        .map(|s| s.trim().to_uppercase().chars().take(20).collect())
        .unwrap_or(current.bank_ifsc);
    let currency_symbol = input
        .currency_symbol
        .map(|s| s.trim().chars().take(6).collect::<String>())
        .filter(|s| !s.is_empty())
        .unwrap_or(current.currency_symbol);
    let financial_year_start_month = input
        .financial_year_start_month
        .unwrap_or(current.financial_year_start_month)
        .clamp(1, 12);
    let invoice_prefix = input
        .invoice_prefix
        .map(|s| s.trim().chars().take(16).collect())
        .filter(|s: &String| !s.is_empty())
        .unwrap_or(current.invoice_prefix);
    let invoice_next_seq = input
        .invoice_next_seq
        .unwrap_or(current.invoice_next_seq)
        .max(1);
    let logo_attachment_id = match input.logo_attachment_id {
        Some(v) => v,
        None => current.logo_attachment_id,
    };
    let payment_methods = match input.payment_methods {
        Some(methods) => {
            let cleaned: Vec<String> = methods
                .into_iter()
                .map(|m| m.trim().to_lowercase())
                .filter(|m| matches!(m.as_str(), "cash" | "bank" | "upi" | "cheque" | "other"))
                .collect();
            if cleaned.is_empty() {
                current.payment_methods
            } else {
                cleaned
            }
        }
        None => current.payment_methods,
    };
    let pm_json = serde_json::to_string(&payment_methods).unwrap_or_else(|_| "[\"cash\",\"bank\",\"upi\",\"cheque\",\"other\"]".into());
    let report_footer_note = input
        .report_footer_note
        .map(|s| s.trim().chars().take(240).collect())
        .unwrap_or(current.report_footer_note);
    let show_gst_on_reports = input
        .show_gst_on_reports
        .unwrap_or(current.show_gst_on_reports);
    let theme = match input.theme {
        Some(t) => {
            if !matches!(t.as_str(), "light" | "dark" | "system") {
                return Err(AppError::Validation("Invalid theme option".into()));
            }
            t
        }
        None => current.theme,
    };
    let backup_time = input.auto_backup_time.unwrap_or(current.auto_backup_time);
    if backup_time.len() != 5 || chrono::NaiveTime::parse_from_str(&backup_time, "%H:%M").is_err() {
        return Err(AppError::Validation("Choose a valid daily backup time".into()));
    }
    let auto_backup_enabled = input.auto_backup_enabled.unwrap_or(current.auto_backup_enabled);
    let backup_dir = input.backup_dir.map(|s| s.trim().to_string()).unwrap_or(current.backup_dir);
    let backup_retention_days = input
        .backup_retention_days
        .unwrap_or(current.backup_retention_days)
        .clamp(1, 3650);

    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE business_profile SET
            name = ?1, phone = ?2, address = ?3, gst_number = ?4,
            invoice_description = ?5, invoice_terms = ?6,
            cgst_bps = ?7, sgst_bps = ?8, igst_bps = ?9,
            gst_registration_type = ?10, gst_price_mode = ?11,
            bank_name = ?12, bank_branch = ?13, bank_account = ?14, bank_ifsc = ?15,
            currency_symbol = ?16, financial_year_start_month = ?17,
            invoice_prefix = ?18, invoice_next_seq = ?19,
            logo_attachment_id = ?20, payment_methods_json = ?21,
            report_footer_note = ?22, show_gst_on_reports = ?23,
            theme = ?24, auto_backup_enabled = ?25, backup_dir = ?26,
            backup_retention_days = ?27, updated_at = ?28
         WHERE id = 1",
        params![
            name,
            phone,
            address,
            gst_number,
            invoice_description,
            invoice_terms,
            cgst_bps,
            sgst_bps,
            igst_bps,
            gst_registration_type,
            gst_price_mode,
            bank_name,
            bank_branch,
            bank_account,
            bank_ifsc,
            currency_symbol,
            financial_year_start_month,
            invoice_prefix,
            invoice_next_seq,
            logo_attachment_id,
            pm_json,
            report_footer_note,
            i64::from(show_gst_on_reports),
            theme,
            i64::from(auto_backup_enabled),
            backup_dir,
            backup_retention_days,
            now,
        ],
    )?;
    if changes > 0 {
        tx.execute(
            "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
             VALUES ('BUSINESS_PROFILE_UPDATED', 'business_profile', '1', ?1, ?2)",
            params![format!("{{\"changes\":{}}}", changes), now],
        )?;
    }
    tx.execute("INSERT OR REPLACE INTO app_metadata(key,value) VALUES ('daily_backup_time',?1)", [&backup_time])?;
    tx.commit()?;
    Ok((get_business_profile(conn)?, changes))
}
