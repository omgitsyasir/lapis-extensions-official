//! `v1.peers.list`, `v1.peers.remove`, `v1.peer.role`, `v1.peer.set` and invite pairing.

use serde_json::{json, Value};

use super::{err, strict, text, MeshState, Res};

/// Adds `b` to `a`'s trusted peers, or updates its role (and name when given).
pub fn upsert(st: &mut MeshState, a: &str, b: &str, name: &str, role: &str) {
    let peers = st.dev(a).config["peers"]
        .as_array_mut()
        .expect("peers list");
    match peers.iter_mut().find(|p| p["deviceId"] == b) {
        Some(p) => {
            p["role"] = json!(role);
            if !name.is_empty() {
                p["name"] = json!(name);
            }
        }
        None => peers.push(json!({"deviceId": b, "name": name, "role": role})),
    }
}

fn status(st: &MeshState, me: &str, other: &str) -> Option<Value> {
    let peers = st.devs.get(me)?.config["peers"].as_array()?;
    let p = peers.iter().find(|p| p["deviceId"] == other)?;
    let state = if st.linked(me, other) {
        "connected-lan"
    } else {
        "disconnected"
    };
    let name = p["name"].as_str().filter(|n| !n.is_empty());
    Some(
        json!({"deviceId": other, "name": name, "role": p["role"], "state": state,
        "transport": if state == "disconnected" { Value::Null } else { json!("quic") },
        "autoAccept": true}),
    )
}

fn known(st: &MeshState, me: &str, other: &str) -> Res {
    status(st, me, other).ok_or_else(|| err(-32602, format!("unknown peer {other}")))
}

fn session_of(code: &str) -> &str {
    code.rsplit_once("id=").map_or(code, |(_, sid)| sid)
}

pub fn handle(st: &mut MeshState, caller: &str, method: &str, params: &Value) -> Res {
    match method {
        "v1.peers.list" => {
            strict(params, &[])?;
            let ids: Vec<String> = st.dev(caller).config["peers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["deviceId"].as_str().map(str::to_owned))
                .collect();
            Ok(Value::Array(
                ids.iter().filter_map(|id| status(st, caller, id)).collect(),
            ))
        }
        "v1.peers.remove" => {
            strict(params, &["deviceId"])?;
            let id = text(params, "deviceId")?;
            known(st, caller, id)?;
            let peers = st.dev(caller).config["peers"]
                .as_array_mut()
                .expect("peers");
            peers.retain(|p| p["deviceId"] != id);
            Ok(json!({"ok": true}))
        }
        "v1.peer.role" => {
            strict(params, &["peer", "role"])?;
            let (peer, role) = (text(params, "peer")?, text(params, "role")?);
            if !matches!(role, "restricted" | "full" | "admin") {
                return Err(err(-32602, format!("invalid role {role}")));
            }
            known(st, caller, peer)?;
            upsert(st, caller, peer, "", role);
            known(st, caller, peer)
        }
        "v1.peer.set" => {
            strict(
                params,
                &["peer", "name", "introducer", "autoAccept", "overrides"],
            )?;
            let peer = text(params, "peer")?;
            let role = st
                .role(caller, peer)
                .ok_or_else(|| err(-32602, "unknown peer"))?;
            let name = params["name"].as_str().unwrap_or_default();
            upsert(st, caller, peer, name, &role);
            known(st, caller, peer)
        }
        "v1.pair.start" => {
            strict(params, &["mode", "ttlSeconds"])?;
            if params["mode"] != "invite" {
                return Err(err(-32602, "only invite mode is faked"));
            }
            let sid = st.next_id("s");
            st.sessions.insert(sid.clone(), caller.to_owned());
            Ok(json!({"sessionId": sid, "mode": "invite",
                "uri": format!("lapis://pair?v=1&id={sid}"), "expiresAt": "2026-01-01T00:10:00Z"}))
        }
        "v1.pair.accept" => {
            strict(params, &["code", "name"])?;
            let sid = session_of(text(params, "code")?).to_owned();
            let host = st
                .sessions
                .get(&sid)
                .cloned()
                .ok_or_else(|| err(-32004, "wrong or unknown code"))?;
            if st.role(caller, &host).is_some() {
                return Err(err(-32002, "already paired"));
            }
            st.sessions.remove(&sid);
            let name = params["name"].as_str().unwrap_or_default();
            upsert(st, caller, &host, name, "restricted");
            upsert(st, &host, caller, "", "restricted");
            st.set_link(caller, &host, true);
            st.emit(
                &host,
                "pair.succeeded",
                json!({"sessionId": sid, "deviceId": caller,
                "mode": "invite", "role": "host"}),
            );
            st.emit(
                caller,
                "pair.succeeded",
                json!({"deviceId": host, "mode": "invite",
                "role": "acceptor"}),
            );
            known(st, caller, &host)
        }
        "v1.pair.cancel" => {
            strict(params, &["sessionId"])?;
            let sid = text(params, "sessionId")?;
            st.sessions.remove(sid);
            Ok(json!({"ok": true}))
        }
        other => Err(err(-32601, format!("method not found: {other}"))),
    }
}
