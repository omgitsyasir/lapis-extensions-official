//! Host params: values the host passes to the service in `initialize.hostParams` and the
//! `hostParamsChanged` notification (the whole object each time). Read: `applicationId` (the
//! host's Discord application), `launcherVisible` (the launcher window is shown, not
//! minimized or hidden to the tray; gates the browsing presence) and `language` (the host's
//! BCP 47 UI language, supplied by the engine). Nothing is compiled in: there is no built-in
//! Lapis Discord application id. Host params are never logged.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DiscordError;
use crate::Result;

/// Shortest and longest Discord application id (a snowflake), in digits.
pub const APPLICATION_ID_DIGITS: std::ops::RangeInclusive<usize> = 17..=20;

/// The language presence text is requested in when the host sent none.
pub const DEFAULT_LANGUAGE: &str = "en";

/// The host params this service reads. Unknown keys are ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HostParams {
    /// The Discord application the host registered for Lapis.
    pub application_id: Option<String>,
    /// The host's UI language (a non-empty string; not validated further).
    pub language: Option<String>,
    /// Whether the launcher window is shown (not minimized or hidden to the tray), for the
    /// browsing presence; `false` unless `true` was sent.
    pub launcher_visible: bool,
}

impl HostParams {
    /// Parses the `hostParams` value. A value that is not an object, or a field of the wrong
    /// type, gives the defaults (no id): host params never stop the service.
    pub fn from_value(value: &Value) -> HostParams {
        let mut params = HostParams::default();
        if let Some(id) = value.get("applicationId").and_then(Value::as_str) {
            params.application_id = Some(id.to_owned());
        }
        params.language = value
            .get("language")
            .and_then(Value::as_str)
            .filter(|lang| !lang.trim().is_empty())
            .map(str::to_owned);
        params.launcher_visible =
            value.get("launcherVisible").and_then(Value::as_bool) == Some(true);
        params
    }

    /// The language to request presence text in: the host's, else `en`.
    pub fn language_or_default(&self) -> &str {
        self.language.as_deref().unwrap_or(DEFAULT_LANGUAGE)
    }

    /// Whether `id` looks like a Discord application id: 17 to 20 ASCII digits.
    pub fn is_application_id(id: &str) -> bool {
        APPLICATION_ID_DIGITS.contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
    }

    /// The host's application id if it is valid; an invalid id counts as absent.
    pub fn application_id(&self) -> Option<&str> {
        self.application_id
            .as_deref()
            .filter(|id| Self::is_application_id(id))
    }

    /// `discord.invalid-setting` when the host sent an id that is not valid, so the caller
    /// can surface it; the id is still treated as absent.
    pub fn check(&self) -> Result<()> {
        match &self.application_id {
            Some(id) if !Self::is_application_id(id) => Err(DiscordError::invalid_setting(
                "the host's applicationId must be 17 to 20 digits",
            )),
            _ => Ok(()),
        }
    }
}
