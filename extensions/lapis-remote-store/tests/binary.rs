//! The real `lapis-remote-store` binary with a cleared environment: an unencrypted `fs`
//! remote (no keychain use), then `shutdown` or the end of stdin.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const RID: &str = "3c1d0000-0000-4000-8000-000000000001";

fn spawn() -> Child {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lapis-remote-store"));
    cmd.env_clear();
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("LAPIS_EXTENSION_KIND", "Remote")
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
fn serves_an_fs_remote_and_exits_on_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = spawn();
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
            "kind": "Remote", "deviceId": "dev-1", "engineVersion": "test", "remoteIds": [RID], "hostParams": {}}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "configure", "params": {"remoteId": RID,
            "config": {"backend": "fs", "root": dir.path().to_string_lossy(), "encryption": "none"}, "secrets": {}}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "status", "params": {"remoteId": RID}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "pushOps", "params": {"remoteId": RID,
            "batchId": "b-1", "ops": [{"opId": "x"}]}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "pullOps", "params": {"remoteId": RID, "cursor": null, "limit": 10}}),
    ];
    let mut answers = Vec::new();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let line = rx.recv_timeout(Duration::from_secs(10)).expect("an answer");
        let msg: Value = serde_json::from_str(&line).expect("one JSON object per line");
        assert_eq!(msg["id"], request["id"], "{line}");
        assert!(msg.get("error").is_none(), "{line}");
        answers.push(msg["result"].clone());
    }
    assert_eq!(answers[0], json!({"protocolVersion": 1}));
    assert_eq!(answers[2], json!({"state": "ok"}));
    assert_eq!(answers[3], json!({"accepted": 1}));
    assert_eq!(answers[4]["ops"], json!([{"opId": "x"}]));
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "method": "shutdown"})).unwrap();
    stdin.flush().unwrap();
    assert!(wait(&mut child).success());
}

#[test]
fn exits_when_stdin_closes() {
    let mut child = spawn();
    drop(child.stdin.take());
    assert!(wait(&mut child).success());
}
