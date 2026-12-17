//! The capability probe: `v1.capabilities` lists the features of the daemon build.

use lapis_p2p::daemon::RpcError;
use serde_json::Value;

use super::{channel_error, DaemonChannel};
use crate::channel::{ChannelError, Features};

/// The feature name that means the daemon has app messages.
const APP_MESSAGES: &str = "app.messages";

/// Whether a `v1.capabilities` result lists [`APP_MESSAGES`]. A feature is a name or an object
/// with a `name` (the daemon's own shape).
pub fn lists_app_messages(capabilities: &Value) -> bool {
    capabilities
        .get("features")
        .and_then(Value::as_array)
        .is_some_and(|list| {
            list.iter().any(|f| {
                f.as_str() == Some(APP_MESSAGES)
                    || f.get("name").and_then(Value::as_str) == Some(APP_MESSAGES)
            })
        })
}

impl DaemonChannel {
    /// Asks the daemon what it can do. A daemon that does not know the call is a daemon
    /// without app messages; a call that fails is trouble, not an answer.
    pub(super) async fn probe_features(&self) -> Result<Features, ChannelError> {
        let link = self.link().await.map_err(channel_error)?;
        let app_messages = match self.call("v1.capabilities", serde_json::json!({})).await {
            Ok(value) => lists_app_messages(&value),
            Err(RpcError::Rpc { code: -32601, .. }) => false,
            Err(e) => return Err(channel_error(e)),
        };
        self.set_app(link.id, app_messages);
        Ok(Features { app_messages })
    }
}
