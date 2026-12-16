//! The `getPresenceText` result: a localization table for the game's rich presence, or `null`
//! when no provider has one (yet).

use std::collections::BTreeMap;

use serde_json::Value;

use super::{string, string_map, uint};
use crate::service::EngineError;

/// The format of Steam rich-presence tables (`steam_display` tokens); the only one used.
pub const STEAM_FORMAT: &str = "steam-rich-presence";

/// The table in another language when the requested one lacks tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FallbackDto {
    pub language: String,
    pub tokens: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresenceTextDto {
    pub provider: String,
    pub format: String,
    pub language: String,
    pub tokens: BTreeMap<String, String>,
    pub fallback: Option<FallbackDto>,
    pub fetched_at_ms: Option<u64>,
    pub max_age_seconds: Option<u64>,
}

/// Parses a `getPresenceText` result: `null` is `None`; an object needs a string `format`.
pub fn parse(result: &Value) -> Result<Option<PresenceTextDto>, EngineError> {
    if result.is_null() {
        return Ok(None);
    }
    let bad = || EngineError::Other("bad-result".to_owned());
    let obj = result.as_object().ok_or_else(bad)?;
    let fallback = obj
        .get("fallback")
        .and_then(Value::as_object)
        .map(|f| FallbackDto {
            language: string(f, "language").unwrap_or_default(),
            tokens: string_map(f.get("tokens")).unwrap_or_default(),
        });
    Ok(Some(PresenceTextDto {
        provider: string(obj, "provider").unwrap_or_default(),
        format: string(obj, "format").ok_or_else(bad)?,
        language: string(obj, "language").unwrap_or_default(),
        tokens: string_map(obj.get("tokens")).unwrap_or_default(),
        fallback,
        fetched_at_ms: uint(obj, "fetchedAtMs"),
        max_age_seconds: uint(obj, "maxAgeSeconds"),
    }))
}
