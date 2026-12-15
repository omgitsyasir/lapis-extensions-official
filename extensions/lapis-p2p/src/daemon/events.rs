//! Opening the daemon for a long-lived user (the device-group library): a request client
//! plus a channel of events filtered by type patterns.

use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

use super::conn::Connector;
use super::info::DaemonInfo;
use super::rpc::{spawn_events, spawn_requests, Daemon, DaemonClient, EventSink, RpcError};
use super::types::Event;

/// What the events connection delivers.
#[derive(Debug, Clone)]
pub enum DaemonInput {
    Event(Event),
    /// The events connection ended; the daemon must be opened again.
    Lost,
}

/// Opens both connections, subscribes to `types` (for example `peer.*`) and checks the
/// daemon is the one `info` names. Every failure is [`RpcError::Unavailable`].
pub fn open(
    info: &DaemonInfo,
    connector: &dyn Connector,
    types: &[&str],
    timeout: Duration,
) -> Result<(DaemonClient, Receiver<DaemonInput>), RpcError> {
    let unavailable = |m: String| RpcError::Unavailable(m);
    let connect = || {
        connector
            .connect(&info.control_address)
            .map_err(|e| unavailable(format!("cannot connect to the daemon: {e}")))
    };
    let request_conn = connect()?;
    let events_conn = connect()?;

    let (inputs, received) = channel();
    let sink: EventSink = Box::new(move |event| match event {
        Some(event) => inputs.send(DaemonInput::Event(event)).is_ok(),
        None => {
            let _ = inputs.send(DaemonInput::Lost);
            false
        }
    });
    let types = types.iter().map(|t| (*t).to_owned()).collect();
    match spawn_events(events_conn, types, sink).recv_timeout(timeout) {
        Ok(Ok(())) => {}
        Ok(Err(m)) => return Err(unavailable(format!("subscribe failed: {m}"))),
        Err(_) => return Err(unavailable("subscribe timed out".to_owned())),
    }
    let client = spawn_requests(request_conn, timeout);
    let status = client
        .call("v1.status", json!({}))
        .map_err(|e| unavailable(e.to_string()))?;
    if !same_device(&status, &info.device_id) {
        return Err(unavailable(
            "the daemon is a different device than daemon.json names".to_owned(),
        ));
    }
    Ok((client, received))
}

fn same_device(status: &Value, device_id: &str) -> bool {
    status.get("deviceId").and_then(Value::as_str) == Some(device_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_check() {
        assert!(same_device(&json!({"deviceId":"AB-CD"}), "AB-CD"));
        assert!(!same_device(&json!({"deviceId":"AB-CE"}), "AB-CD"));
        assert!(!same_device(&json!({}), "AB-CD"));
    }
}
