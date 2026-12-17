//! `config.schema.json` and `game-settings.schema.json` against lapis-core's own checker
//! (lapis-domain at the pinned tag) and against `parse_layers`.

use std::collections::BTreeSet;

use lapis_discord::presence::settings_wire::{CONFIG_ONLY, GAME_ONLY, KEYS};
use lapis_discord::presence::{
    ButtonKind, LargeImage, NameChoice, Rule, RuleMatch, SmallImage, StatusTextSource, SteamFields,
    Timer, UnresolvedToken,
};
use lapis_discord::{parse_layers, Privacy, Settings};
use lapis_domain::{
    check_config_schema, check_game_settings_schema, game_settings_problems, validate_config,
    with_defaults,
};
use serde_json::{json, Map, Value};

const CONFIG: &str = include_str!("../config.schema.json");
const GAME: &str = include_str!("../game-settings.schema.json");
const FULL: &str = include_str!("../../../fixtures/discord/settings-full.json");
const NULLABLE: [&str; 2] = ["idleHideMinutes", "achievementFlashSeconds"];

fn config() -> Value {
    serde_json::from_str(CONFIG).unwrap()
}

fn game() -> Value {
    serde_json::from_str(GAME).unwrap()
}

fn properties(schema: &Value) -> &Map<String, Value> {
    schema["properties"].as_object().unwrap()
}

fn names(schema: &Value) -> BTreeSet<String> {
    properties(schema).keys().cloned().collect()
}

fn keys_without(skip: &[&str]) -> BTreeSet<String> {
    KEYS.iter()
        .filter(|k| !skip.contains(k))
        .map(|k| (*k).to_owned())
        .collect()
}

fn full() -> Map<String, Value> {
    let fixture: Value = serde_json::from_str(FULL).unwrap();
    fixture["value"].as_object().unwrap().clone()
}

fn one(key: &str, value: Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.to_owned(), value);
    map
}

#[test]
fn config_schema_passes_core_check() {
    assert_eq!(check_config_schema(&config()), Ok(()));
}

#[test]
fn game_settings_schema_passes_core_check() {
    assert_eq!(check_game_settings_schema(&game()), Ok(()));
}

#[test]
fn empty_object_is_valid_for_both_schemas() {
    assert!(validate_config(&config(), &json!({})).is_empty());
    assert!(game_settings_problems(&game(), &Map::new(), &Map::new()).is_empty());
}

#[test]
fn schema_keys_match_the_wire_keys() {
    assert_eq!(names(&config()), keys_without(GAME_ONLY));
    assert_eq!(names(&game()), keys_without(CONFIG_ONLY));
    assert_eq!(KEYS.len(), 25);
}

#[test]
fn application_id_only_in_game_settings_and_browsing_only_in_config() {
    assert_eq!(GAME_ONLY, &["applicationId"]);
    assert_eq!(CONFIG_ONLY, &["browsing"]);
    assert!(!properties(&config()).contains_key("applicationId"));
    assert!(properties(&game()).contains_key("applicationId"));
    assert!(properties(&config()).contains_key("browsing"));
    assert!(!properties(&game()).contains_key("browsing"));
    let problems = game_settings_problems(&game(), &Map::new(), &one("browsing", json!(true)));
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].reason, "is not a game setting");
}

#[test]
fn null_is_accepted_only_for_the_two_nullable_keys() {
    for key in properties(&game()).keys() {
        let ok = game_settings_problems(&game(), &Map::new(), &one(key, Value::Null)).is_empty();
        assert_eq!(ok, NULLABLE.contains(&key.as_str()), "game {key}");
    }
    for key in properties(&config()).keys() {
        let ok = validate_config(&config(), &Value::Object(one(key, Value::Null))).is_empty();
        assert_eq!(ok, NULLABLE.contains(&key.as_str()), "config {key}");
    }
}

#[test]
fn nullable_keys_are_typed_with_limits_and_no_default() {
    for schema in [config(), game()] {
        for (key, max) in NULLABLE.iter().zip([1440, 300]) {
            let property = &properties(&schema)[*key];
            assert_eq!(property["type"], json!(["integer", "null"]), "{key}");
            assert_eq!(property["minimum"], 1, "{key}");
            assert_eq!(property["maximum"], max, "{key}");
            assert!(property.get("default").is_none(), "{key}");
        }
    }
}

#[test]
fn config_defaults_equal_the_program_defaults() {
    let filled = with_defaults(&config(), &json!({}));
    let filled = filled.as_object().unwrap();
    assert_eq!(filled.len(), 22, "every typed config key has a default");
    let e = parse_layers(filled, &Map::new());
    assert_eq!(e.settings, Settings::default());
    assert_eq!(e.application_id, None);
}

fn walk(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if key == "default" || key == "format" {
                    found.push(key.clone());
                }
                walk(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
        _ => {}
    }
}

#[test]
fn game_settings_schema_has_no_defaults_and_no_secret() {
    let mut found = Vec::new();
    walk(&game(), &mut found);
    assert!(found.is_empty(), "{found:?}");
    let mut found = Vec::new();
    walk(&config(), &mut found);
    assert!(
        !found.iter().any(|k| k == "format"),
        "no secret in the config"
    );
}

#[test]
fn hide_unfocused_description_states_the_store_launch_limit() {
    for schema in [config(), game()] {
        let text = properties(&schema)["hideUnfocused"]["description"]
            .as_str()
            .unwrap();
        assert!(text.contains("only processes Lapis started"), "{text}");
        assert!(text.contains("store client"), "{text}");
        assert!(text.contains("stays shown"), "{text}");
    }
}

#[test]
fn full_example_is_valid_for_core_and_parses() {
    let value = full();
    assert_eq!(value.len(), 25, "every stored key is set");
    let mut as_config = value.clone();
    as_config.remove("applicationId");
    assert_eq!(
        validate_config(&config(), &Value::Object(as_config)),
        Vec::<String>::new()
    );
    let mut as_game = value.clone();
    as_game.remove("browsing");
    assert_eq!(
        game_settings_problems(&game(), &Map::new(), &as_game),
        vec![]
    );

    let e = parse_layers(&value, &value);
    let s = &e.settings;
    assert!(!s.enabled);
    assert_eq!(s.privacy, Privacy::GameOnly);
    assert_eq!(
        s.rules,
        vec![
            Rule {
                matcher: RuleMatch::Tag("Horror".to_owned()),
                privacy: Privacy::Generic
            },
            Rule {
                matcher: RuleMatch::Collection("Work".to_owned()),
                privacy: Privacy::Off
            },
        ]
    );
    assert!(s.hide_nsfw && s.hide_when_unfocused);
    assert_eq!(s.hide_after_idle_minutes, Some(15));
    assert_eq!(s.status_text_source, StatusTextSource::AppName);
    assert_eq!(s.line1, "{title} \u{b7} {session}");
    assert_eq!(s.line2, "{playtime} played");
    assert_eq!(
        s.steam_fields,
        SteamFields::Keys(vec!["score".to_owned(), "map".to_owned()])
    );
    assert_eq!(s.unresolved_token, UnresolvedToken::Raw);
    assert_eq!(s.fallback_text, "Playing");
    assert_eq!(s.achievement_flash_seconds, Some(8));
    assert!(!s.show_party);
    assert_eq!(s.timer, Timer::TotalPlaytime);
    assert_eq!(s.large_image, LargeImage::Hero);
    assert_eq!(s.large_image_text, "Art of {title}");
    assert_eq!(s.small_image, SmallImage::PlatformIcon);
    assert_eq!(s.small_image_text, "via Lapis");
    assert!(!s.clickable_title && !s.clickable_line2 && s.clickable_art);
    assert_eq!(
        s.buttons,
        vec![
            ButtonKind::Website,
            ButtonKind::Custom {
                label: "Mods".to_owned(),
                url: "https://mods.example.com".to_owned()
            }
        ]
    );
    assert_eq!(s.name, NameChoice::Lapis);
    assert!(s.browsing_library);
    // The same value in both layers: the game's applicationId is inherited, so ignored.
    assert_eq!(e.application_id, None);
    assert_eq!(
        parse_layers(&Map::new(), &value).application_id.as_deref(),
        Some("123456789012345678")
    );
    assert_eq!(parse_layers(&value, &Map::new()).application_id, None);
}

#[test]
fn nullable_counts_are_limited_by_core_at_both_ends() {
    for (key, max) in [("idleHideMinutes", 1440), ("achievementFlashSeconds", 300)] {
        for schema in [config(), game()] {
            let valid = |v: Value| validate_config(&schema, &Value::Object(one(key, v))).is_empty();
            for ok in [json!(1), json!(max), Value::Null] {
                assert!(valid(ok.clone()), "{key}: {ok}");
            }
            for bad in [json!(0), json!(max + 1), json!(1.5), json!("5")] {
                assert!(!valid(bad.clone()), "{key}: {bad}");
            }
        }
    }
}
