//! `parse_layers`: the launcher's stored keys, layered game -> config -> default, key by key.

use lapis_discord::presence::{LargeImage, Rule, RuleMatch, Timer};
use lapis_discord::{parse_layers, EffectiveSettings, Privacy, Settings};
use serde_json::{json, Map, Value};

const ID17: &str = "12345678901234567";
const ID20: &str = "12345678901234567890";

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
fn empty_layers_give_the_defaults() {
    let e = parse(json!({}), json!({}));
    assert_eq!(e.settings, Settings::default());
    assert_eq!(e.application_id, None);
}

#[test]
fn unknown_keys_are_ignored() {
    let s = settings(
        json!({"nope": 1, "hideNsfw": true, "showParty": false}),
        json!({"future": {"x": 1}, "browsingLibrary": true}),
    );
    assert_eq!(s, Settings::default());
}

#[test]
fn an_unparseable_value_counts_as_unset_key_by_key() {
    let s = settings(
        json!({"privacy": "sideways", "timer": "total", "enabled": "yes", "party": false}),
        json!({}),
    );
    assert_eq!(s.privacy, Privacy::Full);
    assert!(s.enabled);
    assert_eq!(s.timer, Timer::TotalPlaytime);
    assert!(!s.show_party);
}

#[test]
fn a_bad_game_value_falls_back_to_the_config_value_then_the_default() {
    let config = json!({"privacy": "generic", "fallbackText": "Busy"});
    let s = settings(
        config.clone(),
        json!({"privacy": "weekly", "fallbackText": 5, "largeImage": "poster"}),
    );
    assert_eq!(s.privacy, Privacy::Generic);
    assert_eq!(s.fallback_text, "Busy");
    assert_eq!(s.large_image, LargeImage::Cover);
    let s = settings(config, json!({"privacy": "off"}));
    assert_eq!(s.privacy, Privacy::Off);
}

#[test]
fn null_turns_idle_and_flash_off_and_is_unset_elsewhere() {
    let config = json!({"idleHideMinutes": 10, "achievementFlashSeconds": 5, "privacy": "generic"});
    let s = settings(
        config.clone(),
        json!({"idleHideMinutes": null, "achievementFlashSeconds": null, "privacy": null}),
    );
    assert_eq!(s.hide_after_idle_minutes, None);
    assert_eq!(s.achievement_flash_seconds, None);
    assert_eq!(s.privacy, Privacy::Generic);
    let s = settings(config, json!({}));
    assert_eq!(s.hide_after_idle_minutes, Some(10));
    assert_eq!(s.achievement_flash_seconds, Some(5));
}

#[test]
fn zero_negative_or_fractional_counts_are_unset() {
    let bad = [
        json!(0),
        json!(-1),
        json!(1.5),
        json!(5.0),
        json!("5"),
        json!(true),
    ];
    for value in bad {
        let s = settings(
            json!({"idleHideMinutes": 7, "achievementFlashSeconds": 3}),
            json!({"idleHideMinutes": value, "achievementFlashSeconds": value}),
        );
        assert_eq!(s.hide_after_idle_minutes, Some(7), "{value}");
        assert_eq!(s.achievement_flash_seconds, Some(3), "{value}");
    }
    let s = settings(json!({"idleHideMinutes": 4_294_967_295_u64}), json!({}));
    assert_eq!(s.hide_after_idle_minutes, Some(1440));
}

#[test]
fn application_id_comes_only_from_the_game_layer_and_must_be_digits() {
    assert_eq!(
        parse(json!({"applicationId": ID17}), json!({})).application_id,
        None
    );
    for good in [ID17, ID20] {
        let e = parse(json!({}), json!({"applicationId": good}));
        assert_eq!(e.application_id.as_deref(), Some(good));
    }
    let bad = [
        json!(""),
        json!("1234567890123456"),
        json!("123456789012345678901"),
        json!("12ab"),
        json!(5),
    ];
    for value in bad {
        let e = parse(json!({}), json!({ "applicationId": value }));
        assert_eq!(e.application_id, None, "{value}");
    }
}

#[test]
fn application_id_inherited_from_the_config_layer_is_ignored() {
    let e = parse(
        json!({"applicationId": ID17}),
        json!({"applicationId": ID17}),
    );
    assert_eq!(e.application_id, None);
    let e = parse(
        json!({"applicationId": ID17}),
        json!({"applicationId": ID20}),
    );
    assert_eq!(e.application_id.as_deref(), Some(ID20));
    let e = parse(json!({"applicationId": ""}), json!({"applicationId": ID20}));
    assert_eq!(e.application_id.as_deref(), Some(ID20));
}

#[test]
fn browsing_is_read_from_the_config_layer_only() {
    assert!(settings(json!({"browsing": true}), json!({})).browsing_library);
    assert!(!settings(json!({}), json!({"browsing": true})).browsing_library);
    assert!(settings(json!({"browsing": true}), json!({"browsing": false})).browsing_library);
}

#[test]
fn rules_and_hide_adult_apply_per_game() {
    let s = settings(
        json!({"hideAdult": false, "rules": []}),
        json!({"hideAdult": true, "rules": [{"kind": "tag", "value": "Horror", "privacy": "off"}]}),
    );
    assert!(s.hide_nsfw);
    assert_eq!(
        s.rules,
        vec![Rule {
            matcher: RuleMatch::Tag("Horror".to_owned()),
            privacy: Privacy::Off
        }]
    );
}

#[test]
fn counts_above_the_maximum_become_the_maximum() {
    for (idle, flash) in [(1440, 300), (1441, 301), (u64::MAX, u64::MAX)] {
        let config = json!({"idleHideMinutes": idle, "achievementFlashSeconds": flash});
        let s = settings(config, json!({}));
        assert_eq!(s.hide_after_idle_minutes, Some(1440), "{idle}");
        assert_eq!(s.achievement_flash_seconds, Some(300), "{flash}");
    }
}

#[test]
fn counts_of_one_are_kept_and_below_one_count_as_unset() {
    let low = json!({"idleHideMinutes": 1, "achievementFlashSeconds": 1});
    let s = settings(low.clone(), json!({}));
    assert_eq!(s.hide_after_idle_minutes, Some(1));
    assert_eq!(s.achievement_flash_seconds, Some(1));
    for bad in [0, -1] {
        let over = json!({"idleHideMinutes": bad, "achievementFlashSeconds": bad});
        let s = settings(low.clone(), over);
        assert_eq!(s.hide_after_idle_minutes, Some(1), "{bad}");
        assert_eq!(s.achievement_flash_seconds, Some(1), "{bad}");
    }
}
