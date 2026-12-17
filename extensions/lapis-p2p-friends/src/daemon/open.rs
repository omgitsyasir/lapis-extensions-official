//! Opening the real daemon: the event subscription depends on its capabilities, and every
//! `v1.app.send` gets a connection of its own, so sends wait neither for each other nor hold
//! up the other calls while a peer takes its time to acknowledge.

use std::sync::Arc;
use std::time::Duration;

use lapis_p2p::daemon::events::{open_address_with, open_requests};
use lapis_p2p::daemon::rpc::Failure;
use lapis_p2p::daemon::{Connector, Daemon, DaemonClient, RpcError};
use serde_json::{json, Value};

use super::features::lists_app_messages;
use super::{Opened, Opener, APP_EVENT_TYPES, EVENT_TYPES};
use crate::contract::topics::TOPIC_FRIENDS;

/// How long one `v1.app.send` may take: the daemon waits up to 10 s for the acknowledgement.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(20);

/// The `v1.events.subscribe` params. Without app messages there is no `topics` member.
fn subscription(daemon: &dyn Daemon) -> Result<Value, RpcError> {
    let app = match daemon.call("v1.capabilities", json!({})) {
        Ok(value) => lists_app_messages(&value),
        Err(RpcError::Rpc { code: -32601, .. }) => false,
        Err(e) => return Err(e),
    };
    if !app {
        return Ok(json!({ "types": EVENT_TYPES }));
    }
    let types: Vec<&str> = EVENT_TYPES.into_iter().chain(APP_EVENT_TYPES).collect();
    Ok(json!({ "types": types, "topics": [TOPIC_FRIENDS] }))
}

struct Split {
    client: DaemonClient,
    address: String,
    connector: Arc<dyn Connector>,
}

impl Daemon for Split {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.call_reasoned(method, params).map_err(|(e, _)| e)
    }

    fn call_reasoned(&self, method: &str, params: Value) -> Result<Value, Failure> {
        if method != "v1.app.send" {
            return self.client.call_reasoned(method, params);
        }
        open_requests(&self.address, self.connector.as_ref(), SEND_TIMEOUT)
            .map_err(|e| (e, None))?
            .call_reasoned(method, params)
    }
}

/// The opener of the daemon at `address`; `timeout` bounds every call but a send.
pub fn opener_for(address: String, connector: Arc<dyn Connector>, timeout: Duration) -> Opener {
    Box::new(move || {
        let (client, events, local_id) =
            open_address_with(&address, connector.as_ref(), timeout, |c| subscription(c))?;
        Ok(Opened {
            daemon: Arc::new(Split {
                client,
                address: address.clone(),
                connector: connector.clone(),
            }),
            events,
            local_id,
        })
    })
}
