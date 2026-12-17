//! P1: limits, wrapper, topics and transport rules of the contract.

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE};
use base64::Engine as _;
use lapis_p2p_friends::channel::PeerId;
use lapis_p2p_friends::contract::send::Scope;
use lapis_p2p_friends::contract::topics::{is_valid_topic, REGISTRATIONS};
use lapis_p2p_friends::contract::transport::is_valid_kind;
use lapis_p2p_friends::contract::wrapper::{decode, encode, from_base64, to_base64};
use lapis_p2p_friends::contract::{
    check_message_len, check_ttl, topic_for_scope, TransportId, MAX_APP_DATA_BYTES,
    MAX_MESSAGE_BYTES, MAX_TTL_SECONDS, TOPIC_FRIENDS, TOPIC_OWN,
};
use lapis_p2p_friends::error::ErrorCode;
use serde_json::json;

#[test]
fn base64_of_46_kib_is_62806_chars_unpadded() {
    assert_eq!(MAX_MESSAGE_BYTES, 46 * 1024);
    let bytes = vec![0xA5u8; MAX_MESSAGE_BYTES];
    assert_eq!(STANDARD_NO_PAD.encode(&bytes).len(), 62_806);
    assert_eq!(STANDARD.encode(&bytes).len(), 62_808);
}

#[test]
fn worst_case_message_fits_one_app_send_with_2_7_kib_to_spare() {
    let wrapped = encode(&vec![0xFFu8; MAX_MESSAGE_BYTES]);
    let encoded = serde_json::to_vec(&wrapped).unwrap().len();
    assert!(encoded <= MAX_APP_DATA_BYTES);
    assert!(
        MAX_APP_DATA_BYTES - encoded >= 2_700,
        "spare {}",
        MAX_APP_DATA_BYTES - encoded
    );
}

#[test]
fn message_over_46_kib_is_refused_with_too_large() {
    assert!(check_message_len(MAX_MESSAGE_BYTES).is_ok());
    let err = check_message_len(MAX_MESSAGE_BYTES + 1).unwrap_err();
    assert_eq!(err.code, ErrorCode::TooLarge);
    let text = STANDARD.encode(vec![1u8; MAX_MESSAGE_BYTES + 1]);
    assert_eq!(from_base64(&text).unwrap_err().code, ErrorCode::TooLarge);
    let exact = STANDARD.encode(vec![1u8; MAX_MESSAGE_BYTES]);
    assert_eq!(from_base64(&exact).unwrap().len(), MAX_MESSAGE_BYTES);
}

#[test]
fn wrapper_round_trips_every_byte_value() {
    let bytes: Vec<u8> = (0..=255u8).collect();
    let wrapped = encode(&bytes);
    assert_eq!(wrapped["v"], 1);
    assert_eq!(wrapped["m"], to_base64(&bytes));
    assert_eq!(decode(&wrapped).unwrap(), bytes);
    assert_eq!(decode(&encode(&[])).unwrap(), Vec::<u8>::new());
}

#[test]
fn wrapper_rejects_wrong_version_extra_members_and_non_strings() {
    for bad in [
        json!({"v": 2, "m": "AA=="}),
        json!({"v": "1", "m": "AA=="}),
        json!({"v": 1, "m": "AA==", "x": 1}),
        json!({"v": 1}),
        json!({"m": "AA=="}),
        json!({"v": 1, "m": 5}),
        json!({"v": 1, "m": null}),
        json!("AA=="),
        json!([1, 2]),
        json!(null),
    ] {
        assert_eq!(
            decode(&bad).unwrap_err().code,
            ErrorCode::BadRequest,
            "{bad}"
        );
    }
}

#[test]
fn base64_decode_accepts_padded_and_unpadded_standard_alphabet() {
    for len in 0..8usize {
        let bytes: Vec<u8> = (0..len as u8).map(|b| b.wrapping_mul(37)).collect();
        assert_eq!(from_base64(&STANDARD.encode(&bytes)).unwrap(), bytes);
        assert_eq!(from_base64(&STANDARD_NO_PAD.encode(&bytes)).unwrap(), bytes);
    }
}

#[test]
fn base64_decode_rejects_url_alphabet_and_garbage() {
    let bytes = [0xFBu8, 0xFF, 0xFE];
    assert_eq!(URL_SAFE.encode(bytes), "-__-");
    assert_eq!(from_base64("-__-").unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(from_base64("+//+").unwrap(), bytes);
    for bad in ["not base64!", "A", "AA=A", " AA==", "AA== "] {
        assert_eq!(
            from_base64(bad).unwrap_err().code,
            ErrorCode::BadRequest,
            "{bad:?}"
        );
    }
}

#[test]
fn topics_match_the_p2p_topic_pattern() {
    assert!(is_valid_topic(TOPIC_FRIENDS));
    assert!(is_valid_topic(TOPIC_OWN));
    assert!(is_valid_topic("0a"));
    assert!(is_valid_topic(&"a".repeat(64)));
    for bad in ["", "-a", ".a", "Lapis", "a b", "a_b", "é"] {
        assert!(!is_valid_topic(bad), "{bad:?}");
    }
    assert!(!is_valid_topic(&"a".repeat(65)));
}

#[test]
fn topic_follows_scope_not_role() {
    assert_eq!(topic_for_scope(Scope::Own), TOPIC_OWN);
    assert_eq!(topic_for_scope(Scope::Friend), TOPIC_FRIENDS);
    // The wire spelling is lowercase.
    assert_eq!(serde_json::to_value(Scope::Own).unwrap(), json!("own"));
    assert_eq!(
        serde_json::to_value(Scope::Friend).unwrap(),
        json!("friend")
    );
}

#[test]
fn registrations_give_friends_three_roles_and_own_two() {
    let friends = REGISTRATIONS
        .iter()
        .find(|r| r.topic == TOPIC_FRIENDS)
        .unwrap();
    let own = REGISTRATIONS.iter().find(|r| r.topic == TOPIC_OWN).unwrap();
    assert_eq!(friends.roles, ["restricted", "full", "admin"]);
    assert_eq!(own.roles, ["full", "admin"]);
    assert_eq!(REGISTRATIONS.len(), 2);
}

#[test]
fn ttl_zero_and_over_604800_are_bad_requests() {
    for bad in [0, MAX_TTL_SECONDS + 1, u64::MAX] {
        assert_eq!(check_ttl(bad).unwrap_err().code, ErrorCode::BadRequest);
    }
}

#[test]
fn ttl_604800_is_accepted() {
    assert_eq!(check_ttl(604_800).unwrap(), 604_800);
    assert_eq!(check_ttl(1).unwrap(), 1);
}

#[test]
fn transport_kind_matches_core_pattern() {
    for good in ["p2p", "a", "a.b-c", "x9", &"a".repeat(32)] {
        assert!(is_valid_kind(good), "{good}");
    }
    for bad in ["", "P2P", "1p", ".p", "-p", "p_2", &"a".repeat(33)] {
        assert!(!is_valid_kind(bad), "{bad}");
    }
}

#[test]
fn transport_id_over_128_bytes_is_refused() {
    let mut t = TransportId {
        kind: "p2p".into(),
        id: "A".repeat(128),
    };
    assert!(t.validate().is_ok());
    t.id = "A".repeat(129);
    assert_eq!(t.validate().unwrap_err().code, ErrorCode::BadRequest);
    t.id.clear();
    assert!(t.validate().is_err());
    t.id = "A".into();
    t.kind = "P2P".into();
    assert!(t.validate().is_err());
}

#[test]
fn foreign_transport_kind_or_bad_device_id_has_no_peer_id() {
    let peer = PeerId::parse("ABCD-1234").unwrap();
    let ours = TransportId::p2p(&peer);
    assert_eq!(ours.kind, "p2p");
    assert_eq!(ours.to_peer_id(), Some(peer));
    let foreign = TransportId {
        kind: "tcp".into(),
        id: "ABCD-1234".into(),
    };
    assert_eq!(foreign.to_peer_id(), None);
    for bad in ["", "abcd", "-ABCD", "ABCD-", "AB CD"] {
        let t = TransportId {
            kind: "p2p".into(),
            id: bad.into(),
        };
        assert_eq!(t.to_peer_id(), None, "{bad:?}");
    }
}
