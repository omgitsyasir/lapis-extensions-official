//! End to end against the fake daemon: success, resume and the heartbeat.

mod support;

use serde_json::{json, Value};
use support::harness::{initial_state, run, Case, HASH, PEER, SHARE};

fn methods(v: &[(std::time::Duration, Value)]) -> Vec<&str> {
    v.iter()
        .map(|(_, l)| l["method"].as_str().unwrap_or("response"))
        .collect()
}

fn assert_delivered(staging: &std::path::Path) {
    assert!(staging.join("game.sh").is_file());
    assert!(staging.join("empty.txt").is_file());
    assert_eq!(
        std::fs::metadata(staging.join("empty.txt")).unwrap().len(),
        0
    );
    assert!(staging.join("data/levels/level1.dat").is_file());
    assert!(!staging.join(".lapis-p2p").exists());
}

#[test]
fn complete_writes_the_exact_lines() {
    let out = run(Case::new("complete"));
    assert_eq!(
        methods(&out.lines),
        [
            "progress",
            "driverState",
            "progress",
            "progress",
            "progress",
            "progress",
            "driverState",
            "driverState",
            "response"
        ]
    );
    let l = |i: usize| &out.lines[i].1;
    assert_eq!(l(0)["params"], json!({"bytesDone": 0}));
    let states = out.driver_states();
    assert_eq!(states[0]["transferId"], "tr-1");
    assert_eq!(states[0]["phase"], "pull");
    assert_eq!(states[1]["phase"], "finalize");
    assert_eq!(states[2]["phase"], "done");
    assert_eq!(l(5)["params"]["bytesDone"], 1000);
    assert!(l(5)["params"]["bytesPerSecond"].as_f64().unwrap() > 0.0);
    assert_eq!(
        *l(8),
        json!({"jsonrpc":"2.0","id":1,"result":{"expectedTreeHash":HASH,"content":{
            "actions":[{"name":"Play","executable":"game.sh","isPrimary":true}],
            "version":{"label":"1.0"}}}})
    );
    assert_delivered(out.staging.path());
    let pulls = support::fake_daemon::lock(&out.daemon).pulls.clone();
    let directory = out.staging.path().join(".lapis-p2p");
    assert_eq!(
        pulls,
        [json!({"peer":PEER,"share":SHARE,"directory":directory,"autoSources":true})]
    );
}

#[test]
fn quiet_transfers_keep_the_heartbeat() {
    let out = run(Case::new("quiet-gap"));
    assert_eq!(out.response()["result"]["expectedTreeHash"], HASH);
    let mut last = std::time::Duration::ZERO;
    let mut widest = std::time::Duration::ZERO;
    for (at, _) in &out.lines {
        widest = widest.max(*at - last);
        last = *at;
    }
    assert!(widest.as_secs() <= 15, "gap of {widest:?}");
}

#[test]
fn resume_attaches_to_an_active_transfer() {
    let mut case = Case::new("complete");
    case.preexisting = Some("active");
    let mut state = initial_state();
    state["transferId"] = json!("tr-1");
    case.state = Some(state);
    let out = run(case);
    assert!(support::fake_daemon::lock(&out.daemon).pulls.is_empty());
    assert_eq!(out.response()["result"]["expectedTreeHash"], HASH);
    assert_delivered(out.staging.path());
}

#[test]
fn resume_starts_a_new_pull_after_a_failure() {
    let mut case = Case::new("complete");
    case.preexisting = Some("failed");
    let mut state = initial_state();
    state["transferId"] = json!("tr-1");
    case.state = Some(state);
    let out = run(case);
    assert_eq!(support::fake_daemon::lock(&out.daemon).pulls.len(), 1);
    assert_delivered(out.staging.path());
}

#[test]
fn a_finished_transfer_is_finalized_without_the_daemon() {
    for phase in ["finalize", "done"] {
        let mut case = Case::new("complete");
        case.no_connect = true;
        case.scenario = None;
        let mut state = initial_state();
        state["phase"] = json!(phase);
        case.state = Some(state);
        case.prestage = Some(|staging| {
            std::fs::create_dir_all(staging.join("data")).unwrap();
            std::fs::write(staging.join("game.sh"), "#!/bin/sh\n").unwrap();
        });
        let out = run(case);
        assert_eq!(
            out.response()["result"]["expectedTreeHash"],
            HASH,
            "{phase}"
        );
    }
}

#[cfg(unix)]
#[test]
fn works_over_a_unix_socket() {
    let mut case = Case::new("complete");
    case.unix_socket = true;
    let out = run(case);
    assert_eq!(out.response()["result"]["expectedTreeHash"], HASH);
    assert_delivered(out.staging.path());
}
