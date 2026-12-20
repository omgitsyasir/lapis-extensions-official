//! The `status` result and the `statusChanged` params: `{discord, detected, showing, problem?}`.

use serde::Serialize;

use crate::error::ErrorCode;
use crate::ipc::LinkState;

/// Whether the service holds a Discord session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    Connected,
    #[default]
    Disconnected,
}

impl From<&LinkState> for LinkKind {
    fn from(link: &LinkState) -> Self {
        match link {
            LinkState::Connected { .. } => LinkKind::Connected,
            LinkState::Disconnected => LinkKind::Disconnected,
        }
    }
}

/// Why the presence cannot be shown as configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub code: &'static str,
    pub message: String,
}

impl Problem {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: code.as_str(),
            message: message.into(),
        }
    }

    pub fn library_missing() -> Self {
        Self::new(
            ErrorCode::LibraryMissing,
            "the engine refuses getGame and getPresenceText (-32601): grant the library permission or update Lapis",
        )
    }

    pub fn invalid_host_application_id() -> Self {
        Self::new(
            ErrorCode::InvalidSetting,
            "the host's applicationId must be 17 to 20 digits",
        )
    }

    pub fn application_id_missing() -> Self {
        Self::new(
            ErrorCode::ApplicationIdMissing,
            "no Discord application id: set one for the game or let the host provide one",
        )
    }
}

/// The service status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// The Discord link. With nothing to show the service does not connect, so
    /// `disconnected` is normal then.
    pub discord: LinkKind,
    /// Whether a local Discord IPC endpoint is present (or a session is connected).
    pub detected: bool,
    /// Whether an activity (a game's or browsing) is currently set in Discord: something is
    /// wanted and the link is connected.
    pub showing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
}

impl Status {
    pub fn new(link: &LinkState, detected: bool, wanted: bool, problem: Option<Problem>) -> Self {
        let discord = LinkKind::from(link);
        Status {
            discord,
            detected: detected || discord == LinkKind::Connected,
            showing: wanted && discord == LinkKind::Connected,
            problem,
        }
    }

    /// The JSON object sent on the wire.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::json!({}))
    }
}
