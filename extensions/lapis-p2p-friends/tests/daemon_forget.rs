//! `friend.forgetPeer` over a scripted daemon: `v1.peers.remove {deviceId, ifRole}`, and
//! `v1.config.get {}` to explain a refusal.

mod support;

use lapis_p2p::daemon::{DaemonInput, RpcError};
use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Pairing};
use lapis_p2p_friends::contract::forget::ForgetPeerParams;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::daemon::DaemonChannel;
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::service::{forget_store, Deps, Service};
use serde_json::{json, Value};
use support::pid;
use support::scripted_daemon::*;

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";
const OTHER: &str = "CCCC-0003";

fn config(peers: Value) -> Value {
    json!({ "device": { "name": "me" }, "peers": peers })
}

fn removed_ok() -> Value {
    json!({ "ok": true })
}

fn rpc(code: i64) -> RpcError {
    RpcError::Rpc {
        code,
        message: "scripted".into(),
    }
}

fn if_restricted() -> Value {
    json!({ "deviceId": FRIEND, "ifRole": "restricted" })
}

/// `removed`, or the code of the request error.
async fn try_forget(
    daemon: &ScriptedDaemon,
    state_dir: Option<&std::path::Path>,
) -> Result<bool, ErrorCode> {
    let (channel, _events) = channel_over(daemon, ME);
    let mut deps = Deps::silent();
    deps.state_dir = state_dir.map(Into::into);
    let (service, _notes) = Service::new(channel.clone(), channel, deps);
    let params = ForgetPeerParams {
        transport: TransportId {
            kind: "p2p".into(),
            id: FRIEND.into(),
        },
        cause: Default::default(),
    };
    let answer = service.forget_peer(params).await;
    answer.map(|a| a.removed).map_err(|e| e.code)
}

#[tokio::test(start_paused = true)]
async fn forget_removes_with_if_role_restricted_in_one_call() {
    let daemon = ScriptedDaemon::new().answer("v1.peers.remove", removed_ok());
    assert_eq!(try_forget(&daemon, None).await, Ok(true));
    assert_eq!(daemon.calls(), ["v1.peers.remove"]);
    // Exactly the documented members: the daemon decodes strictly.
    assert_eq!(daemon.params_of("v1.peers.remove"), [if_restricted()]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_removal_of_a_peer_that_is_not_restricted_answers_removed_false() {
    for code in [-32002, -32602] {
        for role in [json!("full"), json!("admin"), json!("owner"), json!(7)] {
            let peers = json!([{ "deviceId": FRIEND, "role": role }]);
            let daemon = ScriptedDaemon::new()
                .fail("v1.peers.remove", rpc(code))
                .answer("v1.config.get", config(peers));
            assert_eq!(try_forget(&daemon, None).await, Ok(false), "{code} {role}");
            assert_eq!(daemon.calls(), ["v1.peers.remove", "v1.config.get"]);
            assert_eq!(daemon.params_of("v1.config.get"), [json!({})]);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_removal_of_an_absent_peer_answers_removed_false() {
    for peers in [json!([]), json!([{ "deviceId": OTHER }]), json!(null)] {
        let daemon = ScriptedDaemon::new()
            .fail("v1.peers.remove", rpc(-32602))
            .answer("v1.config.get", config(peers.clone()));
        assert_eq!(try_forget(&daemon, None).await, Ok(false), "{peers}");
        assert_eq!(daemon.params_of("v1.peers.remove").len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_v010_daemon_refusing_if_role_is_never_taken_for_not_found() {
    for peer in [
        json!({ "deviceId": FRIEND }),
        json!({ "deviceId": FRIEND, "role": "" }),
        json!({ "deviceId": FRIEND, "role": "restricted" }),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let daemon = ScriptedDaemon::new()
            .fail("v1.peers.remove", rpc(-32602))
            .answer("v1.config.get", config(json!([peer])));
        assert_eq!(
            try_forget(&daemon, Some(dir.path())).await,
            Err(ErrorCode::Unavailable),
            "{peer}"
        );
        let stored = forget_store::load(dir.path(), &|line| panic!("{line}"));
        assert!(stored.contains(&pid(FRIEND)), "{peer}");
        let removes = daemon.params_of("v1.peers.remove");
        assert!(removes.iter().all(|p| *p == if_restricted()), "{removes:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_refusal_the_config_cannot_explain_keeps_the_forget() {
    let answers = [
        Err(rpc(-32000)),
        Err(RpcError::Unavailable("gone".into())),
        Ok(json!({ "device": {} })),
        Ok(json!({ "peers": "none" })),
        Ok(json!(null)),
    ];
    for answer in answers {
        let dir = tempfile::tempdir().unwrap();
        let daemon = ScriptedDaemon::new()
            .fail("v1.peers.remove", rpc(-32602))
            .then("v1.config.get", answer.clone());
        assert_eq!(
            try_forget(&daemon, Some(dir.path())).await,
            Err(ErrorCode::Unavailable),
            "{answer:?}"
        );
        let stored = forget_store::load(dir.path(), &|line| panic!("{line}"));
        assert!(stored.contains(&pid(FRIEND)), "{answer:?}");
    }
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
    channel.remove_restricted_peer(&pid(FRIEND)).await.unwrap();
    // Without a device id in the result the newest recent pairing among the new peers decides:
    // the removed one is not among them any more.
    assert_eq!(channel.pair_accept("invite").await.unwrap(), pid(OTHER));
}
