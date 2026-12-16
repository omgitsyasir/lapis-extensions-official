//! `getGame` and `getPresenceText` results to the presence inputs (pure).

mod support;

use std::collections::BTreeMap;

use lapis_discord::contract::game;
use lapis_discord::contract::presence_text;
use lapis_discord::presence::{Art, ButtonKind, Links, Timer};
use lapis_discord::service::mapping::{
    attributes_from, facts_from, live_playtime, localization_from, rich_presence_from,
};
use lapis_discord::service::state::State;
use lapis_discord::{build_effective, GameFacts, HostParams, Localization, RunState, Settings};
use serde_json::{json, Value};
use support::events::{game_json, game_with_settings};
use support::APP;

/// The PCGamingWiki button's URL the presence builds for these facts.
fn pcgamingwiki(facts: &GameFacts) -> Option<String> {
    let settings = Settings {
        buttons: vec![ButtonKind::PcGamingWiki],
        ..Settings::default()
    };
    let host = HostParams::from_value(&json!({ "applicationId": APP }));
    let run = RunState::default();
    let plan = build_effective(
        &settings,
        None,
        &host,
        facts,
        &run,
        &Localization::default(),
        0,
    );
    plan.ok()?.activity.buttons.first().map(|b| b.url.clone())
}

fn dto(value: Value) -> game::GameDto {
    game::parse(&value).unwrap()
}

#[test]
fn title_tags_collections_platform_and_device_map() {
    let d = dto(game_json("g", "Hollow Knight"));
    let facts = facts_from(&d);
    assert_eq!(facts.title, "Hollow Knight");
    assert_eq!(facts.tags, ["Metroidvania"]);
    assert_eq!(facts.collections, ["Favorites"]);
    assert_eq!(facts.platform.as_deref(), Some("Steam"));
    assert_eq!(d.device_name.as_deref(), Some("Desk PC"));
    assert_eq!(d.game_id, "g");
    // A result without a title is unusable; missing lists are empty.
    assert!(game::parse(&json!({"gameId": "g"})).is_err());
    let bare = dto(json!({"title": "T"}));
    assert!(bare.tags.is_empty() && bare.links.is_empty() && bare.settings.is_empty());
}

#[test]
fn only_https_artwork_urls_are_used_never_paths() {
    let facts = facts_from(&dto(game_json("g", "T")));
    assert_eq!(
        facts.art,
        Art {
            cover: Some("https://cdn.example.com/hk/cover.jpg".into()),
            hero: None,
            icon: None,
            logo: None,
        }
    );
}

#[test]
fn links_take_the_first_store_and_website_and_ignore_other_kinds() {
    let mut value = game_json("g", "T");
    value["links"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind": "wiki", "url": "https://wiki.example.com"}));
    let facts = facts_from(&dto(value));
    assert_eq!(
        facts.links,
        Links {
            store: Some("https://store.steampowered.com/app/367520".into()),
            website: Some("https://www.hollowknight.com".into()),
            pcgamingwiki: None,
        }
    );
}

#[test]
fn steam_provider_id_gives_the_app_id_and_the_pcgamingwiki_link() {
    let facts = facts_from(&dto(game_json("g", "T")));
    assert_eq!(facts.steam_app_id, Some(367520));
    assert_eq!(
        pcgamingwiki(&facts).as_deref(),
        Some("https://www.pcgamingwiki.com/api/appid.php?appid=367520")
    );
    let mut numeric = game_json("g", "T");
    numeric["providerIds"] = json!({"steam": 620});
    assert_eq!(facts_from(&dto(numeric)).steam_app_id, Some(620));
    for bad in [json!("abc"), json!("99999999999"), json!(""), json!("-5")] {
        let mut value = game_json("g", "T");
        value["providerIds"] = json!({ "steam": bad });
        assert_eq!(facts_from(&dto(value)).steam_app_id, None, "{bad}");
    }
}

#[test]
fn playtime_adds_the_live_run_to_the_stored_total() {
    let d = dto(game_json("g", "T"));
    assert_eq!(d.playtime.total_seconds, 7200);
    assert_eq!(facts_from(&d).total_playtime_seconds, 7200);
    assert_eq!(live_playtime(7200, 1_000_000, 1_000_000 + 90_500), 7290);
    assert_eq!(live_playtime(7200, 2_000_000, 1_000_000), 7200);
}

#[test]
fn achievements_map_and_absent_is_none() {
    let facts = facts_from(&dto(game_json("g", "T")));
    let a = facts.achievements.unwrap();
    assert_eq!((a.unlocked, a.total), (12, 40));
    assert_eq!(facts_from(&dto(json!({"title": "T"}))).achievements, None);
    let partial = json!({"title": "T", "achievements": {"unlocked": 3}});
    assert_eq!(facts_from(&dto(partial)).achievements, None);
}

#[test]
fn settings_layer_overrides_the_config_file_key_by_key() {
    let line = |t: &str| json!({"preset": "custom", "template": t});
    let config = json!({"timer": "total", "line2": line("From config"), "party": false});
    let settings = json!({"line2": line("From game"), "timer": "bogus",
                          "applicationId": "323456789012345678"});
    let mut state = State::new(config.as_object().unwrap().clone(), HostParams::default());
    state.apply(lapis_discord::contract::events::ServiceEvent::RunStarted {
        game_id: "g".into(),
        run_id: "r".into(),
        pids: vec![],
        started_at_ms: 1,
        attributes: BTreeMap::new(),
    });
    state.set_game("g", dto(game_with_settings("g", "T", settings)));
    let effective = state.games["g"].effective.clone().unwrap();
    assert_eq!(effective.settings.line2, "From game");
    assert_eq!(effective.settings.timer, Timer::TotalPlaytime);
    assert!(!effective.settings.show_party);
    assert_eq!(
        effective.application_id.as_deref(),
        Some("323456789012345678")
    );
}

fn text(value: Value) -> Option<presence_text::PresenceTextDto> {
    presence_text::parse(&value).unwrap()
}

#[test]
fn presence_text_null_and_other_formats_give_no_localization() {
    assert_eq!(text(Value::Null), None);
    assert_eq!(localization_from(None), None);
    let other = text(json!({"provider": "x", "format": "other", "language": "en",
                            "tokens": {"#A": "a"}}));
    assert_eq!(localization_from(other.as_ref()), None);
    assert!(presence_text::parse(&json!({"tokens": {}})).is_err());
    assert!(presence_text::parse(&json!("text")).is_err());
}

#[test]
fn steam_presence_text_maps_tokens_and_fallback() {
    let dto = text(json!({
        "provider": "lapis-meta-steam", "format": "steam-rich-presence", "language": "de",
        "tokens": {"#Status_Main": "Hauptmenü", "#Bad": 5},
        "fallback": {"language": "en", "tokens": {"#Status_Main": "Main menu", "#Only_En": "English"}},
        "fetchedAtMs": 1, "maxAgeSeconds": 86400
    }));
    let loc: Localization = localization_from(dto.as_ref()).unwrap();
    assert_eq!(loc.get("#status_main"), Some("Hauptmenü"));
    assert_eq!(loc.get("Only_En"), Some("English"));
    assert_eq!(loc.get("#Bad"), None);
}

#[test]
fn private_attribute_is_exactly_true() {
    let attrs = |v: &str| BTreeMap::from([("private".to_owned(), v.to_owned())]);
    assert!(attributes_from(&attrs("true")).play_privately);
    for other in ["True", "TRUE", "yes", "1", "false", " true"] {
        assert!(!attributes_from(&attrs(other)).play_privately, "{other}");
    }
    assert!(!attributes_from(&BTreeMap::new()).play_privately);
    let fields = BTreeMap::from([("score".to_owned(), "5".to_owned())]);
    let rp = rich_presence_from(&fields, Some("Menu"));
    assert_eq!(rp.get("status").map(String::as_str), Some("Menu"));
    let own = BTreeMap::from([("status".to_owned(), "Own".to_owned())]);
    assert_eq!(rich_presence_from(&own, Some("Menu"))["status"], "Own");
}
