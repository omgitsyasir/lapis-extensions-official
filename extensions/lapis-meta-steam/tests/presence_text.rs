//! `presenceText` against recorded answers of Steam's `GetAppRichPresenceLocalization`.

mod support;

use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use support::presence::{
    on_presence, presence, presence_line, presence_line_in, recorded, recorded_tokens, PRESENCE,
};
use support::{exchange, ok, output_with, result, DataDir, FixtureTransport, NoSleep, FAKE_KEY};

/// A transport with one answer for the presence tables of `app`.
fn steam(app: u32, fixture: &str) -> FixtureTransport {
    let transport = FixtureTransport::default();
    on_presence(&transport, app, vec![ok(recorded(fixture))]);
    transport
}

fn assert_shape(text: &Value, language: &str) {
    assert_eq!(text["format"], "steam-rich-presence");
    assert_eq!(text["language"], language);
    assert_eq!(text["maxAgeSeconds"], 86_400);
    assert!(text["fetchedAtMs"].as_u64().is_some(), "{text}");
    assert!(text["tokens"].is_object(), "{text}");
}

fn the_one_url(transport: &FixtureTransport) -> String {
    let urls = transport.urls();
    assert_eq!(urls.len(), 1, "{urls:?}");
    urls[0].clone()
}

#[test]
fn german_has_tokens_and_an_english_fallback() {
    let transport = steam(440, "440_german.json");
    let text = presence(&transport, &presence_line("440", "de-DE"));
    assert_shape(&text, "de-DE");
    assert_eq!(text["tokens"], recorded_tokens("440_german.json", "german"));
    assert_eq!(text["fallback"]["language"], "en");
    let english = recorded_tokens("440_german.json", "english");
    assert_eq!(text["fallback"]["tokens"], english);
    assert_ne!(text["tokens"], text["fallback"]["tokens"]);
    let url = the_one_url(&transport);
    assert!(url.starts_with(PRESENCE));
    assert!(url.ends_with("?appid=440&language=german"), "{url}");
}

#[test]
fn english_has_no_fallback() {
    let transport = steam(440, "440_english.json");
    let text = presence(&transport, &presence_line("440", "en"));
    assert_shape(&text, "en");
    assert_eq!(
        text["tokens"],
        recorded_tokens("440_english.json", "english")
    );
    assert!(text.get("fallback").is_none(), "{text}");
    assert!(the_one_url(&transport).ends_with("&language=english"));
}

#[test]
fn unknown_language_tag_is_served_in_english() {
    let transport = steam(440, "440_english.json");
    let text = presence(&transport, &presence_line("440", "xx"));
    assert_shape(&text, "xx");
    assert_eq!(
        text["tokens"],
        recorded_tokens("440_english.json", "english")
    );
    assert!(text.get("fallback").is_none(), "{text}");
    assert!(the_one_url(&transport).ends_with("&language=english"));
}

#[test]
fn the_steam_language_name_is_asked() {
    for (tag, steam_name) in [("zh-CN", "schinese"), ("pt-BR", "brazilian")] {
        let transport = steam(440, "440_english.json");
        let text = presence(&transport, &presence_line("440", tag));
        assert_shape(&text, tag);
        let url = the_one_url(&transport);
        assert!(url.ends_with(&format!("&language={steam_name}")), "{url}");
    }
}

#[test]
fn missing_language_list_gives_empty_tokens_with_the_english_fallback() {
    let transport = steam(440, "440_english.json");
    let text = presence(&transport, &presence_line("440", "de-DE"));
    assert_shape(&text, "de-DE");
    assert_eq!(text["tokens"], json!({}));
    assert_eq!(text["fallback"]["language"], "en");
    let english = recorded_tokens("440_english.json", "english");
    assert_eq!(text["fallback"]["tokens"], english);
}

#[test]
fn app_without_rich_presence_is_an_empty_result_with_max_age() {
    let transport = steam(10, "10_none.json");
    let text = presence(&transport, &presence_line("10", "de-DE"));
    assert_shape(&text, "de-DE");
    assert_eq!(text["tokens"], json!({}));
    assert!(text.get("fallback").is_none(), "{text}");
}

#[test]
fn plain_and_prefixed_external_ids_are_accepted() {
    let plain = steam(440, "440_german.json");
    let prefixed = steam(440, "440_german.json");
    let one = presence(&plain, &presence_line("440", "de"));
    let other = presence(&prefixed, &presence_line("steam:440", "de"));
    assert_eq!(one, other);
    assert_eq!(the_one_url(&plain), the_one_url(&prefixed));
    assert!(the_one_url(&plain).contains("?appid=440&"));
}

#[test]
fn a_bad_external_id_is_unsupported_game() {
    let none = FixtureTransport::default();
    for external_id in ["gog:1", "steam:", "44a", "4294967296"] {
        let response = exchange(&none, &presence_line(external_id, "en"));
        let error = &response["error"];
        assert_eq!(error["code"], -32602, "{response}");
        assert_eq!(
            error["data"]["code"], "steam.unsupported-game",
            "{response}"
        );
        assert_eq!(error["data"]["retryable"], false);
    }
    assert!(none.urls().is_empty());
}

#[test]
fn the_configured_web_api_key_is_never_sent() {
    let dir = DataDir::with_key("presence-key", FAKE_KEY);
    let transport = steam(440, "440_german.json");
    let text = presence(&transport, &presence_line_in("440", "de-DE", &dir));
    assert!(!text["tokens"].as_object().unwrap().is_empty());
    let url = the_one_url(&transport);
    assert!(url.starts_with(PRESENCE));
    assert!(!url.contains(FAKE_KEY) && !url.contains("key="), "{url}");
}

#[test]
fn fetched_at_is_the_wall_clock_in_milliseconds() {
    let transport = steam(440, "440_english.json");
    let clock = NoSleep::at(UNIX_EPOCH + Duration::from_millis(1_765_584_000_123));
    let text = output_with(&transport, &clock, &presence_line("440", "en"));
    let text = result(serde_json::from_str(&text).unwrap());
    assert_eq!(text["fetchedAtMs"], 1_765_584_000_123_u64);
}
