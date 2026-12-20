//! The command client against a scripted fake Discord.

mod support;

use std::time::Duration;

use lapis_discord::ipc::frame::{read_frame, write_frame, Opcode};
use lapis_discord::{Activity, ErrorCode, IpcClient};
use serde_json::{json, Value};
use support::APP;
use tokio::io::DuplexStream;

const READY: fn() -> Value = || json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}});

async fn send(s: &mut DuplexStream, op: Opcode, v: Value) {
    write_frame(s, op, &v).await.unwrap();
}

/// A connected client plus the Discord side of the stream.
async fn connected() -> (IpcClient<DuplexStream>, DuplexStream) {
    let (a, mut b) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let hello = read_frame(&mut b).await.unwrap();
        assert_eq!(hello.opcode, Opcode::Handshake);
        assert_eq!(hello.payload, json!({"v": 1, "client_id": APP}));
        send(&mut b, Opcode::Frame, READY()).await;
        b
    });
    let client = IpcClient::handshake(a, APP).await.unwrap();
    (client, server.await.unwrap())
}

#[tokio::test]
async fn handshake_waits_for_ready() {
    let (client, _) = connected().await;
    assert_eq!(client.application_id(), APP);
}

#[tokio::test]
async fn close_during_handshake_is_closed_with_discords_reason() {
    let (a, mut b) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move {
        read_frame(&mut b).await.unwrap();
        let close = json!({"code": 4000, "message": "Invalid Client ID"});
        send(&mut b, Opcode::Close, close).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    let err = IpcClient::handshake(a, APP).await.err().unwrap();
    assert_eq!(err.code, ErrorCode::Closed);
    assert!(err.message.contains("4000"), "{}", err.message);
    assert!(err.message.contains("Invalid Client ID"), "{}", err.message);
}

#[tokio::test]
async fn malformed_application_id_fails_the_handshake_without_sending() {
    let (a, _b) = tokio::io::duplex(64);
    let err = IpcClient::handshake(a, "lapis").await.err().unwrap();
    assert_eq!(err.code, ErrorCode::Handshake);
}

#[tokio::test(start_paused = true)]
async fn silent_discord_times_out_as_a_handshake_error() {
    let (a, _b) = tokio::io::duplex(1 << 16);
    let err = IpcClient::handshake(a, APP).await.err().unwrap();
    assert_eq!(err.code, ErrorCode::Handshake);
    assert!(err.message.contains("Social SDK"), "{}", err.message);
}

#[tokio::test]
async fn ping_is_answered_with_pong_and_replies_match_the_nonce() {
    let (mut client, mut b) = connected().await;
    let server = tokio::spawn(async move {
        let cmd = read_frame(&mut b).await.unwrap().payload;
        assert_eq!(cmd["cmd"], "SET_ACTIVITY");
        assert_eq!(cmd["args"]["pid"], 42);
        assert_eq!(cmd["args"]["activity"]["details"], "Exploring");
        let nonce = cmd["nonce"].clone();
        assert_eq!(nonce.as_str().unwrap().len(), 36);
        send(&mut b, Opcode::Ping, json!({"p": 1})).await;
        let pong = read_frame(&mut b).await.unwrap();
        assert_eq!((pong.opcode, pong.payload), (Opcode::Pong, json!({"p": 1})));
        // A reply for another nonce is skipped.
        send(
            &mut b,
            Opcode::Frame,
            json!({"cmd": "SET_ACTIVITY", "nonce": "other", "evt": "ERROR"}),
        )
        .await;
        send(
            &mut b,
            Opcode::Frame,
            json!({"cmd": "SET_ACTIVITY", "nonce": nonce, "evt": null, "data": {"ok": true}}),
        )
        .await;
        b
    });
    let activity = Activity {
        details: Some("Exploring".to_owned()),
        ..Activity::default()
    };
    let reply = client.set_activity(42, Some(&activity)).await.unwrap();
    assert_eq!(reply["data"]["ok"], true);
    server.await.unwrap();
}

#[tokio::test]
async fn error_event_is_rejected_with_discords_message() {
    let (mut client, mut b) = connected().await;
    tokio::spawn(async move {
        let cmd = read_frame(&mut b).await.unwrap().payload;
        let reply = json!({"cmd": "SET_ACTIVITY", "nonce": cmd["nonce"], "evt": "ERROR",
                           "data": {"code": 4000, "message": "child \"activity\" fails"}});
        send(&mut b, Opcode::Frame, reply).await;
        b
    });
    let err = client
        .set_activity(1, Some(&Activity::default()))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Rejected);
    assert!(err.message.contains("fails"), "{}", err.message);
}

#[tokio::test]
async fn clear_sends_a_null_activity() {
    let (mut client, mut b) = connected().await;
    let server = tokio::spawn(async move {
        let cmd = read_frame(&mut b).await.unwrap().payload;
        assert!(cmd["args"]["activity"].is_null());
        assert!(cmd["args"].as_object().unwrap().contains_key("activity"));
        let reply = json!({"cmd": "SET_ACTIVITY", "nonce": cmd["nonce"], "evt": null});
        send(&mut b, Opcode::Frame, reply).await;
        b
    });
    client.clear_activity(7).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn close_while_waiting_for_a_reply_is_closed() {
    let (mut client, mut b) = connected().await;
    tokio::spawn(async move {
        read_frame(&mut b).await.unwrap();
        send(
            &mut b,
            Opcode::Close,
            json!({"code": 1000, "message": "bye"}),
        )
        .await;
        b
    });
    let err = client.clear_activity(7).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Closed);
}
