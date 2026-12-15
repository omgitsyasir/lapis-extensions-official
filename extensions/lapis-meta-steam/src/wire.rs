//! The requests and responses on the wire: JSON-RPC 2.0, one object per line. The methods are
//! `describe`, `search` and `discover`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::Error;

const PROTOCOL_VERSION: u64 = 1;
const CAPABILITY: &str = "metadata:steam";
const REQUEST_ID: u64 = 1;
/// The longest response line, without its newline.
const MAX_LINE: usize = 8 * 1024 * 1024;
/// The longest search text, in characters.
const MAX_QUERY_CHARS: usize = 200;
/// The most games one request may ask for.
const MAX_LIMIT: i64 = 50;
/// The longest decimal `u32`.
const MAX_TAG_DIGITS: usize = 10;

const PARSE_ERROR: i64 = -32700;
const UNKNOWN_METHOD: i64 = -32601;
const BAD_PARAMS: i64 = -32602;
const FAILED: i64 = -32000;

/// The methods this sidecar serves; `just docs-check` reads this list.
const METHODS: &[&str] = &["describe", "search", "discover"];

/// What the host asks for.
#[derive(Debug)]
pub(crate) enum Request {
    Describe(DescribeRequest),
    Search(SearchRequest),
    Discover(DiscoverRequest),
}

#[derive(Debug)]
pub(crate) struct DescribeRequest {
    pub app_id: u32,
    /// BCP 47.
    pub language: String,
    pub data_dir: PathBuf,
    /// Where image files go.
    pub staging_dir: Option<PathBuf>,
}

#[derive(Debug)]
pub(crate) struct SearchRequest {
    /// Trimmed, and not empty.
    pub query: String,
    pub limit: usize,
    pub language: String,
    pub data_dir: PathBuf,
}

#[derive(Debug)]
pub(crate) struct DiscoverRequest {
    pub mode: Mode,
    pub language: String,
    pub data_dir: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Tags,
    ByTag { tag_id: u32, limit: usize },
}

/// An error and its JSON-RPC code.
#[derive(Debug)]
pub(crate) struct Failure {
    rpc_code: i64,
    /// `None` is a plain JSON-RPC error without a `data` object.
    error: Option<Error>,
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self {
            rpc_code: FAILED,
            error: Some(error),
        }
    }
}

fn failure(rpc_code: i64, error: Error) -> Failure {
    Failure {
        rpc_code,
        error: Some(error),
    }
}

fn bad(reason: &'static str) -> Failure {
    failure(BAD_PARAMS, Error::BadRequest(reason))
}

/// The members every method has; the other members of `params` are ignored.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Common {
    protocol_version: u64,
    capability: String,
    language: String,
    data_dir: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DescribeParams {
    canonical_id: String,
    staging_dir: Option<PathBuf>,
}

#[derive(Deserialize)]
struct SearchParams {
    query: String,
    limit: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoverParams {
    mode: String,
    tag_id: Option<String>,
    limit: Option<i64>,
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
    let method = message["method"].as_str().unwrap_or_default().to_owned();
    if !METHODS.contains(&method.as_str()) {
        // No `data.code`: the host maps a plain -32601 to its own "unsupported" error.
        return Err(Failure {
            rpc_code: UNKNOWN_METHOD,
            error: None,
        });
    }
    let params = message["params"].take();
    let wrong = || bad("a param is missing or has the wrong type");
    let common: Common = Deserialize::deserialize(&params).map_err(|_| wrong())?;
    if common.protocol_version != PROTOCOL_VERSION {
        return Err(bad("only protocol version 1 is spoken"));
    }
    if common.capability != CAPABILITY {
        return Err(bad("the only capability is metadata:steam"));
    }
    let Common {
        language, data_dir, ..
    } = common;
    match method.as_str() {
        "describe" => {
            let own = DescribeParams::deserialize(&params).map_err(|_| wrong())?;
            let app_id = app_id(&own.canonical_id)
                .ok_or_else(|| failure(BAD_PARAMS, Error::UnsupportedGame))?;
            Ok(Request::Describe(DescribeRequest {
                app_id,
                language,
                data_dir,
                staging_dir: own.staging_dir,
            }))
        }
        "search" => {
            let own = SearchParams::deserialize(&params).map_err(|_| wrong())?;
            let query = own.query.trim();
            if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
                return Err(bad("the query is empty or longer than 200 characters"));
            }
            Ok(Request::Search(SearchRequest {
                query: query.to_owned(),
                limit: limit(own.limit)?,
                language,
                data_dir,
            }))
        }
        _ => {
            let own = DiscoverParams::deserialize(&params).map_err(|_| wrong())?;
            let mode = match (own.mode.as_str(), own.tag_id, own.limit) {
                ("tags", ..) => Mode::Tags,
                ("byTag", Some(tag_id), Some(limit_given)) => Mode::ByTag {
                    tag_id: tag_id_of(&tag_id)
                        .ok_or_else(|| bad("the tagId is not a Steam tag"))?,
                    limit: limit(limit_given)?,
                },
                ("byTag", ..) => return Err(bad("byTag needs a tagId and a limit")),
                _ => return Err(bad("the modes are tags and byTag")),
            };
            Ok(Request::Discover(DiscoverRequest {
                mode,
                language,
                data_dir,
            }))
        }
    }
}

fn limit(given: i64) -> Result<usize, Failure> {
    match usize::try_from(given) {
        Ok(limit) if (1..=MAX_LIMIT as usize).contains(&limit) => Ok(limit),
        _ => Err(bad("the limit is from 1 to 50")),
    }
}

/// The number in `steam:<digits>`.
fn app_id(canonical_id: &str) -> Option<u32> {
    let key = canonical_id.strip_prefix("steam:")?;
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse().ok()
}

/// A Steam tag id: up to ten digits that make a `u32`.
fn tag_id_of(tag_id: &str) -> Option<u32> {
    let plain = !tag_id.is_empty()
        && tag_id.len() <= MAX_TAG_DIGITS
        && tag_id.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| tag_id.parse().ok()).flatten()
}

#[derive(Serialize)]
struct Success<'a, T> {
    jsonrpc: &'static str,
    id: u64,
    result: &'a T,
}

/// The one response line, newline included.
pub(crate) fn response<T: Serialize>(answer: Result<T, Failure>) -> Vec<u8> {
    let mut line = match answer {
        Ok(result) => success(&result).unwrap_or_else(|error| error_line(&error.into())),
        Err(failure) => error_line(&failure),
    };
    line.push(b'\n');
    line
}

fn success<T: Serialize>(result: &T) -> Result<Vec<u8>, Error> {
    let message = Success {
        jsonrpc: "2.0",
        id: REQUEST_ID,
        result,
    };
    let line = serde_json::to_vec(&message)
        .map_err(|_| Error::BadResponse("the answer could not be written"))?;
    if line.len() > MAX_LINE {
        return Err(Error::BadResponse("the answer is too large"));
    }
    Ok(line)
}

fn error_line(failure: &Failure) -> Vec<u8> {
    let Some(error) = &failure.error else {
        let message = json!({
            "jsonrpc": "2.0",
            "id": REQUEST_ID,
            "error": {"code": failure.rpc_code, "message": "method not found"},
        });
        return message.to_string().into_bytes();
    };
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
#[path = "wire_tests.rs"]
mod tests;
