//! What the host is told when Steam fails a `presenceText`.

mod support;

use serde_json::Value;
use support::presence::{on_presence, presence_line, recorded};
use support::{answer, exchange, ok, FixtureTransport};

/// The response to a `presenceText` of app 440 answered with `answers`, and the URLs asked.
fn ask(answers: Vec<lapis_meta_steam::http::Response>) -> (Value, usize) {
    let transport = FixtureTransport::default();
    on_presence(&transport, 440, answers);
    let response = exchange(&transport, &presence_line("440", "de-DE"));
    (response, transport.urls().len())
}

fn assert_error(response: &Value, code: &str, retryable: bool) {
    let error = &response["error"];
    assert_eq!(error["code"], -32000, "{response}");
    assert_eq!(error["data"]["code"], code, "{response}");
    assert_eq!(error["data"]["retryable"], retryable, "{response}");
    assert!(!error["message"].as_str().unwrap().contains("http"));
    assert!(response.get("result").is_none());
}

#[test]
fn http_failure_is_unavailable_and_retryable() {
    let (response, asked) = ask(vec![answer(503, "")]);
    assert_error(&response, "steam.unavailable", true);
    assert_eq!(asked, 3, "one request and its two retries");
}

#[test]
fn rate_limited_is_retryable() {
    let (response, asked) = ask(vec![answer(429, "")]);
    assert_error(&response, "steam.rate-limited", true);
    assert_eq!(asked, 3);
}

#[test]
fn a_refused_request_is_bad_response() {
    let (response, asked) = ask(vec![answer(403, "Forbidden")]);
    assert_error(&response, "steam.bad-response", false);
    assert_eq!(asked, 1);
}

#[test]
fn malformed_answer_is_bad_response() {
    for body in [
        recorded("malformed.json"),
        b"<html>".to_vec(),
        b"{\"response\":[]}".to_vec(),
        b"[1]".to_vec(),
        b"{}".to_vec(),
    ] {
        let (response, asked) = ask(vec![ok(body)]);
        assert_error(&response, "steam.bad-response", false);
        assert_eq!(asked, 1);
    }
}
