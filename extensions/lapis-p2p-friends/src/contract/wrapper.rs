//! The data wrapper `{"v":1,"m":"<base64>"}` and the base64 rules.
//!
//! Base64 is the standard alphabet. Input may be padded or not; output is padded. The size cap
//! is checked on the decoded bytes, so the spelling never matters. A url-safe alphabet is
//! refused.

use base64::alphabet::STANDARD as ALPHABET;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD};
use base64::engine::DecodePaddingMode;
use base64::Engine as _;
use serde_json::{json, Value};

use super::limits::{check_message_len, WRAPPER_VERSION};
use crate::error::FriendsError;

/// Standard alphabet, padding optional when decoding.
const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &ALPHABET,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Standard alphabet, padded.
pub fn to_base64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Decodes padded or unpadded standard base64 and enforces the 46 KiB cap on the result.
pub fn from_base64(text: &str) -> Result<Vec<u8>, FriendsError> {
    let bytes = LENIENT
        .decode(text)
        .map_err(|_| FriendsError::bad_request("message is not valid base64"))?;
    check_message_len(bytes.len())?;
    Ok(bytes)
}

/// The `data` of one app message.
pub fn encode(bytes: &[u8]) -> Value {
    json!({ "v": WRAPPER_VERSION, "m": to_base64(bytes) })
}

/// Strict: exactly the members `v` (equal to 1) and `m` (a string), then [`from_base64`].
pub fn decode(data: &Value) -> Result<Vec<u8>, FriendsError> {
    let object = data
        .as_object()
        .ok_or_else(|| FriendsError::bad_request("data is not an object"))?;
    if object.len() != 2 {
        return Err(FriendsError::bad_request("data has unexpected members"));
    }
    if object.get("v").and_then(Value::as_u64) != Some(WRAPPER_VERSION) {
        return Err(FriendsError::bad_request("unsupported wrapper version"));
    }
    let text = object
        .get("m")
        .and_then(Value::as_str)
        .ok_or_else(|| FriendsError::bad_request("m is not a string"))?;
    from_base64(text)
}
