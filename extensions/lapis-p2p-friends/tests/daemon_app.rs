//! The real app calls and `app.*` events over a scripted daemon (no socket, no pipe).

mod support;

use lapis_p2p::daemon::RpcError;
use lapis_p2p_friends::channel::{
    AppChannel, ChannelEvent, PairError, Pairing, Role, SendError, SendMode, SendState,
};
use serde_json::{json, Value};
use support::scripted_daemon::*;
use support::{payload, pid, spec, TOPIC};

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";

fn app_daemon() -> ScriptedDaemon {
    ScriptedDaemon::new().answer("v1.capabilities", json!({ "features": ["app.messages"] }))
}

#[tokio::test(start_paused = true)]
async fn topics_are_set_and_removed_with_the_documented_params() {
    let daemon = app_daemon()
        .answer("v1.app.topics.set", json!({}))
        .answer("v1.app.topics.remove", json!({ "ok": true }));
    let (channel, _events) = channel_over(&daemon, ME);
    let roles = [Role::restricted(), Role::full()];
    channel.set_topic(spec(TOPIC, &roles)).await.unwrap();
    channel.remove_topic(TOPIC).await.unwrap();
    assert_eq!(
        daemon.params_of("v1.app.topics.set"),
        [json!({ "topic": TOPIC, "roles": ["restricted", "full"] })]
    );
    assert_eq!(
        daemon.params_of("v1.app.topics.remove"),
        [json!({ "topic": TOPIC })]
    );
}

#[tokio::test(start_paused = true)]
async fn send_without_and_with_ttl() {
    let daemon = app_daemon()
        .then(
            "v1.app.send",
            Ok(json!({ "id": "m1", "state": "delivered" })),
        )
        .then("v1.app.send", Ok(json!({ "id": "m2", "state": "queued" })));
    let (channel, _events) = channel_over(&daemon, ME);
    let peer = pid(FRIEND);
    let direct = SendMode::direct().with_connect_timeout(0);
    let first = channel.send(&peer, TOPIC, payload("x"), direct).await;
    assert_eq!(first.unwrap().state, SendState::Delivered);
    let queued = SendMode::queued(Some(60)).with_connect_timeout(0);
    let second = channel.send(&peer, TOPIC, payload("x"), queued).await;
    assert_eq!(second.unwrap().state, SendState::Queued);
    let base = json!({ "peer": FRIEND, "topic": TOPIC, "data": payload("x"),
                       "connectTimeoutSeconds": 0 });
    let mut with_ttl = base.clone();
    with_ttl["queue"] = Value::Bool(true);
    with_ttl["ttlSeconds"] = json!(60);
    assert_eq!(daemon.params_of("v1.app.send"), [base, with_ttl]);
}

#[tokio::test(start_paused = true)]
async fn send_errors_map_by_reason() {
    for (code, reason) in [
        (-32003, "peer-not-connected"),
        (-32003, "peer-unsupported"),
        (-32003, "no-ack"),
        (-32003, "no-receiver"),
        (-32005, "topic-not-available"),
        (-32002, "rate-limited"),
        (-32002, "queue-full"),
        (-32602, "unknown-peer"),
        (-32602, "invalid"),
    ] {
        let daemon = app_daemon().refuse("v1.app.send", code, reason);
        let (channel, _events) = channel_over(&daemon, ME);
        let error = channel
            .send(&pid(FRIEND), TOPIC, payload("x"), SendMode::direct())
            .await
            .unwrap_err();
        assert_eq!((error.reason(), error.code()), (Some(reason), Some(code)));
    }
    let daemon = app_daemon().fail("v1.app.send", RpcError::Unavailable("gone".into()));
    let (channel, _events) = channel_over(&daemon, ME);
    let sent = channel
        .send(&pid(FRIEND), TOPIC, payload("x"), SendMode::direct())
        .await;
    assert_eq!(sent.unwrap_err(), SendError::Unavailable);
}

#[tokio::test(start_paused = true)]
async fn app_events_become_channel_events_and_nothing_is_acknowledged() {
    let daemon = app_daemon();
    let (channel, events) = channel_over(&daemon, ME);
    let mut rx = channel.subscribe(&[TOPIC.to_owned()]).await.unwrap();
    let base = json!({ "id": "m1", "deviceId": FRIEND, "topic": TOPIC,
                       "data": payload("x"), "reason": "peer removed" });
    events.send(event("app.message", json!({}))).unwrap();
    for kind in ["app.message", "app.delivered", "app.expired", "app.denied"] {
        events.send(event(kind, base.clone())).unwrap();
    }
    let ChannelEvent::Message(message) = rx.recv().await.unwrap() else {
        panic!("a message");
    };
    assert_eq!((message.id.as_str(), &message.data), ("m1", &payload("x")));
    assert_eq!(message.device_id, pid(FRIEND));
    assert!(matches!(
        rx.recv().await.unwrap(),
        ChannelEvent::Delivered { .. }
    ));
    assert!(matches!(
        rx.recv().await.unwrap(),
        ChannelEvent::Expired { reason, .. } if reason == "peer removed"
    ));
    assert!(matches!(
        rx.recv().await.unwrap(),
        ChannelEvent::Denied { .. }
    ));
    assert!(daemon.calls().is_empty(), "{:?}", daemon.calls());
}

#[tokio::test(start_paused = true)]
async fn an_invite_too_large_is_a_failed_pairing_and_v010_is_asked_without_max_bytes() {
    let daemon = ScriptedDaemon::new().refuse("v1.pair.start", -32003, "invite-too-large");
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_start(60).await,
        Err(PairError::Failed(_))
    ));
    let refused = RpcError::Rpc {
        code: -32602,
        message: "unknown field".into(),
    };
    let daemon = ScriptedDaemon::new()
        .then("v1.pair.start", Err(refused))
        .answer("v1.pair.start", json!({ "uri": "lapis://pair?x" }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_start(60).await.unwrap(), "lapis://pair?x");
    assert_eq!(
        daemon.params_of("v1.pair.start"),
        [
            json!({ "mode": "invite", "ttlSeconds": 60, "maxBytes": 2048 }),
            json!({ "mode": "invite", "ttlSeconds": 60 })
        ]
    );
}
