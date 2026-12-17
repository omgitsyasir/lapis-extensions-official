//! P9: core's vendored friend fixtures (`fixtures/core/sidecar/friends/`) and their setup table.

mod support;

use lapis_p2p_friends::contract::limits::MAX_MESSAGE_BYTES;
use lapis_p2p_friends::contract::wrapper::from_base64;
use lapis_p2p_friends::contract::TransportId;
use lapis_p2p_friends::error::ErrorCode;
use serde_json::Value;
use support::fixture::*;
use support::setup::{setup_of, SETUP};

/// The exact set of core's files.
const FILES: [&str; 6] = [
    "errors.json",
    "forget-peer.json",
    "notifications.json",
    "pair.json",
    "send-own.json",
    "send.json",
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
fn every_error_is_one_of_the_sidecars_with_its_rpc_code_and_retryable_flag() {
    let fixture = load(&dir().join("errors.json"));
    let mut seen = 0;
    for step in fixture["exchange"].as_array().unwrap() {
        let Some(error) = step.get("expect").and_then(|m| m.get("error")) else {
            continue;
        };
        let code = ErrorCode::ALL
            .into_iter()
            .find(|c| error["data"]["code"] == c.as_str())
            .unwrap_or_else(|| panic!("unknown code in {error}"));
        assert_eq!(error["data"]["retryable"], code.retryable(), "{error}");
        let rpc = if code == ErrorCode::BadRequest {
            -32602
        } else {
            -32000
        };
        assert_eq!(error["code"], rpc, "{error}");
        seen += 1;
    }
    assert_eq!(seen, 4);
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
