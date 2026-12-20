//! Errors that reach the host as a coded JSON-RPC error (`data.code`, `retryable`, `action`).

use std::fmt;

/// A failure with a stable, machine-readable code the host understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepotError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub action: Option<String>,
}

impl DepotError {
    pub fn new(code: &str, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            retryable,
            action: None,
        }
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }
}

impl fmt::Display for DepotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DepotError {}

pub type Result<T> = std::result::Result<T, DepotError>;
