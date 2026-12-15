//! Serving one fake device over loopback TCP, with type-filtered `v1.events.subscribe`.

use std::sync::Arc;

use lapis_p2p::daemon::{Daemon, RpcError};
use serde_json::{json, Value};

use super::super::wire::{self, send, Writer};
use super::FakeNode;

impl FakeNode {
    /// Serves this device over loopback TCP with type-filtered `v1.events.subscribe`.
    pub fn serve_tcp(&self) -> u16 {
        let node = self.clone();
        wire::serve_tcp(Arc::new(move |request: &Value, writer: &Writer| {
            let id = request["id"].clone();
            let method = request["method"].as_str().unwrap_or_default();
            let params = request.get("params").cloned().unwrap_or(json!({}));
            let result = if method == "v1.events.subscribe" {
                let mut mesh = node.mesh.lock();
                let types: Vec<String> = params["types"]
                    .as_array()
                    .map(|t| {
                        t.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                mesh.dev(&node.id).tcp.push((writer.clone(), types));
                Ok(json!({"subscribed": true}))
            } else {
                node.call(method, params)
            };
            let reply = match result {
                Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                Err(RpcError::Rpc { code, message }) => {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
                }
                Err(RpcError::Unavailable(m)) => {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32003,"message":m}})
                }
            };
            send(writer, &reply);
        }))
    }
}
