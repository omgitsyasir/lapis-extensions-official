//! Run-2 audit fixes: `config.changed`, a daemon with app messages this client cannot use
//! yet, and the event connection closing when its consumer is gone.

mod support;

use lapis_p2p_friends::channel::{
    AppChannel, ChannelError, ChannelEvent, Pairing, SendError, SendMode,
};
use lapis_p2p_friends::daemon::{DaemonChannel, EVENT_TYPES};
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::service::{AppMessages, Deps, Notification, Service};
use serde_json::json;
use support::scripted_daemon::*;
use support::{payload, pid, spec, TOPIC};
use tokio::sync::mpsc::Receiver;

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";

fn app_daemon() -> ScriptedDaemon {
    ScriptedDaemon::new()
        .answer("v1.capabilities", json!({ "features": ["app.messages"] }))
        .answer("v1.peers.list", json!([]))
}

#[test]
fn the_event_types_include_config_changed() {
    assert!(EVENT_TYPES.contains(&"config.changed"));
}

#[tokio::test(start_paused = true)]
async fn a_config_changed_event_is_a_peers_changed_event() {
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    events
        .send(event("config.changed", json!({ "source": "rpc" })))
        .unwrap();
    assert_eq!(rx.recv().await.unwrap(), ChannelEvent::PeersChanged);
}

#[tokio::test(start_paused = true)]
async fn app_calls_with_the_feature_listed_are_unsupported_by_this_client() {
    let daemon = app_daemon();
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.set_topic(spec(TOPIC, &[])).await.unwrap_err(),
        ChannelError::Unsupported
    );
    assert_eq!(
        channel.remove_topic(TOPIC).await.unwrap_err(),
        ChannelError::Unsupported
    );
    let sent = channel
        .send(&pid(FRIEND), TOPIC, payload("x"), SendMode::direct())
        .await;
    assert_eq!(sent.unwrap_err(), SendError::Unavailable);
    assert!(daemon.calls().iter().all(|c| c == "v1.capabilities"));
}

#[tokio::test(start_paused = true)]
async fn status_blames_the_client_not_the_daemon_when_the_feature_is_listed() {
    let daemon = app_daemon();
    let (channel, _events) = channel_over(&daemon, ME);
    let (service, _notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    for _ in 0..100_000 {
        if service.status().problem.is_some() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let status = service.status();
    let problem = status.problem.expect("a problem");
    assert_eq!(problem.code, ErrorCode::AppMessagesUnsupportedClient);
    assert_eq!(problem.code.as_str(), "p2p.app-messages-unsupported-client");
    assert_ne!(problem.code, ErrorCode::AppMessagesMissing);
    assert_eq!(status.app_messages, AppMessages::Available);
    service.stop().await;
}

#[tokio::test(start_paused = true)]
async fn dropping_the_event_stream_closes_the_event_connection_promptly() {
    // The daemon is handed over with no other clone, so its drop signal says the event
    // connection (and the link that held it) is gone. The wait is on that channel, not a clock.
    let daemon = ScriptedDaemon::new();
    let gone = daemon.on_drop();
    let scripted = Scripted::new(daemon, ME);
    let events = scripted.events.clone();
    let (opener, _) = opener(vec![scripted]);
    let channel = DaemonChannel::new(opener);
    let rx = channel.subscribe(&[]).await.unwrap();
    assert!(events.send(peer_event("peer.connected", FRIEND)).is_ok());
    drop(rx);
    // The reader thread notices within its poll interval and lets go of the connection.
    let closed = tokio::task::spawn_blocking(move || gone.recv())
        .await
        .unwrap();
    assert!(
        closed.is_ok(),
        "the reader thread kept the event connection open"
    );
    assert!(events.send(peer_event("peer.connected", FRIEND)).is_err());
}

#[tokio::test(start_paused = true)]
async fn pair_succeeded_is_forwarded_as_paired_and_still_remembered() {
    // Both are new after the accept and the daemon names no device: only the remembered
    // `pair.succeeded` tells which one it was.
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", Ok(json!([])))
        .then(
            "v1.peers.list",
            Ok(json!([{ "deviceId": FRIEND }, { "deviceId": "CCCC-0003" }])),
        )
        .answer("v1.pair.accept", json!({}));
    let (channel, events) = channel_over(&daemon, ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    events
        .send(peer_event("pair.succeeded", "CCCC-0003"))
        .unwrap();
    assert_eq!(
        rx.recv().await.unwrap(),
        ChannelEvent::Paired(pid("CCCC-0003"))
    );
    assert_eq!(
        channel.pair_accept("invite").await.unwrap(),
        pid("CCCC-0003")
    );
}

/// A daemon without app messages that lists `FRIEND` in `state`.
fn daemon_listing_friend(state: &str) -> ScriptedDaemon {
    ScriptedDaemon::new()
        .answer("v1.capabilities", json!({ "features": [] }))
        .answer(
            "v1.peers.list",
            json!([{ "deviceId": FRIEND, "role": "restricted", "state": state }]),
        )
}

async fn next_seen(notes: &mut Receiver<Notification>) -> (String, bool) {
    loop {
        if let Notification::PeerSeen(p) = notes.recv().await.expect("the service runs") {
            return (p.transport.id, p.online);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_connected_restricted_peer_the_daemon_lists_is_reported_after_start() {
    let (channel, _events) = channel_over(&daemon_listing_friend("relayed"), ME);
    let (service, mut notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    service.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_peer_connected_event_after_the_start_is_reported_then_its_disconnect() {
    let (channel, events) = channel_over(&daemon_listing_friend("offline"), ME);
    let (service, mut notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    events.send(peer_event("peer.connected", FRIEND)).unwrap();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    events
        .send(peer_event("peer.disconnected", FRIEND))
        .unwrap();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), false));
    service.stop().await;
}
