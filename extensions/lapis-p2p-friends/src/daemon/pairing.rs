//! [`Pairing`] over `v1.pair.start`, `v1.pair.accept` and `v1.pair.cancel`.
//!
//! Params are exactly the documented members: the daemon decodes strictly, so there is no
//! `intent` until the daemon ships it. `v1.pair.start` runs in `invite` mode, whose
//! `lapis://pair` text works across networks.

use lapis_p2p::daemon::RpcError;
use serde_json::{json, Value};

use super::DaemonChannel;
use crate::channel::{AppChannel, PairError, Pairing, PeerId, PAIR_WRONG_CODE};
use crate::contract::limits::MAX_PAIRING_BYTES;

/// `-32003`: the daemon is up but cannot pair (networking is not running).
const UNAVAILABLE: i64 = -32003;

fn pair_error(e: RpcError) -> PairError {
    match e {
        RpcError::Unavailable(_) => PairError::Unavailable,
        RpcError::Rpc {
            code: PAIR_WRONG_CODE,
            ..
        } => PairError::Rejected,
        RpcError::Rpc {
            code: UNAVAILABLE, ..
        } => PairError::Unavailable,
        RpcError::Rpc { message, .. } => PairError::Failed(message),
    }
}

/// The invite text of a `v1.pair.start` result: a string, or an object with `uri`.
fn invite_text(result: &Value) -> Option<&str> {
    result
        .as_str()
        .or_else(|| result.get("uri").and_then(Value::as_str))
        .filter(|t| !t.is_empty())
}

fn device_of(result: &Value) -> Option<PeerId> {
    PeerId::parse(result.get("deviceId")?.as_str()?)
}

impl DaemonChannel {
    /// The peers the daemon trusts now. One failed look is retried once; `None` means the
    /// list is unknown (the caller must not treat every peer as new).
    async fn known_ids(&self) -> Option<Vec<PeerId>> {
        for _ in 0..2 {
            if let Ok(peers) = self.peers().await {
                return Some(peers.into_iter().map(|p| p.device_id).collect());
            }
        }
        None
    }
}

impl Pairing for DaemonChannel {
    async fn pair_start(&self, ttl_seconds: u64) -> Result<String, PairError> {
        let mut params = json!({
            "mode": "invite", "ttlSeconds": ttl_seconds, "maxBytes": MAX_PAIRING_BYTES
        });
        let mut answer = self.call_reasoned("v1.pair.start", params.clone()).await;
        // lapis-p2p v0.1.0 decodes strictly and refuses `maxBytes`.
        if matches!(answer, Err((RpcError::Rpc { code: -32602, .. }, _))) {
            if let Some(members) = params.as_object_mut() {
                members.remove("maxBytes");
            }
            answer = self.call_reasoned("v1.pair.start", params).await;
        }
        let result = answer.map_err(|(e, reason)| match reason.as_deref() {
            Some("invite-too-large") => {
                PairError::Failed(format!("no invite fits into {MAX_PAIRING_BYTES} bytes"))
            }
            _ => pair_error(e),
        })?;
        let text = invite_text(&result)
            .ok_or_else(|| PairError::Failed("the daemon gave no invite".to_owned()))?;
        if text.len() > MAX_PAIRING_BYTES {
            // Nobody can use this invite, so it is not left open at the daemon (best effort).
            if let Some(session) = result.get("sessionId").and_then(Value::as_str) {
                let cancel = json!({ "sessionId": session });
                let _ = self.call("v1.pair.cancel", cancel).await;
            }
            return Err(PairError::Failed(format!(
                "the invite is over {MAX_PAIRING_BYTES} bytes"
            )));
        }
        Ok(text.to_owned())
    }

    /// The inviter's device id comes from the result (`peers.Status`). Failing that, the
    /// devices that are new in `v1.peers.list` (read before and after the accept, each
    /// read retried once) decide: a `pair.succeeded` event picks among
    /// them, and a single new device is the one. Anything else is an error: the pairing
    /// happened, but this crate will not guess who it was with.
    async fn pair_accept(&self, pairing: &str) -> Result<PeerId, PairError> {
        let before = self.known_ids().await;
        let result = self
            .call("v1.pair.accept", json!({ "code": pairing }))
            .await
            .map_err(pair_error)?;
        if let Some(id) = device_of(&result) {
            return Ok(id);
        }
        let Some(known) = before else {
            return Err(PairError::Failed(
                "paired, but the peer list could not be read to tell with which device".to_owned(),
            ));
        };
        let fresh: Vec<PeerId> = self
            .known_ids()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|id| !known.contains(id))
            .collect();
        let by_event = self
            .recent_pairs()
            .into_iter()
            .rev()
            .find(|id| fresh.contains(id));
        match (by_event, fresh.as_slice()) {
            (Some(id), _) => Ok(id),
            (None, [only]) => Ok(only.clone()),
            _ => Err(PairError::Failed(
                "paired, but the daemon did not say with which device".to_owned(),
            )),
        }
    }
}
