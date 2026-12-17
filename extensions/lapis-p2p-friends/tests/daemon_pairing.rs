//! P4: the real pairing over a scripted daemon.

mod support;

use lapis_p2p::daemon::RpcError;
use lapis_p2p_friends::channel::{AppChannel, ChannelEvent, PairError, Pairing};
use lapis_p2p_friends::daemon::DaemonChannel;
use serde_json::json;
use support::pid;
use support::scripted_daemon::*;

const ME: &str = "AAAA-0001";
const FRIEND: &str = "BBBB-0002";
const OTHER: &str = "CCCC-0003";
const INVITE: &str = "lapis://pair?v=1&id=ABCD";

fn peer(id: &str) -> serde_json::Value {
    json!({ "deviceId": id, "role": "restricted", "state": "connected-lan" })
}

#[tokio::test(start_paused = true)]
async fn pair_start_sends_invite_mode_and_ttl_without_intent() {
    let daemon = ScriptedDaemon::new().answer(
        "v1.pair.start",
        json!({ "sessionId": "s1", "mode": "invite", "uri": INVITE }),
    );
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_start(900).await.unwrap(), INVITE);
    // Exactly the documented members: the daemon decodes strictly.
    assert_eq!(
        daemon.params_of("v1.pair.start"),
        [json!({ "mode": "invite", "ttlSeconds": 900, "maxBytes": 2048 })]
    );
}

#[tokio::test(start_paused = true)]
async fn pair_start_accepts_a_string_or_an_object_result() {
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", json!(INVITE));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_start(60).await.unwrap(), INVITE);
    for bad in [
        json!({ "sessionId": "s", "code": "1234-ABCD" }),
        json!(""),
        json!(null),
    ] {
        let daemon = ScriptedDaemon::new().answer("v1.pair.start", bad);
        let (channel, _events) = channel_over(&daemon, ME);
        assert!(matches!(
            channel.pair_start(60).await,
            Err(PairError::Failed(_))
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn pair_start_over_2048_bytes_is_refused() {
    let big = format!("lapis://pair?{}", "x".repeat(2049 - 13));
    assert_eq!(big.len(), 2049);
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", json!({ "uri": big }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_start(60).await,
        Err(PairError::Failed(_))
    ));
    let fits = format!("lapis://pair?{}", "x".repeat(2048 - 13));
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", json!({ "uri": fits }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_start(60).await.unwrap().len(), 2048);
}

/// An invite of exactly `len` bytes.
fn invite_of(len: usize) -> String {
    let head = "lapis://pair?";
    format!("{head}{}", "x".repeat(len - head.len()))
}

#[tokio::test(start_paused = true)]
async fn pair_start_over_2048_bytes_cancels_the_daemon_session() {
    let answer = json!({ "sessionId": "s1", "uri": invite_of(2049) });
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", answer);
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_start(60).await,
        Err(PairError::Failed(_))
    ));
    // The cancel is unanswered here (-32601): its failure does not change the error.
    assert_eq!(daemon.calls(), ["v1.pair.start", "v1.pair.cancel"]);
    assert_eq!(
        daemon.params_of("v1.pair.cancel"),
        [json!({ "sessionId": "s1" })]
    );
}

#[tokio::test(start_paused = true)]
async fn pair_start_over_2048_bytes_without_a_session_id_fails_without_cancel() {
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", json!({ "uri": invite_of(2049) }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_start(60).await,
        Err(PairError::Failed(_))
    ));
    assert_eq!(daemon.calls(), ["v1.pair.start"]);
}

#[tokio::test(start_paused = true)]
async fn pair_start_at_exactly_2048_bytes_is_returned_and_nothing_is_cancelled() {
    let answer = json!({ "sessionId": "s1", "uri": invite_of(2048) });
    let daemon = ScriptedDaemon::new().answer("v1.pair.start", answer);
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_start(60).await.unwrap(), invite_of(2048));
    assert_eq!(daemon.calls(), ["v1.pair.start"]);
}

#[tokio::test(start_paused = true)]
async fn pair_accept_sends_the_code_and_reads_the_device_id_from_the_result() {
    let daemon = ScriptedDaemon::new().answer("v1.pair.accept", peer(FRIEND));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_accept(INVITE).await.unwrap(), pid(FRIEND));
    assert_eq!(
        daemon.params_of("v1.pair.accept"),
        [json!({ "code": INVITE })]
    );
}

#[tokio::test(start_paused = true)]
async fn pair_accept_falls_back_to_the_pair_succeeded_event() {
    // The answer names no device, and two devices are new: the event says which one paired.
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", Ok(json!([])))
        .answer("v1.peers.list", json!([peer(OTHER), peer(FRIEND)]))
        .answer("v1.pair.accept", json!({}));
    let (channel, events) = channel_over(&daemon, ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    events
        .send(event("pair.succeeded", json!({ "deviceId": FRIEND })))
        .unwrap();
    // Once the forwarded pairing is through, it was remembered too.
    assert_eq!(rx.recv().await.unwrap(), ChannelEvent::Paired(pid(FRIEND)));
    assert_eq!(channel.pair_accept(INVITE).await.unwrap(), pid(FRIEND));
}

#[tokio::test(start_paused = true)]
async fn pair_accept_falls_back_to_a_peers_list_diff() {
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", Ok(json!([peer(OTHER)])))
        .answer("v1.peers.list", json!([peer(OTHER), peer(FRIEND)]))
        .answer("v1.pair.accept", json!(null));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_accept(INVITE).await.unwrap(), pid(FRIEND));
    // Nothing new, or several new devices without an event: not guessed.
    let daemon = ScriptedDaemon::new()
        .answer("v1.peers.list", json!([peer(OTHER)]))
        .answer("v1.pair.accept", json!({}));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_accept(INVITE).await,
        Err(PairError::Failed(_))
    ));
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", Ok(json!([])))
        .answer("v1.peers.list", json!([peer(OTHER), peer(FRIEND)]))
        .answer("v1.pair.accept", json!({}));
    let (channel, _events) = channel_over(&daemon, ME);
    assert!(matches!(
        channel.pair_accept(INVITE).await,
        Err(PairError::Failed(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn pair_accept_wrong_code_is_rejected() {
    let rpc = |code, message: &str| RpcError::Rpc {
        code,
        message: message.into(),
    };
    for (error, want) in [
        (rpc(-32004, "wrong code"), PairError::Rejected),
        (
            rpc(-32003, "networking is not running"),
            PairError::Unavailable,
        ),
        (
            rpc(-32602, "bad code"),
            PairError::Failed("bad code".into()),
        ),
        (
            rpc(-32002, "already paired"),
            PairError::Failed("already paired".into()),
        ),
    ] {
        let daemon = ScriptedDaemon::new().fail("v1.pair.accept", error);
        let (channel, _events) = channel_over(&daemon, ME);
        assert_eq!(channel.pair_accept(INVITE).await.unwrap_err(), want);
    }
}

#[tokio::test(start_paused = true)]
async fn pairing_while_the_daemon_is_down_is_unavailable() {
    let (opener, opens) = opener(Vec::new());
    let channel = DaemonChannel::new(opener);
    assert_eq!(
        channel.pair_start(60).await.unwrap_err(),
        PairError::Unavailable
    );
    assert_eq!(
        channel.pair_accept(INVITE).await.unwrap_err(),
        PairError::Unavailable
    );
    assert!(
        opens.load(std::sync::atomic::Ordering::SeqCst) >= 2,
        "each call tries again"
    );
    let daemon = ScriptedDaemon::new().fail("v1.pair.start", RpcError::Unavailable("gone".into()));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(
        channel.pair_start(60).await.unwrap_err(),
        PairError::Unavailable
    );
}

fn list_error() -> Result<serde_json::Value, RpcError> {
    Err(RpcError::Rpc {
        code: -32603,
        message: "internal".to_owned(),
    })
}

#[tokio::test(start_paused = true)]
async fn pair_accept_retries_a_failed_peer_list_once() {
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", list_error())
        .then("v1.peers.list", Ok(json!([peer(OTHER)])))
        .answer("v1.peers.list", json!([peer(OTHER), peer(FRIEND)]))
        .answer("v1.pair.accept", json!({}));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_accept(INVITE).await.unwrap(), pid(FRIEND));
    let lists = daemon
        .calls()
        .iter()
        .filter(|c| *c == "v1.peers.list")
        .count();
    assert_eq!(
        lists, 3,
        "two reads before the accept (one retry), one after"
    );
}

#[tokio::test(start_paused = true)]
async fn pair_accept_does_not_treat_every_peer_as_new_when_the_list_stays_unreadable() {
    let daemon = ScriptedDaemon::new()
        .then("v1.peers.list", list_error())
        .then("v1.peers.list", list_error())
        .answer("v1.peers.list", json!([peer(FRIEND)]))
        .answer("v1.pair.accept", json!({}));
    let (channel, events) = channel_over(&daemon, ME);
    let mut rx = channel.subscribe(&[]).await.unwrap();
    // A pair.succeeded event is not enough to trust a pairing when "new" cannot be told.
    events
        .send(event("pair.succeeded", json!({ "deviceId": FRIEND })))
        .unwrap();
    assert_eq!(rx.recv().await.unwrap(), ChannelEvent::Paired(pid(FRIEND)));
    assert!(matches!(
        channel.pair_accept(INVITE).await,
        Err(PairError::Failed(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn pair_accept_with_a_device_id_in_the_result_needs_no_peer_list() {
    let daemon = ScriptedDaemon::new()
        .fail(
            "v1.peers.list",
            RpcError::Rpc {
                code: -32603,
                message: "x".to_owned(),
            },
        )
        .answer("v1.pair.accept", json!({ "deviceId": FRIEND }));
    let (channel, _events) = channel_over(&daemon, ME);
    assert_eq!(channel.pair_accept(INVITE).await.unwrap(), pid(FRIEND));
}
