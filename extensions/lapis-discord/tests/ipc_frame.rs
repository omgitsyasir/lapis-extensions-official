//! Discord IPC framing: round trip, limits and bad input.

use lapis_discord::ipc::frame::{encode, read_frame, try_decode, write_frame, Opcode, MAX_FRAME};
use lapis_discord::ErrorCode;
use serde_json::json;
use tokio::io::AsyncWriteExt;

fn header(op: u32, len: u32) -> Vec<u8> {
    let mut out = op.to_le_bytes().to_vec();
    out.extend_from_slice(&len.to_le_bytes());
    out
}

#[tokio::test]
async fn round_trip_every_opcode() {
    let (mut a, mut b) = tokio::io::duplex(1 << 16);
    let ops = [
        Opcode::Handshake,
        Opcode::Frame,
        Opcode::Close,
        Opcode::Ping,
        Opcode::Pong,
    ];
    for (i, op) in ops.into_iter().enumerate() {
        let payload = json!({"n": i, "text": "héllo"});
        write_frame(&mut a, op, &payload).await.unwrap();
        let frame = read_frame(&mut b).await.unwrap();
        assert_eq!((frame.opcode, frame.payload), (op, payload));
    }
}

#[test]
fn encode_layout_is_little_endian() {
    let bytes = encode(Opcode::Frame, &json!({})).unwrap();
    assert_eq!(bytes, [1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
}

#[tokio::test]
async fn oversize_frames_are_rejected_before_reading_the_body() {
    let (mut a, mut b) = tokio::io::duplex(64);
    a.write_all(&header(1, (MAX_FRAME + 1) as u32))
        .await
        .unwrap();
    let err = read_frame(&mut b).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Protocol);

    let mut buf = header(1, u32::MAX);
    assert_eq!(try_decode(&mut buf).unwrap_err().code, ErrorCode::Protocol);

    let big = json!({"x": "a".repeat(MAX_FRAME)});
    assert_eq!(
        encode(Opcode::Frame, &big).unwrap_err().code,
        ErrorCode::Protocol
    );
}

#[tokio::test]
async fn unknown_opcode_and_bad_json_are_protocol_errors() {
    let (mut a, mut b) = tokio::io::duplex(64);
    a.write_all(&header(9, 2)).await.unwrap();
    a.write_all(b"{}").await.unwrap();
    assert_eq!(
        read_frame(&mut b).await.unwrap_err().code,
        ErrorCode::Protocol
    );

    let mut buf = header(1, 3);
    buf.extend_from_slice(b"{x}");
    assert_eq!(try_decode(&mut buf).unwrap_err().code, ErrorCode::Protocol);
}

#[test]
fn try_decode_waits_for_whole_frames_and_keeps_the_rest() {
    let mut whole = encode(Opcode::Ping, &json!({"a": 1})).unwrap();
    whole.extend(encode(Opcode::Pong, &json!({"b": 2})).unwrap());
    let mut buf = whole[..5].to_vec();
    assert!(try_decode(&mut buf).unwrap().is_none());
    buf = whole.clone();
    let first = try_decode(&mut buf).unwrap().unwrap();
    assert_eq!(first.opcode, Opcode::Ping);
    let second = try_decode(&mut buf).unwrap().unwrap();
    assert_eq!(second.payload, json!({"b": 2}));
    assert!(buf.is_empty());
}

#[tokio::test]
async fn end_of_stream_is_closed() {
    let (a, mut b) = tokio::io::duplex(64);
    drop(a);
    assert_eq!(
        read_frame(&mut b).await.unwrap_err().code,
        ErrorCode::Closed
    );
}
