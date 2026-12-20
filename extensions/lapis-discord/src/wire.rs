//! The `Service` sidecar wire (protocol v1, lapis-extension-sidecar.md "Long-lived sidecars
//! (Service)"): JSON-RPC 2.0 over stdin and stdout, one object per line. The engine sends
//! `initialize` and `status` requests and the notifications `shutdown`, `$/cancel`,
//! `hostParamsChanged` and `event`; this service sends `statusChanged` and its own requests
//! `getGame` and `getPresenceText`, whose answers are routed to the engine client.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use tokio::io::{AsyncRead, AsyncWrite, BufReader};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::contract::events::{self, Parsed};
use crate::focus::FocusProbe;
use crate::ipc::Connector;
use crate::presence::HostParams;
use crate::service::driver::{self, DriverDeps, DriverHandle, Input};
use crate::service::{Clock, DetectFn, LinkKind, LogFn, Status};

mod frame;
mod rate;

pub mod engine_calls;

use engine_calls::{Answer, EngineClient};
use frame::{read_line, Incoming, Line, Outbox, MAX_IN_LINE};

/// The methods the engine may call.
pub(crate) const METHODS: &[&str] = &["initialize", "status"];
/// The notifications the engine sends.
pub(crate) const NOTIFICATIONS_IN: &[&str] =
    &["shutdown", "$/cancel", "hostParamsChanged", "event"];

/// JSON-RPC server error: an error with `data.code` (read in engine answers).
pub(crate) const SERVER_ERROR: i64 = -32000;
/// JSON-RPC method not found.
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;

/// The protocol version this sidecar speaks.
const PROTOCOL_VERSION: u64 = 1;

/// What the service needs from the outside world.
pub struct Deps<C: Connector> {
    /// Opens Discord sessions (the real Discord, or a fake in tests).
    pub connector: C,
    pub probe: Arc<dyn FocusProbe>,
    pub clock: Arc<dyn Clock>,
    pub log: LogFn,
    pub detect_discord: DetectFn,
    /// The extension config file: the defaults layer of the settings.
    pub config: Map<String, Value>,
    /// The process Discord attributes the activity to.
    pub pid: u32,
}

/// The parts of [`Deps`] the driver takes on the first `initialize`.
struct Pending<C: Connector> {
    connector: C,
    probe: Arc<dyn FocusProbe>,
    clock: Arc<dyn Clock>,
    detect_discord: DetectFn,
    config: Map<String, Value>,
    pid: u32,
}

struct Running {
    handle: DriverHandle,
    forward: JoinHandle<()>,
}

/// The `hostParams` member of `initialize` or `hostParamsChanged`; anything else gives the
/// defaults. Never logged.
fn host_params(params: &Value) -> HostParams {
    HostParams::from_value(params.get("hostParams").unwrap_or(&Value::Null))
}

/// Forwards every status change as `statusChanged` (bursts are coalesced by the watch).
fn forward_status(out: Outbox, mut status: watch::Receiver<Status>) -> JoinHandle<()> {
    tokio::spawn(async move {
        while status.changed().await.is_ok() {
            let params = status.borrow_and_update().to_json();
            out.notify("statusChanged", params);
        }
    })
}

fn start<C: Connector>(
    pending: Pending<C>,
    log: &LogFn,
    engine: &Arc<EngineClient>,
    out: &Outbox,
    host: HostParams,
) -> Running {
    let deps = DriverDeps {
        connector: pending.connector,
        pid: pending.pid,
        probe: pending.probe,
        clock: pending.clock,
        log: log.clone(),
        detect_discord: pending.detect_discord,
        config: pending.config,
    };
    let handle = driver::spawn(deps, engine.clone(), host);
    let forward = forward_status(out.clone(), handle.status.clone());
    Running { handle, forward }
}

/// Serves one engine connection until `shutdown` or the end of `input`, then clears the
/// Discord activity (at most 5 s), flushes `output` and returns.
pub async fn serve<R, W, C>(input: R, output: W, deps: Deps<C>) -> std::io::Result<()>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
    C: Connector,
{
    let log = deps.log.clone();
    let detect_discord = deps.detect_discord.clone();
    let out = Outbox::start(output, log.clone());
    let engine = Arc::new(EngineClient::new(out.clone(), log.clone()));
    let mut pending = Some(Pending {
        connector: deps.connector,
        probe: deps.probe,
        clock: deps.clock,
        detect_discord: deps.detect_discord,
        config: deps.config,
        pid: deps.pid,
    });
    let mut running: Option<Running> = None;
    let mut reader = BufReader::new(input);
    loop {
        let text = match read_line(&mut reader, MAX_IN_LINE).await {
            Ok(Some(Line::Text(text))) => text,
            Ok(Some(Line::TooLong)) => {
                log("skipped an incoming line over 8 MiB");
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
        let params = msg.params.unwrap_or(Value::Null);
        let Some(method) = msg.method else {
            match msg.id {
                Some(id) => {
                    engine.route_response(&id, Answer::from_members(msg.result, msg.error));
                }
                None => log("skipped a message without a method or id"),
            }
            continue;
        };
        match (msg.id, method.as_str()) {
            (Some(id), m) if !METHODS.contains(&m) => {
                out.respond_err(&id, METHOD_NOT_FOUND, "method not found");
            }
            (Some(id), "initialize") => {
                let host = host_params(&params);
                match (&running, pending.take()) {
                    (None, Some(p)) => running = Some(start(p, &log, &engine, &out, host)),
                    (Some(r), _) => {
                        let _ = r.handle.input.send(Input::HostParams(host));
                    }
                    (None, None) => {}
                }
                out.respond_ok(&id, json!({ "protocolVersion": PROTOCOL_VERSION }));
            }
            (Some(id), "status") => {
                let mut status = running
                    .as_ref()
                    .map(|r| r.handle.status.borrow().clone())
                    .unwrap_or_default();
                status.detected = status.discord == LinkKind::Connected || (detect_discord)();
                out.respond_ok(&id, status.to_json());
            }
            (Some(id), _) => out.respond_err(&id, METHOD_NOT_FOUND, "method not found"),
            // Unknown notifications are ignored.
            (None, m) if !NOTIFICATIONS_IN.contains(&m) => {}
            (None, "shutdown") => break,
            (None, "hostParamsChanged") => {
                if let Some(r) = &running {
                    let _ = r.handle.input.send(Input::HostParams(host_params(&params)));
                }
            }
            (None, "event") => match events::parse(&params) {
                Parsed::Event(event) => {
                    if let Some(r) = &running {
                        let _ = r.handle.input.send(Input::Event(event));
                    }
                }
                Parsed::Ignored(kind) => {
                    log(&format!(
                        "ignored a {kind} event with missing or mistyped members"
                    ));
                }
                Parsed::Unknown => {}
            },
            // `$/cancel`: no request runs long enough to cancel.
            (None, _) => {}
        }
    }
    if let Some(r) = running {
        let _ = r.handle.input.send(Input::Shutdown);
        let _ = r.handle.task.await;
        r.forward.abort();
    }
    engine.close();
    out.close().await;
    Ok(())
}
