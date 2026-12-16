//! `build` across privacy levels, images, the header, the application id and host params.
// Tests change one setting at a time from the defaults.
#![allow(clippy::field_reassign_with_default)]

mod support;

use lapis_discord::presence::{
    browsing_library_activity, LargeImage, NameChoice, SmallImage, StatusTextSource,
};
use lapis_discord::{
    build, Activity, ErrorCode, GameFacts, GameOverrides, HostParams, Localization, NoPlan,
    PresencePlan, Privacy, RunState, Settings,
};
use serde_json::json;
use support::{facts, run, APP, APP2, NOW};

fn host() -> HostParams {
    HostParams::from_value(&json!({ "discordApplicationId": APP }))
}

fn plan(s: &Settings, f: &GameFacts, r: &RunState) -> Result<PresencePlan, NoPlan> {
    build(s, None, &host(), f, r, &Localization::default(), NOW)
}

fn activity(s: &Settings, f: &GameFacts) -> Activity {
    plan(s, f, &run()).unwrap().activity
}

fn with_privacy(privacy: Privacy) -> Settings {
    Settings {
        privacy,
        ..Settings::default()
    }
}

#[test]
fn off_gives_no_plan() {
    let mut r = run();
    r.attributes.play_privately = true;
    assert_eq!(
        plan(&Settings::default(), &facts(), &r),
        Err(NoPlan::PrivacyOff)
    );
    assert_eq!(NoPlan::PrivacyOff.error(), None);
    assert_eq!(
        plan(&with_privacy(Privacy::Off), &facts(), &run()),
        Err(NoPlan::PrivacyOff)
    );
}

#[test]
fn game_only_shows_the_title_and_nothing_else() {
    let mut s = with_privacy(Privacy::GameOnly);
    s.achievement_flash_seconds = Some(60);
    let a = activity(&s, &facts());
    assert_eq!(a.name.as_deref(), Some("Hollow Knight"));
    assert!(
        a.details.is_none(),
        "the title line equals the name and is dropped"
    );
    assert!(a.state.is_none() && a.party.is_none() && a.buttons.is_empty());
    assert!(a.details_url.is_none());
    assert!(a.timestamps.is_some());
    let assets = a.assets.unwrap();
    assert_eq!(
        assets.large_image.as_deref(),
        Some("https://cdn.example.com/hk/cover.jpg")
    );
}

#[test]
fn generic_never_leaks_the_title() {
    let mut s = with_privacy(Privacy::Generic);
    s.clickable_title = true;
    let a = activity(&s, &facts());
    let text = serde_json::to_string(&a).unwrap();
    assert!(!text.contains("Hollow"), "{text}");
    assert!(!text.contains("cdn.example.com"), "{text}");
    assert_eq!(a.details.as_deref(), Some("Playing a game"));
    assert!(a.name.is_none() && a.status_display_type.is_none());
    assert!(a.party.is_none() && a.buttons.is_empty());
    assert!(a.timestamps.is_some(), "the timer is kept");
    let assets = a.assets.unwrap();
    assert_eq!(assets.large_image.as_deref(), Some("lapis"));
    assert_eq!(assets.large_text.as_deref(), Some("Lapis"));
}

#[test]
fn image_fallback_chain_and_local_paths() {
    let mut s = Settings::default();
    s.large_image = LargeImage::Logo;
    let mut f = facts();
    let large = |s: &Settings, f: &GameFacts| activity(s, f).assets.unwrap().large_image.unwrap();
    assert_eq!(
        large(&s, &f),
        "https://cdn.example.com/hk/cover.jpg",
        "logo unset: cover"
    );
    s.large_image = LargeImage::Hero;
    assert_eq!(large(&s, &f), "https://cdn.example.com/hk/hero.jpg");
    f.art.cover = Some("C:\\Games\\cover.png".to_owned());
    f.art.hero = Some("file:///home/me/hero.png".to_owned());
    f.art.icon = Some("http://cdn.example.com/icon.png".to_owned());
    f.art.logo = Some("https://cdn.example.com/logo.png".to_owned());
    assert_eq!(large(&s, &f), "https://cdn.example.com/logo.png");
    f.art.logo = Some("/home/me/logo.png".to_owned());
    assert_eq!(large(&s, &f), "lapis");
}

#[test]
fn small_image_modes() {
    let mut s = Settings::default();
    let small = |s: &Settings, f: &GameFacts| {
        let assets = activity(s, f).assets.unwrap();
        (assets.small_image, assets.small_text)
    };
    let mut f = facts();
    s.small_image = SmallImage::PlatformIcon;
    f.platform = Some("Epic Games".to_owned());
    assert_eq!(
        small(&s, &f),
        (
            Some("platform-epic-games".into()),
            Some("Epic Games".into())
        )
    );
    f.platform = None;
    assert_eq!(small(&s, &f), (None, None));
    s.small_image = SmallImage::Device;
    assert_eq!(
        small(&s, &f),
        (Some("device".into()), Some("Desk PC".into()))
    );
    s.small_image = SmallImage::None;
    assert_eq!(small(&s, &f), (None, None));
}

#[test]
fn status_text_source_mapping() {
    let header = |source, name| {
        let s = Settings {
            status_text_source: source,
            name,
            line2: "{achievements}".to_owned(),
            ..Settings::default()
        };
        let a = activity(&s, &facts());
        (a.name, a.status_display_type)
    };
    let title = || Some("Hollow Knight".to_owned());
    use StatusTextSource as T;
    assert_eq!(
        header(T::GameTitle, NameChoice::GameIfPossible),
        (title(), Some(0))
    );
    assert_eq!(
        header(T::Line1, NameChoice::GameIfPossible),
        (title(), Some(2))
    );
    assert_eq!(
        header(T::Line2, NameChoice::GameIfPossible),
        (title(), Some(1))
    );
    assert_eq!(
        header(T::AppName, NameChoice::GameIfPossible),
        (None, Some(0))
    );
    assert_eq!(header(T::GameTitle, NameChoice::Lapis), (None, None));

    // Line 2 source with an empty line 2: the name carries the title.
    let s = Settings {
        status_text_source: T::Line2,
        ..Settings::default()
    };
    let a = activity(&s, &facts());
    assert_eq!(
        (a.name.as_deref(), a.status_display_type),
        (Some("Hollow Knight"), Some(0))
    );
}

#[test]
fn application_id_comes_from_the_game_then_the_host() {
    let (s, f, r, l) = (Settings::default(), facts(), run(), Localization::default());
    let per_game = GameOverrides {
        discord_application_id: Some(APP2.to_owned()),
        ..GameOverrides::default()
    };
    let id = |o: Option<&GameOverrides>, h: &HostParams| {
        build(&s, o, h, &f, &r, &l, NOW).map(|p| p.application_id)
    };
    assert_eq!(id(None, &host()), Ok(APP.to_owned()));
    assert_eq!(id(Some(&per_game), &host()), Ok(APP2.to_owned()));
    assert_eq!(
        id(Some(&per_game), &HostParams::default()),
        Ok(APP2.to_owned())
    );
    assert_eq!(
        id(None, &HostParams::default()),
        Err(NoPlan::ApplicationIdMissing)
    );
    let err = NoPlan::ApplicationIdMissing.error().unwrap();
    assert_eq!(err.code, ErrorCode::ApplicationIdMissing);
    assert_eq!(err.code.as_str(), "discord.application-id-missing");

    let bad_host = HostParams::from_value(&json!({ "discordApplicationId": "not-an-id" }));
    assert_eq!(id(None, &bad_host), Err(NoPlan::ApplicationIdMissing));
    assert_eq!(
        bad_host.check().unwrap_err().code,
        ErrorCode::InvalidSetting
    );
    assert!(host().check().is_ok());
}

#[test]
fn generic_never_uses_the_per_game_application_id() {
    let (f, r, l) = (facts(), run(), Localization::default());
    let s = with_privacy(Privacy::Generic);
    let per_game = GameOverrides {
        discord_application_id: Some(APP2.to_owned()),
        ..GameOverrides::default()
    };
    let id =
        |h: &HostParams| build(&s, Some(&per_game), h, &f, &r, &l, NOW).map(|p| p.application_id);
    assert_eq!(id(&host()), Ok(APP.to_owned()));
    assert_eq!(
        id(&HostParams::default()),
        Err(NoPlan::ApplicationIdMissing)
    );

    // The same through a rule, with the per-game id also set as an override.
    let mut by_rule = Settings::default();
    by_rule.rules = vec![lapis_discord::presence::Rule {
        matcher: lapis_discord::presence::RuleMatch::Tag("Metroidvania".to_owned()),
        privacy: Privacy::Generic,
    }];
    let plan = build(&by_rule, Some(&per_game), &host(), &f, &r, &l, NOW).unwrap();
    assert_eq!(plan.application_id, APP);
}

#[test]
fn host_params_ignore_unknown_keys_and_bad_shapes() {
    let params = HostParams::from_value(&json!({
        "discordApplicationId": APP,
        "remoteStoreClient": {"id": "x"},
        "future": 1
    }));
    assert_eq!(params.application_id(), Some(APP));
    let typed: HostParams =
        serde_json::from_value(json!({ "discordApplicationId": APP, "other": true })).unwrap();
    assert_eq!(typed, params);
    assert_eq!(
        HostParams::from_value(&json!("text")),
        HostParams::default()
    );
    assert_eq!(
        HostParams::from_value(&json!({ "discordApplicationId": 5 })),
        HostParams::default()
    );
}

#[test]
fn browsing_library_is_off_by_default() {
    assert_eq!(browsing_library_activity(&Settings::default()), None);
    let s = Settings {
        browsing_library: true,
        ..Settings::default()
    };
    let a = browsing_library_activity(&s).unwrap();
    assert_eq!(a.details.as_deref(), Some("Browsing library"));
    assert_eq!(a.assets.unwrap().large_image.as_deref(), Some("lapis"));
    let off = Settings {
        browsing_library: true,
        enabled: false,
        ..Settings::default()
    };
    assert_eq!(browsing_library_activity(&off), None);
}
