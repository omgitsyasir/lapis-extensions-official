//! Run-2 audit fixes: `config.changed`, a daemon with app messages this client cannot use
//! yet, and the event connection closing when its consumer is gone.

mod support;

use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, Pairing};
use lapis_p2p_friends::daemon::{DaemonChannel, EVENT_TYPES};
use lapis_p2p_friends::service::{Deps, Notification, Service};
use serde_json::json;
use support::pid;
use support::scripted_daemon::*;
use tokio::sync::mpsc::Receiver;

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";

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
    for _ in 0..200_000 {
        while let Ok(note) = notes.try_recv() {
            if let Notification::PeerSeen(p) = note {
                return (p.transport.id, p.online);
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    panic!("no peerSeen came");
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

const OTHER: &str = "CCCC-0003";

/// A peer list of (id, state), all `restricted`.
fn listed(peers: &[(&str, &str)]) -> serde_json::Value {
    let peers: Vec<_> = peers
        .iter()
        .map(|(id, state)| json!({ "deviceId": id, "role": "restricted", "state": state }))
        .collect();
    json!(peers)
}

fn listing(peers: &[(&str, &str)]) -> ScriptedDaemon {
    ScriptedDaemon::new()
        .answer("v1.capabilities", json!({ "features": [] }))
        .answer("v1.peers.list", listed(peers))
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_reports_offline_then_only_what_the_new_list_has_online() {
    let first = listing(&[(FRIEND, "relayed"), (OTHER, "relayed")]);
    let second = listing(&[(FRIEND, "offline"), (OTHER, "relayed")]);
    let (first, second) = (Scripted::new(first, ME), Scripted::new(second, ME));
    let (events, _keep) = (first.events.clone(), second.events.clone());
    let (open, _) = opener(vec![first, second]);
    let channel = DaemonChannel::new(open);
    let (service, mut notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    assert_eq!(next_seen(&mut notes).await, (OTHER.to_owned(), true));
    events.send(lapis_p2p::daemon::DaemonInput::Lost).unwrap();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), false));
    assert_eq!(next_seen(&mut notes).await, (OTHER.to_owned(), false));
    assert_eq!(next_seen(&mut notes).await, (OTHER.to_owned(), true));
    service.stop().await;
    assert_eq!(next_seen(&mut notes).await, (OTHER.to_owned(), false));
    assert!(notes.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_config_change_without_the_peer_reports_it_offline() {
    let daemon = listing(&[]).then("v1.peers.list", Ok(listed(&[(FRIEND, "relayed")])));
    let (channel, events) = channel_over(&daemon, ME);
    let (service, mut notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    events.send(event("config.changed", json!({}))).unwrap();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), false));
    service.stop().await;
}

#[tokio::test(start_paused = true)]
async fn an_unavailable_peer_list_call_reports_offline_and_opens_again() {
    let first = listing(&[])
        .then("v1.peers.list", Ok(listed(&[(FRIEND, "relayed")])))
        .then(
            "v1.peers.list",
            Err(lapis_p2p::daemon::RpcError::Unavailable("gone".to_owned())),
        );
    let second = listing(&[(FRIEND, "relayed")]);
    let (first, second) = (Scripted::new(first, ME), Scripted::new(second, ME));
    let (events, _keep) = (first.events.clone(), second.events.clone());
    let (open, opens) = opener(vec![first, second]);
    let channel = DaemonChannel::new(open);
    let (service, mut notes) = Service::new(channel.clone(), channel, Deps::silent());
    service.start();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    events.send(event("config.changed", json!({}))).unwrap();
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), false));
    assert_eq!(next_seen(&mut notes).await, (FRIEND.to_owned(), true));
    assert_eq!(opens.load(std::sync::atomic::Ordering::SeqCst), 2);
    service.stop().await;
}
