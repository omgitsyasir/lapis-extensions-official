//! The loopback listener over real localhost TCP (127.0.0.1, ephemeral ports).

use std::time::Duration;

use lapis_remote_store::oauth::loopback::{
    bind, parse_callback, parse_request_target, CallbackOutcome,
};
use lapis_remote_store::oauth::Provider;
use lapis_remote_store::ErrorCode;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;

const WAIT: Duration = Duration::from_secs(10);

fn port_of(redirect_uri: &str) -> u16 {
    url::Url::parse(redirect_uri).unwrap().port().unwrap()
}

/// Sends one raw request and returns the whole response.
async fn send(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    out
}

async fn get(port: u16, target: &str) -> String {
    send(
        port,
        &format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
    )
    .await
}

/// Runs the listener against `requests` (sent in order) and returns its result and the
/// responses.
async fn run(requests: &[&str]) -> (lapis_remote_store::Result<String>, Vec<String>) {
    let lb = bind(Provider::Google, None).await.unwrap();
    let port = port_of(lb.redirect_uri());
    let waiter = tokio::spawn(lb.wait_for_code("S", WAIT));
    let mut responses = Vec::new();
    for r in requests {
        responses.push(send(port, r).await);
    }
    (waiter.await.unwrap(), responses)
}

fn req(target: &str) -> String {
    format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
}

#[tokio::test]
async fn success() {
    let (result, responses) = run(&[&req("/callback?code=abc&state=S")]).await;
    assert_eq!(result.unwrap(), "abc");
    assert!(responses[0].starts_with("HTTP/1.1 200"), "{}", responses[0]);
    assert!(responses[0].contains("Lapis is authorized"));
}

#[tokio::test]
async fn other_paths_get_404_and_the_wait_continues() {
    let (result, responses) =
        run(&[&req("/favicon.ico"), &req("/callback?code=xyz&state=S")]).await;
    assert!(responses[0].starts_with("HTTP/1.1 404"), "{}", responses[0]);
    assert_eq!(result.unwrap(), "xyz");
}

#[tokio::test]
async fn garbage_gets_400_and_the_wait_continues() {
    let (result, responses) =
        run(&["HELLO there\r\n\r\n", &req("/callback?code=c1&state=S")]).await;
    assert!(responses[0].starts_with("HTTP/1.1 400"), "{}", responses[0]);
    assert_eq!(result.unwrap(), "c1");
}

#[tokio::test]
async fn failures_end_the_wait() {
    let cases = [
        ("/callback?code=abc&state=WRONG", "state"),
        (
            "/callback?error=access_denied&error_description=User+denied&state=S",
            "access_denied",
        ),
        ("/callback?state=S", "no code"),
    ];
    for (target, needle) in cases {
        let (result, responses) = run(&[&req(target)]).await;
        let err = result.unwrap_err();
        assert_eq!(err.code, ErrorCode::Oauth);
        assert!(err.message.contains(needle), "{target}: {}", err.message);
        assert!(responses[0].contains("Authorization failed"));
    }
}

#[tokio::test]
async fn times_out_without_a_request() {
    let lb = bind(Provider::Google, None).await.unwrap();
    let err = lb
        .wait_for_code("S", Duration::from_millis(200))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Oauth);
    assert!(err.message.contains("timed out"));
}

#[tokio::test]
async fn redirect_uris() {
    let google = bind(Provider::Google, None).await.unwrap();
    let u = url::Url::parse(google.redirect_uri()).unwrap();
    assert_eq!(
        (u.scheme(), u.host_str(), u.path()),
        ("http", Some("127.0.0.1"), "/callback")
    );
    assert_ne!(u.port(), Some(0));
    let microsoft = bind(Provider::Microsoft, None).await.unwrap();
    let u = url::Url::parse(microsoft.redirect_uri()).unwrap();
    assert_eq!((u.host_str(), u.path()), (Some("localhost"), "/callback"));
    // The Microsoft "localhost" URI still reaches the 127.0.0.1 listener.
    let port = port_of(microsoft.redirect_uri());
    let waiter = tokio::spawn(microsoft.wait_for_code("S", WAIT));
    assert!(get(port, "/callback?code=m&state=S")
        .await
        .starts_with("HTTP/1.1 200"));
    assert_eq!(waiter.await.unwrap().unwrap(), "m");
}

#[test]
fn pure_parsers() {
    assert_eq!(
        parse_request_target("GET /callback?x=1 HTTP/1.1\r\nHost: a\r\n"),
        Some("/callback?x=1")
    );
    assert_eq!(parse_request_target("POST /callback HTTP/1.1\r\n"), None);
    assert_eq!(parse_request_target("GET http://evil/ HTTP/1.1\r\n"), None);
    assert_eq!(parse_request_target("garbage"), None);
    assert_eq!(
        parse_callback("/favicon.ico", "S"),
        CallbackOutcome::NotCallback
    );
    assert_eq!(
        parse_callback("/callback?code=a%2Fb&state=S", "S"),
        CallbackOutcome::Code("a/b".into())
    );
    assert!(matches!(
        parse_callback("/callback?code=a", "S"),
        CallbackOutcome::Failed(_)
    ));
    assert!(matches!(
        parse_callback("/callback?code=&state=S", "S"),
        CallbackOutcome::Failed(_)
    ));
}
