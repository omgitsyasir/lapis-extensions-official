//! `friend.forgetPeer` over a scripted daemon: `v1.config.get {withVersion}` and
//! `v1.peers.remove {deviceId, ifVersion}`.

mod support;

use lapis_p2p::daemon::{DaemonInput, RpcError};
use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Pairing, RemoveError, Role};
use lapis_p2p_friends::contract::forget::ForgetPeerParams;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::daemon::DaemonChannel;
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::service::{Deps, Service};
use serde_json::{json, Value};
use support::pid;
use support::scripted_daemon::*;

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";
const OTHER: &str = "CCCC-0003";
const V1: &str = "0123456789abcdef";
const V2: &str = "fedcba9876543210";

fn config(version: &str, peers: Value) -> Value {
    json!({ "version": version, "value": { "device": { "name": "me" }, "peers": peers } })
}

/// As the daemon writes a restricted peer: without a `role` member.
fn restricted_friend() -> Value {
    json!([{ "deviceId": FRIEND, "name": "Friend", "addresses": ["dynamic"] }])
}

fn removed_ok() -> Value {
    json!({ "ok": true, "configVersion": V2 })
}

fn rpc(code: i64) -> RpcError {
    RpcError::Rpc {
        code,
        message: "scripted".into(),
    }
}

async fn forget(daemon: &ScriptedDaemon, id: &str) -> bool {
    try_forget(daemon, id).await.unwrap()
}

/// `removed`, or the code of the request error.
async fn try_forget(daemon: &ScriptedDaemon, id: &str) -> Result<bool, ErrorCode> {
    let (channel, _events) = channel_over(daemon, ME);
    let (service, _notes) = Service::new(channel.clone(), channel, Deps::silent());
    let params = ForgetPeerParams {
        transport: TransportId {
            kind: "p2p".into(),
            id: id.into(),
        },
        cause: Default::default(),
    };
    let answer = service.forget_peer(params).await;
    answer.map(|a| a.removed).map_err(|e| e.code)
}

#[tokio::test(start_paused = true)]
async fn forget_reads_the_config_with_its_version_then_removes_with_if_version() {
    let daemon = ScriptedDaemon::new()
        .answer("v1.config.get", config(V1, restricted_friend()))
        .answer("v1.peers.remove", removed_ok());
    assert!(forget(&daemon, FRIEND).await);
    // `v1.capabilities` is the probe for queued messages: this daemon has no app messages.
    assert_eq!(
        daemon.calls(),
        ["v1.config.get", "v1.capabilities", "v1.peers.remove"]
    );
    // Exactly the documented members: the daemon decodes strictly.
    assert_eq!(
        daemon.params_of("v1.config.get"),
        [json!({ "withVersion": true })]
    );
    assert_eq!(
        daemon.params_of("v1.peers.remove"),
        [json!({ "deviceId": FRIEND, "ifVersion": V1 })]
    );
}

#[tokio::test(start_paused = true)]
async fn a_config_peer_without_a_role_is_restricted() {
    let peers = json!([
        { "deviceId": FRIEND },
        { "deviceId": OTHER, "role": "" },
        { "deviceId": "DDDD-0004", "role": "restricted" },
        { "deviceId": "EEEE-0005", "role": "full" },
        { "deviceId": "FFFF-0006", "role": 7 },
        { "deviceId": "not an id" },
    ]);
    let daemon = ScriptedDaemon::new().answer("v1.config.get", config(V1, peers));
    let (channel, _events) = channel_over(&daemon, ME);
    let snapshot = channel.role_snapshot().await.unwrap();
    assert_eq!(snapshot.version, V1);
    assert_eq!(snapshot.roles.len(), 5);
    for id in [FRIEND, OTHER, "DDDD-0004"] {
        assert_eq!(snapshot.roles[&pid(id)], Role::restricted(), "{id}");
    }
    assert_eq!(snapshot.roles[&pid("EEEE-0005")], Role::full());
    assert!(!snapshot.roles[&pid("FFFF-0006")].is_restricted());
    // A config without peers has none.
    let daemon = ScriptedDaemon::new().answer(
        "v1.config.get",
        json!({ "version": V1, "value": { "device": {} } }),
    );
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(channel.role_snapshot().await.unwrap().roles.is_empty());
}

#[tokio::test(start_paused = true)]
async fn full_admin_and_unknown_roles_never_reach_peers_remove() {
    for role in [json!("full"), json!("admin"), json!("owner"), json!(null)] {
        let peers = json!([{ "deviceId": FRIEND, "role": role }]);
        let daemon = ScriptedDaemon::new()
            .answer("v1.config.get", config(V1, peers))
            .answer("v1.peers.remove", removed_ok());
        assert!(!forget(&daemon, FRIEND).await, "{role}");
        assert_eq!(daemon.calls(), ["v1.config.get"], "{role}");
    }
}

#[tokio::test(start_paused = true)]
async fn version_mismatch_is_stale_and_retried_from_a_fresh_read() {
    let daemon = ScriptedDaemon::new()
        .then("v1.config.get", Ok(config(V1, restricted_friend())))
        .then("v1.config.get", Ok(config(V2, restricted_friend())))
        .then("v1.peers.remove", Err(rpc(-32002)))
        .answer("v1.peers.remove", removed_ok());
    assert!(forget(&daemon, FRIEND).await);
    assert_eq!(
        daemon.calls(),
        [
            "v1.config.get",
            "v1.capabilities",
            "v1.peers.remove",
            "v1.config.get",
            "v1.peers.remove"
        ]
    );
    assert_eq!(
        daemon.params_of("v1.peers.remove"),
        [
            json!({ "deviceId": FRIEND, "ifVersion": V1 }),
            json!({ "deviceId": FRIEND, "ifVersion": V2 }),
        ]
    );
    // The fresh read decides: a role raised meanwhile ends it.
    let raised = json!([{ "deviceId": FRIEND, "role": "full" }]);
    let daemon = ScriptedDaemon::new()
        .then("v1.config.get", Ok(config(V1, restricted_friend())))
        .then("v1.config.get", Ok(config(V2, raised)))
        .fail("v1.peers.remove", rpc(-32002));
    assert!(!forget(&daemon, FRIEND).await);
    assert_eq!(daemon.params_of("v1.peers.remove").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_v010_daemon_refusing_with_version_is_unsupported_and_never_removes() {
    let daemon = ScriptedDaemon::new()
        .fail("v1.config.get", rpc(-32602))
        .answer("v1.peers.remove", removed_ok());
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.role_snapshot().await.unwrap_err(),
        RemoveError::Unsupported
    );
    assert_eq!(
        try_forget(&daemon, FRIEND).await,
        Err(ErrorCode::Unavailable)
    );
    assert_eq!(daemon.calls(), ["v1.config.get", "v1.config.get"]);
}

#[tokio::test(start_paused = true)]
async fn a_config_answer_without_a_version_is_unsupported() {
    let value = json!({ "peers": restricted_friend() });
    for answer in [
        // The bare value, as without `withVersion`.
        value.clone(),
        json!({ "value": value }),
        json!({ "version": "", "value": value }),
        json!({ "version": "0123456789ABCDEF", "value": value }),
        json!({ "version": "0123456789abcde", "value": value }),
        json!(null),
    ] {
        let daemon = ScriptedDaemon::new()
            .answer("v1.config.get", answer.clone())
            .answer("v1.peers.remove", removed_ok());
        let (channel, _events) = channel_over(&daemon, ME);
        assert_eq!(
            channel.role_snapshot().await.unwrap_err(),
            RemoveError::Unsupported,
            "{answer}"
        );
        assert_eq!(
            try_forget(&daemon, FRIEND).await,
            Err(ErrorCode::Unavailable),
            "{answer}"
        );
        assert!(daemon.params_of("v1.peers.remove").is_empty(), "{answer}");
    }
    // The daemon takes an empty `ifVersion` for "no check": nothing is sent without one.
    let daemon = ScriptedDaemon::new().answer("v1.peers.remove", removed_ok());
    let (channel, _events) = channel_over(&daemon, ME);
    for version in ["", "1", "not-a-version-xx"] {
        assert_eq!(
            channel.remove_peer_if(&pid(FRIEND), version).await,
            Err(RemoveError::Unsupported)
        );
    }
    assert!(daemon.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn peers_remove_not_found_is_not_found() {
    let daemon = ScriptedDaemon::new()
        .answer("v1.config.get", config(V1, restricted_friend()))
        .fail("v1.peers.remove", rpc(-32602));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.remove_peer_if(&pid(FRIEND), V1).await,
        Err(RemoveError::NotFound)
    );
    assert!(!forget(&daemon, FRIEND).await);
    // Not retried: one removal by the channel call, one by the service.
    assert_eq!(daemon.params_of("v1.peers.remove").len(), 2);
}

/// Sends `events`, then waits until the channel has seen all of them.
async fn deliver(
    channel: &DaemonChannel,
    sender: &std::sync::mpsc::Sender<DaemonInput>,
    events: &[DaemonInput],
) {
    let mut rx = channel.subscribe(&[]).await.unwrap();
    for event in events {
        sender.send(event.clone()).unwrap();
    }
    sender
        .send(peer_event("peer.connected", "DDDD-0004"))
        .unwrap();
    while !matches!(rx.recv().await, Some(ChannelEvent::PeerOnline(_))) {}
}

#[tokio::test(start_paused = true)]
async fn a_removed_peer_leaves_the_recent_pairs() {
    let list = |ids: &[&str]| {
        json!(ids
            .iter()
            .map(|id| json!({ "deviceId": id }))
            .collect::<Vec<_>>())
    };
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", Ok(list(&[])))
        .then("v1.peers.list", Ok(list(&[FRIEND, OTHER])))
        .answer("v1.pair.accept", json!({}))
        .answer("v1.peers.remove", removed_ok());
    let (channel, events) = channel_over(&daemon, ME);
    let paired = [
        peer_event("pair.succeeded", OTHER),
        peer_event("pair.succeeded", FRIEND),
    ];
    deliver(&channel, &events, &paired).await;
    channel.remove_peer_if(&pid(FRIEND), V1).await.unwrap();
    // Without a device id in the result the newest recent pairing among the new peers decides:
    // the removed one is not among them any more.
    assert_eq!(channel.pair_accept("invite").await.unwrap(), pid(OTHER));
}
