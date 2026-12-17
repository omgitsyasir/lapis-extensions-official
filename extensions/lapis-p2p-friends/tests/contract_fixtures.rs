//! P8: the provisional contract fixtures (`fixtures/p2p-friends/contract/`). They are derived
//! from the contract text: core is pinned at beta.11, which publishes none (P9-core-03).

mod support;

use lapis_p2p_friends::contract::limits::MAX_MESSAGE_BYTES;
use lapis_p2p_friends::contract::wrapper::from_base64;
use lapis_p2p_friends::contract::TransportId;
use serde_json::Value;
use support::fixture::*;
use support::setup::{setup_of, SETUP};

/// The exact set of provisional files. When core publishes its own, the files go and this shrinks to nothing.
const FILES: [&str; 22] = [
    "forget-peer-bad-cause.json",
    "forget-peer-block-queued.json",
    "forget-peer-own.json",
    "forget-peer-remove-queued.json",
    "forget-peer-restricted.json",
    "forget-peer-unknown.json",
    "pair-accept-rejected.json",
    "pair-accept.json",
    "pair-start.json",
    "peer-seen-last-seen.json",
    "peer-seen-offline.json",
    "peer-seen-online.json",
    "received.json",
    "send-all-of-mixed.json",
    "send-app-messages-missing-unreachable.json",
    "send-delivered.json",
    "send-offline-without-ttl-unreachable.json",
    "send-own-scope-to-friend-unreachable.json",
    "send-queued-with-ttl.json",
    "status-app-messages-missing.json",
    "status-ok.json",
    "transport-ids.json",
];

fn all() -> Vec<(String, Value)> {
    names(&dir())
        .into_iter()
        .map(|n| {
            let value = load(&dir().join(&n));
            (n, value)
        })
        .collect()
}

#[test]
fn the_contract_fixture_folder_lists_exactly_these_files() {
    assert_eq!(names(&dir()), FILES);
}

#[test]
fn every_contract_fixture_is_marked_provisional_with_the_exact_text() {
    for (name, fixture) in all() {
        assert_eq!(fixture["_provisional"], PROVISIONAL, "{name}");
    }
}

#[test]
fn every_fixture_has_description_direction_and_exchange() {
    for (name, fixture) in all() {
        assert!(
            fixture["description"]
                .as_str()
                .is_some_and(|d| d.len() > 20),
            "{name}"
        );
        assert_eq!(fixture["direction"], "host-sidecar", "{name}");
        let steps = fixture["exchange"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}"));
        assert!(!steps.is_empty(), "{name}");
        for step in steps {
            let message = step
                .get("send")
                .or_else(|| step.get("expect"))
                .expect(&name);
            assert_eq!(message["jsonrpc"], "2.0", "{name}");
            assert!(step.as_object().unwrap().len() == 1, "{name}");
        }
        // Only the members of core's format (plus the marker), and no placeholders.
        for key in fixture.as_object().unwrap().keys() {
            let known = ["_provisional", "description", "direction", "exchange"];
            assert!(known.contains(&key.as_str()), "{name}: {key}");
        }
    }
}

fn transports(value: &Value, out: &mut Vec<TransportId>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("kind") && map.contains_key("id") {
                out.push(serde_json::from_value(value.clone()).expect("a transport"));
            }
            map.values().for_each(|v| transports(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| transports(v, out)),
        _ => {}
    }
}

#[test]
fn fixture_transports_and_messages_are_valid_and_within_46_kib() {
    for (name, fixture) in all() {
        let mut found = Vec::new();
        transports(&fixture["exchange"], &mut found);
        for transport in &found {
            transport
                .validate()
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            if transport.kind == "p2p" {
                assert!(transport.to_peer_id().is_some(), "{name}: {transport:?}");
            }
        }
        let mut messages = Vec::new();
        collect_messages(&fixture["exchange"], &mut messages);
        for text in messages {
            let bytes = from_base64(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(bytes.len() <= MAX_MESSAGE_BYTES, "{name}");
        }
    }
}

fn collect_messages(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            // Message bytes sit in friend.send params and friend.received params, never in
            // an error's human text.
            let carries = map.contains_key("transportIds") || map.contains_key("transport");
            if let (true, Some(Value::String(m))) = (carries, map.get("message")) {
                out.push(m.clone());
            }
            map.values().for_each(|v| collect_messages(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| collect_messages(v, out)),
        _ => {}
    }
}

/// Fails the moment core's friend fixtures are vendored while the provisional ones remain.
#[test]
fn no_core_friend_fixtures_are_vendored_yet() {
    let friends = core_dir().join("friends");
    assert!(
        !friends.exists(),
        "core's friend fixtures are here: delete fixtures/p2p-friends/contract/ and shrink FILES"
    );
    for folder in names(&core_dir()) {
        assert!(!folder.starts_with("friend"), "{folder}");
    }
    // Core's vendored sidecar folders hold no friend.* exchange either.
    let mut found = Vec::new();
    for folder in std::fs::read_dir(core_dir()).unwrap().flatten() {
        for file in names(&folder.path()) {
            let text = std::fs::read_to_string(folder.path().join(&file)).unwrap();
            if text.contains("\"friend.") {
                found.push(file);
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_setup_table_and_the_folder_list_the_same_files_both_ways() {
    let table: Vec<&str> = SETUP.iter().map(|(n, _)| *n).collect();
    let folder = names(&dir());
    for name in &folder {
        assert!(
            table.contains(&name.as_str()),
            "{name} has no entry in SETUP"
        );
    }
    for name in &table {
        assert!(
            folder.iter().any(|f| f == name),
            "SETUP names {name}, which is not in the folder"
        );
    }
    assert_eq!(table.len(), folder.len(), "a file is in SETUP twice");
}

#[test]
fn no_file_holds_a_placeholder_or_a_world_member() {
    for (name, fixture) in all() {
        let text = fixture.to_string();
        for banned in ["<any>", "<invite>"] {
            assert!(!text.contains(banned), "{name}: {banned}");
        }
        assert!(fixture.get("world").is_none(), "{name}");
    }
}

#[test]
fn every_not_compared_pointer_points_into_an_expected_message() {
    for (name, fixture) in all() {
        for pointer in setup_of(&name).not_compared {
            let found = fixture["exchange"].as_array().unwrap().iter().any(|step| {
                step.get("expect")
                    .is_some_and(|m| m.pointer(pointer).is_some())
            });
            assert!(found, "{name}: {pointer} is in no expect");
        }
    }
}

#[test]
fn a_pair_accept_file_has_an_invite_setup_unless_it_expects_a_rejection() {
    for (name, fixture) in all() {
        let accepts = fixture.to_string().contains("friend.pairAccept");
        let rejected = fixture.to_string().contains("friends.pair-rejected");
        assert_eq!(
            setup_of(&name).invite_from.is_some(),
            accepts && !rejected,
            "{name}"
        );
    }
}
