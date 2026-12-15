//! Reading the places settings come from, and judging one member. Every reason is a fixed
//! text: nothing read is ever repeated.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde_json::{Map, Value};

use super::ApiKey;

/// The most bytes read from a file or the secrets variable.
pub(super) const MAX_BYTES: usize = 64 * 1024;

/// What one source says about one setting.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Member<T> {
    /// Nothing: not there, null, or an empty key.
    Absent,
    Usable(T),
    /// There, but of no use; the reason never holds the value.
    Unusable(&'static str),
}

/// The JSON object in the file at `path`; `None` when there is no file.
pub(super) fn read_object(path: &Path) -> Result<Option<Map<String, Value>>, &'static str> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("it could not be opened"),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "it could not be read")?;
    if bytes.len() > MAX_BYTES {
        return Err("it is larger than 64 KiB");
    }
    // Windows editors often start a file with a byte order mark.
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    object(serde_json::from_slice(text).map_err(|_| "it is not JSON")?).map(Some)
}

/// The JSON object of pointer to secret in `text`.
pub(super) fn parse_secrets(text: &OsStr) -> Result<Map<String, Value>, &'static str> {
    if text.len() > MAX_BYTES {
        return Err("it is larger than 64 KiB");
    }
    let text = text.to_str().ok_or("it is not UTF-8")?;
    object(serde_json::from_str(text).map_err(|_| "it is not JSON")?)
}

fn object(value: Value) -> Result<Map<String, Value>, &'static str> {
    match value {
        Value::Object(object) => Ok(object),
        _ => Err("it is not a JSON object"),
    }
}

/// A `webApiKey` member: 32 hex digits, padding trimmed; empty is no key.
pub(super) fn key_member(value: Option<&Value>) -> Member<ApiKey> {
    const UNUSABLE: &str = "it is not 32 hex digits";
    match value {
        // A settings page may write the member before there is a key.
        None | Some(Value::Null) => Member::Absent,
        Some(Value::String(key)) => match key.trim() {
            "" => Member::Absent,
            key => ApiKey::parse(key).map_or(Member::Unusable(UNUSABLE), Member::Usable),
        },
        Some(_) => Member::Unusable(UNUSABLE),
    }
}

/// A `saveHints` member: true or false.
pub(super) fn hints_member(value: Option<&Value>) -> Member<bool> {
    match value {
        None | Some(Value::Null) => Member::Absent,
        Some(Value::Bool(on)) => Member::Usable(*on),
        Some(_) => Member::Unusable("it is not true or false"),
    }
}
