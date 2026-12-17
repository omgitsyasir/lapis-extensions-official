//! P1: the channel types and error code mapping.

use std::collections::HashSet;

use lapis_p2p_friends::channel::{
    PeerId, Role, SendError, SendState, Sent, INVALID, NOT_AVAILABLE, NOT_CONNECTED, QUEUE_FULL,
};
use lapis_p2p_friends::contract::TransportState;
use lapis_p2p_friends::error::ErrorCode;

#[test]
fn send_error_from_p2p_codes() {
    assert_eq!(
        SendError::from_code(-32003, "m"),
        SendError::NotConnected("m".into())
    );
    assert_eq!(
        SendError::from_code(-32005, "m"),
        SendError::TopicUnavailable("m".into())
    );
    assert_eq!(
        SendError::from_code(-32002, "m"),
        SendError::QueueFull("m".into())
    );
    assert_eq!(
        SendError::from_code(-32602, "m"),
        SendError::Invalid("m".into())
    );
    assert_eq!(
        SendError::from_code(-32099, "m"),
        SendError::Other {
            code: -32099,
            message: "m".into()
        }
    );
    assert_eq!(
        [NOT_CONNECTED, NOT_AVAILABLE, QUEUE_FULL, INVALID],
        [-32003, -32005, -32002, -32602]
    );
    assert_eq!(SendError::NotConnected(String::new()).code(), Some(-32003));
    assert_eq!(SendError::Unavailable.code(), None);
    let typed = SendError::from_reason(-32003, Some("no-receiver"), "m");
    assert_eq!(
        (typed.code(), typed.reason()),
        (Some(-32003), Some("no-receiver"))
    );
    let typed = SendError::from_reason(-32002, Some("rate-limited"), "m");
    assert_eq!(
        (typed.code(), typed.reason()),
        (Some(-32002), Some("rate-limited"))
    );
    assert_eq!(
        SendError::from_reason(-32003, None, "m").reason(),
        Some("peer-not-connected")
    );
}

#[test]
fn every_send_error_maps_to_unreachable() {
    for err in [
        SendError::NotConnected("x".into()),
        SendError::TopicUnavailable("x".into()),
        SendError::QueueFull("x".into()),
        SendError::Invalid("x".into()),
        SendError::PeerUnsupported("x".into()),
        SendError::NoAck("x".into()),
        SendError::NoReceiver("x".into()),
        SendError::RateLimited("x".into()),
        SendError::NotFound("x".into()),
        SendError::Unavailable,
        SendError::Other {
            code: -1,
            message: "x".into(),
        },
    ] {
        assert_eq!(
            TransportState::from_send(&Err(err)),
            TransportState::Unreachable
        );
    }
}

#[test]
fn delivered_and_queued_keep_their_state() {
    let delivered = Ok(Sent {
        id: "1".into(),
        state: SendState::Delivered,
    });
    let queued = Ok(Sent {
        id: "2".into(),
        state: SendState::Queued,
    });
    assert_eq!(
        TransportState::from_send(&delivered),
        TransportState::Delivered
    );
    assert_eq!(TransportState::from_send(&queued), TransportState::Queued);
    assert_eq!(
        serde_json::to_string(&TransportState::Unreachable).unwrap(),
        "\"unreachable\""
    );
    assert_eq!(
        serde_json::to_string(&TransportState::Delivered).unwrap(),
        "\"delivered\""
    );
}

#[test]
fn role_is_own_for_full_and_admin_only() {
    assert!(Role::full().is_own());
    assert!(Role::admin().is_own());
    assert!(!Role::restricted().is_own());
    assert!(!Role::new("Full").is_own());
    assert!(!Role::new("").is_own());
}

#[test]
fn peer_id_accepts_only_daemon_device_ids() {
    for good in ["A", "ABCD-EFGH-1234", &"A".repeat(80)] {
        assert_eq!(PeerId::parse(good).unwrap().as_str(), good);
    }
    for bad in ["", "-A", "A-", "a", "A B", "A_B", &"A".repeat(81)] {
        assert!(PeerId::parse(bad).is_none(), "{bad:?}");
    }
}

#[test]
fn error_codes_are_unique_and_match_the_core_pattern() {
    let mut seen = HashSet::new();
    for code in ErrorCode::ALL {
        let text = code.as_str();
        let b = text.as_bytes();
        assert!((1..=64).contains(&b.len()), "{text}");
        assert!(b[0].is_ascii_lowercase() || b[0].is_ascii_digit(), "{text}");
        assert!(
            b.iter().all(|c| c.is_ascii_lowercase()
                || c.is_ascii_digit()
                || matches!(c, b'.' | b'_' | b'-')),
            "{text}"
        );
        assert!(
            text.starts_with("friends.") || text.starts_with("p2p."),
            "{text}"
        );
        assert!(seen.insert(text), "duplicate {text}");
    }
    assert_eq!(seen.len(), 11);
}

#[test]
fn only_daemon_trouble_codes_are_retryable() {
    let retryable: Vec<_> = ErrorCode::ALL
        .into_iter()
        .filter(|c| c.retryable())
        .collect();
    assert_eq!(
        retryable,
        [
            ErrorCode::Unavailable,
            ErrorCode::Busy,
            ErrorCode::DaemonUnavailable,
            ErrorCode::TopicsFailed
        ]
    );
}
