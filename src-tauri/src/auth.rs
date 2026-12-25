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
use zeroize::{Zeroize, Zeroizing};

/// Salted Argon2id PHC hash for first-run provisioning (m=19456, t=2, p=1).
/// Plaintext initial credentials are never embedded in source, config, Git, or binaries.
pub const DEFAULT_BOOTSTRAP_ARGON2_HASH: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$5VFZpm2n1otNosV6w79q+Q$6QSO9S1fXRTUNcek39lgesGI86O/jngyty5yg6cpX7w";

// Older profiles can still hold the original four-digit PIN after a prior rotation.
const LEGACY_BOOTSTRAP_PIN_HASH: &str =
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
    // Earlier releases allowed the default PIN to be selected again after rotation.
    let must_change = must_change != 0
        || (ok && verify_password(&password, if password.len() == 4 {
            LEGACY_BOOTSTRAP_PIN_HASH
        } else {
            DEFAULT_BOOTSTRAP_ARGON2_HASH
        })?);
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

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE auth_account SET failed_attempts = 0, locked_until = NULL, last_login_at = ?1, updated_at = ?1,
         must_change_password = ?3 WHERE id = ?2",
        params![now_str, account_id, must_change],
    )?;
    tx.execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", [&now_str])?;
    tx.execute(
        "INSERT INTO auth_sessions (token_hash, account_id, created_at, expires_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?3)",
        params![token_hash, account_id, now_str, expires_at],
    )?;
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('LOGIN_SUCCESS', 'auth_account', ?1, '{}', ?2)",
        params![account_id, now_str],
    )?;
    tx.commit()?;

    Ok(AuthSessionInfo {
        token,
        username: db_username,
        must_change_password: must_change,
        expires_at,
    })
}

pub fn require_session(conn: &Connection, token: &str) -> AppResult<String> {
    require_session_with_activity(conn, token, true)
}

pub(crate) fn require_read_session(conn: &Connection, token: &str) -> AppResult<String> {
    require_session_with_activity(conn, token, false)
}

fn require_session_with_activity(conn: &Connection, token: &str, touch: bool) -> AppResult<String> {
    let session = validate_session_with_activity(conn, token, touch)?;
    if session.must_change_password {
        return Err(AppError::Forbidden("Replace the temporary password before continuing".into()));
    }
    Ok(session.account_id)
}

struct ValidatedSession {
    account_id: String,
    username: String,
    must_change_password: bool,
}

// Limited sessions can inspect their status and change the initial credential only.
fn validate_session(conn: &Connection, token: &str) -> AppResult<ValidatedSession> {
    validate_session_with_activity(conn, token, true)
}

fn validate_session_with_activity(
    conn: &Connection,
    token: &str,
    touch: bool,
) -> AppResult<ValidatedSession> {
    if token.trim().is_empty() {
        return Err(AppError::Unauthorized);
    }
    let token_hash = hash_session_token(token.trim());
    let now = Utc::now();
    let now_str = now.to_rfc3339();

    let row: Option<(ValidatedSession, String)> = conn
        .query_row(
            "SELECT s.account_id, a.username, a.must_change_password, s.expires_at
             FROM auth_sessions s
             JOIN auth_account a ON a.id = s.account_id
             WHERE s.token_hash = ?1",
            [&token_hash],
            |r| Ok((ValidatedSession {
                account_id: r.get(0)?,
                username: r.get(1)?,
                must_change_password: r.get(2)?,
            }, r.get(3)?)),
        )
        .optional()?;

    let Some((session, expires_at)) = row else {
        return Err(AppError::Unauthorized);
    };

    let exp_dt = DateTime::parse_from_rfc3339(&expires_at)
        .map_err(|_| AppError::Unauthorized)?
        .with_timezone(&Utc);
    if exp_dt <= now {
        if touch {
            conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [&token_hash])?;
        }
        return Err(AppError::Unauthorized);
    }

    if touch {
        conn.execute(
            "UPDATE auth_sessions SET last_seen_at = ?1 WHERE token_hash = ?2",
            params![now_str, token_hash],
        )?;
    }

    Ok(session)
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
    let session = match token.map(|token| validate_session(conn, token)) {
        Some(Ok(session)) => Some(session),
        Some(Err(AppError::Unauthorized)) | None => None,
        Some(Err(error)) => return Err(error),
    };

    Ok(AuthStatusResponse {
        authenticated: session.is_some(),
        must_change_password: session.as_ref().is_some_and(|s| s.must_change_password),
        username: session.map(|s| s.username),
        db_integrity_ok,
        db_integrity_error,
        startup_warnings,
        can_cloud_recover_on_login: false,
    })
}

pub fn change_password(
    conn: &Connection,
    token: &str,
    current_password: String,
    new_password: String,
) -> AppResult<()> {
    let current_password = Zeroizing::new(current_password);
    let new_password = Zeroizing::new(new_password);
    let session = validate_session(conn, token)?;
    let account_id = &session.account_id;
    if new_password.len() < 6 {
        return Err(AppError::Validation(
            "New password must be at least 6 characters".into(),
        ));
    }
    if current_password == new_password {
        return Err(AppError::Validation(
            "New password must differ from current password".into(),
        ));
    }

    let (existing_hash, failed_attempts, locked_until): (String, i64, Option<String>) = conn
        .query_row(
            "SELECT password_hash, failed_attempts, locked_until FROM auth_account WHERE id = ?1",
            [account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    let now = Utc::now();
    if let Some(ref locked_str) = locked_until {
        if let Ok(lock_dt) = DateTime::parse_from_rfc3339(locked_str) {
            if lock_dt.with_timezone(&Utc) > now {
                return Err(AppError::AccountLocked {
                    until: locked_str.clone(),
                });
            }
        }
    }

    let valid = verify_password(&current_password, &existing_hash)?;
    if !valid {
        let lock_until = record_failed_password_attempt(
            conn,
            account_id,
            failed_attempts,
            now,
            "PASSWORD_CHANGE_FAILED",
        )?;
        if let Some(until) = lock_until {
            return Err(AppError::AccountLocked { until });
        }
        return Err(AppError::Validation("Current password is incorrect".into()));
    }

    if verify_password(&new_password, DEFAULT_BOOTSTRAP_ARGON2_HASH)? {
        return Err(AppError::Validation("The temporary password cannot be reused".into()));
    }
    let new_hash = hash_password(&new_password)?;
    let now_str = now.to_rfc3339();

    let hash = hash_session_token(token.trim());
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE auth_account
         SET password_hash = ?1, must_change_password = 0, failed_attempts = 0, locked_until = NULL, updated_at = ?2
         WHERE id = ?3",
        params![new_hash, now_str, account_id],
    )?;
    // Initial PIN replacement must never promote a session issued using the default PIN.
    tx.execute(
        "DELETE FROM auth_sessions WHERE account_id = ?1 AND (?2 OR token_hash != ?3)",
        params![account_id, session.must_change_password, hash],
    )?;
    tx.execute(
        "INSERT INTO audit_log (action, entity_type, entity_id, details_json, created_at)
         VALUES ('PASSWORD_CHANGED', 'auth_account', ?1, '{}', ?2)",
        params![account_id, now_str],
    )?;
    tx.commit()?;
    Ok(())
}

/// Verifies the active account's PIN/password with existing lockout & rate-limit enforcement.
pub fn verify_account_password(
    conn: &Connection,
    account_id: &str,
    mut password: String,
) -> AppResult<()> {
    if password.is_empty() {
        return Err(AppError::Validation("Current PIN / password is required".into()));
    }
    let (existing_hash, failed_attempts, locked_until): (String, i64, Option<String>) = conn
        .query_row(
            "SELECT password_hash, failed_attempts, locked_until FROM auth_account WHERE id = ?1",
            [account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

    let now = Utc::now();
    if let Some(ref locked_str) = locked_until {
        if let Ok(lock_dt) = DateTime::parse_from_rfc3339(locked_str) {
            if lock_dt.with_timezone(&Utc) > now {
                password.zeroize();
                return Err(AppError::AccountLocked {
                    until: locked_str.clone(),
                });
            }
        }
    }

    let valid = verify_password(&password, &existing_hash)?;
    password.zeroize();
    if !valid {
        let lock_until = record_failed_password_attempt(
            conn,
            account_id,
            failed_attempts,
            now,
            "RESTORE_PIN_FAILED",
        )?;
        if let Some(until) = lock_until {
            return Err(AppError::AccountLocked { until });
        }
        return Err(AppError::Validation("Incorrect PIN / password".into()));
    }

    if failed_attempts != 0 || locked_until.is_some() {
        conn.execute(
            "UPDATE auth_account SET failed_attempts = 0, locked_until = NULL, updated_at = ?1 WHERE id = ?2",
            params![now.to_rfc3339(), account_id],
        )?;
    }
    Ok(())
}
