//! The `describe` request and its response on the wire: JSON-RPC 2.0, one object per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::description::Description;
use crate::error::Error;

const PROTOCOL_VERSION: u64 = 1;
const CAPABILITY: &str = "metadata:steam";
const REQUEST_ID: u64 = 1;
/// The longest response line, without its newline.
const MAX_LINE: usize = 8 * 1024 * 1024;

const PARSE_ERROR: i64 = -32700;
const UNKNOWN_METHOD: i64 = -32601;
const BAD_PARAMS: i64 = -32602;
const FAILED: i64 = -32000;

/// What the host asks about.
#[derive(Debug)]
pub(crate) struct Request {
    pub app_id: u32,
    /// BCP 47.
    pub language: String,
    pub data_dir: PathBuf,
    /// Where image files go.
    pub staging_dir: Option<PathBuf>,
}

/// An error and its JSON-RPC code.
#[derive(Debug)]
pub(crate) struct Failure {
    rpc_code: i64,
    error: Error,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self {
            rpc_code: FAILED,
            error,
        }
    }
}

fn failure(rpc_code: i64, error: Error) -> Failure {
    Failure { rpc_code, error }
}

/// The members of `params` that are used; the others are ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Params {
    protocol_version: u64,
    capability: String,
    canonical_id: String,
    language: String,
    data_dir: PathBuf,
    staging_dir: Option<PathBuf>,
}

pub(crate) fn parse(line: &[u8]) -> Result<Request, Failure> {
    let unreadable = || {
        let error = Error::BadRequest("the request is not a JSON-RPC 2.0 message with id 1");
        failure(PARSE_ERROR, error)
    };
    let mut message: Value = serde_json::from_slice(line).map_err(|_| unreadable())?;
    if message["jsonrpc"] != "2.0" || message["id"] != REQUEST_ID {
        return Err(unreadable());
    }
    if message["method"] != "describe" {
        let error = Error::BadRequest("the only method is describe");
        return Err(failure(UNKNOWN_METHOD, error));
    }
    let bad = |reason| failure(BAD_PARAMS, Error::BadRequest(reason));
    let params: Params = serde_json::from_value(message["params"].take())
        .map_err(|_| bad("a param is missing or has the wrong type"))?;
    if params.protocol_version != PROTOCOL_VERSION {
        return Err(bad("only protocol version 1 is spoken"));
    }
    if params.capability != CAPABILITY {
        return Err(bad("the only capability is metadata:steam"));
    }
    let app_id =
        app_id(&params.canonical_id).ok_or_else(|| failure(BAD_PARAMS, Error::UnsupportedGame))?;
    Ok(Request {
        app_id,
        language: params.language,
        data_dir: params.data_dir,
        staging_dir: params.staging_dir,
    })
}

/// The number in `steam:<digits>`.
fn app_id(canonical_id: &str) -> Option<u32> {
    let key = canonical_id.strip_prefix("steam:")?;
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse().ok()
}

#[derive(Serialize)]
struct Success<'a> {
    jsonrpc: &'static str,
    id: u64,
    result: &'a Description,
}

/// The one response line, newline included.
pub(crate) fn response(answer: Result<Description, Failure>) -> Vec<u8> {
    let mut line = match answer {
        Ok(description) => success(&description).unwrap_or_else(|error| error_line(&error.into())),
        Err(failure) => error_line(&failure),
    };
    line.push(b'\n');
    line
}

fn success(description: &Description) -> Result<Vec<u8>, Error> {
    let message = Success {
        jsonrpc: "2.0",
        id: REQUEST_ID,
        result: description,
    };
    let line = serde_json::to_vec(&message)
        .map_err(|_| Error::BadResponse("the description could not be written"))?;
    if line.len() > MAX_LINE {
        return Err(Error::BadResponse("the description is too large"));
    }
    Ok(line)
}

fn error_line(failure: &Failure) -> Vec<u8> {
    let error = &failure.error;
    let mut data = json!({"code": error.code(), "retryable": error.retryable()});
    if let Some(action) = error.action() {
        data["action"] = action.into();
    }
    let message = json!({
        "jsonrpc": "2.0",
        "id": REQUEST_ID,
        "error": {"code": failure.rpc_code, "message": error.to_string(), "data": data},
    });
    message.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids_are_plain_u32_digits() {
        assert_eq!(app_id("steam:105600"), Some(105_600));
        for bad in [
            "steam:",
            "steam:+5",
            "steam: 5",
            "steam:4294967296",
            "gog:1",
        ] {
            assert_eq!(app_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_oversized_description_becomes_an_error() {
        let description = Description {
            dlc: vec![crate::description::Dlc {
                canonical_id: "steam:1".into(),
                name: "x".repeat(MAX_LINE),
                description: None,
                released_on: None,
                header: None,
            }],
            ..Description::default()
        };
        let line = response(Ok(description));
        let message: Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(message["error"]["data"]["code"], "steam.bad-response");
    }
}
