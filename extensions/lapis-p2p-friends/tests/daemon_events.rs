//! Run-2 audit fixes: `config.changed`, a daemon with app messages this client cannot use
//! yet, and the event connection closing when its consumer is gone.

mod support;

use std::sync::mpsc::channel;
use std::time::Duration;

use lapis_p2p_friends::channel::{AppChannel, ChannelError, ChannelEvent, SendError, SendMode};
use lapis_p2p_friends::daemon::EVENT_TYPES;
use lapis_p2p_friends::error::ErrorCode;
use lapis_p2p_friends::service::{AppMessages, Deps, Service};
use serde_json::json;
use support::scripted_daemon::*;
use support::{payload, pid, spec, TOPIC};

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";

fn app_daemon() -> ScriptedDaemon {
    ScriptedDaemon::new()
        .answer("v1.capabilities", json!({ "features": ["app.messages"] }))
        .answer("v1.peers.list", json!([]))
}

/// Waits (really, on a blocking thread) while a reader thread works.
async fn real_pause() {
    let _ = tokio::task::spawn_blocking(|| {
        let (_keep, never) = channel::<()>();
        let _ = never.recv_timeout(Duration::from_millis(50));
    })
    .await;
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
    let (channel, events) = channel_over(&ScriptedDaemon::new(), ME);
    let rx = channel.subscribe(&[]).await.unwrap();
    assert!(events.send(peer_event("peer.connected", FRIEND)).is_ok());
    drop(rx);
    // The reader thread notices within its poll interval and drops its end of the connection.
    let mut closed = false;
    for _ in 0..40 {
        real_pause().await;
        if events.send(peer_event("peer.connected", FRIEND)).is_err() {
            closed = true;
            break;
        }
    }
    assert!(closed, "the reader thread kept the event connection open");
}
