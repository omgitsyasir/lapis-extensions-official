//! P7: what the sidecar tells core, as it appears on the wire.

mod support;

use lapis_p2p_friends::channel::{AppChannel, SendMode};
use lapis_p2p_friends::contract::wrapper::{encode, to_base64};
use serde_json::json;
use support::host::HostSim;

fn now() -> SendMode {
    SendMode::direct().with_connect_timeout(0)
}

#[tokio::test(start_paused = true)]
async fn friend_received_has_transport_and_message_only() {
    let mut host = HostSim::new();
    host.started().await;
    let bytes = "héllo\nsecond line \u{1F600}".as_bytes().to_vec();
    host.friend
        .send(host.me.id(), "lapis.friends", encode(&bytes), now())
        .await
        .unwrap();
    host.wait_until(|m| m.iter().any(|v| v["method"] == "friend.received"))
        .await;
    let received = host.notifications("friend.received");
    assert_eq!(received.len(), 1);
    let params = received[0].as_object().unwrap();
    let mut keys: Vec<_> = params.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["message", "transport"]);
    assert_eq!(
        params["transport"],
        json!({"kind": "p2p", "id": "FRIEND-0002"})
    );
    assert_eq!(params["message"], to_base64(&bytes));
}

#[tokio::test(start_paused = true)]
async fn friend_peer_seen_omits_last_seen_when_unknown() {
    let mut host = HostSim::new();
    host.started().await;
    // The own device (role full) is in scope from the start.
    host.wait_until(|m| m.iter().any(|v| v["method"] == "friend.peerSeen"))
        .await;
    let seen = host.notifications("friend.peerSeen");
    let own = seen
        .iter()
        .find(|p| p["transport"]["id"] == "OWN-0004")
        .unwrap();
    assert_eq!(own["online"], true);
    assert!(own.get("lastSeenAtMs").is_none(), "absent, not null: {own}");
    host.net.set_online(&host.own, false);
    host.wait_until(|m| {
        m.iter()
            .any(|v| v["method"] == "friend.peerSeen" && v["params"]["online"] == false)
    })
    .await;
    let seen = host.notifications("friend.peerSeen");
    assert!(seen.iter().all(|p| p.get("lastSeenAtMs").is_none()));
}

#[tokio::test(start_paused = true)]
async fn transport_ids_are_sent_after_initialize() {
    let mut host = HostSim::new();
    host.settle().await;
    assert!(
        host.notifications("friend.transportIds").is_empty(),
        "nothing before initialize"
    );
    host.started().await;
    let ids = host.notifications("friend.transportIds");
    assert_eq!(ids, [json!({"ids": [{"kind": "p2p", "id": "ME-0001"}]})]);
}

#[tokio::test(start_paused = true)]
async fn every_notification_is_exactly_one_line() {
    let mut host = HostSim::new();
    host.started().await;
    host.friend
        .send(host.me.id(), "lapis.friends", encode(b"a\nb\r\nc"), now())
        .await
        .unwrap();
    host.wait_until(|m| m.iter().any(|v| v["method"] == "friend.received"))
        .await;
    let lines = host.lines();
    assert!(lines.len() >= 4);
    for line in &lines {
        assert!(line.ends_with('\n'));
        assert!(
            !line[..line.len() - 1].contains(['\n', '\r']),
            "one object per line: {line:?}"
        );
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(value["jsonrpc"], "2.0");
        if value.get("id").is_none() {
            assert!(value["method"].is_string() && value.get("result").is_none());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_incoming_friend_message_reaches_the_host_through_the_wire() {
    let mut host = HostSim::new();
    host.started().await;
    // A friend sends, then the host answers one of its own requests: both flow on one pipe.
    let big = vec![0xAB_u8; 47_104];
    host.friend
        .send(host.me.id(), "lapis.friends", encode(&big), now())
        .await
        .unwrap();
    // The own device uses the own-device topic.
    host.own
        .send(host.me.id(), "lapis.friends.own", encode(b"own"), now())
        .await
        .unwrap();
    host.wait_until(|m| {
        m.iter()
            .filter(|v| v["method"] == "friend.received")
            .count()
            == 2
    })
    .await;
    let received = host.notifications("friend.received");
    assert_eq!(received[0]["message"], to_base64(&big));
    assert_eq!(received[1]["transport"]["id"], "OWN-0004");
    let status = host.request("status", json!({})).await;
    assert!(status.get("result").is_some());
}
