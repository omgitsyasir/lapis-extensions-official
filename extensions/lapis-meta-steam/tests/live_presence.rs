//! Keyless smoke tests of `presenceText` against the real Steam:
//! `cargo test -p lapis-meta-steam --test live_presence -- --ignored`. They need the internet,
//! and no key or data folder.

mod support;

use lapis_meta_steam::http::SystemClock;
use lapis_meta_steam::http_ureq::UreqTransport;
use lapis_meta_steam::serve;
use serde_json::{json, Value};
use support::presence::{presence_line, MAX_LINE};
use support::result;

/// The `result` of one request with the real network, and its line length.
fn ask(line: &str) -> (Value, usize) {
    let mut written = Vec::new();
    serve(
        line.as_bytes(),
        &mut written,
        &SystemClock,
        &UreqTransport::new(),
    )
    .unwrap();
    let text = String::from_utf8(written).unwrap();
    (result(serde_json::from_str(&text).unwrap()), text.len())
}

#[test]
#[ignore = "needs the internet"]
fn live_presence_text_for_tf2_in_german() {
    let (text, length) = ask(&presence_line("440", "de-DE"));
    assert!(length <= MAX_LINE);
    assert_eq!(text["format"], "steam-rich-presence");
    assert_eq!(text["language"], "de-DE");
    let tokens = text["tokens"].as_object().unwrap();
    assert!(!tokens.is_empty());
    assert!(tokens
        .keys()
        .any(|name| name.eq_ignore_ascii_case("#TF_RichPresence_Display")));
    assert_eq!(text["fallback"]["language"], "en");
    assert!(!text["fallback"]["tokens"].as_object().unwrap().is_empty());
}

#[test]
#[ignore = "needs the internet"]
fn live_presence_text_for_an_app_without_rich_presence() {
    let (text, _) = ask(&presence_line("steam:10", "de-DE"));
    assert_eq!(text["tokens"], json!({}));
    assert!(text.get("fallback").is_none(), "{text}");
}
