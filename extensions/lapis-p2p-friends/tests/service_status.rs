//! P6: the status object and `statusChanged`.

mod support;

use lapis_p2p_friends::service::{AppMessages, DaemonState, Deps, Notification, Service, Status};
use serde_json::json;
use support::rig::*;
use support::*;

fn changes(notes: &[Notification]) -> Vec<Status> {
    notes
        .iter()
        .filter_map(|n| match n {
            Notification::StatusChanged(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn problem_code(status: &Status) -> Option<&'static str> {
    status.problem.as_ref().map(|p| p.code.as_str())
}

#[tokio::test(start_paused = true)]
async fn status_is_connected_and_available_when_all_is_well() {
    let rig = Rig::started().await;
    let status = rig.service.status();
    assert_eq!(status.daemon, DaemonState::Connected);
    assert_eq!(status.app_messages, AppMessages::Available);
    assert_eq!(
        status.to_json(),
        json!({ "daemon": "connected", "appMessages": "available" })
    );
}

#[tokio::test(start_paused = true)]
async fn status_names_app_messages_missing() {
    let rig = Rig::new();
    rig.net.set_app_messages(&rig.me, false);
    rig.service.start();
    settle().await;
    let status = rig.service.status();
    assert_eq!(
        (status.daemon, status.app_messages),
        (DaemonState::Connected, AppMessages::Missing)
    );
    assert_eq!(problem_code(&status), Some("p2p.app-messages-missing"));
    let json = status.to_json();
    assert_eq!(json["problem"]["code"], "p2p.app-messages-missing");
    assert!(json["problem"]["message"].is_string());
}

#[tokio::test(start_paused = true)]
async fn status_names_daemon_not_configured() {
    let rig = Rig::new();
    let mut deps = Deps::silent();
    deps.not_configured = Some("daemon.controlAddress is not set; the launcher sets it".into());
    let (service, mut notes) = Service::new(rig.spy.clone(), rig.me.clone(), deps);
    service.start();
    settle().await;
    let status = service.status();
    assert_eq!(status.daemon, DaemonState::NotConfigured);
    assert_eq!(problem_code(&status), Some("p2p.daemon-not-configured"));
    assert_eq!(status.to_json()["daemon"], "notConfigured");
    assert_eq!(changes(&[notes.try_recv().unwrap()]).len(), 1);
    // It never touches the daemon and every send is unreachable.
    assert_eq!(
        rig.spy
            .peers_calls
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert!(rig.spy.topic_names().is_empty());
    let result = service
        .send(params(&[&rig.friend], b"x", None))
        .await
        .unwrap();
    assert_eq!(
        result.results[0].state,
        lapis_p2p_friends::contract::TransportState::Unreachable
    );
    service.stop().await;
}

#[tokio::test(start_paused = true)]
async fn status_names_daemon_unavailable_and_clears_it_on_reconnect() {
    let rig = Rig::started().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    let status = rig.service.status();
    assert_eq!(status.daemon, DaemonState::Disconnected);
    assert_eq!(status.app_messages, AppMessages::Unknown);
    assert_eq!(problem_code(&status), Some("p2p.daemon-unavailable"));
    advance(5).await;
    assert_eq!(
        problem_code(&rig.service.status()),
        Some("p2p.daemon-unavailable"),
        "still down"
    );
    rig.net.restore_connection(&rig.me);
    advance(10).await;
    let status = rig.service.status();
    assert_eq!(
        (status.daemon, problem_code(&status)),
        (DaemonState::Connected, None)
    );
}

#[tokio::test(start_paused = true)]
async fn status_names_topics_failed_and_clears_it_on_success() {
    let rig = Rig::new();
    rig.spy
        .fail_topics
        .store(1, std::sync::atomic::Ordering::SeqCst);
    rig.service.start();
    settle().await;
    let status = rig.service.status();
    assert_eq!(problem_code(&status), Some("p2p.topics-failed"));
    assert_eq!(
        (status.daemon, status.app_messages),
        (DaemonState::Connected, AppMessages::Available)
    );
    advance(1).await;
    assert_eq!(problem_code(&rig.service.status()), None);
}

#[tokio::test(start_paused = true)]
async fn status_changed_is_sent_once_per_change() {
    let mut rig = Rig::started().await;
    rig.net.drop_connection(&rig.me);
    settle().await;
    for _ in 0..4 {
        advance(30).await; // several failed retries change nothing
    }
    rig.net.restore_connection(&rig.me);
    advance(30).await;
    let seen = changes(&rig.drain());
    let summary: Vec<_> = seen.iter().map(|s| (s.daemon, problem_code(s))).collect();
    assert_eq!(
        summary,
        [
            (DaemonState::Connected, None),
            (DaemonState::Disconnected, Some("p2p.daemon-unavailable")),
            (DaemonState::Connected, None),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn status_never_contains_message_bytes_or_peer_names() {
    let rig = Rig::new();
    let states = [
        Status::starting(),
        Status::disconnected(
            lapis_p2p_friends::error::ErrorCode::DaemonUnavailable,
            "the lapis-p2p daemon is not reachable",
        ),
    ];
    rig.net.set_app_messages(&rig.me, false);
    rig.service.start();
    settle().await;
    let missing = rig.service.status();
    for status in states.iter().chain([&missing]) {
        let text = status.to_json().to_string();
        for needle in ["FRIEND", "OWN-", "ME-0001", "device ", "SECRET"] {
            assert!(!text.contains(needle), "{text} contains {needle}");
        }
    }
}
