//! Core error type and the serializable error every Tauri command returns.

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// A seam that a later unit has not filled in yet.
    #[error("not implemented: {0}")]
    NotImplemented(&'static str),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("secret store error: {0}")]
    Secret(String),
    #[error("tunnel error: {0}")]
    Tunnel(String),
    /// The SSH server presented a different host key than the one trusted on first use.
    #[error("{0}")]
    HostKeyChanged(String),
    #[error("database error: {0}")]
    Database(String),
    /// A write was refused because the connection is read-only.
    #[error("read-only connection: {0}")]
    ReadOnly(String),
    /// The request was cancelled by the user (AI assistant).
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl CoreError {
    /// Stable machine-readable code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::NotImplemented(_) => "not_implemented",
            CoreError::NotFound(_) => "not_found",
            CoreError::Invalid(_) => "invalid",
            CoreError::Io(_) => "io",
            CoreError::Json(_) => "json",
            CoreError::Secret(_) => "secret",
            CoreError::Tunnel(_) => "tunnel",
            CoreError::HostKeyChanged(_) => "host_key_changed",
            CoreError::Database(_) => "database",
            CoreError::ReadOnly(_) => "read_only",
            CoreError::Cancelled => "cancelled",
            CoreError::Other(_) => "other",
        }
    }
}

pub type CoreResult<T> = Result<T, CoreError>;

/// Error as the UI sees it: `{ code, message }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl From<CoreError> for AppError {
    fn from(e: CoreError) -> Self {
        AppError {
            code: e.code().to_string(),
            message: e.to_string(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_to_app_error() {
        let e: AppError = CoreError::NotImplemented("x").into();
        assert_eq!(e.code, "not_implemented");
        assert_eq!(e.message, "not implemented: x");
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["code"], "not_implemented");
    }
}
