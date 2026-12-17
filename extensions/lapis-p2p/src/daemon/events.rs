//! Opening the daemon for a long-lived user (the device-group library): a request client
//! plus a channel of events filtered by type patterns.

use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

use super::conn::Connector;
use super::info::DaemonInfo;
use super::rpc::{spawn_events, spawn_requests, Daemon, DaemonClient, EventSink, RpcError};
use super::types::Event;

/// A further request connection, for calls that must not wait behind the others.
pub fn open_requests(
    address: &str,
    connector: &dyn Connector,
    timeout: Duration,
) -> Result<DaemonClient, RpcError> {
    let conn = connector
        .connect(address)
        .map_err(|e| RpcError::Unavailable(format!("cannot connect to the daemon: {e}")))?;
    Ok(spawn_requests(conn, timeout))
}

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
    let (client, received, device_id) =
        open_address(&info.control_address, connector, types, timeout)?;
    if device_id != info.device_id {
        return Err(RpcError::Unavailable(
            "the daemon is a different device than daemon.json names".to_owned(),
        ));
    }
    Ok((client, received))
}

/// Opens both connections to the daemon at `address`, subscribes to `types` and returns the
/// daemon's own device id from `v1.status`. Every failure is [`RpcError::Unavailable`].
pub fn open_address(
    address: &str,
    connector: &dyn Connector,
    types: &[&str],
    timeout: Duration,
) -> Result<(DaemonClient, Receiver<DaemonInput>, String), RpcError> {
    let params = json!({ "types": types });
    open_address_with(address, connector, timeout, |_| Ok(params))
}

/// [`open_address`] with the `v1.events.subscribe` params chosen by `params`, which may ask the
/// daemon first (for example for its capabilities).
pub fn open_address_with(
    address: &str,
    connector: &dyn Connector,
    timeout: Duration,
    params: impl FnOnce(&DaemonClient) -> Result<Value, RpcError>,
) -> Result<(DaemonClient, Receiver<DaemonInput>, String), RpcError> {
    let unavailable = |m: String| RpcError::Unavailable(m);
    let connect = || {
        connector
            .connect(address)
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
    let client = spawn_requests(request_conn, timeout);
    let params = params(&client)?;
    match spawn_events(events_conn, params, sink).recv_timeout(timeout) {
        Ok(Ok(())) => {}
        Ok(Err(m)) => return Err(unavailable(format!("subscribe failed: {m}"))),
        Err(_) => return Err(unavailable("subscribe timed out".to_owned())),
    }
    let status = client
        .call("v1.status", json!({}))
        .map_err(|e| unavailable(e.to_string()))?;
    match device_of(&status) {
        Some(id) => Ok((client, received, id)),
        None => Err(unavailable(
            "the daemon reported no valid device id".to_owned(),
        )),
    }
}

/// `deviceId` of a `v1.status` answer, when it is a valid daemon device id.
fn device_of(status: &Value) -> Option<String> {
    status
        .get("deviceId")
        .and_then(Value::as_str)
        .filter(|id| crate::group::ids::valid_device_id(id))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_check() {
        assert_eq!(
            device_of(&json!({"deviceId":"AB-CD"})).as_deref(),
            Some("AB-CD")
        );
        assert_eq!(device_of(&json!({"deviceId":"ab-cd"})), None);
        assert_eq!(device_of(&json!({"deviceId":""})), None);
        assert_eq!(device_of(&json!({})), None);
    }
}
