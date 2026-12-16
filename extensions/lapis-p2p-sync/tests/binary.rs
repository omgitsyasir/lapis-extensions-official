//! The real `lapis-p2p-sync` binary with a cleared environment and a config without
//! `daemon.controlAddress` (no daemon, no network), then `shutdown` or the end of stdin.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const RID: &str = "3c1d0000-0000-4000-8000-000000000001";

fn spawn(data: &Path) -> Child {
    let config = data.join("extension-config.json");
    std::fs::write(&config, "{}").unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lapis-p2p-sync"));
    cmd.env_clear();
    for key in ["PATH", "SystemRoot", "TEMP", "TMP", "HOME", "TMPDIR"] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("LAPIS_EXTENSION_ID", "lapis-p2p-sync")
        .env("LAPIS_EXTENSION_DATA_DIR", data)
        .env("LAPIS_EXTENSION_CONFIG", &config)
        .env("LAPIS_EXTENSION_KIND", "Remote")
        .env("LAPIS_PROTOCOL_VERSION", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Waits up to 10 s for the process to exit.
fn wait(child: &mut Child) -> std::process::ExitStatus {
    for _ in 0..200 {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    panic!("the sidecar did not exit within 10 s");
}

#[test]
fn answers_without_a_daemon_and_exits_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = spawn(dir.path());
    let mut stdin = child.stdin.take().unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let _ = tx.send(line.unwrap());
        }
    });
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": 1,
            "kind": "Remote", "deviceId": "9e2a0000-0000-4000-8000-000000000001",
            "engineVersion": "test", "remoteIds": [RID], "hostParams": {}}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "configure", "params": {"remoteId": RID,
            "config": {}, "secrets": {}}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "status", "params": {"remoteId": RID}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "test", "params": {"remoteId": RID}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "pushOps", "params": {"remoteId": RID,
            "batchId": "7f9c0000-0000-4000-8000-000000000001", "ops": [{"opId": "x"}]}}),
    ];
    let mut answers = Vec::new();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        // Notifications (statusChanged) may come first; wait for the answer.
        loop {
            let line = rx.recv_timeout(Duration::from_secs(10)).expect("an answer");
            let msg: Value = serde_json::from_str(&line).expect("one JSON object per line");
            assert_eq!(msg["jsonrpc"], "2.0");
            if msg.get("method").is_none() {
                assert_eq!(msg["id"], request["id"], "{line}");
                answers.push(msg);
                break;
            }
        }
    }
    assert_eq!(answers[0]["result"], json!({"protocolVersion": 1}));
    assert_eq!(answers[1]["result"], json!({}));
    let status = &answers[2]["result"];
    assert_eq!(status["state"], "error");
    assert_eq!(status["code"], "remote.daemon-not-configured");
    assert_eq!(status["action"], "editConfig");
    assert_eq!(answers[3]["result"]["ok"], false);
    assert_eq!(
        answers[4]["error"]["data"]["code"],
        "remote.daemon-not-configured"
    );
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "method": "shutdown"})).unwrap();
    stdin.flush().unwrap();
    assert!(wait(&mut child).success());
    while let Ok(line) = rx.recv_timeout(Duration::from_millis(200)) {
        let msg: Value = serde_json::from_str(&line).unwrap();
        assert!(
            msg.get("method").is_some(),
            "no answer after shutdown: {line}"
        );
    }
}

#[test]
fn exits_when_stdin_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = spawn(dir.path());
    drop(child.stdin.take());
    assert!(wait(&mut child).success());
}
