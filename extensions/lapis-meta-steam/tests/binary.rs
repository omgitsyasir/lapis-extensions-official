//! The built program, with requests that are refused before any network call.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Sends `input`, keeps stdin open, and returns what was written until the exit.
fn run(input: &str) -> (bool, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lapis-meta-steam"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("it did not exit");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let mut output = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    drop(stdin);
    (status.success(), output)
}

fn assert_one_error(input: &str, code: &str) {
    let (succeeded, output) = run(input);
    assert!(succeeded);
    assert_eq!(output.matches('\n').count(), 1, "{output}");
    let response: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(response["id"], 1);
    assert_eq!(response["error"]["data"]["code"], code);
}

#[test]
fn an_unknown_method_gets_one_line() {
    let input = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"acquire\"}\n";
    assert_one_error(input, "steam.bad-request");
}

#[test]
fn another_store_gets_one_line() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"describe","params":{"protocolVersion":1,"#,
        r#""capability":"metadata:steam","canonicalId":"gog:1","title":"t","language":"en","#,
        r#""stagingDir":"s","dataDir":"d"}}"#,
        "\n"
    );
    assert_one_error(input, "steam.unsupported-game");
}

#[test]
fn a_cancel_does_not_keep_it_running() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"describe","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"cancel"}"#,
        "\n"
    );
    // The answer may or may not be out before the cancel is read.
    assert!(run(input).0);
}
