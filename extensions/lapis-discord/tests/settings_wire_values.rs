//! `parse_layers` value shapes: rules, buttons, line presets, enums, Steam keys, template
//! limits, and that every parse validates.

use lapis_discord::presence::{
    ButtonKind, LargeImage, NameChoice, Rule, RuleMatch, SmallImage, StatusTextSource, SteamFields,
    Timer, UnresolvedToken,
};
use lapis_discord::{parse_layers, EffectiveSettings, Privacy, Settings};
use serde_json::{json, Map, Value};

fn map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

fn parse(config: Value, game: Value) -> EffectiveSettings {
    parse_layers(&map(config), &map(game))
}

fn settings(config: Value, game: Value) -> Settings {
    parse(config, game).settings
}

#[test]
fn rules_parse_item_by_item_and_keep_64() {
    let s = settings(
        json!({"rules": [
            {"kind": "tag", "value": " Horror ", "privacy": "off"},
            {"kind": "x", "value": "a", "privacy": "off"},
            {"kind": "tag", "value": "a", "privacy": "hidden"},
            {"kind": "tag", "value": "   ", "privacy": "off"},
            {"kind": "tag", "value": "x".repeat(129), "privacy": "off"},
            {"kind": "collection", "value": 5, "privacy": "off"},
            3,
            {"kind": "collection", "value": "Work", "privacy": "generic"}
        ]}),
        json!({}),
    );
    assert_eq!(
        s.rules,
        vec![
            Rule {
                matcher: RuleMatch::Tag("Horror".to_owned()),
                privacy: Privacy::Off
            },
            Rule {
                matcher: RuleMatch::Collection("Work".to_owned()),
                privacy: Privacy::Generic
            },
        ]
    );
    let many: Vec<Value> = (0..100)
        .map(|i| json!({"kind": "tag", "value": format!("t{i}"), "privacy": "off"}))
        .collect();
    assert_eq!(
        settings(json!({ "rules": many }), json!({})).rules.len(),
        64
    );
    let s = settings(
        json!({"rules": [{"kind": "tag", "value": "a", "privacy": "off"}]}),
        json!({"rules": "none"}),
    );
    assert_eq!(s.rules.len(), 1, "a non-array is unset");
}

#[test]
fn buttons_skip_none_unknown_and_unsendable_and_keep_two() {
    let custom = |label: &str, url: &str| json!({"kind": "custom", "label": label, "url": url});
    let s = settings(
        json!({"buttons": [
            {"kind": "none"}, {"kind": "bogus"}, "store",
            custom("Hi", "http://a.b"), custom("", "https://a.b"), custom(&"x".repeat(33), "https://a.b"),
            {"kind": "custom", "label": "No url"},
            custom("Mods", "https://mods.example.com"), {"kind": "pcgamingwiki"}, {"kind": "store"}
        ]}),
        json!({}),
    );
    assert_eq!(
        s.buttons,
        vec![
            ButtonKind::Custom {
                label: "Mods".to_owned(),
                url: "https://mods.example.com".to_owned()
            },
            ButtonKind::PcGamingWiki,
        ]
    );
    let none = settings(
        json!({"buttons": [{"kind": "none"}, {"kind": "none"}]}),
        json!({}),
    );
    assert!(none.buttons.is_empty());
    let website = settings(
        json!({"buttons": [{"kind": "website"}]}),
        json!({"buttons": {}}),
    );
    assert_eq!(website.buttons, vec![ButtonKind::Website]);
}

#[test]
fn line_presets_map_to_templates() {
    let line = |value: Value| settings(json!({ "line1": value }), json!({})).line1;
    assert_eq!(line(json!({"preset": "title"})), "{title}");
    assert_eq!(
        line(json!({"preset": "status", "template": "x"})),
        "{status}"
    );
    assert_eq!(line(json!({"preset": "achievements"})), "{achievements}");
    assert_eq!(line(json!({"preset": "playtime"})), "{playtime} played");
    assert_eq!(line(json!({"preset": "none", "template": "x"})), "");
    assert_eq!(
        line(json!({"preset": "custom", "template": "{title}!"})),
        "{title}!"
    );
    assert_eq!(line(json!({"preset": "custom"})), "");
    assert_eq!(line(json!({"preset": "custom", "template": 5})), "{status}");
    assert_eq!(line(json!({"preset": "fancy"})), "{status}");
    assert_eq!(line(json!("{title}")), "{status}");
    let s = settings(
        json!({"line2": {"preset": "title"}}),
        json!({"line2": {"preset": "none"}}),
    );
    assert_eq!(s.line2, "");
}

#[test]
fn clickable_member_list_and_enums_map() {
    let s = settings(
        json!({"clickable": "title", "memberList": "line1", "timer": "none", "largeImage": "logo",
               "smallImage": "device", "unresolved": "hide", "name": "lapis", "party": false}),
        json!({"clickable": "line2", "memberList": "appName"}),
    );
    assert!(!s.clickable_title && s.clickable_line2 && !s.clickable_art);
    assert_eq!(s.status_text_source, StatusTextSource::AppName);
    assert_eq!(s.timer, Timer::None);
    assert_eq!(s.large_image, LargeImage::Logo);
    assert_eq!(s.small_image, SmallImage::Device);
    assert_eq!(s.unresolved_token, UnresolvedToken::Hide);
    assert_eq!(s.name, NameChoice::Lapis);
    assert!(!s.show_party);
    let off = settings(json!({"clickable": "art"}), json!({"clickable": "off"}));
    assert!(!off.clickable_title && !off.clickable_line2 && !off.clickable_art);
    let names = settings(
        json!({"memberList": "name", "smallImage": "platform"}),
        json!({}),
    );
    assert_eq!(names.status_text_source, StatusTextSource::GameTitle);
    assert_eq!(names.small_image, SmallImage::PlatformIcon);
}

#[test]
fn steam_fields_and_keys_combine_across_layers() {
    let s = settings(
        json!({"steamKeys": [" score ", "map", "score", "", 5, "x".repeat(65)]}),
        json!({"steamFields": "keys"}),
    );
    assert_eq!(
        s.steam_fields,
        SteamFields::Keys(vec!["score".to_owned(), "map".to_owned()])
    );
    let s = settings(
        json!({"steamFields": "keys", "steamKeys": ["a"]}),
        json!({"steamFields": "none"}),
    );
    assert_eq!(s.steam_fields, SteamFields::None);
    let s = settings(json!({"steamFields": "keys"}), json!({"steamKeys": ["b"]}));
    assert_eq!(s.steam_fields, SteamFields::Keys(vec!["b".to_owned()]));
    let s = settings(json!({"steamKeys": ["a"]}), json!({}));
    assert_eq!(s.steam_fields, SteamFields::StatusOnly);
    let many: Vec<String> = (0..100).map(|i| format!("k{i}")).collect();
    let s = settings(json!({"steamFields": "keys", "steamKeys": many}), json!({}));
    assert!(matches!(s.steam_fields, SteamFields::Keys(keys) if keys.len() == 64));
}

#[test]
fn templates_over_512_characters_are_unset() {
    let long = "x".repeat(513);
    let wide = "\u{6f22}".repeat(512);
    let s = settings(
        json!({"fallbackText": long, "largeImageText": wide, "smallImageText": ""}),
        json!({"line1": {"preset": "custom", "template": long}}),
    );
    assert_eq!(s.fallback_text, "In game");
    assert_eq!(s.large_image_text, wide);
    assert_eq!(s.small_image_text, "");
    assert_eq!(s.line1, "{status}");
}

#[test]
fn parsed_settings_always_validate() {
    let long = "x".repeat(600);
    let rules: Vec<Value> = (0..100)
        .map(|i| json!({"kind": "collection", "value": format!("c{i}"), "privacy": "gameOnly"}))
        .collect();
    let buttons: Vec<Value> = (0..5)
        .map(|i| json!({"kind": "custom", "label": format!("b{i}"), "url": "https://a.b"}))
        .collect();
    let hostile = [
        json!({"enabled": 1, "privacy": 2, "rules": "x", "hideAdult": "no", "idleHideMinutes": 0,
               "line1": [], "line2": {"preset": 1}, "steamFields": [], "steamKeys": {},
               "fallbackText": long, "largeImageText": long, "smallImageText": long,
               "buttons": 7, "clickable": true, "name": null, "applicationId": []}),
        json!({ "rules": rules, "buttons": buttons }),
        json!({"buttons": [
            {"kind": "custom", "label": "x".repeat(40), "url": "https://a.b"},
            {"kind": "custom", "label": "ok", "url": "javascript:alert(1)"},
            {"kind": "custom", "label": "ok", "url": "http://a.b"},
            {"kind": "custom", "label": "ok", "url": format!("https://{long}")}
        ], "line1": {"preset": "custom", "template": long}}),
    ];
    for config in &hostile {
        for game in &hostile {
            let e = parse(config.clone(), game.clone());
            assert!(e.settings.validate().is_ok(), "{config} / {game}");
        }
    }
}
