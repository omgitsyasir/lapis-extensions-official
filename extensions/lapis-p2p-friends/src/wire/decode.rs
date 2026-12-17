//! Params in, errors out: the JSON-RPC shapes around the contract types.
//!
//! A malformed request is `-32602` with `data.code` `friends.bad-request`; any other
//! `FriendsError` is `-32000` with its own `data.code`. A send never fails for network
//! reasons, so those never get here.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{INVALID_PARAMS, SERVER_ERROR};
use crate::error::{ErrorCode, FriendsError};

/// Reads `params` as `T`; the message never repeats a value (they may be message bytes).
pub fn params<T: DeserializeOwned>(params: Value) -> Result<T, FriendsError> {
    serde_json::from_value(params)
        .map_err(|_| FriendsError::bad_request("the params are missing or malformed"))
}

/// `(code, message, data)` of the JSON-RPC error for `error`.
pub fn render(error: &FriendsError) -> (i64, &str, Value) {
    let code = if error.code == ErrorCode::BadRequest {
        INVALID_PARAMS
    } else {
        SERVER_ERROR
    };
    (code, &error.message, error.data())
}
