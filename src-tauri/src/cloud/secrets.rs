//! OS Credential Storage abstraction for sensitive cloud backup secrets.
//! Production uses `keyring` (macOS Keychain / Windows Credential Manager).
//! Tests inject `MemorySecretStore` so OS keychains are never modified.

use crate::error::{AppError, AppResult};
use std::collections::HashMap;
use std::sync::Mutex;

const SERVICE_NAME: &str = "com.hisab.business.cloud";

pub const SECRET_GOOGLE_TOKENS: &str = "google_oauth_tokens";
pub const SECRET_GOOGLE_CLIENT_SECRET: &str = "google_client_secret";
pub const SECRET_R2_ACCESS_KEY_ID: &str = "r2_access_key_id";
pub const SECRET_R2_SECRET_ACCESS_KEY: &str = "r2_secret_access_key";
pub const SECRET_RECOVERY_PASSWORD: &str = "cloud_recovery_password";

pub trait SecretStore: Send + Sync {
    fn get_secret(&self, key: &str) -> AppResult<Option<String>>;
    fn set_secret(&self, key: &str, value: &str) -> AppResult<()>;
    fn delete_secret(&self, key: &str) -> AppResult<()>;
}

#[derive(Debug, Default)]
pub struct OsKeyringStore {
    namespace: String,
}

impl OsKeyringStore {
    pub fn new(namespace: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
        }
    }

    fn scoped_user(&self, key: &str) -> String {
        if self.namespace.trim().is_empty() {
            key.to_string()
        } else {
            format!("{}:{}", self.namespace, key)
        }
    }
}

impl SecretStore for OsKeyringStore {
    fn get_secret(&self, key: &str) -> AppResult<Option<String>> {
        let entry = keyring::Entry::new(SERVICE_NAME, &self.scoped_user(key))
            .map_err(|e| AppError::Storage(format!("Credential store init failed: {e}")))?;
        match entry.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AppError::Storage(format!(
                "Could not read credential from OS keychain: {e}"
            ))),
        }
    }

    fn set_secret(&self, key: &str, value: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, &self.scoped_user(key))
            .map_err(|e| AppError::Storage(format!("Credential store init failed: {e}")))?;
        entry.set_password(value).map_err(|e| {
            AppError::Storage(format!("Could not save credential to OS keychain: {e}"))
        })
    }

    fn delete_secret(&self, key: &str) -> AppResult<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, &self.scoped_user(key))
            .map_err(|e| AppError::Storage(format!("Credential store init failed: {e}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AppError::Storage(format!(
                "Could not delete credential from OS keychain: {e}"
            ))),
        }
    }
}

/// Isolated in-memory secret vault for deterministic unit/integration tests and
/// ephemeral disaster recovery sessions on uninitialized computers.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    map: Mutex<HashMap<String, String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn get_secret(&self, key: &str) -> AppResult<Option<String>> {
        let g = self
            .map
            .lock()
            .map_err(|_| AppError::Internal("Secret store lock poisoned".into()))?;
        Ok(g.get(key).cloned())
    }

    fn set_secret(&self, key: &str, value: &str) -> AppResult<()> {
        let mut g = self
            .map
            .lock()
            .map_err(|_| AppError::Internal("Secret store lock poisoned".into()))?;
        g.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete_secret(&self, key: &str) -> AppResult<()> {
        let mut g = self
            .map
            .lock()
            .map_err(|_| AppError::Internal("Secret store lock poisoned".into()))?;
        g.remove(key);
        Ok(())
    }
}
