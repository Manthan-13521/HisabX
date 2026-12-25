use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Authentication required")]
    Unauthorized,

    #[error("Too many attempts. Please try again later.")]
    AccountLocked { until: String },

    #[error("Too many requests. Please slow down.")]
    RateLimited,

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Conflict: {0}")]
    Conflict(String),

    #[error("Forbidden: {0}")]
    Forbidden(String),

    #[error("Prohibited operation: {0}")]
    Prohibited(String),

    #[error("Precondition failed: {0}")]
    PreconditionFailed(String),

    #[error("Expired: {0}")]
    Expired(String),

    #[error("Insufficient stock: {0}")]
    InsufficientStock(String),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Database corruption detected: {0}")]
    DatabaseCorrupted(String),

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_until: Option<String>,
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Unauthorized => "UNAUTHORIZED",
            AppError::AccountLocked { .. } => "ACCOUNT_LOCKED",
            AppError::RateLimited => "RATE_LIMITED",
            AppError::Validation(_) => "VALIDATION_ERROR",
            AppError::NotFound(_) => "NOT_FOUND",
            AppError::Conflict(_) => "CONFLICT",
            AppError::Forbidden(_) => "FORBIDDEN",
            AppError::Prohibited(_) => "PROHIBITED_OPERATION",
            AppError::PreconditionFailed(_) => "PRECONDITION_FAILED",
            AppError::Expired(_) => "EXPIRED",
            AppError::InsufficientStock(_) => "INSUFFICIENT_STOCK",
            AppError::Database(_) => "DATABASE_ERROR",
            AppError::DatabaseCorrupted(_) => "DATABASE_CORRUPTED",
            AppError::Storage(_) => "STORAGE_ERROR",
            AppError::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_ipc_string(&self) -> String {
        #[cfg(feature = "qa-instrumentation")]
        crate::qa_trace::event(serde_json::json!({"kind":"ipc_error","code":self.code()}));
        let payload = ErrorPayload {
            code: self.code(),
            message: self.to_string(),
            locked_until: match self {
                Self::AccountLocked { until } => Some(until.clone()),
                _ => None,
            },
        };
        serde_json::to_string(&payload).unwrap_or_else(|_| self.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        let msg = err.to_string();
        if msg.contains("database disk image is malformed") || msg.contains("file is not a database") {
            AppError::DatabaseCorrupted(msg)
        } else if msg.contains("UNIQUE constraint failed") {
            AppError::Conflict(msg)
        } else {
            AppError::Database(msg)
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::Storage(err.to_string())
    }
}

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.to_ipc_string()
    }
}

pub type AppResult<T> = Result<T, AppError>;
