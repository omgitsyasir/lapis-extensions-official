//! The `Service` sidecar wire (protocol v1, lapis-extension-sidecar.md "Long-lived sidecars
//! (Service)"): JSON-RPC 2.0 over stdin and stdout, one object per line.
//!
//! Core sends the requests `initialize`, `status`, `friend.send`, `friend.pairStart`,
//! `friend.pairAccept` and `friend.forgetPeer`, and the notifications `shutdown`, `$/cancel`
//! and `hostParamsChanged`.
//! This sidecar sends the notifications `friend.received`, `friend.peerSeen`,
//! `friend.transportIds` and `statusChanged`. It sends no requests of its own.
//!
//! Method and notification names are literals here (docs-check reads them); a test checks the
//! friend ones against [`crate::contract::names`]. Requests run in spawned tasks, at most
//! [`MAX_IN_FLIGHT`] at a time with up to [`MAX_WAITING`] more waiting (the rest get
//! `friends.busy`), and are answered in any order; `$/cancel` drops the answer. A
//! `friend.forgetPeer` is recorded as it is read, so none of these loses it.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use crate::channel::{AppChannel, Pairing};
use crate::error::FriendsError;
use crate::service::{self, LogFn, Notification, Service};

mod decode;
mod frame;
mod handshake;
mod slots;

use frame::{read_line, Incoming, Line, Outbox, MAX_IN_LINE};
use slots::{Admission, Slots};
pub use slots::{MAX_IN_FLIGHT, MAX_WAITING};

/// The methods core may call.
pub const METHODS: &[&str] = &[
    "initialize",
    "status",
    "friend.send",
    "friend.pairStart",
    "friend.pairAccept",
    "friend.forgetPeer",
];
/// The notifications core sends.
pub const NOTIFICATIONS_IN: &[&str] = &["shutdown", "$/cancel", "hostParamsChanged"];

/// JSON-RPC server error: an error with `data.code` (`friends.*`).
pub(crate) const SERVER_ERROR: i64 = -32000;
/// JSON-RPC invalid request: a request before `initialize`.
pub(crate) const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC method not found.
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC invalid params.
pub(crate) const INVALID_PARAMS: i64 = -32602;

/// What [`serve`] needs from the outside world.
pub struct Deps<C, P> {
    pub channel: C,
    pub pairing: P,
    pub log: LogFn,
    /// Why there is no daemon address (the service then never connects).
    pub not_configured: Option<String>,
    /// The extension's data directory (see `service::Deps::state_dir`).
    pub state_dir: Option<PathBuf>,
}

type InFlight = Arc<Mutex<HashMap<String, AbortHandle>>>;

/// Forwards what the service tells core. Every outgoing notification name is a literal here.
fn forward(out: &Outbox, notification: Notification) {
    match notification {
        Notification::Received(p) => out.notify("friend.received", to_value(&p)),
        Notification::PeerSeen(p) => out.notify("friend.peerSeen", to_value(&p)),
        Notification::TransportIds(p) => out.notify("friend.transportIds", to_value(&p)),
        Notification::StatusChanged(s) => out.notify("statusChanged", s.to_json()),
    }
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Runs one request of core and renders its answer.
async fn call<C: AppChannel, P: Pairing>(
    service: &Service<C, P>,
    method: &str,
    params: Value,
) -> Result<Value, FriendsError> {
    match method {
        "friend.send" => Ok(to_value(&service.send(decode::params(params)?).await?)),
        "friend.pairStart" => Ok(to_value(
            &service.pair_start(decode::params(params)?).await?,
        )),
        "friend.pairAccept" => Ok(to_value(
            &service.pair_accept(decode::params(params)?).await?,
        )),
        _ => Err(FriendsError::bad_request("unknown method")),
    }
}

/// The work of one request, made as its line is read. A forget is recorded right here, before
/// the queue, `$/cancel` or `shutdown` can drop the request.
fn request<C: AppChannel, P: Pairing>(
    service: &Service<C, P>,
    method: String,
    params: Value,
) -> impl Future<Output = Result<Value, FriendsError>> + Send + 'static {
    let forget = (method == "friend.forgetPeer")
        .then(|| decode::params(params.clone()).map(|p| service.forget_peer(p)));
    let service = service.clone();
    async move {
        match forget {
            Some(forget) => Ok(to_value(&forget?.await?)),
            None => call(&service, &method, params).await,
        }
    }
}

fn spawn_request(
    out: &Outbox,
    slots: &Slots,
    inflight: &InFlight,
    id: Value,
    work: impl Future<Output = Result<Value, FriendsError>> + Send + 'static,
) {
    let Some(admission) = slots.admit() else {
        let busy = FriendsError::busy("too many requests are waiting; try again shortly");
        let (code, message, data) = decode::render(&busy);
        out.respond_err(&id, code, message, Some(data));
        return;
    };
    let key = id.to_string();
    let out = out.clone();
    let table = inflight.clone();
    let done_key = key.clone();
    let task = tokio::spawn(async move {
        let permit = match admission {
            Admission::Running(permit) => Some(permit),
            Admission::Waiting(waiter) => waiter.slot().await,
        };
        let answer = work.await;
        drop(permit);
        match answer {
            Ok(result) => out.respond_ok(&id, result),
            Err(error) => {
                let (code, message, data) = decode::render(&error);
                out.respond_err(&id, code, message, Some(data));
            }
        }
        if let Ok(mut table) = table.lock() {
            table.remove(&done_key);
        }
    });
    if let Ok(mut table) = inflight.lock() {
        table.insert(key, task.abort_handle());
    }
}

/// Drops the answer of the request `params.id` names (it may still run to its end).
fn cancel(inflight: &InFlight, params: &Value) {
    let Some(id) = params.get("id") else { return };
    let handle = inflight
        .lock()
        .ok()
        .and_then(|mut table| table.remove(&id.to_string()));
    if let Some(handle) = handle {
        handle.abort();
    }
}

/// Serves one engine connection until `shutdown` or the end of `input`, then stops the
/// service (the topics stay registered), flushes `output` and returns.
pub async fn serve<R, W, C, P>(input: R, output: W, deps: Deps<C, P>) -> std::io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: AppChannel,
    P: Pairing,
{
    let log = deps.log.clone();
    let out = Outbox::start(output, log.clone());
    let mut service_deps = service::Deps::new(log.clone());
    service_deps.not_configured = deps.not_configured;
    service_deps.state_dir = deps.state_dir;
    let (service, mut notices) = Service::new(deps.channel, deps.pairing, service_deps);
    let (finish, mut finished) = oneshot::channel::<()>();
    let forwarding = {
        let out = out.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    note = notices.recv() => match note {
                        Some(note) => forward(&out, note),
                        None => break,
                    },
                    _ = &mut finished => break,
                }
            }
            // What the stopping service queued last.
            while let Ok(note) = notices.try_recv() {
                forward(&out, note);
            }
        })
    };
    let slots = Slots::new();
    let inflight: InFlight = Arc::default();
    let mut initialized = false;
    let mut reader = BufReader::new(input);
    loop {
        let text = match read_line(&mut reader, MAX_IN_LINE).await {
            Ok(Some(Line::Text(text))) => text,
            Ok(Some(Line::TooLong)) => {
                log("skipped an incoming line over 1 MiB");
                continue;
            }
            Ok(None) => break,
            Err(e) => {
                log(&format!("reading stdin failed: {}", e.kind()));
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
        let params = msg.params.unwrap_or(Value::Null);
        match (msg.id, method.as_str()) {
            (Some(id), m) if !METHODS.contains(&m) => {
                out.respond_err(&id, METHOD_NOT_FOUND, "method not found", None);
            }
            (Some(id), "initialize") => {
                if let Some(note) = handshake::kind_note(&params) {
                    log(&note);
                }
                if !initialized {
                    initialized = true;
                    service.start();
                }
                out.respond_ok(&id, handshake::answer());
            }
            (Some(id), _) if !initialized => {
                out.respond_err(&id, INVALID_REQUEST, "send initialize first", None);
            }
            (Some(id), "status") => out.respond_ok(&id, service.status().to_json()),
            (Some(id), _) => {
                let work = request(&service, method, params);
                spawn_request(&out, &slots, &inflight, id, work);
            }
            // Unknown notifications are ignored.
            (None, m) if !NOTIFICATIONS_IN.contains(&m) => {}
            (None, "shutdown") => break,
            (None, "$/cancel") => cancel(&inflight, &params),
            // `hostParamsChanged`: nothing in host params concerns this sidecar; never logged.
            (None, _) => {}
        }
    }
    service.stop().await;
    let pending: Vec<AbortHandle> = inflight
        .lock()
        .map(|mut table| table.drain().map(|(_, handle)| handle).collect())
        .unwrap_or_default();
    pending.iter().for_each(AbortHandle::abort);
    let _ = finish.send(());
    let _ = forwarding.await;
    out.close().await;
    Ok(())
}
