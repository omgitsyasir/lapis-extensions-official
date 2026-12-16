//! The `Remote` sidecar wire (lapis-sync.md section 6, protocol v1): JSON-RPC 2.0 over stdin and
//! stdout, one object per line. Requests run concurrently and are answered in completion
//! order; `$/cancel`, `shutdown` and `hostParamsChanged` are notifications from the engine;
//! `authorized`, `progress` and `log` go the other way.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::task::AbortHandle;

use crate::format::KdfParams;
use crate::oauth::token::HttpPost;
use crate::secrets::SecretStore;

mod authorize;
mod blobs;
pub mod config;
mod error;
mod frame;
mod instance;
pub mod notify;
mod ops;
mod secrets;
mod setup;
pub mod status;

use error::RpcError;
use frame::{read_line, Incoming, Line, Outbox, MAX_IN_LINE};
use instance::Registry;

/// The methods of protocol v1, engine to sidecar.
pub(crate) const METHODS: &[&str] = &[
    "initialize",
    "configure",
    "forget",
    "authorize",
    "test",
    "unlock",
    "lock",
    "status",
    "pushOps",
    "pullOps",
    "hasBlobs",
    "putBlob",
    "getBlob",
];
/// The notifications the engine sends.
pub(crate) const NOTIFICATIONS_IN: &[&str] = &["$/cancel", "shutdown", "hostParamsChanged"];

const SERVER_ERROR: i64 = -32000;
const METHOD_NOT_FOUND: i64 = -32601;

/// Where diagnostics go (stderr in the binary). Never given secrets or host params.
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

/// What the wire needs from the outside world.
pub struct Deps<H: HttpPost> {
    /// The sidecar's own secrets (derived keys, refresh tokens): the OS keychain.
    pub secrets: Arc<dyn SecretStore>,
    /// Posts to OAuth token endpoints.
    pub http: Arc<H>,
    pub kdf: KdfParams,
    /// How long an `authorize` flow waits for the browser.
    pub authorize_timeout: Duration,
    pub log: LogFn,
}

/// State shared by every request.
pub(crate) struct Shared<H: HttpPost> {
    pub deps: Deps<H>,
    pub out: Outbox,
    pub reg: Registry,
}

/// One running request.
pub(crate) struct Req {
    pub id: Value,
    pub cancel: Arc<AtomicBool>,
}

/// A result: a JSON value, or JSON text sent as is (op text is passed through unchanged).
pub(crate) enum Reply {
    Value(Value),
    Raw(String),
}

impl From<Value> for Reply {
    fn from(v: Value) -> Self {
        Reply::Value(v)
    }
}

pub(crate) type Handled = Result<Reply, RpcError>;

/// Parses request params; the message never repeats a value (it may be a secret).
pub(crate) fn params<T: DeserializeOwned>(p: &str) -> Result<T, RpcError> {
    serde_json::from_str(p).map_err(|e| {
        let what = match e.classify() {
            serde_json::error::Category::Data => "missing or mistyped member",
            _ => "not a JSON object",
        };
        RpcError::bad_request(format!("invalid params: {what}"))
    })
}

/// `authorized {remoteId, ok, message?}`.
pub(crate) fn send_authorized(out: &Outbox, remote_id: &str, ok: bool, message: Option<&str>) {
    let mut params = json!({"remoteId": remote_id, "ok": ok});
    if let Some(m) = message {
        params["message"] = json!(m);
    }
    out.notify("authorized", params);
}

/// `progress {requestId, bytesDone, bytesTotal}`.
pub(crate) fn send_progress(out: &Outbox, request_id: &Value, done: u64, total: u64) {
    let params = json!({"requestId": request_id, "bytesDone": done, "bytesTotal": total});
    out.notify("progress", params);
}

/// `log {line}` for the engine log.
pub(crate) fn send_log(out: &Outbox, line: &str) {
    out.notify("log", json!({ "line": line }));
}

async fn handle<H: HttpPost + 'static>(
    sh: Arc<Shared<H>>,
    req: Req,
    method: String,
    raw: Option<Box<RawValue>>,
) -> Handled {
    if !METHODS.contains(&method.as_str()) {
        return Err(RpcError::method_not_found());
    }
    let p = raw.as_deref().map_or("{}", RawValue::get);
    match method.as_str() {
        "initialize" => setup::initialize(&sh, p),
        "configure" => setup::configure(&sh, p),
        "forget" => setup::forget(&sh, p),
        "authorize" => authorize::authorize(&sh, p).await,
        "test" => setup::test(&sh, p).await,
        "unlock" => setup::unlock(&sh, p).await,
        "lock" => setup::lock(&sh, p),
        "status" => status::status(&sh, p).await,
        "pushOps" => ops::push_ops(&sh, p).await,
        "pullOps" => ops::pull_ops(&sh, p).await,
        "hasBlobs" => blobs::has_blobs(&sh, p).await,
        "putBlob" => blobs::put_blob(&sh, &req, p).await,
        "getBlob" => blobs::get_blob(&sh, &req, p).await,
        _ => Err(RpcError::method_not_found()),
    }
}

type InFlight = Arc<Mutex<HashMap<String, (AbortHandle, Arc<AtomicBool>)>>>;

fn spawn_request<H: HttpPost + 'static>(
    sh: &Arc<Shared<H>>,
    inflight: &InFlight,
    id: Value,
    method: String,
    raw: Option<Box<RawValue>>,
) {
    let key = id.to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let req = Req {
        id: id.clone(),
        cancel: cancel.clone(),
    };
    let (sh2, map, key2, flag) = (sh.clone(), inflight.clone(), key.clone(), cancel.clone());
    let task = tokio::spawn(async move {
        let out = sh2.out.clone();
        let result = handle(sh2, req, method, raw).await;
        if !flag.load(Ordering::SeqCst) {
            match result {
                Ok(Reply::Value(v)) => out.respond_ok(&id, v),
                Ok(Reply::Raw(text)) => out.respond_raw(&id, &text),
                Err(e) => out.respond_err(&id, e),
            }
        }
        if let Ok(mut m) = map.lock() {
            m.remove(&key2);
        }
    });
    if let Ok(mut m) = inflight.lock() {
        m.retain(|_, (h, _)| !h.is_finished());
        if !task.is_finished() {
            m.insert(key, (task.abort_handle(), cancel));
        }
    }
}

#[derive(Deserialize)]
struct CancelParams {
    id: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostParamsChanged {
    #[serde(default)]
    host_params: Value,
}

/// Serves one engine connection until `shutdown` or the end of `input`, then aborts what is
/// still running, flushes `output` and returns.
pub async fn serve<R, W, H>(input: R, output: W, deps: Deps<H>) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
    H: HttpPost + 'static,
{
    let log = deps.log.clone();
    let out = Outbox::start(output, log.clone());
    let sh = Arc::new(Shared {
        deps,
        out,
        reg: Registry::default(),
    });
    let inflight: InFlight = Arc::default();
    let mut reader = BufReader::new(input);
    loop {
        let text = match read_line(&mut reader, MAX_IN_LINE).await {
            Ok(Some(Line::Text(text))) => text,
            Ok(Some(Line::TooLong)) => {
                log("skipped an incoming line over 64 MiB");
                continue;
            }
            Ok(None) => break,
            Err(e) => {
                log(&format!("reading stdin failed: {e}"));
                break;
            }
        };
        if text.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(msg) = serde_json::from_slice::<Incoming>(&text) else {
            log("skipped a line that is not a JSON-RPC object");
            continue;
        };
        let Some(method) = msg.method else {
            log("skipped a message without a method");
            continue;
        };
        let p = msg.params.as_deref().map_or("{}", RawValue::get);
        match (msg.id, method.as_str()) {
            (Some(id), _) => spawn_request(&sh, &inflight, id, method, msg.params),
            // Unknown notifications (and `event`) are ignored.
            (None, m) if !NOTIFICATIONS_IN.contains(&m) => {}
            (None, "$/cancel") => {
                if let Ok(c) = serde_json::from_str::<CancelParams>(p) {
                    let entry = inflight
                        .lock()
                        .ok()
                        .and_then(|mut m| m.remove(&c.id.to_string()));
                    if let Some((handle, flag)) = entry {
                        flag.store(true, Ordering::SeqCst);
                        handle.abort();
                    }
                }
            }
            (None, "shutdown") => break,
            (None, "hostParamsChanged") => match serde_json::from_str::<HostParamsChanged>(p) {
                Ok(c) => sh.reg.set_host_params(&c.host_params, &log),
                Err(_) => log("hostParamsChanged without an object; ignored"),
            },
            (None, _) => {}
        }
    }
    sh.reg.abort_all_authorize();
    let running: Vec<_> = inflight
        .lock()
        .map(|mut m| m.drain().map(|(_, v)| v).collect())
        .unwrap_or_default();
    for (handle, flag) in running {
        flag.store(true, Ordering::SeqCst);
        handle.abort();
    }
    sh.out.close().await;
    Ok(())
}
