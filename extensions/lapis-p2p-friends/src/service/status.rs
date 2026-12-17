//! The status object: `{daemon, appMessages, problem?}` (decision Q7), sent as the result of
//! `status` and as `statusChanged` whenever it changes.

use serde_json::{json, Value};

use crate::error::ErrorCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonState {
    Connected,
    Disconnected,
    NotConfigured,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMessages {
    Available,
    Missing,
    Unknown,
}

/// What is wrong, as an `ErrorCode` (the `p2p.*` ones) and a message for people. Never
/// contains message bytes or peer names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub daemon: DaemonState,
    pub app_messages: AppMessages,
    pub problem: Option<Problem>,
}

impl Status {
    /// Before the first connection attempt has finished.
    pub fn starting() -> Self {
        Self {
            daemon: DaemonState::Disconnected,
            app_messages: AppMessages::Unknown,
            problem: None,
        }
    }

    pub fn connected(app_messages: AppMessages, problem: Option<Problem>) -> Self {
        Self {
            daemon: DaemonState::Connected,
            app_messages,
            problem,
        }
    }

    pub fn disconnected(code: ErrorCode, message: &str) -> Self {
        let daemon = if code == ErrorCode::DaemonNotConfigured {
            DaemonState::NotConfigured
        } else {
            DaemonState::Disconnected
        };
        Self {
            daemon,
            app_messages: AppMessages::Unknown,
            problem: Some(Problem {
                code,
                message: message.to_owned(),
            }),
        }
    }

    pub fn to_json(&self) -> Value {
        let daemon = match self.daemon {
            DaemonState::Connected => "connected",
            DaemonState::Disconnected => "disconnected",
            DaemonState::NotConfigured => "notConfigured",
        };
        let app = match self.app_messages {
            AppMessages::Available => "available",
            AppMessages::Missing => "missing",
            AppMessages::Unknown => "unknown",
        };
        let mut status = json!({ "daemon": daemon, "appMessages": app });
        if let Some(p) = &self.problem {
            status["problem"] = json!({ "code": p.code.as_str(), "message": p.message });
        }
        status
    }
}

impl<C, P> super::Shared<C, P> {
    /// Replaces the status; `statusChanged` is sent once per change, never for the same status.
    /// A status the host queue had no room for is sent again by [`Self::resend_status`].
    pub(super) fn set_status(&self, status: Status) {
        self.lock_state().status = status;
        self.resend_status();
    }

    /// Sends the current status unless that exact status was already queued.
    pub(super) fn resend_status(&self) {
        let status = {
            let state = self.lock_state();
            if state.status_sent.as_ref() == Some(&state.status) {
                return;
            }
            state.status.clone()
        };
        if self.emit(super::Notification::StatusChanged(status.clone())) {
            self.lock_state().status_sent = Some(status);
        } else {
            self.mark_dirty();
        }
    }
}
