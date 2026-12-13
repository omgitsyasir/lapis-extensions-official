//! Every failure path answers with the right code, retryable flag and action.

mod support;

use serde_json::{json, Value};
use support::fake_daemon::lock;
use support::harness::{initial_state, run, Case, DaemonFile};

const DAEMON_ACTION: &str = "Open Lapis and check that the P2P extension is enabled and running.";

fn assert_error(
    out: &support::harness::Outcome,
    code: &str,
    retryable: bool,
    action: Option<&str>,
) {
    let data = out.error_data();
    assert_eq!(data["code"], code, "{}", out.response());
    assert_eq!(data["retryable"], retryable);
    assert_eq!(data.get("action").and_then(Value::as_str), action);
    assert_eq!(out.response()["error"]["code"], -32000);
    assert_eq!(out.response()["id"], 1);
}

fn offline(state: Option<Value>) -> Case {
    let mut case = Case::new("complete");
    case.scenario = None;
    case.no_connect = true;
    case.state = state;
    case
}

#[test]
fn a_missing_or_broken_driver_state_is_no_offer() {
    for state in [None, Some(json!("garbage")), Some(json!({"v": 2}))] {
        let out = run(offline(state));
        assert_error(&out, "p2p.no-offer", false, None);
    }
}

#[test]
fn unsafe_actions_are_a_bad_offer() {
    for executable in [
        "..",
        "/bin/sh",
        "\\\\srv\\share\\a.exe",
        "C:\\game.exe",
        "a/../b",
    ] {
        let mut state = initial_state();
        state["content"]["actions"][0]["executable"] = json!(executable);
        let out = run(offline(Some(state)));
        assert_error(&out, "p2p.bad-offer", false, None);
    }
}

#[test]
fn a_missing_daemon_file_is_unavailable() {
    let mut case = Case::new("complete");
    case.daemon_file = DaemonFile::Missing;
    case.no_connect = true;
    let out = run(case);
    assert_error(&out, "p2p.daemon-unavailable", true, Some(DAEMON_ACTION));
}

#[test]
fn a_different_device_is_unavailable() {
    let mut case = Case::new("complete");
    case.daemon_file = DaemonFile::WrongDevice;
    let out = run(case);
    assert_error(&out, "p2p.daemon-unavailable", true, Some(DAEMON_ACTION));
    assert!(lock(&out.daemon).pulls.is_empty());
}

#[test]
fn a_refused_connection_is_unavailable() {
    let mut case = Case::new("complete");
    case.refuse = true;
    let out = run(case);
    assert_error(&out, "p2p.daemon-unavailable", true, Some(DAEMON_ACTION));
}

#[test]
fn share_unavailable() {
    let out = run(Case::new("share-unavailable"));
    assert_error(
        &out,
        "p2p.share-unavailable",
        false,
        Some("Ask your friend to offer the game again."),
    );
}

#[test]
fn source_changed() {
    let out = run(Case::new("source-changed"));
    assert_error(&out, "p2p.source-changed", true, None);
    assert!(out.methods().contains(&"log".to_owned()));
    let log = out
        .lines
        .iter()
        .find(|(_, v)| v["method"] == "log")
        .unwrap();
    assert_eq!(log.1["params"]["line"], "source SRC-1: mismatch (hash)");
}

#[test]
fn peer_offline_after_fifteen_minutes() {
    let out = run(Case::new("peer-offline"));
    assert_error(
        &out,
        "p2p.peer-offline",
        true,
        Some("Ask your friend to open Lapis, then resume."),
    );
    assert_eq!(lock(&out.daemon).cancels, ["tr-1"]);
    let last = out.driver_states().pop().unwrap();
    assert_eq!(last["transferId"], Value::Null);
    assert_eq!(last["phase"], "pull");
}

#[test]
fn cancel_from_the_host() {
    let mut case = Case::new("cancel");
    case.cancel_after_events = Some(2);
    let out = run(case);
    assert_error(&out, "p2p.cancelled", true, None);
    assert_eq!(lock(&out.daemon).cancels, ["tr-1"]);
    let last = out.driver_states().pop().unwrap();
    assert_eq!(last["transferId"], Value::Null);
    assert_eq!(last["phase"], "pull");
    assert_eq!(out.methods().last().unwrap(), "response");
}

#[test]
fn an_overlay_in_the_delivery_is_refused() {
    let mut case = Case::new("complete");
    case.inline = Some(json!({"steps":[
        {"advance":1,"event":{"type":"transfer.accepted","data":{"id":"{id}","bytesTotal":10,"bytesDone":0}}},
        {"deliver":"small-game","extra":".lapis-vanilla"},
        {"advance":1,"event":{"type":"transfer.completed","data":{"id":"{id}","bytesTotal":10,"bytesDone":10}}}
    ]}));
    let out = run(case);
    assert_error(&out, "p2p.overlay-present", true, None);
    assert!(!out.staging.path().join("game.sh").exists());
}
