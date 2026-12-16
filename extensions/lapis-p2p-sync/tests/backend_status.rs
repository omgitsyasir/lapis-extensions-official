//! [`P2pBackend`] over a [`GroupRemote`] without a daemon (not configured, or one that never
//! answers), through the real wire: status read back with core's own `RemoteStatus`, the
//! capped member detail, `x.members`, and the not-configured and unknown-instance errors.

mod support;

use std::sync::Arc;

use lapis_domain::{RemoteAction, RemoteState, RemoteStatus};
use lapis_p2p::daemon::RpcError as DaemonError;
use lapis_p2p::group::{
    DaemonSource, GroupRemote, Limits, MemberState, MemberView, Opener, RemoteTiming,
};
use lapis_p2p::SystemClock;
use lapis_p2p_sync::wire::status::{detail, members_result, MAX_DETAIL_BYTES};
use lapis_p2p_sync::{P2pBackend, Server};
use serde_json::{json, Value};
use support::{initialize_line, parsed, quiet, RID};

fn backend(dir: &tempfile::TempDir, source: DaemonSource) -> P2pBackend {
    let remote = GroupRemote::new(
        dir.path().to_owned(),
        source,
        Arc::new(SystemClock::new()),
        RemoteTiming::default(),
        Limits::default(),
    );
    P2pBackend::new(remote)
}

fn unreachable() -> DaemonSource {
    let opener: Opener = Box::new(|| Err(DaemonError::Unavailable("pipe not found".into())));
    DaemonSource::Configured(opener)
}

/// Sends `initialize`, `configure` and then `method`; returns its answer.
fn ask(b: &mut P2pBackend, method: &str, params: Value) -> Value {
    let mut server = Server::new(b, quiet());
    server.handle_line(initialize_line().as_bytes());
    let configure = json!({"jsonrpc": "2.0", "id": 2, "method": "configure",
        "params": {"remoteId": RID, "config": {}, "secrets": {}}});
    let out = parsed(&server.handle_line(configure.to_string().as_bytes()));
    assert_eq!(out[0]["result"], json!({}));
    let msg = json!({"jsonrpc": "2.0", "id": 3, "method": method, "params": params});
    let out = parsed(&server.handle_line(msg.to_string().as_bytes()));
    out.into_iter().find(|m| m["id"] == 3).unwrap()
}

fn member(i: usize, name: &str) -> MemberView {
    MemberView {
        device_id: format!("{i:064x}"),
        name: name.to_owned(),
        role: "full".to_owned(),
        online: i.is_multiple_of(2),
        engine_device_id: Some(format!("9e2a0000-0000-4000-8000-{i:012}")),
        last_pull_at_ms: Some(1_797_422_400_999),
        head_seq: 3,
        fetched_seq: 2,
        pending_pulls: 1,
        state: MemberState::Behind,
    }
}

#[test]
fn not_configured_status_reads_back_through_core() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = backend(
        &dir,
        DaemonSource::NotConfigured("daemon.controlAddress is not set".into()),
    );
    let status = ask(&mut b, "status", json!({"remoteId": RID}))["result"].clone();
    let core = RemoteStatus::from_wire(&status).unwrap();
    assert_eq!(core.state, RemoteState::Error);
    assert_eq!(core.code.as_deref(), Some("remote.daemon-not-configured"));
    assert_eq!(core.action, Some(RemoteAction::EditConfig));
    assert!(core.message.unwrap().contains("controlAddress"));
    assert!(status.get("usedBytes").is_none() && status.get("quotaBytes").is_none());

    let push =
        json!({"remoteId": RID, "batchId": "7f9c0000-0000-4000-8000-000000000001", "ops": [1]});
    let e = ask(&mut b, "pushOps", push)["error"].clone();
    assert_eq!(
        e["data"],
        json!({"code": "remote.daemon-not-configured", "retryable": false})
    );
    let t = ask(&mut b, "test", json!({"remoteId": RID}))["result"].clone();
    assert_eq!(t["ok"], false);
    assert!(t["message"].is_string());
}

#[test]
fn an_unreachable_daemon_is_offline_and_retryable_through_core() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = backend(&dir, unreachable());
    let status = ask(&mut b, "status", json!({"remoteId": RID}))["result"].clone();
    let core = RemoteStatus::from_wire(&status).unwrap();
    assert_eq!(core.state, RemoteState::Offline);
    assert_eq!(core.code.as_deref(), Some("remote.offline"));
    let has = json!({"remoteId": RID, "hashes": ["a".repeat(64)]});
    let e = ask(&mut b, "hasBlobs", has)["error"].clone();
    assert_eq!(
        e["data"],
        json!({"code": "remote.offline", "retryable": true})
    );
}

#[test]
fn unknown_instances_fail_and_forget_of_one_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = backend(&dir, unreachable());
    let other = "3c1d0000-0000-4000-8000-000000000009";
    let e = ask(&mut b, "status", json!({"remoteId": other}))["error"].clone();
    assert_eq!(e["data"]["code"], "remote.unknown-instance");
    let e = ask(&mut b, "x.members", json!({"remoteId": other}))["error"].clone();
    assert_eq!(e["data"]["code"], "remote.unknown-instance");
    assert_eq!(
        ask(&mut b, "forget", json!({"remoteId": other}))["result"],
        json!({})
    );
    assert_eq!(
        ask(&mut b, "x.members", json!({}))["result"],
        json!({"members": []})
    );
    assert_eq!(
        ask(&mut b, "forget", json!({"remoteId": RID}))["result"],
        json!({})
    );
    assert!(!dir.path().join("instance.json").exists());
}

#[test]
fn detail_is_capped_at_64_members_and_16_kib_and_core_keeps_it() {
    let few: Vec<MemberView> = (0..3).map(|i| member(i, "Desk")).collect();
    let d = detail(&few);
    assert_eq!(d["members"].as_array().unwrap().len(), 3);
    assert!(d.get("truncated").is_none());
    assert_eq!(d["members"][0]["lastPullAt"], "2026-12-16T12:00:00Z");
    assert_eq!(d["members"][0]["state"], "behind");
    assert!(d["members"][0].get("headSeq").is_none());

    let many: Vec<MemberView> = (0..100).map(|i| member(i, &"é".repeat(100))).collect();
    let d = detail(&many);
    let list = d["members"].as_array().unwrap();
    assert!(list.len() < 64, "cut by size too: {}", list.len());
    assert_eq!(d["truncated"], true);
    assert!(serde_json::to_vec(&d).unwrap().len() <= MAX_DETAIL_BYTES);
    assert!(list.iter().all(|m| m["name"].as_str().unwrap().len() <= 64));
    let status = json!({"state": "degraded", "detail": d});
    assert_eq!(RemoteStatus::from_wire(&status).unwrap().detail, Some(d));

    let short: Vec<MemberView> = (0..80).map(|i| member(i, "")).collect();
    let list = detail(&short)["members"].as_array().unwrap().len();
    assert!(list <= 64);
}

#[test]
fn x_members_lists_every_member_uncut() {
    let many: Vec<MemberView> = (0..80).map(|i| member(i, &"n".repeat(100))).collect();
    let r = members_result(&many);
    let list = r["members"].as_array().unwrap();
    assert_eq!(list.len(), 80);
    assert_eq!(list[0]["name"].as_str().unwrap().len(), 100);
    for key in [
        "deviceId",
        "role",
        "online",
        "state",
        "engineDeviceId",
        "lastPullAt",
        "headSeq",
        "fetchedSeq",
        "pendingPulls",
    ] {
        assert!(list[0].get(key).is_some(), "{key}");
    }
}
