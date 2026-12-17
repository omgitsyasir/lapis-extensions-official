//! The Service shapes of the stamped contract `p8-service-context` as core v0.1.0-beta.11
//! publishes them (lapis-extension-sidecar.md "Events (engine to Service)" and "Requests
//! (Service to engine)"): the `event` notification params, the `getGame` and
//! `getPresenceText` requests and their results, and the engine's error codes. This is the
//! only code that knows those member names; the service layer sees typed values.

pub mod events;
pub mod game;
pub mod presence_text;
pub mod requests;

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// A string member.
pub(crate) fn string(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// A non-negative integer member.
pub(crate) fn uint(obj: &Map<String, Value>, key: &str) -> Option<u64> {
    obj.get(key).and_then(Value::as_u64)
}

/// The string values of an object member; other values are skipped. `None` when the member is
/// not an object.
pub(crate) fn string_map(value: Option<&Value>) -> Option<BTreeMap<String, String>> {
    let obj = value?.as_object()?;
    Some(
        obj.iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
            .collect(),
    )
}

/// The strings of an array member; other items are skipped, a missing member is empty.
pub(crate) fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
