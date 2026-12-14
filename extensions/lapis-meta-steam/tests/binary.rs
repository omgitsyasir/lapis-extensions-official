//! The built program, with requests that are refused before any network call, and one that
//! is cancelled while it waits on a proxy that is this test.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, ExitStatus, Stdio};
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
    let (succeeded, output) = run(input);
    assert!(succeeded);
    assert_eq!(output.matches('\n').count(), 1, "{output}");
    let response: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(response["error"]["code"], -32601);
    assert!(response["error"].get("data").is_none(), "{output}");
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

/// The connection the program makes, if it makes one in time.
fn accept(listener: &TcpListener, child: &mut Child) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => panic!("no connection: {error}"),
        }
        if started.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("it made no request");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn exit_within(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let started = Instant::now();
    while started.elapsed() < limit {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    None
}

#[test]
fn a_cancel_does_not_keep_it_running() {
    // A proxy that never answers holds the first request; nothing leaves this machine.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_lapis-meta-steam"))
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env("ALL_PROXY", proxy)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let describe = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"describe","params":{"protocolVersion":1,"#,
        r#""capability":"metadata:steam","canonicalId":"steam:105600","title":"t","#,
        r#""language":"en","stagingDir":"no-such-dir","dataDir":"no-such-dir"}}"#,
        "\n"
    );
    stdin.write_all(describe.as_bytes()).unwrap();

    // Held open to the end, so that the request stays unanswered.
    let connection = accept(&listener, &mut child);
    assert!(child.try_wait().unwrap().is_none(), "it did not wait");
    let cancel = "{\"jsonrpc\":\"2.0\",\"method\":\"cancel\"}\n";
    stdin.write_all(cancel.as_bytes()).unwrap();

    let Some(status) = exit_within(&mut child, Duration::from_secs(5)) else {
        child.kill().unwrap();
        panic!("it did not exit on cancel");
    };
    assert!(status.success());
    let mut output = String::new();
    let mut stdout = child.stdout.take().unwrap();
    stdout.read_to_string(&mut output).unwrap();
    assert_eq!(output, "");
    drop((stdin, connection));
}
