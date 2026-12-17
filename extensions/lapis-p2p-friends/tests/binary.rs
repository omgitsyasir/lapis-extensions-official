//! P7: the real binary over real pipes, without a daemon. This file is the one listed
//! exception to paused time: it runs a real process on the real clock.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

const WAIT: Duration = Duration::from_secs(20);

struct Sidecar {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

fn spawn() -> Sidecar {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lapis-p2p-friends"))
        .env_remove("LAPIS_EXTENSION_CONFIG")
        .env("LAPIS_EXTENSION_KIND", "Service")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the binary starts");
    let stdout = child.stdout.take().expect("stdout");
    let stdin = child.stdin.take();
    let (tx, lines) = channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Sidecar {
        child,
        stdin,
        lines,
    }
}

/// A failed assertion must not leave the sidecar running: it is killed when this goes away.
impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Sidecar {
    fn write(&mut self, value: Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{value}").expect("write");
        stdin.flush().expect("flush");
    }

    fn next_line(&self) -> String {
        self.lines
            .recv_timeout(WAIT)
            .expect("a line from the sidecar")
    }

    /// Reads lines until the answer to request `id` (notifications on the way are returned too).
    fn answer(&self, id: i64) -> (Value, Vec<Value>) {
        let mut others = Vec::new();
        loop {
            let value: Value = serde_json::from_str(&self.next_line()).expect("JSON line");
            if value["id"] == id {
                return (value, others);
            }
            others.push(value);
        }
    }

    fn call(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.answer(id).0
    }

    fn initialize(&mut self) {
        let params = json!({"protocolVersion": 1, "kind": "Service", "hostParams": {}});
        let answer = self.call(1, "initialize", params);
        assert_eq!(answer["result"], json!({"protocolVersion": 1}));
    }

    /// Waits for the process to exit and returns its success flag.
    fn exited_ok(&mut self) -> bool {
        self.stdin = None;
        for _ in 0..400 {
            if let Some(status) = self.child.try_wait().expect("wait") {
                return status.success();
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        panic!("the binary did not exit");
    }
}

#[test]
fn the_binary_serves_initialize_status_and_shutdown_without_a_daemon() {
    let mut sidecar = spawn();
    sidecar.initialize();
    let status = sidecar.call(2, "status", json!({}));
    // Not connected: still starting (`disconnected`) or already `notConfigured`.
    let daemon = status["result"]["daemon"].as_str().expect("daemon");
    assert!(
        ["disconnected", "notConfigured"].contains(&daemon),
        "{daemon}"
    );
    sidecar.write(json!({"jsonrpc": "2.0", "method": "shutdown"}));
    assert!(sidecar.exited_ok());
}

#[test]
fn the_binary_answers_every_send_unreachable_without_a_daemon() {
    let mut sidecar = spawn();
    sidecar.initialize();
    let params = json!({
        "userId": "u", "message": "aGVsbG8=", "scope": "friend", "transportIds": [
            {"kind": "p2p", "id": "FRIEND-0002"}, {"kind": "p2p", "id": "OTHER-0003"}]
    });
    let answer = sidecar.call(2, "friend.send", params);
    let states: Vec<&str> = answer["result"]["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|r| r["state"].as_str().expect("state"))
        .collect();
    assert_eq!(states, ["unreachable", "unreachable"]);
    // The status names why: there is no daemon address.
    let status = sidecar.call(3, "status", json!({}));
    assert_eq!(status["result"]["daemon"], "notConfigured");
    assert_eq!(
        status["result"]["problem"]["code"],
        "p2p.daemon-not-configured"
    );
    sidecar.write(json!({"jsonrpc": "2.0", "method": "shutdown"}));
    assert!(sidecar.exited_ok());
}

#[test]
fn the_binary_exits_when_stdin_closes() {
    let mut sidecar = spawn();
    sidecar.initialize();
    assert!(
        sidecar.exited_ok(),
        "closing stdin ends the process cleanly"
    );
}

#[test]
fn the_binary_writes_only_protocol_lines_to_stdout() {
    let mut sidecar = spawn();
    sidecar.write(json!("not a request"));
    sidecar.initialize();
    let _ = sidecar.call(2, "status", json!({}));
    sidecar.write(json!({"jsonrpc": "2.0", "method": "shutdown"}));
    assert!(sidecar.exited_ok());
    let mut count = 0;
    while let Ok(line) = sidecar.lines.recv_timeout(Duration::from_secs(2)) {
        let value: Value = serde_json::from_str(&line).expect("stdout carries JSON only");
        assert_eq!(value["jsonrpc"], "2.0", "{line}");
        count += 1;
    }
    // Everything before the answers was read by `call`; what is left is whole lines too.
    assert!(count < 10);
}
