//! P7: the Service protocol around the service: initialize, refusals, shutdown, framing.

mod support;

use serde_json::json;
use support::host::HostSim;

#[tokio::test(start_paused = true)]
async fn initialize_answers_protocol_version_1() {
    let mut host = HostSim::new();
    let answer = host.init().await;
    assert_eq!(answer["jsonrpc"], "2.0");
    assert_eq!(answer["result"], json!({"protocolVersion": 1}));
    assert!(answer.get("error").is_none());
}

#[tokio::test(start_paused = true)]
async fn initialize_ignores_unknown_members_and_host_params() {
    let mut host = HostSim::new();
    let params = json!({
        "protocolVersion": 7, "kind": "Service", "unknown": [1, 2],
        "hostParams": {"language": "de-DE", "secret": "HOSTSECRET"}
    });
    let answer = host.request("initialize", params).await;
    assert_eq!(answer["result"], json!({"protocolVersion": 1}));
    // A second initialize is answered again and starts nothing new.
    let again = host.request("initialize", json!({})).await;
    assert_eq!(again["result"], json!({"protocolVersion": 1}));
    assert!(host.log_lines().iter().all(|l| !l.contains("HOSTSECRET")));
}

#[tokio::test(start_paused = true)]
async fn requests_before_initialize_are_refused() {
    let mut host = HostSim::new();
    for method in [
        "status",
        "friend.send",
        "friend.pairStart",
        "friend.pairAccept",
    ] {
        let answer = host.request(method, json!({})).await;
        assert_eq!(answer["error"]["code"], -32600, "{method}");
    }
    host.init().await;
    let status = host.request("status", json!({})).await;
    assert!(status.get("error").is_none());
}

#[tokio::test(start_paused = true)]
async fn an_unknown_method_is_minus_32601() {
    let mut host = HostSim::new();
    host.init().await;
    let answer = host.request("friend.nope", json!({})).await;
    assert_eq!(answer["error"]["code"], -32601);
    assert!(answer["error"].get("data").is_none());
    // Before initialize too: the method is unknown, whatever the state.
    let mut early = HostSim::new();
    let answer = early.request("nope", json!({})).await;
    assert_eq!(answer["error"]["code"], -32601);
}

#[tokio::test(start_paused = true)]
async fn unknown_notifications_are_ignored() {
    let mut host = HostSim::new();
    host.init().await;
    host.notify("event", json!({"type": "run.started"})).await;
    host.notify("mystery", json!({})).await;
    let before = host.lines().len();
    let status = host.request("status", json!({})).await;
    assert!(status.get("result").is_some());
    // Only what the service itself says (never an answer to a notification) was added.
    let added = host.messages().into_iter().skip(before).count();
    assert!(added >= 1);
    assert!(host.messages().iter().all(|m| m["method"] != "mystery"));
    assert!(host.log_lines().is_empty());
}

#[tokio::test(start_paused = true)]
async fn shutdown_keeps_the_topics_and_ends_serve() {
    // lapis-p2p v0.2.0 A2: topics are daemon config and stay; without a subscription a sender
    // gets `no receiver`.
    let mut host = HostSim::new();
    host.started().await;
    assert_eq!(host.me.topics().len(), 2);
    host.shutdown().await.unwrap();
    assert_eq!(host.me.topics().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn end_of_input_keeps_the_topics_and_ends_serve() {
    let mut host = HostSim::new();
    host.started().await;
    host.close_input().await.unwrap();
    assert_eq!(host.me.topics().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn host_params_changed_is_ignored_and_never_logged() {
    let mut host = HostSim::new();
    host.init().await;
    host.notify(
        "hostParamsChanged",
        json!({"hostParams": {"language": "fr", "k": "HOSTSECRET"}}),
    )
    .await;
    host.notify("hostParamsChanged", json!("garbage HOSTSECRET"))
        .await;
    let status = host.request("status", json!({})).await;
    assert!(status.get("result").is_some());
    assert!(host.log_lines().iter().all(|l| !l.contains("HOSTSECRET")));
}

#[tokio::test(start_paused = true)]
async fn status_answers_before_the_daemon_is_up() {
    let mut host = HostSim::new();
    host.net.drop_connection(&host.me);
    host.init().await;
    let status = host.request("status", json!({})).await;
    assert_eq!(status["result"]["daemon"], "disconnected");
    assert_eq!(status["result"]["appMessages"], "unknown");
    let mut unconfigured = HostSim::not_configured("daemon.controlAddress is not set");
    unconfigured.init().await;
    unconfigured.settle().await;
    let status = unconfigured.request("status", json!({})).await;
    assert_eq!(status["result"]["daemon"], "notConfigured");
    assert_eq!(
        status["result"]["problem"]["code"],
        "p2p.daemon-not-configured"
    );
}

#[tokio::test(start_paused = true)]
async fn a_status_change_sends_status_changed() {
    let mut host = HostSim::new();
    host.started().await;
    let changed = host.notifications("statusChanged");
    let last = changed.last().unwrap();
    assert_eq!(last["daemon"], "connected");
    assert_eq!(last["appMessages"], "available");
    host.net.drop_connection(&host.me);
    host.wait_until(|m| {
        m.iter()
            .any(|v| v["method"] == "statusChanged" && v["params"]["daemon"] == "disconnected")
    })
    .await;
    let status = host.request("status", json!({})).await;
    assert_eq!(
        Some(&status["result"]),
        host.notifications("statusChanged").last()
    );
}

#[tokio::test(start_paused = true)]
async fn blank_and_garbage_lines_are_skipped_and_logged_without_content() {
    let mut host = HostSim::new();
    for line in [
        "",
        "   ",
        "garbage SECRETWORDS {",
        "[1,2,3]",
        "\"SECRETWORDS\"",
        "{\"id\":1}",
    ] {
        host.raw(line).await;
    }
    host.init().await;
    let logs = host.log_lines();
    assert!(!logs.is_empty());
    assert!(logs.iter().all(|l| !l.contains("SECRETWORDS")), "{logs:?}");
    // `{"id":1}` has no method, so it is skipped too: the only answer is the initialize one.
    let answers = host
        .messages()
        .into_iter()
        .filter(|m| m.get("id").is_some());
    assert_eq!(answers.count(), 1, "only the initialize answer");
}

#[tokio::test(start_paused = true)]
async fn an_incoming_line_over_the_limit_is_skipped() {
    let mut host = HostSim::new();
    host.init().await;
    let big = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":99,\"method\":\"status\",\"params\":\"{}\"}}",
        "x".repeat(1024 * 1024 + 10)
    );
    host.raw(&big).await;
    let status = host.request("status", json!({})).await;
    assert!(status.get("result").is_some());
    assert!(host.messages().iter().all(|m| m["id"] != 99));
    assert!(host.log_lines().iter().any(|l| l.contains("over 1 MiB")));
}

#[tokio::test(start_paused = true)]
async fn shutdown_writes_the_offline_peer_reports_before_closing() {
    let mut host = HostSim::new();
    host.started().await;
    host.wait_until(|m| {
        m.iter()
            .filter(|v| v["method"] == "friend.peerSeen")
            .count()
            == 2
    })
    .await;
    host.shutdown().await.unwrap();
    host.settle().await;
    let offline: Vec<_> = host
        .notifications("friend.peerSeen")
        .into_iter()
        .filter(|p| p["online"] == false)
        .map(|p| p["transport"]["id"].clone())
        .collect();
    assert_eq!(offline, ["FRIEND-0002", "OWN-0004"]);
}
