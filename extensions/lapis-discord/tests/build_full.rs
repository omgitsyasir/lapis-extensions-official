//! `build` at privacy `full`: the payload fixture, lines, timer, achievement flash, buttons,
//! clickable links and Discord's field limits.
// Tests change one setting at a time from the defaults.
#![allow(clippy::field_reassign_with_default)]

mod support;

use lapis_discord::presence::{ButtonKind, LastAchievement, Timer};
use lapis_discord::{build, Activity, GameOverrides, HostParams, Localization, Settings};
use serde_json::Value;
use support::{facts, run, APP, NOW, STARTED};

fn host() -> HostParams {
    HostParams {
        application_id: Some(APP.to_owned()),
        ..HostParams::default()
    }
}

fn full(s: &Settings, f: &lapis_discord::GameFacts, r: &lapis_discord::RunState) -> Activity {
    build(s, None, &host(), f, r, &Localization::default(), NOW)
        .unwrap()
        .activity
}

#[test]
fn payload_matches_the_fixture() {
    let mut s = Settings::default();
    s.line2 = "{status} · {achievements}".to_owned();
    s.clickable_title = true;
    s.clickable_art = true;
    s.buttons = vec![ButtonKind::StorePage, ButtonKind::PcGamingWiki];
    let activity = full(&s, &facts(), &run());
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/discord/activity_full.json"
    );
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&activity).unwrap(), expected);
}

#[test]
fn default_full_shape() {
    let a = full(&Settings::default(), &facts(), &run());
    assert_eq!(a.name.as_deref(), Some("Hollow Knight"));
    assert_eq!(a.details.as_deref(), Some("Exploring Greenpath"));
    assert!(a.state.is_none(), "line 2 is empty by default");
    assert_eq!(
        a.status_display_type,
        Some(0),
        "member list shows the title"
    );
    assert_eq!(a.timestamps.unwrap().start, Some(STARTED / 1000));
    assert_eq!(a.party.unwrap().size, [1, 4]);
    assert_eq!(a.buttons.len(), 1);
    assert_eq!(a.buttons[0].label, "Store page");
    assert!(a.details_url.is_none() && a.state_url.is_none());
    let assets = a.assets.unwrap();
    assert_eq!(assets.large_text.as_deref(), Some("Hollow Knight"));
    assert_eq!(assets.small_image.as_deref(), Some("lapis"));
    assert_eq!(assets.small_text.as_deref(), Some("Lapis"));
    assert!(assets.large_url.is_none());
}

#[test]
fn a_line_equal_to_the_name_is_dropped() {
    let mut s = Settings::default();
    s.line1 = "{title}".to_owned();
    s.line2 = "{status}".to_owned();
    s.clickable_title = true;
    let a = full(&s, &facts(), &run());
    assert_eq!(a.name.as_deref(), Some("Hollow Knight"));
    assert!(a.details.is_none() && a.details_url.is_none());
    assert_eq!(a.state.as_deref(), Some("Exploring Greenpath"));

    s.line1 = "{status}".to_owned();
    s.line2 = " {title} ".to_owned();
    let a = full(&s, &facts(), &run());
    assert_eq!(a.details.as_deref(), Some("Exploring Greenpath"));
    assert!(a.state.is_none());

    s.status_text_source = lapis_discord::presence::StatusTextSource::AppName;
    s.line1 = "{title}".to_owned();
    let a = full(&s, &facts(), &run());
    assert!(a.name.is_none(), "app name: the title is not the name");
    assert_eq!(a.details.as_deref(), Some("Hollow Knight"));
}

#[test]
fn achievement_flash_window() {
    let mut s = Settings::default();
    let mut r = run();
    r.last_achievement = Some(LastAchievement {
        name: "Falsehood".to_owned(),
        unlocked_at_unix_ms: NOW - 9_000,
    });
    assert!(full(&s, &facts(), &r).state.is_none());
    s.achievement_flash_seconds = Some(10);
    assert_eq!(
        full(&s, &facts(), &r).state.as_deref(),
        Some("Achievement unlocked: Falsehood")
    );
    r.last_achievement.as_mut().unwrap().unlocked_at_unix_ms = NOW - 11_000;
    assert!(full(&s, &facts(), &r).state.is_none());
}

#[test]
fn timer_modes() {
    let mut s = Settings::default();
    s.timer = Timer::None;
    let a = full(&s, &facts(), &run());
    assert!(a.timestamps.is_none());
    assert!(a.state.is_none());

    s.timer = Timer::TotalPlaytime;
    let a = full(&s, &facts(), &run());
    assert!(a.timestamps.is_none());
    assert_eq!(
        a.state.as_deref(),
        Some("34 h played"),
        "empty line 2 becomes it"
    );

    s.line2 = "{status}".to_owned();
    assert_eq!(
        full(&s, &facts(), &run()).state.as_deref(),
        Some("Exploring Greenpath · 34 h played")
    );
}

#[test]
fn buttons_skip_missing_links_and_stop_at_two() {
    let mut s = Settings::default();
    let mut f = facts();
    f.links.store = None;
    s.buttons = vec![
        ButtonKind::StorePage,
        ButtonKind::Website,
        ButtonKind::PcGamingWiki,
    ];
    let a = full(&s, &f, &run());
    let labels: Vec<_> = a.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["Website", "PCGamingWiki"]);
    assert_eq!(
        a.buttons[1].url,
        "https://www.pcgamingwiki.com/api/appid.php?appid=367520"
    );

    f.steam_app_id = None;
    f.links.pcgamingwiki = Some("https://www.pcgamingwiki.com/wiki/Hollow_Knight".to_owned());
    s.buttons = vec![
        ButtonKind::PcGamingWiki,
        ButtonKind::Custom {
            label: "Mods".to_owned(),
            url: "https://mods.example.com".to_owned(),
        },
    ];
    let a = full(&s, &f, &run());
    assert_eq!(
        a.buttons[0].url,
        "https://www.pcgamingwiki.com/wiki/Hollow_Knight"
    );
    assert_eq!(a.buttons[1].label, "Mods");

    f.links.pcgamingwiki = None;
    s.buttons = vec![ButtonKind::PcGamingWiki];
    assert!(full(&s, &f, &run()).buttons.is_empty());
}

#[test]
fn clickable_links_are_https_and_at_most_256_chars() {
    let mut s = Settings::default();
    s.clickable_title = true;
    s.clickable_line2 = true;
    s.clickable_art = true;
    s.line2 = "{achievements}".to_owned();
    let store = "https://store.steampowered.com/app/367520";
    let a = full(&s, &facts(), &run());
    assert_eq!(a.details_url.as_deref(), Some(store));
    assert_eq!(a.state_url.as_deref(), Some(store));
    assert_eq!(a.assets.unwrap().large_url.as_deref(), Some(store));

    let mut f = facts();
    f.links.store = Some(format!("https://example.com/{}", "a".repeat(240)));
    let a = full(&s, &f, &run());
    assert_eq!(
        a.details_url.as_deref(),
        Some("https://www.hollowknight.com"),
        "website fallback"
    );
    f.links.website = Some("http://insecure.example.com".to_owned());
    assert!(full(&s, &f, &run()).details_url.is_none());
}

#[test]
fn text_limits() {
    let mut f = facts();
    f.title = "T".repeat(200);
    let mut r = run();
    r.rich_presence.insert("status".to_owned(), "S".repeat(200));
    let mut s = Settings::default();
    s.line2 = "x".to_owned();
    let a = full(&s, &f, &r);
    let details = a.details.unwrap();
    assert_eq!(details.chars().count(), 128);
    assert!(details.ends_with('…'));
    assert_eq!(a.name.unwrap().chars().count(), 128);
    s.line1 = "{title}".to_owned();
    let a = full(&s, &f, &r);
    assert!(
        a.details.is_none(),
        "a truncated title line equals the truncated name"
    );
    assert!(a.state.is_none(), "one-character strings are dropped");

    let mut s = Settings::default();
    s.line1 = "é".repeat(300);
    let a = full(&s, &facts(), &run());
    assert_eq!(a.details.unwrap().chars().count(), 128);
}

#[test]
fn overrides_apply_per_game() {
    let o = GameOverrides {
        line1: Some("{title} ({platform})".to_owned()),
        ..GameOverrides::default()
    };
    let plan = build(
        &Settings::default(),
        Some(&o),
        &host(),
        &facts(),
        &run(),
        &Localization::default(),
        NOW,
    )
    .unwrap();
    assert_eq!(
        plan.activity.details.as_deref(),
        Some("Hollow Knight (Steam)")
    );
}
