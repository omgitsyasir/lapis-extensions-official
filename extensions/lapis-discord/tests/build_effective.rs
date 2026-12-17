//! `build_effective` (settings in effect plus the game's own application id) and the host
//! param `applicationId`.

mod support;

use lapis_discord::presence::settings_merge::effective;
use lapis_discord::{
    build, build_effective, parse_layers, GameOverrides, HostParams, Localization, Privacy,
    Settings,
};
use serde_json::{json, Map, Value};
use support::{facts, run, APP, APP2, NOW};

fn host() -> HostParams {
    HostParams::from_value(&json!({ "applicationId": APP }))
}

fn map(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

#[test]
fn effective_build_matches_the_merge_build() {
    let (f, r, l) = (facts(), run(), Localization::default());
    let generic = Settings {
        privacy: Privacy::Generic,
        ..Settings::default()
    };
    let pairs = [
        (Settings::default(), None),
        (
            Settings::default(),
            Some(GameOverrides {
                application_id: Some(APP2.to_owned()),
                line1: Some("{title}".to_owned()),
                ..GameOverrides::default()
            }),
        ),
        (
            generic,
            Some(GameOverrides {
                application_id: Some(APP2.to_owned()),
                ..GameOverrides::default()
            }),
        ),
        (
            Settings::default(),
            Some(GameOverrides {
                privacy: Some(Privacy::Off),
                ..GameOverrides::default()
            }),
        ),
    ];
    for (defaults, overrides) in &pairs {
        let overrides = overrides.as_ref();
        let merged = effective(defaults, overrides);
        let game_id = overrides.and_then(|o| o.application_id.as_deref());
        assert_eq!(
            build_effective(&merged, game_id, &host(), &f, &r, &l, NOW),
            build(defaults, overrides, &host(), &f, &r, &l, NOW),
        );
    }
}

#[test]
fn build_effective_uses_the_game_application_id_except_at_generic() {
    let (f, r, l) = (facts(), run(), Localization::default());
    let id = |config: Value| {
        let e = parse_layers(&map(config), &map(json!({ "applicationId": APP2 })));
        build_effective(
            &e.settings,
            e.application_id.as_deref(),
            &host(),
            &f,
            &r,
            &l,
            NOW,
        )
        .map(|p| p.application_id)
    };
    assert_eq!(id(json!({"applicationId": ""})), Ok(APP2.to_owned()));
    assert_eq!(id(json!({"privacy": "generic"})), Ok(APP.to_owned()));
}

#[test]
fn host_params_read_application_id() {
    let params = HostParams::from_value(&json!({ "applicationId": APP }));
    assert_eq!(params.application_id(), Some(APP));
    let old = HostParams::from_value(&json!({ "discordApplicationId": APP }));
    assert_eq!(old.application_id(), None);
}
