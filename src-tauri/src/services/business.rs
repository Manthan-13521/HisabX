use crate::error::{AppError, AppResult};
use crate::models::{BusinessProfile, UpdateBusinessProfileInput};
use crate::services::validate_gst_number;
use chrono::Utc;
use rusqlite::{params, Connection};

pub fn get_business_profile(conn: &Connection) -> AppResult<BusinessProfile> {
    conn.query_row(
        "SELECT business_id, name, slug, phone, address, gst_number,
                invoice_description, cgst_bps, sgst_bps, igst_bps,
                bank_name, bank_branch, bank_account, bank_ifsc,
                theme, auto_backup_enabled, backup_dir, backup_retention_days,
                last_auto_backup_at,
                inventory_valuation_method, allow_negative_stock,
                gst_registration_type, gst_price_mode,
                financial_year_start_month, invoice_next_seq, invoice_prefix
         FROM business_profile WHERE id = 1",
        [],
        |r| {
            Ok(BusinessProfile {
                business_id: r.get(0)?,
                name: r.get(1)?,
                slug: r.get(2)?,
                phone: r.get(3)?,
                address: r.get(4)?,
                gst_number: r.get(5)?,
                invoice_description: r.get(6)?,
                cgst_bps: r.get(7)?,
                sgst_bps: r.get(8)?,
                igst_bps: r.get(9)?,
                bank_name: r.get(10)?,
                bank_branch: r.get(11)?,
                bank_account: r.get(12)?,
                bank_ifsc: r.get(13)?,
                theme: r.get(14)?,
                auto_backup_enabled: r.get::<_, i64>(15)? != 0,
                backup_dir: r.get(16)?,
                backup_retention_days: r.get(17)?,
                last_auto_backup_at: r.get(18)?,
                inventory_valuation_method: r.get(19)?,
                allow_negative_stock: r.get::<_, i64>(20)? != 0,
                gst_registration_type: r.get(21)?,
                gst_price_mode: r.get(22)?,
                financial_year_start_month: r.get(23)?,
                invoice_next_seq: r.get(24)?,
                invoice_prefix: r.get(25)?,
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
                return Err(AppError::Validation(
                    "Business name cannot exceed 200 characters".into(),
                ));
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
                return Err(AppError::Validation(
                    "Phone number cannot exceed 20 characters".into(),
                ));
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
                return Err(AppError::Validation(
                    "Address cannot exceed 500 characters".into(),
                ));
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
    let cgst_bps = input.cgst_bps.unwrap_or(current.cgst_bps).clamp(0, 10_000);
    let sgst_bps = input.sgst_bps.unwrap_or(current.sgst_bps).clamp(0, 10_000);
    let igst_bps = input.igst_bps.unwrap_or(current.igst_bps).clamp(0, 10_000);
    if (cgst_bps > 0 || sgst_bps > 0) && igst_bps > 0 {
        return Err(AppError::Validation(
            "CGST/SGST and IGST cannot both be non-zero at the same time".into(),
        ));
    }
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
    let theme = match input.theme {
        Some(t) => {
            if !matches!(t.as_str(), "light" | "dark" | "system") {
                return Err(AppError::Validation("Invalid theme option".into()));
            }
            t
        }
        None => current.theme,
    };
    let auto_backup_enabled = input
        .auto_backup_enabled
        .unwrap_or(current.auto_backup_enabled);
    let backup_dir = input
        .backup_dir
        .map(|s| s.trim().to_string())
        .unwrap_or(current.backup_dir);
    let backup_retention_days = input
        .backup_retention_days
        .unwrap_or(current.backup_retention_days)
        .clamp(1, 3650);

    let inventory_valuation_method = match input.inventory_valuation_method {
        Some(m) => {
            let norm = m.trim().to_uppercase();
            if !matches!(norm.as_str(), "WEIGHTED_AVG" | "FIFO") {
                return Err(AppError::Validation(
                    "Valuation method must be WEIGHTED_AVG or FIFO".into(),
                ));
            }
            if norm != current.inventory_valuation_method {
                changes += 1;
            }
            norm
        }
        None => current.inventory_valuation_method,
    };
    let allow_negative_stock = input
        .allow_negative_stock
        .unwrap_or(current.allow_negative_stock);
    let gst_registration_type = match input.gst_registration_type {
        Some(g) => {
            let norm = g.trim().to_uppercase();
            if !matches!(
                norm.as_str(),
                "PENDING_CONFIRMATION" | "REGULAR_ITC" | "COMPOSITION" | "UNREGISTERED"
            ) {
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
            if !matches!(
                norm.as_str(),
                "PENDING_CONFIRMATION" | "EXCLUSIVE" | "INCLUSIVE"
            ) {
                return Err(AppError::Validation("Invalid GST price mode".into()));
            }
            if norm != current.gst_price_mode {
                changes += 1;
            }
            norm
        }
        None => current.gst_price_mode,
    };
    let financial_year_start_month = input
        .financial_year_start_month
        .unwrap_or(current.financial_year_start_month)
        .clamp(1, 12);
    let invoice_prefix = input
        .invoice_prefix
        .map(|s| s.trim().chars().take(16).collect())
        .filter(|s: &String| !s.is_empty())
        .unwrap_or(current.invoice_prefix);

    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE business_profile SET
            name = ?1, phone = ?2, address = ?3, gst_number = ?4,
            invoice_description = ?5, cgst_bps = ?6, sgst_bps = ?7, igst_bps = ?8,
            bank_name = ?9, bank_branch = ?10, bank_account = ?11, bank_ifsc = ?12,
            theme = ?13, auto_backup_enabled = ?14, backup_dir = ?15,
            backup_retention_days = ?16,
            inventory_valuation_method = ?17, allow_negative_stock = ?18,
            gst_registration_type = ?19, gst_price_mode = ?20,
            financial_year_start_month = ?21, invoice_prefix = ?22,
            updated_at = ?23
         WHERE id = 1",
        params![
            name,
            phone,
            address,
            gst_number,
            invoice_description,
            cgst_bps,
            sgst_bps,
            igst_bps,
            bank_name,
            bank_branch,
            bank_account,
            bank_ifsc,
            theme,
            if auto_backup_enabled { 1 } else { 0 },
            backup_dir,
            backup_retention_days,
            inventory_valuation_method,
            if allow_negative_stock { 1 } else { 0 },
            gst_registration_type,
            gst_price_mode,
            financial_year_start_month,
            invoice_prefix,
            now
        ],
    )?;

    if changes > 0 {
        tx.execute(
            "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
             VALUES ('BUSINESS_PROFILE_UPDATED', 'business_profile', '1', ?1, ?2)",
            params![format!("{{\"changes\":{}}}", changes), now],
        )?;
    }
    tx.commit()?;

    let updated = get_business_profile(conn)?;
    Ok((updated, changes))
}
