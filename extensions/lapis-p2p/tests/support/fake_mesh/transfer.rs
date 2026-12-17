//! `v1.transfer.pull`, `v1.transfer.send`, `v1.transfer.cancel` and `v1.transfer.list`.
//! Transfers finish at once (the events follow the answer in the caller's queue), unless
//! the devices are not linked or the source holds its pulls.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::{err, strict, text, MeshState, Res};

fn record(st: &mut MeshState, owner: &str, rec: Value) -> Value {
    st.dev(owner).transfers.push(rec.clone());
    rec
}

fn set_state(st: &mut MeshState, owner: &str, id: &str, state: &str) {
    if let Some(t) = st.dev(owner).transfers.iter_mut().find(|t| t["id"] == id) {
        t["state"] = json!(state);
    }
}

/// The file a share ref names on `peer`, when `caller` may read it. As the real daemon: the
/// caller is a configured peer of any role, and it is allowed when the share has
/// `allowAllTrusted`, lists it in `allow`, or its role is `full` or `admin`.
fn resolve(st: &MeshState, peer: &str, caller: &str, share_ref: &str) -> Option<PathBuf> {
    let (name, sub) = share_ref.split_once('/')?;
    let role = st.role(peer, caller)?;
    let shares = st.devs.get(peer)?.config["shares"].as_array()?;
    let share = shares.iter().find(|s| s["name"] == name)?;
    let allowed = share["allowAllTrusted"] == true
        || share["allow"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == caller))
        || matches!(role.as_str(), "full" | "admin");
    if !allowed || sub.split('/').any(|s| s.is_empty() || s == "..") {
        return None;
    }
    let path = sub
        .split('/')
        .fold(PathBuf::from(share["path"].as_str()?), |p, s| p.join(s));
    std::fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.is_file())
        .map(|_| path)
}

fn copy_into(src: &Path, dir: &Path) -> (String, u64) {
    let name = src.file_name().unwrap().to_str().unwrap().to_owned();
    std::fs::create_dir_all(dir).unwrap();
    let size = std::fs::copy(src, dir.join(&name)).unwrap();
    (name, size)
}

pub fn handle(st: &mut MeshState, caller: &str, method: &str, params: &Value) -> Res {
    match method {
        "v1.transfer.pull" => {
            strict(
                params,
                &["peer", "share", "directory", "sources", "autoSources"],
            )?;
            let (peer, share) = (text(params, "peer")?, text(params, "share")?);
            let directory = params["directory"].as_str().unwrap_or_default().to_owned();
            st.dev(caller).pull_log.push(share.to_owned());
            let id = st.next_id("pull");
            let name = share.rsplit('/').next().unwrap_or_default();
            let answer = record(
                st,
                caller,
                json!({"id": id, "direction": "in", "peer": peer,
                "name": name, "state": "requested", "files": 1, "bytesTotal": 0, "bytesDone": 0,
                "share": share, "directory": directory}),
            );
            let held = st.devs.get(peer).is_none_or(|d| d.hold);
            if !st.linked(caller, peer) || held {
                return Ok(answer);
            }
            match resolve(st, peer, caller, share) {
                Some(src) => {
                    let (name, size) = copy_into(&src, Path::new(&directory));
                    set_state(st, caller, &id, "completed");
                    st.emit(
                        caller,
                        "transfer.completed",
                        json!({"id": id, "direction": "in",
                        "deviceId": peer, "name": name, "bytesTotal": size, "bytesDone": size}),
                    );
                }
                None => {
                    set_state(st, caller, &id, "failed");
                    st.emit(
                        caller,
                        "transfer.failed",
                        json!({"id": id, "direction": "in",
                        "deviceId": peer, "state": "failed", "reason": "share not available"}),
                    );
                }
            }
            Ok(answer)
        }
        "v1.transfer.send" => {
            strict(params, &["peer", "path"])?;
            let (peer, path) = (text(params, "peer")?, PathBuf::from(text(params, "path")?));
            if !path.is_absolute() || !path.is_file() {
                return Err(err(-32602, "path must be an existing absolute file"));
            }
            let id = st.next_id("send");
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let answer = record(
                st,
                caller,
                json!({"id": id, "direction": "out", "peer": peer,
                "name": name, "state": "offered", "files": 1, "bytesTotal": 0, "bytesDone": 0}),
            );
            let trusted = matches!(st.role(peer, caller).as_deref(), Some("full" | "admin"));
            if !st.linked(caller, peer) || !trusted {
                return Ok(answer);
            }
            let receiver = st.dev(peer);
            let dir = match receiver.config["transfer"]["directory"].as_str() {
                Some(dir) if !dir.is_empty() => PathBuf::from(dir),
                _ => receiver.default_recv.clone(),
            };
            let (name, size) = copy_into(&path, &dir);
            set_state(st, caller, &id, "completed");
            record(
                st,
                peer,
                json!({"id": id, "direction": "in", "peer": caller, "name": name,
                "state": "completed", "files": 1, "bytesTotal": size, "bytesDone": size,
                "directory": dir.to_str().unwrap()}),
            );
            let data = |dir: &str, dev: &str| {
                json!({"id": id, "direction": dir, "deviceId": dev, "name": name,
                    "bytesTotal": size, "bytesDone": size})
            };
            st.emit(peer, "transfer.completed", data("in", caller));
            st.emit(caller, "transfer.completed", data("out", peer));
            Ok(answer)
        }
        "v1.transfer.cancel" => {
            strict(params, &["id"])?;
            let id = text(params, "id")?;
            set_state(st, caller, id, "cancelled");
            Ok(json!({"ok": true}))
        }
        "v1.transfer.list" => {
            strict(params, &[])?;
            Ok(Value::Array(st.dev(caller).transfers.clone()))
        }
        other => Err(err(-32601, format!("method not found: {other}"))),
    }
}
