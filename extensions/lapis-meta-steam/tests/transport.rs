//! The real transport against a server on this machine.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use lapis_meta_steam::http::{Options, Transport, MAX_API_BODY};
use lapis_meta_steam::http_ureq::UreqTransport;

const OPTIONS: Options = Options {
    timeout: Duration::from_secs(5),
    follow_redirects: true,
    max_body: MAX_API_BODY,
};

/// Serves the responses, one connection each, and returns the address.
fn serve(responses: Vec<Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
            // The client may hang up early, as with a body over the limit.
            let _ = stream.write_all(&response);
        }
    });
    address
}

fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

#[test]
fn status_body_and_retry_after_come_through() {
    let limited = reply("429 Too Many Requests", "Retry-After: 7\r\n", b"slow");
    let url = serve(vec![limited]);
    let response = UreqTransport::plain_http_for_tests()
        .get(&url, OPTIONS)
        .unwrap();
    assert_eq!(response.status, 429);
    assert_eq!(response.retry_after, Some(Duration::from_secs(7)));
    assert_eq!(response.body, b"slow");
}

#[test]
fn head_gives_the_status() {
    let url = serve(vec![reply("404 Not Found", "", b"")]);
    let status = UreqTransport::plain_http_for_tests().head(&url, OPTIONS);
    assert_eq!(status.unwrap(), 404);
}

#[test]
fn a_body_over_the_limit_is_refused_for_good() {
    let body = vec![b'x'; 4 * 1024 * 1024 + 1];
    let url = serve(vec![reply("200 OK", "", &body)]);
    let error = UreqTransport::plain_http_for_tests()
        .get(&url, OPTIONS)
        .unwrap_err();
    assert!(!error.transient, "{}", error.reason);
}

#[test]
fn the_body_limit_is_the_callers() {
    let small = Options {
        max_body: 3,
        ..OPTIONS
    };
    let transport = UreqTransport::plain_http_for_tests();
    let url = serve(vec![reply("200 OK", "", b"abc")]);
    assert_eq!(transport.get(&url, small).unwrap().body, b"abc");
    let url = serve(vec![reply("200 OK", "", b"abcd")]);
    assert!(!transport.get(&url, small).unwrap_err().transient);
}

#[test]
fn a_silent_server_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/secret", listener.local_addr().unwrap());
    let options = Options {
        timeout: Duration::from_millis(300),
        ..OPTIONS
    };
    let error = UreqTransport::plain_http_for_tests()
        .get(&url, options)
        .unwrap_err();
    assert!(error.transient);
    assert!(!error.reason.contains("secret"), "{}", error.reason);
}

#[test]
fn redirects_are_followed_only_when_allowed() {
    let moved = || reply("302 Found", "Location: /next\r\n", b"");
    let url = serve(vec![moved(), reply("200 OK", "", b"there")]);
    let transport = UreqTransport::plain_http_for_tests();
    assert_eq!(transport.get(&url, OPTIONS).unwrap().body, b"there");

    let url = serve(vec![moved()]);
    let stay = Options {
        follow_redirects: false,
        ..OPTIONS
    };
    assert_eq!(transport.get(&url, stay).unwrap().status, 302);
}

#[test]
fn plain_http_is_refused_outside_tests() {
    // Nothing is connected to: the scheme is refused first.
    let error = UreqTransport::new()
        .get("http://127.0.0.1:9/", OPTIONS)
        .unwrap_err();
    assert!(!error.transient, "{}", error.reason);
}
