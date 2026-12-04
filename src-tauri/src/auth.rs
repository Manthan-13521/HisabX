use crate::error::{AppError, AppResult};
use crate::models::{AuthSessionInfo, AuthStatusResponse};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

/// Salted Argon2id PHC hash for first-run provisioning (m=19456, t=2, p=1).
/// Plaintext initial credentials are never embedded in source, config, Git, or binaries.
pub const DEFAULT_BOOTSTRAP_ARGON2_HASH: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$wyLTyQmmfIBZXhrYoW2IiA$r3nRW6b2dCYU76XxvC99xO7q624oUh4+rcNu45QB0as";

const MAX_FAILED_ATTEMPTS: i64 = 5;
const SESSION_TTL_HOURS: i64 = 24;

fn argon2_instance() -> AppResult<Argon2<'static>> {
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AppError::Internal(format!("Invalid Argon2 params: {e}")))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

pub fn hash_password(password: &str) -> AppResult<String> {
    if password.is_empty() {
        return Err(AppError::Validation("Password cannot be empty".into()));
    }
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = argon2_instance()?;
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hashing failed: {e}")))?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, phc_hash: &str) -> AppResult<bool> {
    let parsed = PasswordHash::new(phc_hash)
        .map_err(|e| AppError::Internal(format!("Corrupted password hash: {e}")))?;
    let argon2 = argon2_instance()?;
    Ok(argon2.verify_password(password.as_bytes(), &parsed).is_ok())
}

pub fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = hex::encode(bytes);
    bytes.zeroize();
    token
}

fn record_failed_password_attempt(
    conn: &Connection,
    account_id: &str,
    failed_attempts: i64,
    now: DateTime<Utc>,
    audit_action: &str,
) -> AppResult<Option<String>> {
    let new_attempts = failed_attempts + 1;
    let lock_until = if new_attempts >= MAX_FAILED_ATTEMPTS {
        let secs = match new_attempts {
            5..=9 => 60,
            10..=14 => 300,
            _ => 900,
        };
        Some((now + Duration::seconds(secs)).to_rfc3339())
    } else {
        None
    };
    conn.execute(
        "UPDATE auth_account SET failed_attempts = ?1, locked_until = ?2, updated_at = ?3 WHERE id = ?4",
        params![new_attempts, lock_until, now.to_rfc3339(), account_id],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES (?1, 'auth_account', ?2, ?3, ?4)",
        params![
            audit_action,
            account_id,
            format!("{{\"attempts\":{}}}", new_attempts),
            now.to_rfc3339()
        ],
    )?;
    Ok(lock_until)
}

pub fn login(
    conn: &Connection,
    username: &str,
    mut password: String,
) -> AppResult<AuthSessionInfo> {
    let trimmed_user = username.trim();
    if trimmed_user.is_empty() || password.is_empty() {
        password.zeroize();
        return Err(AppError::Validation(
            "Username and password are required".into(),
        ));
    }

    let row: Option<(String, String, String, i64, i64, Option<String>)> = conn
        .query_row(
            "SELECT id, username, password_hash, must_change_password, failed_attempts, locked_until
             FROM auth_account WHERE username = ?1",
            [trimmed_user],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;

    let Some((account_id, db_username, password_hash, must_change, failed_attempts, locked_until)) =
        row
    else {
        // Equalize timing with valid-username password verification
        let _ = verify_password(&password, DEFAULT_BOOTSTRAP_ARGON2_HASH);
        password.zeroize();
        return Err(AppError::Unauthorized);
    };

    let now = Utc::now();
    if let Some(ref until_str) = locked_until {
        if let Ok(until_dt) = DateTime::parse_from_rfc3339(until_str) {
            if until_dt.with_timezone(&Utc) > now {
                password.zeroize();
                return Err(AppError::AccountLocked {
                    until: until_str.clone(),
                });
            }
        }
    }

    let ok = verify_password(&password, &password_hash)?;
    password.zeroize();

    if !ok {
        let lock_until =
            record_failed_password_attempt(conn, &account_id, failed_attempts, now, "LOGIN_FAILED")?;
        if let Some(until) = lock_until {
            return Err(AppError::AccountLocked { until });
        }
        return Err(AppError::Unauthorized);
    }

    // Reset lockout & create secure session
    let token = generate_session_token();
    let token_hash = hash_session_token(&token);
    let expires_at = (now + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
    let now_str = now.to_rfc3339();

    conn.execute(
        "UPDATE auth_account SET failed_attempts = 0, locked_until = NULL, last_login_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now_str, account_id],
    )?;
    conn.execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", [&now_str])?;
    conn.execute(
        "INSERT INTO auth_sessions (token_hash, account_id, created_at, expires_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?3)",
        params![token_hash, account_id, now_str, expires_at],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('LOGIN_SUCCESS', 'auth_account', ?1, '{}', ?2)",
        params![account_id, now_str],
    )?;

    Ok(AuthSessionInfo {
        token,
        username: db_username,
        must_change_password: must_change != 0,
        expires_at,
    })
}

pub fn require_session(conn: &Connection, token: &str) -> AppResult<String> {
    if token.trim().is_empty() {
        return Err(AppError::Unauthorized);
    }
    let token_hash = hash_session_token(token.trim());
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT s.account_id, s.expires_at
             FROM auth_sessions s
             WHERE s.token_hash = ?1",
            [&token_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let Some((account_id, expires_at)) = row else {
        return Err(AppError::Unauthorized);
    };

    let exp_dt = DateTime::parse_from_rfc3339(&expires_at)
        .map_err(|_| AppError::Unauthorized)?
        .with_timezone(&Utc);
    if exp_dt <= now {
        conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [&token_hash])?;
        return Err(AppError::Unauthorized);
    }

    conn.execute(
        "UPDATE auth_sessions SET last_seen_at = ?1 WHERE token_hash = ?2",
        params![now_str, token_hash],
    )?;

    Ok(account_id)
}

pub fn logout(conn: &Connection, token: &str) -> AppResult<()> {
    if !token.trim().is_empty() {
        let token_hash = hash_session_token(token.trim());
        conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [&token_hash])?;
    }
    Ok(())
}

pub fn auth_status(
    conn: &Connection,
    token: Option<&str>,
    db_integrity_ok: bool,
    db_integrity_error: Option<String>,
    startup_warnings: Vec<String>,
) -> AppResult<AuthStatusResponse> {
    let mut authenticated = false;
    let mut username = None;
    let mut must_change_password = false;

    if let Some(tok) = token {
        if let Ok(account_id) = require_session(conn, tok) {
            let row: Option<(String, i64)> = conn
                .query_row(
                    "SELECT username, must_change_password FROM auth_account WHERE id = ?1",
                    [&account_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((u, must_change)) = row {
                authenticated = true;
                username = Some(u);
                must_change_password = must_change != 0;
            }
        }
    }

    Ok(AuthStatusResponse {
        authenticated,
        username,
        must_change_password,
        db_integrity_ok,
        db_integrity_error,
        startup_warnings,
    })
}

pub fn change_password(
    conn: &Connection,
    token: &str,
    mut current_password: String,
    mut new_password: String,
) -> AppResult<()> {
    let account_id = require_session(conn, token)?;
    if new_password.len() < 6 {
        current_password.zeroize();
        new_password.zeroize();
        return Err(AppError::Validation(
            "New password must be at least 6 characters".into(),
        ));
    }
    if current_password == new_password {
        current_password.zeroize();
        new_password.zeroize();
        return Err(AppError::Validation(
            "New password must differ from current password".into(),
        ));
    }

    let (existing_hash, failed_attempts, locked_until): (String, i64, Option<String>) = conn
        .query_row(
            "SELECT password_hash, failed_attempts, locked_until FROM auth_account WHERE id = ?1",
            [&account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    let now = Utc::now();
    if let Some(ref locked_str) = locked_until {
        if let Ok(lock_dt) = DateTime::parse_from_rfc3339(locked_str) {
            if lock_dt.with_timezone(&Utc) > now {
                current_password.zeroize();
                new_password.zeroize();
                return Err(AppError::AccountLocked {
                    until: locked_str.clone(),
                });
            }
        }
    }

    let valid = verify_password(&current_password, &existing_hash)?;
    current_password.zeroize();
    if !valid {
        new_password.zeroize();
        let lock_until = record_failed_password_attempt(
            conn,
            &account_id,
            failed_attempts,
            now,
            "PASSWORD_CHANGE_FAILED",
        )?;
        if let Some(until) = lock_until {
            return Err(AppError::AccountLocked { until });
        }
        return Err(AppError::Validation("Current password is incorrect".into()));
    }

    let new_hash = hash_password(&new_password)?;
    new_password.zeroize();
    let now_str = now.to_rfc3339();

    let hash = hash_session_token(token.trim());
    conn.execute(
        "UPDATE auth_account
         SET password_hash = ?1, must_change_password = 0, failed_attempts = 0, locked_until = NULL, updated_at = ?2
         WHERE id = ?3",
        params![new_hash, now_str, account_id],
    )?;
    // Revoke any older UI sessions AND all CLI agent sessions on password change
    conn.execute(
        "DELETE FROM auth_sessions WHERE account_id = ?1 AND token_hash != ?2",
        params![account_id, hash],
    )?;
    conn.execute(
        "UPDATE agent_sessions SET revoked_at = ?1 WHERE account_id = ?2 AND revoked_at IS NULL",
        params![now_str, account_id],
    )?;
    conn.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('PASSWORD_CHANGED', 'auth_account', ?1, '{}', ?2)",
        params![account_id, now_str],
    )?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// V1.1 SCOPED AGENT SESSIONS & OWNER-ONLY APPROVAL BOUNDARY
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionInfo {
    pub token: String,
    pub username: String,
    pub scope: String,
    pub agent_source: String,
    pub expires_at: String,
    pub must_change_password: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionView {
    pub token_prefix: String,
    pub agent_source: String,
    pub scope: String,
    pub created_at: String,
    pub expires_at: String,
    pub last_seen_at: String,
}

pub fn agent_login(
    conn: &Connection,
    username: &str,
    mut password: String,
    scope: &str,
    agent_source: &str,
) -> AppResult<AgentSessionInfo> {
    let norm_scope = scope.trim().to_lowercase();
    if !matches!(norm_scope.as_str(), "read" | "propose") {
        password.zeroize();
        return Err(AppError::Validation(
            "Agent scope must be 'read' or 'propose'. AI agents never receive 'approve' scope.".into(),
        ));
    }
    let clean_source: String = agent_source
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(40)
        .collect();
    let clean_source = if clean_source.is_empty() {
        "cli".to_string()
    } else {
        clean_source
    };

    // Re-use exact owner credential validation, lockout & password verification logic!
    // Create an ephemeral check via login, then swap UI auth_session into a scoped agent_session
    let ui_sess = login(conn, username, password)?;
    let ui_hash = hash_session_token(&ui_sess.token);
    let account_id: String = conn.query_row(
        "SELECT account_id FROM auth_sessions WHERE token_hash = ?1",
        [&ui_hash],
        |r| r.get(0),
    )?;
    conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [&ui_hash])?;

    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let expires_at = (now + Duration::hours(4)).to_rfc3339(); // short 4h expiring agent session
    let token = generate_session_token();
    let token_hash = hash_session_token(&token);

    conn.execute("DELETE FROM agent_sessions WHERE expires_at <= ?1", [&now_str])?;
    conn.execute(
        "INSERT INTO agent_sessions (token_hash, account_id, agent_source, scope, created_at, expires_at, last_seen_at, revoked_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, NULL)",
        params![token_hash, account_id, clean_source, norm_scope, now_str, expires_at],
    )?;

    Ok(AgentSessionInfo {
        token,
        username: ui_sess.username,
        scope: norm_scope,
        agent_source: clean_source,
        expires_at,
        must_change_password: ui_sess.must_change_password,
    })
}

/// Validates a scoped `agent_sessions` token OR an interactive `auth_sessions` owner token.
/// Returns `(account_id, scope, agent_source)`.
pub fn require_agent_session(
    conn: &Connection,
    token: &str,
    required_scope: &str,
) -> AppResult<(String, String, String)> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(AppError::Unauthorized);
    }
    let token_hash = hash_session_token(trimmed);
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    // 1. Check scoped agent_sessions
    let row: Option<(String, String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT account_id, agent_source, scope, expires_at, revoked_at
             FROM agent_sessions WHERE token_hash = ?1",
            [&token_hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    if let Some((account_id, source, scope, expires_at, revoked_at)) = row {
        if revoked_at.is_some() {
            return Err(AppError::Unauthorized);
        }
        let exp_dt = DateTime::parse_from_rfc3339(&expires_at)
            .map_err(|_| AppError::Unauthorized)?
            .with_timezone(&Utc);
        if exp_dt <= now {
            conn.execute("DELETE FROM agent_sessions WHERE token_hash = ?1", [&token_hash])?;
            return Err(AppError::Expired("Agent session expired. Re-authenticate via `aquasync-agent auth login`.".into()));
        }
        if required_scope == "propose" && scope != "propose" {
            return Err(AppError::Forbidden(
                "Session has 'read' scope only; 'propose' scope required.".into(),
            ));
        }
        conn.execute(
            "UPDATE agent_sessions SET last_seen_at = ?1 WHERE token_hash = ?2",
            params![now_str, token_hash],
        )?;
        return Ok((account_id, scope, source));
    }

    // 2. Fallback: valid interactive owner desktop session
    if let Ok(account_id) = require_session(conn, trimmed) {
        return Ok((account_id, "owner".to_string(), "desktop-ui".to_string()));
    }

    Err(AppError::Unauthorized)
}

/// Strictly accepts ONLY an interactive desktop owner `auth_sessions` token.
/// Scoped AI/CLI `agent_sessions` tokens are ALWAYS rejected with Forbidden!
pub fn require_owner_approval_session(conn: &Connection, token: &str) -> AppResult<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(AppError::Unauthorized);
    }
    let token_hash = hash_session_token(trimmed);
    let is_agent: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM agent_sessions WHERE token_hash = ?1",
        [&token_hash],
        |r| r.get(0),
    )?;
    if is_agent {
        return Err(AppError::Forbidden(
            "AI/CLI agent sessions cannot approve or verify proposals. Approval must occur inside the authenticated AquaSync desktop app.".into(),
        ));
    }
    require_session(conn, trimmed)
}

pub fn agent_logout(conn: &Connection, token: &str) -> AppResult<()> {
    let trimmed = token.trim();
    if !trimmed.is_empty() {
        let token_hash = hash_session_token(trimmed);
        let now_str = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE agent_sessions SET revoked_at = ?1 WHERE token_hash = ?2",
            params![now_str, token_hash],
        )?;
    }
    Ok(())
}

pub fn list_active_agent_sessions(conn: &Connection) -> AppResult<Vec<AgentSessionView>> {
    let now_str = Utc::now().to_rfc3339();
    let mut stmt = conn.prepare(
        "SELECT substr(token_hash, 1, 10), agent_source, scope, created_at, expires_at, last_seen_at
         FROM agent_sessions
         WHERE revoked_at IS NULL AND expires_at > ?1
         ORDER BY created_at DESC LIMIT 50",
    )?;
    let rows = stmt
        .query_map([&now_str], |r| {
            Ok(AgentSessionView {
                token_prefix: r.get(0)?,
                agent_source: r.get(1)?,
                scope: r.get(2)?,
                created_at: r.get(3)?,
                expires_at: r.get(4)?,
                last_seen_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn revoke_all_agent_sessions(conn: &Connection) -> AppResult<usize> {
    let now_str = Utc::now().to_rfc3339();
    let count = conn.execute(
        "UPDATE agent_sessions SET revoked_at = ?1 WHERE revoked_at IS NULL",
        [&now_str],
    )?;
    Ok(count)
}
