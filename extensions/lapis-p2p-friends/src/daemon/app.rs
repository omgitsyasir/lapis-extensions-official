//! The app half of the channel: `v1.app.topics.set`, `v1.app.topics.remove` and `v1.app.send`
//! (lapis-p2p v0.2.0 A2). A daemon without the feature `app.messages` is never asked.

use lapis_p2p::daemon::RpcError;
use serde_json::{json, Value};

use super::{channel_error, DaemonChannel};
use crate::channel::{
    AppChannel, ChannelError, PeerId, SendError, SendMode, SendState, Sent, TopicSpec,
};

impl DaemonChannel {
    /// [`ChannelError::Missing`] unless the daemon has app messages (probed once per
    /// connection).
    async fn require_app_messages(&self) -> Result<(), ChannelError> {
        let known = match self.cached_app() {
            Some(known) => known,
            None => self.features().await?.app_messages,
        };
        known.then_some(()).ok_or(ChannelError::Missing)
    }

    async fn topic_call(&self, method: &str, params: Value) -> Result<(), ChannelError> {
        self.require_app_messages().await?;
        self.call(method, params).await.map_err(channel_error)?;
        Ok(())
    }

    pub(super) async fn app_set_topic(&self, spec: TopicSpec) -> Result<(), ChannelError> {
        let roles: Vec<&str> = spec.roles.iter().map(|r| r.as_str()).collect();
        let params = json!({ "topic": spec.topic, "roles": roles });
        self.topic_call("v1.app.topics.set", params).await
    }

    pub(super) async fn app_remove_topic(&self, topic: &str) -> Result<(), ChannelError> {
        let params = json!({ "topic": topic });
        self.topic_call("v1.app.topics.remove", params).await
    }

    pub(super) async fn app_send(
        &self,
        peer: &PeerId,
        topic: &str,
        data: Value,
        mode: SendMode,
    ) -> Result<Sent, SendError> {
        self.require_app_messages()
            .await
            .map_err(|_| SendError::Unavailable)?;
        let mut params = json!({ "peer": peer.as_str(), "topic": topic, "data": data });
        if mode.queue {
            params["queue"] = json!(true);
            if let Some(ttl) = mode.ttl_seconds {
                params["ttlSeconds"] = json!(ttl);
            }
        }
        if let Some(seconds) = mode.connect_timeout_seconds {
            params["connectTimeoutSeconds"] = json!(seconds);
        }
        let result =
            self.call_reasoned("v1.app.send", params)
                .await
                .map_err(|(e, reason)| match e {
                    RpcError::Unavailable(_) => SendError::Unavailable,
                    RpcError::Rpc { code, message } => {
                        SendError::from_reason(code, reason.as_deref(), message)
                    }
                })?;
        sent(&result).ok_or_else(|| SendError::Other {
            code: -32603,
            message: "the daemon gave no send state".to_owned(),
        })
    }
}

/// `{id, state}` of a `v1.app.send` result.
fn sent(result: &Value) -> Option<Sent> {
    let state = match result.get("state")?.as_str()? {
        "delivered" => SendState::Delivered,
        "queued" => SendState::Queued,
        _ => return None,
    };
    let id = result.get("id")?.as_str()?.to_owned();
    Some(Sent { id, state })
}
