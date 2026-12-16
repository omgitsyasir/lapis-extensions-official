//! The wire status (lapis-sync.md 6.4) and member summaries of a [`StatusView`].
//! `usedBytes` and `quotaBytes` are never sent (no meaningful quota for a device group).

use lapis_p2p::group::remote::rfc3339;
use lapis_p2p::group::{MemberView, StatusKind, StatusView};
use serde_json::{json, Map, Value};

use crate::error::{DAEMON_NOT_CONFIGURED, FAILED, OFFLINE};

/// At most this many members in `detail.members`.
pub const MAX_DETAIL_MEMBERS: usize = 64;
/// A name in `detail` is cut to this many bytes.
pub const MAX_DETAIL_NAME_BYTES: usize = 64;
/// The largest `detail`, as JSON (core drops a bigger one).
pub const MAX_DETAIL_BYTES: usize = 16 * 1024;

fn cut(text: &str, max: usize) -> String {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// One member: `{deviceId, name, role, online, state, engineDeviceId?, lastPullAt?}`, plus
/// `headSeq`, `fetchedSeq` and `pendingPulls` when `full`.
pub fn member_json(m: &MemberView, name_max: usize, full: bool) -> Value {
    let mut v = json!({
        "deviceId": m.device_id,
        "name": cut(&m.name, name_max),
        "role": m.role,
        "online": m.online,
        "state": m.state.as_str(),
    });
    if let Some(id) = &m.engine_device_id {
        v["engineDeviceId"] = json!(id);
    }
    if let Some(ms) = m.last_pull_at_ms {
        v["lastPullAt"] = json!(rfc3339(ms));
    }
    if full {
        v["headSeq"] = json!(m.head_seq);
        v["fetchedSeq"] = json!(m.fetched_seq);
        v["pendingPulls"] = json!(m.pending_pulls);
    }
    v
}

/// `detail {members, truncated?}`: at most 64 members and 16 KiB.
pub fn detail(members: &[MemberView]) -> Value {
    let mut list: Vec<Value> = members
        .iter()
        .take(MAX_DETAIL_MEMBERS)
        .map(|m| member_json(m, MAX_DETAIL_NAME_BYTES, false))
        .collect();
    let mut truncated = members.len() > list.len();
    loop {
        let mut d = json!({ "members": list });
        if truncated {
            d["truncated"] = json!(true);
        }
        let size = serde_json::to_vec(&d).map_or(usize::MAX, |b| b.len());
        if size <= MAX_DETAIL_BYTES || list.is_empty() {
            return d;
        }
        list.pop();
        truncated = true;
    }
}

/// The status object of `status` and `statusChanged` (without `remoteId`).
pub fn status_json(view: &StatusView) -> Value {
    let (state, code, action) = match view.kind {
        StatusKind::Ok => ("ok", None, None),
        StatusKind::Degraded => ("degraded", None, None),
        StatusKind::Offline => ("offline", Some(OFFLINE), None),
        StatusKind::NotConfigured => ("error", Some(DAEMON_NOT_CONFIGURED), Some("editConfig")),
        StatusKind::Failed => ("error", Some(FAILED), None),
    };
    let mut v = Map::new();
    v.insert("state".into(), json!(state));
    if let Some(code) = code {
        v.insert("code".into(), json!(code));
    }
    if let Some(action) = action {
        v.insert("action".into(), json!(action));
    }
    if let Some(message) = &view.message {
        v.insert("message".into(), json!(cut(message, 8 * 1024)));
    }
    if !view.members.is_empty() {
        v.insert("detail".into(), detail(&view.members));
    }
    Value::Object(v)
}

/// The `x.members` result: every member, uncut.
pub fn members_result(members: &[MemberView]) -> Value {
    let list: Vec<Value> = members
        .iter()
        .map(|m| member_json(m, usize::MAX, true))
        .collect();
    json!({ "members": list })
}
