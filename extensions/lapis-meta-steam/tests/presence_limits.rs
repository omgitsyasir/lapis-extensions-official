//! `presenceText` keeps the contract's limits itself: tokens over the size limits, duplicate
//! names and tokens past 4096 are dropped, and the response line stays within 1 MiB.

mod support;

use serde_json::{json, Value};
use support::presence::{body, on_presence, presence_line, tokens, MAX_LINE};
use support::{ok, output, result, FixtureTransport};

/// The response line and its `result` for a `presenceText` in German of app 440 answered
/// with `answer`.
fn ask(answer: Vec<u8>) -> (String, Value) {
    let transport = FixtureTransport::default();
    on_presence(&transport, 440, vec![ok(answer)]);
    let line = output(&transport, &presence_line("440", "de-DE"));
    let text = result(serde_json::from_str(&line).unwrap());
    assert_eq!(transport.urls().len(), 1);
    (line, text)
}

fn pairs(tokens: &[(&str, &str)]) -> Vec<(String, String)> {
    tokens
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect()
}

fn names(tokens: &Value) -> Vec<String> {
    tokens.as_object().unwrap().keys().cloned().collect()
}

fn assert_success_within(line: &str, text: &Value) {
    assert!(line.len() <= MAX_LINE, "{} bytes", line.len());
    assert_eq!(text["format"], "steam-rich-presence");
    assert_eq!(text["maxAgeSeconds"], 86_400);
}

#[test]
fn oversize_names_and_values_are_dropped() {
    let name_max = format!("#{}", "n".repeat(127));
    let name_over = format!("#{}", "o".repeat(128));
    let value_max = "v".repeat(1024);
    let value_over = "w".repeat(1025);
    let wide_name = "ü".repeat(64);
    let wide_name_over = format!("{wide_name}x");
    let wide_value = "ü".repeat(512);
    let wide_value_over = "ü".repeat(513);
    let german = pairs(&[
        (&name_max, "a"),
        (&name_over, "b"),
        ("#value_max", &value_max),
        ("#value_over", &value_over),
        (&wide_name, "c"),
        (&wide_name_over, "d"),
        ("#wide_value", &wide_value),
        ("#wide_value_over", &wide_value_over),
    ]);
    let (line, text) = ask(body(&[("german", german)]));
    assert_success_within(&line, &text);
    let mut expected = vec![
        name_max.clone(),
        "#value_max".to_owned(),
        wide_name.clone(),
        "#wide_value".to_owned(),
    ];
    expected.sort();
    assert_eq!(names(&text["tokens"]), expected);
    assert_eq!(text["tokens"]["#value_max"], value_max);
    assert_eq!(text["tokens"]["#wide_value"], wide_value);
}

#[test]
fn tables_are_capped_at_4096_in_steams_order() {
    let all = tokens(5000, 12, 4);
    let (line, text) = ask(body(&[("german", all.clone())]));
    assert_success_within(&line, &text);
    let kept = text["tokens"].as_object().unwrap();
    assert_eq!(kept.len(), 4096);
    for (name, _) in &all[..4096] {
        assert!(kept.contains_key(name), "{name}");
    }
    for (name, _) in &all[4096..] {
        assert!(!kept.contains_key(name), "{name}");
    }
}

#[test]
fn duplicate_names_ignoring_case_keep_the_first() {
    let german = pairs(&[("#A_x", "first"), ("#other", "o"), ("#a_X", "second")]);
    let (_, text) = ask(body(&[("german", german)]));
    assert_eq!(text["tokens"], json!({"#A_x": "first", "#other": "o"}));
}

#[test]
fn non_string_and_empty_tokens_are_dropped() {
    let answer = json!({"response": {"appid": 440, "token_lists": [
        {"language": 7, "tokens": [{"name": "#from_a_list_without_language", "value": "x"}]},
        {"language": "german", "tokens": [
            {"name": null, "value": "a"},
            {"name": 5, "value": "b"},
            {"name": "#no_value"},
            {"name": "#number_value", "value": 3},
            {"name": "", "value": "c"},
            {"value": "d"},
            {"name": "#kept", "value": "e"},
        ]},
        {"language": "english", "tokens": null},
    ]}});
    let (_, text) = ask(answer.to_string().into_bytes());
    assert_eq!(text["tokens"], json!({"#kept": "e"}));
    // The English list is empty, so there is no fallback.
    assert!(text.get("fallback").is_none(), "{text}");
}

#[test]
fn the_fallback_is_dropped_before_the_line_exceeds_one_mebibyte() {
    // About 600 KiB of valid tokens in each language.
    let german = tokens(540, 100, 1024);
    let english = tokens(540, 100, 1024);
    let (line, text) = ask(body(&[("german", german.clone()), ("english", english)]));
    assert_success_within(&line, &text);
    assert!(text.get("fallback").is_none(), "the fallback is left out");
    assert_eq!(text["tokens"].as_object().unwrap().len(), german.len());
}

#[test]
fn tokens_are_emptied_when_they_alone_exceed_one_mebibyte() {
    let german = tokens(4096, 128, 1024);
    let (line, text) = ask(body(&[("german", german)]));
    assert_success_within(&line, &text);
    assert_eq!(text["tokens"], json!({}));
    assert!(text.get("fallback").is_none(), "{line:.200}");
}

#[test]
fn the_response_line_stays_under_one_mebibyte() {
    // Every limit at once, with values that JSON-escape to six bytes a byte.
    let escaped = "\u{1}".repeat(1024);
    let full = |prefix: &str| -> Vec<(String, String)> {
        tokens(4096, 128, 0)
            .into_iter()
            .map(|(name, _)| {
                (
                    format!("{prefix}{}", &name[prefix.len()..]),
                    escaped.clone(),
                )
            })
            .collect()
    };
    let (line, text) = ask(body(&[("german", full("#g")), ("english", full("#e"))]));
    assert_success_within(&line, &text);
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["jsonrpc"], "2.0");
    assert!(response.get("error").is_none());
    assert_eq!(text["tokens"], json!({}));
}
