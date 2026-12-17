//! lapis-core's `presenceText` fixtures (v0.1.0-beta.11, vendored in
//! fixtures/core/sidecar/presenceText) sent to this provider. Each request is sent as core
//! wrote it except `capability` (`metadata:steam`) and `externalId` (`440`), which this
//! provider requires; Steam answers from the recorded fixtures. The answers must read as
//! core's `PresenceText` within core's limits, with the fixtures' member names.

mod support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use lapis_domain::{capped_max_age, PresenceText, MAX_PRESENCE_BYTES, MAX_TOKEN_VALUE};
use serde_json::{json, Value};
use support::presence::{body, on_presence, recorded};
use support::{exchange, ok, FixtureTransport};

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../fixtures/core/sidecar/presenceText/{name}.json"
    ));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The fixture's request line, with this provider's capability and a Steam id.
fn request_line(name: &str) -> String {
    let mut send = fixture(name)["exchange"][0]["send"].clone();
    assert_eq!(send["method"], "presenceText");
    send["params"]["capability"] = json!("metadata:steam");
    send["params"]["externalId"] = json!("440");
    format!("{send}\n")
}

fn expected(name: &str) -> Value {
    fixture(name)["exchange"][1]["expect"].clone()
}

/// A Steam answer with one German token of `len` bytes and one of the limit.
fn long_tokens(len: usize) -> Vec<u8> {
    let tokens = vec![
        ("#Over".to_owned(), "a".repeat(len)),
        ("#Edge".to_owned(), "b".repeat(MAX_TOKEN_VALUE)),
    ];
    body(&[("german", tokens)])
}

/// The transport for one fixture: German and English tables, none, or a token too long.
fn steam_for(name: &str) -> FixtureTransport {
    let transport = FixtureTransport::default();
    let answer = match name {
        "empty" => recorded("10_none.json"),
        "over-limit" => long_tokens(MAX_TOKEN_VALUE + 1),
        _ => recorded("440_german.json"),
    };
    on_presence(&transport, 440, vec![ok(answer)]);
    transport
}

fn answer(name: &str) -> Value {
    let response = exchange(&steam_for(name), &request_line(name));
    assert!(response.get("error").is_none(), "{name}: {response}");
    response["result"].clone()
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn core_presence_fixture_requests_are_answered() {
    for name in ["ok", "english", "empty", "over-limit"] {
        let want = expected(name);
        let response = exchange(&steam_for(name), &request_line(name));
        assert_eq!(response["id"], want["id"], "{name}");
        let got = &response["result"];
        assert_eq!(got["language"], want["result"]["language"], "{name}");
        assert!(got["fetchedAtMs"].is_u64(), "{name}");
        assert!(got["maxAgeSeconds"].is_u64(), "{name}");
    }
    // unsupported: a provider without the method answers a plain -32601 (no data.code). This
    // provider has it, so an unknown method stands in for it.
    let mut line: Value = serde_json::from_str(&request_line("unsupported")).unwrap();
    line["method"] = json!("presenceTextLater");
    let response = exchange(&FixtureTransport::default(), &format!("{line}\n"));
    let want = &expected("unsupported")["error"];
    assert_eq!(response["error"]["code"], want["code"]);
    assert_eq!(response["error"]["message"], want["message"]);
    assert!(response["error"].get("data").is_none(), "{response}");
}

#[test]
fn answers_read_as_core_presence_text() {
    let members: BTreeSet<String> = [
        "format",
        "language",
        "tokens",
        "fallback",
        "fetchedAtMs",
        "maxAgeSeconds",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for name in ["ok", "english", "empty"] {
        let got = answer(name);
        let text: PresenceText = serde_json::from_value(got.clone()).unwrap();
        assert!(text.within_limits(), "{name}");
        assert_eq!(text.has_tokens(), name != "empty", "{name}");
        assert!(serde_json::to_vec(&got).unwrap().len() < MAX_PRESENCE_BYTES);
        // The fixture's result uses the same member names; maxAgeSeconds may be absent there.
        let want = &expected(name)["result"];
        assert!(keys(want).is_subset(&members), "{name}");
        assert!(keys(&got).is_subset(&members), "{name}");
        let mut required = keys(want);
        required.remove("maxAgeSeconds");
        required.remove("fallback");
        assert!(required.is_subset(&keys(&got)), "{name}");
        if let (Some(theirs), Some(ours)) = (want.get("fallback"), got.get("fallback")) {
            assert_eq!(keys(theirs), keys(ours), "{name}");
        }
        // The fixtures' own results read as core's type too (absent maxAgeSeconds aside).
        let mut theirs = want.clone();
        // A missing maxAgeSeconds is filled as the host does (core's default).
        let max_age = capped_max_age(theirs.get("maxAgeSeconds").and_then(Value::as_u64));
        theirs["maxAgeSeconds"] = json!(max_age);
        let theirs: PresenceText = serde_json::from_value(theirs).unwrap();
        assert!(theirs.within_limits(), "{name}");
    }
    let english = answer("english");
    assert!(english.get("fallback").is_none(), "{english}");
    assert_eq!(answer("ok")["fallback"]["language"], "en");
}

/// core's over-limit fixture: a 1025-byte value makes the host drop the whole answer. This
/// provider never sends one: the token is dropped, the 1024-byte one kept.
#[test]
fn over_limit_token_is_dropped_not_sent() {
    let want = &expected("over-limit")["result"]["tokens"]["menu"];
    assert_eq!(want.as_str().unwrap().len(), MAX_TOKEN_VALUE + 1);
    let got = answer("over-limit");
    let tokens = got["tokens"].as_object().unwrap();
    assert!(!tokens.contains_key("#Over"), "{tokens:?}");
    assert_eq!(tokens["#Edge"].as_str().unwrap().len(), MAX_TOKEN_VALUE);
    let text: PresenceText = serde_json::from_value(got).unwrap();
    assert!(text.within_limits() && text.has_tokens());
}
