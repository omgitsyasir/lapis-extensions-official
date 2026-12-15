//! The sidecar protocol: the `acquire` request in, one JSON object per line out.

use std::io::{self, Write};

use serde_json::{json, Value};

use crate::error::{AcquireError, RPC_CODE};
use crate::state::DriverState;

const MAX_LOG: usize = 8 * 1024;
/// The methods this sidecar serves; `just docs-check` reads this list.
const METHODS: &[&str] = &["acquire"];

/// The fields of an `acquire` request the sidecar uses.
#[derive(Debug, Clone)]
pub struct AcquireRequest {
    pub staging_dir: String,
    pub data_dir: String,
    pub driver_state: Option<String>,
}

/// Parses the first stdin line.
pub fn parse_request(line: &[u8]) -> Result<AcquireRequest, AcquireError> {
    let bad = |m: &str| AcquireError::bad_request(m.to_owned());
    let value: Value = serde_json::from_slice(line)
        .map_err(|e| AcquireError::bad_request(format!("not JSON: {e}")))?;
    if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || value.get("id").and_then(Value::as_u64) != Some(1)
        || !value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|m| METHODS.contains(&m))
    {
        return Err(bad("not an acquire request"));
    }
    let params = value
        .get("params")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("missing params"))?;
    if params.get("protocolVersion").and_then(Value::as_u64) != Some(1) {
        return Err(bad("unsupported protocolVersion"));
    }
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    let staging_dir = text("stagingDir")
        .filter(|s| std::path::Path::new(s).is_absolute())
        .ok_or_else(|| bad("stagingDir must be an absolute path"))?;
    if !std::path::Path::new(staging_dir).is_dir() {
        return Err(bad("stagingDir does not exist"));
    }
    let driver_state = match params.get("driverState") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err(bad("driverState must be a string or null")),
    };
    Ok(AcquireRequest {
        staging_dir: staging_dir.to_owned(),
        data_dir: text("dataDir").unwrap_or_default().to_owned(),
        driver_state,
    })
}

/// Writes protocol lines; refuses anything after the response.
pub struct Out<W: Write> {
    writer: W,
    responded: bool,
}

impl<W: Write> Out<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            responded: false,
        }
    }

    fn line(&mut self, value: &Value, response: bool) -> io::Result<()> {
        if self.responded {
            return Err(io::Error::other("a response was already sent"));
        }
        let mut text = value.to_string();
        text.push('\n');
        self.writer.write_all(text.as_bytes())?;
        self.writer.flush()?;
        self.responded = response;
        Ok(())
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        self.line(
            &json!({"jsonrpc":"2.0","method":method,"params":params}),
            false,
        )
    }

    pub fn progress(&mut self, done: u64, total: Option<u64>, rate: Option<f64>) -> io::Result<()> {
        let mut params = json!({"bytesDone": done});
        if let Some(total) = total {
            params["bytesTotal"] = json!(total);
        }
        if let Some(rate) = rate.filter(|r| r.is_finite() && *r >= 0.0) {
            params["bytesPerSecond"] = json!(rate);
        }
        self.notify("progress", params)
    }

    pub fn log(&mut self, line: &str) -> io::Result<()> {
        let mut end = line.len().min(MAX_LOG);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        self.notify("log", json!({"line": &line[..end]}))
    }

    pub fn driver_state(&mut self, state: &DriverState) -> io::Result<()> {
        self.notify("driverState", json!({"state": state.to_json()}))
    }

    pub fn result(&mut self, expected_tree_hash: &str, content: Value) -> io::Result<()> {
        let value = json!({"jsonrpc":"2.0","id":1,"result":{
            "expectedTreeHash": expected_tree_hash, "content": content}});
        self.line(&value, true)
    }

    pub fn error(&mut self, error: &AcquireError) -> io::Result<()> {
        let mut data = json!({"code": error.code, "retryable": error.retryable});
        if let Some(action) = error.action {
            data["action"] = json!(action);
        }
        let value = json!({"jsonrpc":"2.0","id":1,"error":{
            "code": RPC_CODE, "message": error.message, "data": data}});
        self.line(&value, true)
    }

    /// Whether the response has been sent.
    pub fn responded(&self) -> bool {
        self.responded
    }
}
