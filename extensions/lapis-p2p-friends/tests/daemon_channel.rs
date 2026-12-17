//! P4: the real channel over a scripted daemon (no socket, no pipe).

mod support;

use lapis_p2p::daemon::{DaemonInput, RpcError};
use lapis_p2p_friends::channel::{
    AppChannel, ChannelError, ChannelEvent, Role, SendError, SendMode,
};
use lapis_p2p_friends::daemon::DaemonChannel;
use serde_json::json;
use std::sync::atomic::Ordering;
use support::scripted_daemon::*;
use support::{payload, pid, spec, TOPIC};

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";
const OTHER: &str = "CCCC-0003";

fn capabilities(names: &[&str]) -> serde_json::Value {
    let features: Vec<_> = names
        .iter()
        .map(|n| json!({ "name": n, "status": "stable" }))
        .collect();
    json!({ "version": "0.2.0", "features": features })
}

async fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<ChannelEvent>) -> ChannelEvent {
    rx.recv().await.expect("an event")
}

#[tokio::test(start_paused = true)]
async fn features_report_app_messages_when_the_daemon_lists_it() {
    let daemon = ScriptedDaemon::new().answer(
        "v1.capabilities",
        capabilities(&["transfer", "app.messages"]),
    );
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(channel.features().await.unwrap().app_messages);
    // A bare name is read too.
    let daemon =
        ScriptedDaemon::new().answer("v1.capabilities", json!({ "features": ["app.messages"] }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(channel.features().await.unwrap().app_messages);
}

#[tokio::test(start_paused = true)]
async fn features_report_missing_when_the_daemon_lacks_it() {
    let daemon =
        ScriptedDaemon::new().answer("v1.capabilities", capabilities(&["transfer", "pairing"]));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(!channel.features().await.unwrap().app_messages);
    // A daemon that does not know the call is a daemon without the feature.
    let daemon = ScriptedDaemon::new();
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(!channel.features().await.unwrap().app_messages);
}

#[tokio::test(start_paused = true)]
async fn a_failing_capabilities_call_is_unavailable_not_missing() {
    let daemon =
        ScriptedDaemon::new().fail("v1.capabilities", RpcError::Unavailable("gone".into()));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.features().await.unwrap_err(),
        ChannelError::Unavailable
    );
    let daemon = ScriptedDaemon::new().fail(
        "v1.capabilities",
        RpcError::Rpc {
            code: -32603,
            message: "boom".into(),
        },
    );
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.features().await.unwrap_err(),
        ChannelError::Failed { code: -32603, .. }
    ));
}

#[tokio::test(start_paused = true)]
async fn local_id_is_the_status_device_id_and_must_be_valid() {
    let (channel, _events) = channel_over(&ScriptedDaemon::new(), ME);
    assert_eq!(channel.local_id().await.unwrap(), pid(ME));
    let (channel, _events) = channel_over(&ScriptedDaemon::new(), "not a device id");
    assert!(matches!(
        channel.local_id().await.unwrap_err(),
        ChannelError::Failed { .. }
    ));
}

#[tokio::test(start_paused = true)]
async fn peers_list_maps_role_state_and_online() {
    let list = json!([
        { "deviceId": FRIEND, "name": "Friend", "role": "restricted", "state": "connected-lan",
          "features": ["app.messages"], "addresses": [] },
        { "deviceId": OTHER, "name": "Mine", "role": "full", "state": "relayed" },
        { "deviceId": "DDDD-0004", "role": "admin", "state": "disconnected" },
        { "deviceId": "EEEE-0005", "role": "restricted", "state": "dialing" },
        { "deviceId": "not valid", "role": "full", "state": "connected-wan" },
        { "name": "no id" }
    ]);
    let daemon = ScriptedDaemon::new().answer("v1.peers.list", list.clone());
    let (channel, _events) = channel_over(&daemon, ME);
    let peers = channel.peers().await.unwrap();
    let got: Vec<_> = peers
        .iter()
        .map(|p| {
            (
                p.device_id.as_str(),
                p.role.as_str(),
                p.online,
                p.features.len(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (FRIEND, "restricted", true, 1),
            (OTHER, "full", true, 0),
            ("DDDD-0004", "admin", false, 0),
            ("EEEE-0005", "restricted", false, 0),
        ]
    );
    assert_eq!(peers[0].name, "Friend");
    assert_eq!(peers[0].last_seen_at_ms, None);
    assert!(peers[1].role.is_own());
    // The wrapped form is read too.
    let daemon = ScriptedDaemon::new().answer("v1.peers.list", json!({ "peers": list }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.peers().await.unwrap().len(), 4);
    assert_eq!(daemon.params_of("v1.peers.list"), [json!({})]);
}

#[tokio::test(start_paused = true)]
async fn peer_connected_and_disconnected_events_become_channel_events() {
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    events.send(peer_event("peer.connected", FRIEND)).unwrap();
    events
        .send(peer_event("peer.disconnected", FRIEND))
        .unwrap();
    events.send(peer_event("peer.added", OTHER)).unwrap();
    events.send(peer_event("peer.updated", OTHER)).unwrap();
    events
        .send(event("events.dropped", json!({ "count": 3 })))
        .unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::PeerOnline(pid(FRIEND)));
    assert_eq!(next(&mut rx).await, ChannelEvent::PeerOffline(pid(FRIEND)));
    for _ in 0..3 {
        assert_eq!(next(&mut rx).await, ChannelEvent::PeersChanged);
    }
}

#[tokio::test(start_paused = true)]
async fn unrelated_and_malformed_events_are_ignored() {
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    for ignored in [
        event("transfer.progress", json!({ "id": "t1" })),
        event("peer.connected", json!({})),
        event("peer.connected", json!(null)),
        event("peer.connected", json!("text")),
        event("peer.disconnected", json!({ "deviceId": "not valid" })),
        event("peer.discovered", json!({ "deviceId": FRIEND })),
        event("pair.started", json!({})),
        event("pair.succeeded", json!({ "deviceId": 7 })),
    ] {
        events.send(ignored).unwrap();
    }
    events.send(peer_event("peer.connected", OTHER)).unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::PeerOnline(pid(OTHER)));
}

#[tokio::test(start_paused = true)]
async fn a_lost_events_connection_emits_lost_once() {
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    events.send(DaemonInput::Lost).unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::Lost);
    assert!(rx.recv().await.is_none(), "the stream closes after Lost");
    // The daemon side vanishing without a Lost ends the stream the same way.
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    drop(events);
    assert_eq!(next(&mut rx).await, ChannelEvent::Lost);
    assert!(rx.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn subscribing_after_lost_opens_a_new_connection() {
    let first = Scripted::new(ScriptedDaemon::new(), ME);
    let second = Scripted::new(ScriptedDaemon::new(), ME);
    let (first_events, second_events) = (first.events.clone(), second.events.clone());
    let (opener, opens) = opener(vec![first, second]);
    let channel = DaemonChannel::new(opener);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    assert_eq!(opens.load(Ordering::SeqCst), 1);
    first_events.send(DaemonInput::Lost).unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::Lost);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    assert_eq!(opens.load(Ordering::SeqCst), 2);
    second_events
        .send(peer_event("peer.connected", FRIEND))
        .unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::PeerOnline(pid(FRIEND)));
    // Nothing is left to open: the next loss is an outage until the opener works again.
    second_events.send(DaemonInput::Lost).unwrap();
    assert_eq!(next(&mut rx).await, ChannelEvent::Lost);
    assert_eq!(
        channel.local_id().await.unwrap_err(),
        ChannelError::Unavailable
    );
}

#[tokio::test(start_paused = true)]
async fn app_calls_without_the_feature_fail_with_missing_and_never_call_the_daemon() {
    let daemon = ScriptedDaemon::new().answer("v1.capabilities", capabilities(&["transfer"]));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel
            .set_topic(spec(TOPIC, &[Role::restricted()]))
            .await
            .unwrap_err(),
        ChannelError::Missing
    );
    assert_eq!(
        channel.remove_topic(TOPIC).await.unwrap_err(),
        ChannelError::Missing
    );
    let err = channel
        .send(&pid(FRIEND), TOPIC, payload("x"), SendMode::direct())
        .await
        .unwrap_err();
    assert_eq!(err, SendError::Unavailable);
    assert!(
        daemon.calls().iter().all(|c| c == "v1.capabilities"),
        "only the probe: {:?}",
        daemon.calls()
    );
    // The probe is made once per connection.
    assert_eq!(daemon.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn blocking_daemon_calls_do_not_stall_the_async_runtime() {
    let daemon = ScriptedDaemon::new().answer("v1.peers.list", json!([]));
    let (channel, _events) = channel_over(&daemon, ME);
    channel.local_id().await.unwrap();
    let gate = daemon.gate();
    // Paused time does not advance while a blocking task runs, so the proof is plain
    // progress: the runtime keeps polling other tasks while the call sits on its thread.
    let ticker = async {
        let mut ticks = 0;
        for _ in 0..50 {
            tokio::task::yield_now().await;
            ticks += 1;
        }
        gate.send(()).unwrap();
        ticks
    };
    let (peers, ticks) = tokio::join!(channel.peers(), ticker);
    assert_eq!(ticks, 50);
    assert!(peers.unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn queued_ids_is_a_gated_stub_and_never_calls_the_daemon_for_app_messages() {
    for (features, answer) in [
        ("transfer", ChannelError::Missing),
        ("app.messages", ChannelError::Unsupported),
    ] {
        let daemon = ScriptedDaemon::new().answer("v1.capabilities", capabilities(&[features]));
        let (channel, _events) = channel_over(&daemon, ME);
        assert_eq!(channel.queued_ids(&pid(FRIEND)).await, Err(answer));
        assert_eq!(daemon.calls(), ["v1.capabilities"]);
    }
    let daemon =
        ScriptedDaemon::new().fail("v1.capabilities", RpcError::Unavailable("gone".into()));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.queued_ids(&pid(FRIEND)).await,
        Err(ChannelError::Unavailable)
    );
}
