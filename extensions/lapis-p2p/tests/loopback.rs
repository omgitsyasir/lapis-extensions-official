//! DESIGN section 11b: two real daemons on loopback. Run with
//! `LAPIS_P2P_BIN=<lapis-p2p v0.1.0> cargo test -p lapis-p2p --test loopback -- --ignored`.

mod loopback_support;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use loopback_support::{binary, copy_dir, share, trust_by_id, trust_by_invite, Profile};
use serde_json::{json, Value};
use tempfile::TempDir;

struct World {
    _home: TempDir,
    a: Profile,
    b: Profile,
    game: TempDir,
    hash: String,
    share: String,
}

fn world(invite: bool, extra_file_mib: usize) -> Option<World> {
    let bin = binary()?;
    let home = TempDir::new().unwrap();
    let mut a = Profile::start(&bin, home.path(), "a");
    let mut b = Profile::start(&bin, home.path(), "b");
    if invite {
        trust_by_invite(&mut a, &mut b);
    } else {
        trust_by_id(&mut a, &mut b);
    }
    let game = TempDir::new().unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/p2p/small-game");
    copy_dir(&fixture, &game.path().join("small-game"));
    if extra_file_mib > 0 {
        let big = vec![7u8; extra_file_mib * 1024 * 1024];
        std::fs::write(game.path().join("small-game/big.bin"), big).unwrap();
    }
    let hash = lapis_fs::hash_tree(&game.path().join("small-game"))
        .unwrap()
        .root
        .to_string();
    let share_name = lapis_p2p::share::game_share(&hash).unwrap();
    let b_id = b.device_id.clone();
    share(&mut a, &share_name, &game.path().join("small-game"), &b_id);
    Some(World {
        _home: home,
        a,
        b,
        game,
        hash,
        share: share_name,
    })
}

fn state(w: &World, actions: Value, transfer_id: Value) -> Value {
    json!({"v":1,"peer":w.a.device_id,"share":w.share,"treeHash":w.hash,
        "content":{"actions":actions,"version":{}},"transferId":transfer_id,"phase":"pull"})
}

fn good_actions() -> Value {
    json!([{"name":"Play","executable":"game.sh","isPrimary":true}])
}

/// Runs the built sidecar as core would; returns every output line.
fn acquire(
    w: &World,
    staging: &Path,
    data: &Path,
    state: &Value,
    cancel_after_lines: Option<usize>,
) -> Vec<Value> {
    let info = json!({"v":1,"controlAddress":w.b.control_address,"deviceId":w.b.device_id});
    std::fs::write(data.join("daemon.json"), info.to_string()).unwrap();
    let params = json!({"protocolVersion":1,"capability":"acquisition:p2p","jobId":"j","canonicalId":"local:small-game",
        "title":"Small","stagingDir":staging,"dataDir":data,"driverState":state.to_string(),"attempt":1});
    let request = json!({"jsonrpc":"2.0","id":1,"method":"acquire","params":params});
    let mut child = Command::new(env!("CARGO_BIN_EXE_lapis-p2p-acquire"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "{request}").unwrap();
    let mut lines = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        lines.push(serde_json::from_str::<Value>(&line.unwrap()).unwrap());
        if cancel_after_lines == Some(lines.len()) {
            writeln!(stdin, r#"{{"jsonrpc":"2.0","method":"cancel"}}"#).unwrap();
        }
        if lines.last().unwrap().get("id").is_some() {
            break;
        }
    }
    drop(stdin);
    let _ = child.wait();
    lines
}

fn last_state(lines: &[Value]) -> Value {
    let text = lines
        .iter()
        .rev()
        .find(|l| l["method"] == "driverState")
        .unwrap();
    serde_json::from_str(text["params"]["state"].as_str().unwrap()).unwrap()
}

fn assert_staged(w: &World, staging: &Path, lines: &[Value]) {
    let result = &lines.last().unwrap()["result"];
    assert_eq!(result["expectedTreeHash"], w.hash.as_str(), "{lines:?}");
    assert!(lines.iter().any(|l| l["method"] == "progress"));
    assert!(!staging.join(".lapis-p2p").exists());
}

fn complete(invite: bool) {
    let Some(w) = world(invite, 0) else { return };
    let (staging, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let lines = acquire(
        &w,
        staging.path(),
        data.path(),
        &state(&w, good_actions(), Value::Null),
        None,
    );
    assert_staged(&w, staging.path(), &lines);
    let staged = lapis_fs::hash_tree(staging.path())
        .unwrap()
        .root
        .to_string();
    assert_eq!(staged, w.hash);
}

#[test]
#[ignore = "needs LAPIS_P2P_BIN"]
fn trusted_by_device_id() {
    complete(false);
}

#[test]
#[ignore = "needs LAPIS_P2P_BIN"]
fn trusted_by_invite() {
    complete(true);
}

#[test]
#[ignore = "needs LAPIS_P2P_BIN"]
fn a_share_not_allowed_is_unavailable() {
    let Some(mut w) = world(false, 0) else { return };
    w.a.call("v1.config.set", json!({"path": "shares", "value": []}))
        .unwrap();
    let (staging, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let lines = acquire(
        &w,
        staging.path(),
        data.path(),
        &state(&w, good_actions(), Value::Null),
        None,
    );
    assert_eq!(
        lines.last().unwrap()["error"]["data"]["code"],
        "p2p.share-unavailable"
    );
}

#[test]
#[ignore = "needs LAPIS_P2P_BIN"]
fn cancel_then_resume_completes() {
    let Some(w) = world(false, 64) else { return };
    let (staging, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    let first = acquire(
        &w,
        staging.path(),
        data.path(),
        &state(&w, good_actions(), Value::Null),
        Some(2),
    );
    let code = &first.last().unwrap()["error"]["data"]["code"];
    if code == "p2p.cancelled" {
        let saved = last_state(&first);
        assert_eq!(saved["transferId"], Value::Null);
        let second = acquire(&w, staging.path(), data.path(), &saved, None);
        assert_staged(&w, staging.path(), &second);
    } else {
        assert_staged(&w, staging.path(), &first);
    }
}

#[test]
#[ignore = "needs LAPIS_P2P_BIN"]
fn unsafe_actions_are_refused() {
    let Some(w) = world(false, 0) else { return };
    for executable in ["..", "/bin/sh"] {
        let (staging, data) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let actions = json!([{"name":"Play","executable":executable}]);
        let lines = acquire(
            &w,
            staging.path(),
            data.path(),
            &state(&w, actions, Value::Null),
            None,
        );
        assert_eq!(
            lines.last().unwrap()["error"]["data"]["code"],
            "p2p.bad-offer"
        );
    }
    let _ = &w.game;
}
