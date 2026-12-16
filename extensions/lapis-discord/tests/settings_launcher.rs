//! The launcher's own settings (copied into `fixtures/discord/launcher-*.json`) read by
//! `parse_layers` and checked by lapis-core's checker (lapis-domain at the pinned rev).

use lapis_discord::presence::{ButtonKind, Rule, RuleMatch, Timer};
use lapis_discord::{parse_layers, Privacy, Settings};
use lapis_domain::{game_settings_problems, validate_config};
use serde_json::{Map, Value};

const CONFIG: &str = include_str!("../config.schema.json");
const GAME: &str = include_str!("../game-settings.schema.json");
const DEFAULTS: &str = include_str!("../../../fixtures/discord/launcher-defaults.json");
const SAVED: &str = include_str!("../../../fixtures/discord/launcher-config-saved.json");
const RAW: &str = include_str!("../../../fixtures/discord/launcher-overrides-raw.json");
const PARSED: &str = include_str!("../../../fixtures/discord/launcher-overrides-parsed.json");

fn schema(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The `value` of a `{source, value}` fixture.
fn fixture(text: &str) -> Map<String, Value> {
    let fixture: Value = serde_json::from_str(text).unwrap();
    assert!(fixture["source"]
        .as_str()
        .unwrap()
        .starts_with("lapis-launcher@a7fb284 "));
    fixture["value"].as_object().unwrap().clone()
}

/// The launcher's defaults as the program reads them: only `smallImageText` differs (the
/// launcher's default is empty, the extension's is `Lapis`).
fn launcher_defaults() -> Settings {
    Settings {
        small_image_text: String::new(),
        ..Settings::default()
    }
}

#[test]
fn launcher_defaults_parse_to_the_program_defaults_except_small_image_text() {
    let e = parse_layers(&fixture(DEFAULTS), &Map::new());
    assert_eq!(e.settings, launcher_defaults());
    assert_eq!(e.application_id, None);
}

#[test]
fn launcher_defaults_are_a_valid_config_for_core() {
    let value = Value::Object(fixture(DEFAULTS));
    assert_eq!(
        validate_config(&schema(CONFIG), &value),
        Vec::<String>::new()
    );
    let value = Value::Object(fixture(SAVED));
    assert_eq!(
        validate_config(&schema(CONFIG), &value),
        Vec::<String>::new()
    );
}

#[test]
fn launcher_saved_config_parses() {
    let e = parse_layers(&fixture(SAVED), &Map::new());
    let expected = Settings {
        privacy: Privacy::Generic,
        hide_after_idle_minutes: Some(15),
        browsing_library: true,
        ..launcher_defaults()
    };
    assert_eq!(e.settings, expected);
    assert_eq!(e.application_id, None);
}

#[test]
fn launcher_raw_overrides_parse_like_the_launcher_plus_rules_and_hide_adult() {
    let e = parse_layers(&fixture(DEFAULTS), &fixture(RAW));
    let s = &e.settings;
    assert_eq!(s.privacy, Privacy::Generic);
    assert_eq!(s.timer, Timer::SessionElapsed, "weekly is ignored");
    assert_eq!(s.hide_after_idle_minutes, None, "0 is ignored");
    assert_eq!(s.achievement_flash_seconds, Some(10));
    assert_eq!(s.line1, "{title}!");
    assert_eq!(
        s.buttons,
        vec![ButtonKind::Custom {
            label: "Hi".to_owned(),
            url: "https://a.b".to_owned()
        }]
    );
    assert_eq!(e.application_id, None, "12ab is not an id");
    assert!(!s.browsing_library, "a game-layer browsing is ignored");
    // Unlike the launcher, which drops them per game: both schemas declare them (ruling).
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
fn launcher_parsed_overrides_are_valid_game_settings_for_core() {
    let parsed = fixture(PARSED);
    let problems = game_settings_problems(&schema(GAME), &Map::new(), &parsed);
    assert_eq!(problems, vec![]);
    let from_parsed = parse_layers(&fixture(DEFAULTS), &parsed).settings;
    let from_raw = parse_layers(&fixture(DEFAULTS), &fixture(RAW)).settings;
    assert_eq!(from_parsed.privacy, from_raw.privacy);
    assert_eq!(
        from_parsed.achievement_flash_seconds,
        from_raw.achievement_flash_seconds
    );
    assert_eq!(from_parsed.line1, from_raw.line1);
    assert_eq!(from_parsed.buttons, from_raw.buttons);
}
