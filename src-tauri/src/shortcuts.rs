//! Keyboard shortcut binding persistence & validation for V1.1.

use crate::error::{AppError, AppResult};
use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBinding {
    pub action_id: String,
    pub label: String,
    pub category: String,
    pub keys: String,
    pub default_keys: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateShortcutInput {
    pub action_id: String,
    pub keys: String,
}

pub const DEFAULT_SHORTCUTS: &[(&str, &str, &str, &str)] = &[
    ("help", "Shortcut Help", "General", "F1"),
    ("focus_date", "Transaction Date Field", "Data Entry", "F2"),
    ("customer_search", "Customer Search", "Navigation", "F3"),
    ("new_sale", "New Sale", "Data Entry", "F4"),
    ("new_payment", "New Payment", "Data Entry", "F5"),
    ("new_purchase", "Incoming Product / Purchase", "Data Entry", "F6"),
    ("new_customer", "New Customer", "Data Entry", "F7"),
    ("stock_entry", "Stock Entry", "Data Entry", "F8"),
    ("labour_entry", "Labour Entry", "Data Entry", "F9"),
    ("invoice", "GST Invoice", "Navigation", "F10"),
    ("dashboard", "Dashboard", "Navigation", "F11"),
    ("calculator", "Calculator", "General", "F12"),
    ("save_form", "Save Current Manual Form", "Form Actions", "Ctrl+S"),
    ("search_current", "Search Current Module", "Form Actions", "Ctrl+F"),
    ("print_report", "Print Current Report", "Form Actions", "Ctrl+P"),
    ("new_record", "New Record in Current Module", "Form Actions", "Ctrl+N"),
    ("quick_nav", "Quick Navigation Palette", "Navigation", "Ctrl+K"),
    ("cancel_modal", "Close / Cancel", "General", "Escape"),
];

pub fn get_shortcuts(conn: &Connection) -> AppResult<Vec<ShortcutBinding>> {
    let mut stmt = conn.prepare("SELECT action_id, keys FROM keyboard_shortcuts")?;
    let overrides: std::collections::HashMap<String, String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<std::collections::HashMap<_, _>, _>>()?;

    Ok(DEFAULT_SHORTCUTS
        .iter()
        .map(|(id, label, category, def_keys)| ShortcutBinding {
            action_id: (*id).to_string(),
            label: (*label).to_string(),
            category: (*category).to_string(),
            keys: overrides
                .get(*id)
                .cloned()
                .unwrap_or_else(|| (*def_keys).to_string()),
            default_keys: (*def_keys).to_string(),
        })
        .collect())
}

pub fn normalize_shortcut_chord(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err(AppError::Validation(
            "Shortcut chord must be between 1 and 32 characters".into(),
        ));
    }
    let parts: Vec<String> = trimmed
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|p| match p.to_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "esc" | "escape" => "Escape".to_string(),
            s if s.starts_with('f') && s[1..].parse::<u8>().ok().is_some_and(|n| (1..=12).contains(&n)) => {
                s.to_uppercase()
            }
            s if s.len() == 1 => s.to_uppercase(),
            other => other.to_string(),
        })
        .collect();

    if parts.is_empty() {
        return Err(AppError::Validation("Invalid shortcut key combination".into()));
    }
    Ok(parts.join("+"))
}

pub fn save_shortcuts(
    conn: &mut Connection,
    updates: Vec<UpdateShortcutInput>,
) -> AppResult<Vec<ShortcutBinding>> {
    let valid_ids: HashSet<&str> = DEFAULT_SHORTCUTS.iter().map(|(id, _, _, _)| *id).collect();
    let mut normalized: Vec<(String, String)> = Vec::with_capacity(updates.len());
    for u in updates {
        if !valid_ids.contains(u.action_id.as_str()) {
            return Err(AppError::Validation(format!(
                "Unknown shortcut action '{}'",
                u.action_id
            )));
        }
        if u.action_id == "cancel_modal" {
            normalized.push((u.action_id, "Escape".to_string()));
            continue;
        }
        let chord = normalize_shortcut_chord(&u.keys)?;
        normalized.push((u.action_id, chord));
    }

    // Check duplicate key assignments across merged effective bindings
    let mut merged: std::collections::HashMap<String, String> = DEFAULT_SHORTCUTS
        .iter()
        .map(|(id, _, _, def_k)| ((*id).to_string(), (*def_k).to_string()))
        .collect();
    for (id, k) in &normalized {
        merged.insert(id.clone(), k.clone());
    }
    let mut seen_chords: HashSet<String> = HashSet::new();
    for (id, k) in &merged {
        let low = k.to_lowercase();
        if !seen_chords.insert(low) {
            return Err(AppError::Conflict(format!(
                "Duplicate shortcut key '{}' assigned to '{}'",
                k, id
            )));
        }
    }

    let now_str = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;
    for (id, chord) in normalized {
        tx.execute(
            "INSERT INTO keyboard_shortcuts (action_id, keys, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(action_id) DO UPDATE SET keys = excluded.keys, updated_at = excluded.updated_at",
            params![id, chord, now_str],
        )?;
    }
    tx.commit()?;
    get_shortcuts(conn)
}

pub fn reset_shortcuts(conn: &Connection) -> AppResult<Vec<ShortcutBinding>> {
    conn.execute("DELETE FROM keyboard_shortcuts", [])?;
    get_shortcuts(conn)
}
