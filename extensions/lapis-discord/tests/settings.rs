//! Settings defaults, overrides, validation and JSON.
// Tests change one setting at a time from the defaults.
#![allow(clippy::field_reassign_with_default)]

use lapis_discord::presence::settings_merge::effective;
use lapis_discord::presence::{
    ButtonKind, LargeImage, NameChoice, Privacy, Rule, RuleMatch, SmallImage, StatusTextSource,
    SteamFields, Timer, UnresolvedToken,
};
use lapis_discord::{ErrorCode, GameOverrides, Settings};
use serde_json::json;

#[test]
fn defaults_are_the_roadmap_defaults() {
    let s = Settings::default();
    assert!(s.enabled);
    assert_eq!(s.privacy, Privacy::Full);
    assert!(s.rules.is_empty());
    assert!(!s.hide_nsfw);
    assert!(!s.hide_when_unfocused);
    assert_eq!(s.hide_after_idle_minutes, None);
    assert_eq!(s.status_text_source, StatusTextSource::GameTitle);
    assert_eq!(s.line1, "{status}");
    assert_eq!(s.line2, "", "line 2 is empty by default");
    assert_eq!(s.steam_fields, SteamFields::StatusOnly);
    assert_eq!(s.unresolved_token, UnresolvedToken::Fallback);
    assert_eq!(s.fallback_text, "In game");
    assert_eq!(s.achievement_flash_seconds, None);
    assert!(s.show_party);
    assert_eq!(s.timer, Timer::SessionElapsed);
    assert_eq!(s.large_image, LargeImage::Cover);
    assert_eq!(s.small_image, SmallImage::LapisLogo);
    assert_eq!(s.large_image_text, "{title}");
    assert_eq!(s.small_image_text, "Lapis");
    assert!(!s.clickable_title && !s.clickable_line2 && !s.clickable_art);
    assert_eq!(s.buttons, [ButtonKind::StorePage]);
    assert_eq!(s.name, NameChoice::GameIfPossible);
    assert!(!s.browsing_library);
    assert!(s.validate().is_ok());
}

#[test]
fn an_empty_object_gives_the_defaults_and_unknown_fields_are_ignored() {
    let s: Settings = serde_json::from_value(json!({"futureOption": 1})).unwrap();
    assert_eq!(s, Settings::default());
    let o: GameOverrides = serde_json::from_value(json!({"futureOption": true})).unwrap();
    assert_eq!(o, GameOverrides::default());
}

#[test]
fn json_round_trip_uses_camel_case() {
    let mut s = Settings::default();
    s.rules.push(Rule {
        matcher: RuleMatch::Tag("Horror".to_owned()),
        privacy: Privacy::GameOnly,
    });
    s.steam_fields = SteamFields::Keys(vec!["score".to_owned()]);
    s.buttons.push(ButtonKind::Custom {
        label: "Mods".to_owned(),
        url: "https://mods.example.com".to_owned(),
    });
    s.hide_after_idle_minutes = Some(10);
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v["rules"][0],
        json!({"match": {"tag": "Horror"}, "privacy": "gameOnly"})
    );
    assert_eq!(v["steamFields"], json!({"keys": ["score"]}));
    assert_eq!(v["buttons"][0], "storePage");
    assert_eq!(v["buttons"][1]["custom"]["label"], "Mods");
    assert_eq!(v["hideAfterIdleMinutes"], 10);
    assert_eq!(v["statusTextSource"], "gameTitle");
    let back: Settings = serde_json::from_value(v).unwrap();
    assert_eq!(back, s);
}

#[test]
fn overrides_merge_and_reset() {
    let mut defaults = Settings::default();
    defaults.achievement_flash_seconds = Some(10);
    let mut o: GameOverrides = serde_json::from_value(json!({
        "privacy": "generic",
        "line2": "{field:score}",
        "achievementFlashSeconds": null,
        "hideAfterIdleMinutes": 5,
        "applicationId": "123456789012345678"
    }))
    .unwrap();
    let e = effective(&defaults, Some(&o));
    assert_eq!(e.privacy, Privacy::Generic);
    assert_eq!(e.line2, "{field:score}");
    assert_eq!(e.line1, "{status}");
    assert_eq!(e.achievement_flash_seconds, None, "null overrides to off");
    assert_eq!(e.hide_after_idle_minutes, Some(5));
    assert!(o.validate().is_ok());

    let absent: GameOverrides = serde_json::from_value(json!({})).unwrap();
    assert_eq!(
        effective(&defaults, Some(&absent)).achievement_flash_seconds,
        Some(10)
    );

    o.reset();
    assert_eq!(effective(&defaults, Some(&o)), defaults);
    assert_eq!(effective(&defaults, None), defaults);
}

fn invalid(s: &Settings) -> bool {
    s.validate()
        .is_err_and(|e| e.code == ErrorCode::InvalidSetting)
}

#[test]
fn validation_limits() {
    let base = Settings::default();
    let mut s = base.clone();
    s.line1 = "x".repeat(513);
    assert!(invalid(&s));
    s.line1 = "x".repeat(512);
    assert!(!invalid(&s));

    let mut s = base.clone();
    s.buttons = vec![
        ButtonKind::StorePage,
        ButtonKind::Website,
        ButtonKind::PcGamingWiki,
    ];
    assert!(invalid(&s));

    let custom = |label: &str, url: &str| {
        let mut s = base.clone();
        s.buttons = vec![ButtonKind::Custom {
            label: label.to_owned(),
            url: url.to_owned(),
        }];
        s
    };
    assert!(!invalid(&custom("Mods", "https://mods.example.com")));
    assert!(invalid(&custom("", "https://mods.example.com")));
    assert!(invalid(&custom(
        &"a".repeat(33),
        "https://mods.example.com"
    )));
    assert!(invalid(&custom("Mods", "http://mods.example.com")));
    assert!(invalid(&custom("Mods", "file:///C:/game.exe")));
    let long = format!("https://example.com/{}", "a".repeat(500));
    assert!(invalid(&custom("Mods", &long)));

    let mut s = base.clone();
    s.hide_after_idle_minutes = Some(0);
    assert!(invalid(&s));
    s.hide_after_idle_minutes = Some(1);
    assert!(!invalid(&s));

    let mut s = base.clone();
    let rule = Rule {
        matcher: RuleMatch::Collection("x".to_owned()),
        privacy: Privacy::Off,
    };
    s.rules = vec![rule; 65];
    assert!(invalid(&s));
}

#[test]
fn override_application_id_must_be_digits() {
    for bad in ["12345", "12345678901234567a", "123456789012345678901"] {
        let o = GameOverrides {
            application_id: Some(bad.to_owned()),
            ..GameOverrides::default()
        };
        assert_eq!(
            o.validate().unwrap_err().code,
            ErrorCode::InvalidSetting,
            "{bad}"
        );
    }
    let o = GameOverrides {
        line1: Some("x".repeat(600)),
        ..GameOverrides::default()
    };
    assert!(o.validate().is_err());
}

#[test]
fn template_limit_counts_characters() {
    let mut s = Settings::default();
    s.line1 = "\u{6f22}".repeat(200);
    assert_eq!(s.line1.len(), 600);
    assert!(s.validate().is_ok(), "200 characters of 600 bytes fit");
    s.line1 = "a".repeat(513);
    assert!(invalid(&s));
    s.line1 = "a".repeat(512);
    assert!(!invalid(&s));
}
