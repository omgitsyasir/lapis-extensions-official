//! No-leak checks: every input is a marker string; at `generic` none may reach the outgoing
//! SET_ACTIVITY payload or the application id, at `gameOnly` only the title, art (and
//! platform) may. A positive control at `full` shows the markers do flow when allowed.

mod support;

use std::collections::BTreeMap;

use lapis_discord::presence::{
    Achievements, Art, ButtonKind, LargeImage, LastAchievement, Links, RunParty, SmallImage,
    SteamFields, Timer,
};
use lapis_discord::{
    build, GameFacts, GameOverrides, HostParams, Localization, Privacy, RunState, Settings,
};
use serde_json::json;
use support::{NOW, STARTED};

const HOST_APP: &str = "111111111111111111";
const GAME_APP: &str = "222333444555666888";

const TITLE: &str = "LEAKTITLE";
const TAG: &str = "LEAKTAG";
const COLLECTION: &str = "LEAKCOLLECTION";
const STATUS_RAW: &str = "LEAKSTATUSRAW";
const TOKEN: &str = "LEAKTOKEN";
const LOCALIZED: &str = "LEAKLOCALIZED";
const FIELD_KEY: &str = "LEAKFIELDKEY";
const FIELD_VALUE: &str = "LEAKFIELDVALUE";
const ART: [&str; 4] = ["LEAKCOVERURL", "LEAKHEROURL", "LEAKICONURL", "LEAKLOGOURL"];
const STORE: &str = "LEAKSTOREURL";
const WEBSITE: &str = "LEAKWEBSITEURL";
const PCGW: &str = "LEAKPCGWURL";
const STEAM_APP: &str = "7777777";
const PLATFORM: &str = "LEAKPLATFORM";
const DEVICE: &str = "LEAKDEVICE";
const ACHIEVEMENT: &str = "LEAKACHIEVEMENT";
const UNLOCKED: &str = "1357";
const TOTAL: &str = "9753";
const PLAYTIME: &str = "2777 h";
const PARTY_MAX: &str = "4242";

fn url(marker: &str) -> String {
    format!("https://cdn.example.com/{marker}")
}

fn facts() -> GameFacts {
    GameFacts {
        title: TITLE.to_owned(),
        tags: vec![TAG.to_owned()],
        collections: vec![COLLECTION.to_owned()],
        art: Art {
            cover: Some(url(ART[0])),
            hero: Some(url(ART[1])),
            icon: Some(url(ART[2])),
            logo: Some(url(ART[3])),
        },
        links: Links {
            store: Some(url(STORE)),
            website: Some(url(WEBSITE)),
            pcgamingwiki: Some(url(PCGW)),
        },
        steam_app_id: Some(STEAM_APP.parse().unwrap()),
        platform: Some(PLATFORM.to_owned()),
        total_playtime_seconds: 2777 * 3600 + 5,
        achievements: Some(Achievements {
            unlocked: UNLOCKED.parse().unwrap(),
            total: TOTAL.parse().unwrap(),
        }),
    }
}

fn run() -> RunState {
    RunState {
        started_at_unix_ms: STARTED,
        device: Some(DEVICE.to_owned()),
        rich_presence: BTreeMap::from([
            ("steam_display".to_owned(), format!("#{TOKEN}")),
            ("status".to_owned(), STATUS_RAW.to_owned()),
            (FIELD_KEY.to_owned(), FIELD_VALUE.to_owned()),
            ("steam_player_group_size".to_owned(), "3".to_owned()),
        ]),
        party: Some(RunParty {
            size: None,
            max: Some(PARTY_MAX.parse().unwrap()),
        }),
        last_achievement: Some(LastAchievement {
            name: ACHIEVEMENT.to_owned(),
            unlocked_at_unix_ms: NOW - 1000,
        }),
        ..RunState::default()
    }
}

fn loc() -> Localization {
    let english: [(&str, String); 0] = [];
    Localization::new([(TOKEN, format!("{LOCALIZED} %{FIELD_KEY}%"))], english)
}

/// Every option that could carry an input turned on.
fn settings(privacy: Privacy, large: LargeImage, small: SmallImage) -> Settings {
    let every = "{title} {status} {field:LEAKFIELDKEY} {field:steam_display} {achievements} \
                 {playtime} {session} {platform} {device}";
    Settings {
        privacy,
        line1: "{title} {status} {field:LEAKFIELDKEY}".to_owned(),
        line2: every.to_owned(),
        large_image_text: "{achievements} {playtime} {platform}".to_owned(),
        small_image_text: "{device} {session} {title}".to_owned(),
        steam_fields: SteamFields::Keys(vec![FIELD_KEY.to_owned(), "steam_display".to_owned()]),
        buttons: vec![ButtonKind::StorePage, ButtonKind::Website],
        clickable_title: true,
        clickable_line2: true,
        clickable_art: true,
        achievement_flash_seconds: Some(60),
        timer: Timer::TotalPlaytime,
        large_image: large,
        small_image: small,
        ..Settings::default()
    }
}

fn overrides() -> GameOverrides {
    GameOverrides {
        discord_application_id: Some(GAME_APP.to_owned()),
        ..GameOverrides::default()
    }
}

/// The application id and the whole SET_ACTIVITY payload, lowercased, as one string.
fn outgoing(s: &Settings, run: &RunState) -> (String, String) {
    let host = HostParams::from_value(&json!({ "discordApplicationId": HOST_APP }));
    let plan = build(s, Some(&overrides()), &host, &facts(), run, &loc(), NOW).unwrap();
    let payload = json!({
        "application_id": plan.application_id,
        "cmd": "SET_ACTIVITY",
        "args": { "pid": 1, "activity": plan.activity },
    });
    (plan.application_id, payload.to_string().to_lowercase())
}

fn every_combination() -> Vec<(LargeImage, SmallImage)> {
    let large = [
        LargeImage::Cover,
        LargeImage::Hero,
        LargeImage::Icon,
        LargeImage::Logo,
    ];
    let small = [
        SmallImage::LapisLogo,
        SmallImage::PlatformIcon,
        SmallImage::Device,
        SmallImage::None,
    ];
    large
        .iter()
        .flat_map(|l| small.iter().map(move |s| (*l, *s)))
        .collect()
}

fn assert_absent(text: &str, markers: &[&str], context: &str) {
    for marker in markers {
        let m = marker.to_lowercase();
        assert!(!text.contains(&m), "{context}: `{marker}` leaked in {text}");
    }
}

fn game_only_forbidden() -> Vec<&'static str> {
    vec![
        STATUS_RAW,
        TOKEN,
        LOCALIZED,
        FIELD_KEY,
        FIELD_VALUE,
        ACHIEVEMENT,
        UNLOCKED,
        TOTAL,
        PLAYTIME,
        DEVICE,
        STORE,
        WEBSITE,
        PCGW,
        STEAM_APP,
        PARTY_MAX,
        TAG,
        COLLECTION,
    ]
}

#[test]
fn generic_shows_no_marker_anywhere() {
    let mut all = game_only_forbidden();
    all.extend([TITLE, PLATFORM, GAME_APP]);
    all.extend(ART);
    for (large, small) in every_combination() {
        let s = settings(Privacy::Generic, large, small);
        let (app, text) = outgoing(&s, &run());
        assert_eq!(app, HOST_APP);
        assert_absent(&text, &all, &format!("generic {large:?} {small:?}"));
    }
}

#[test]
fn game_only_shows_the_title_and_art_only() {
    for (large, small) in every_combination() {
        let s = settings(Privacy::GameOnly, large, small);
        let (app, text) = outgoing(&s, &run());
        assert_eq!(app, GAME_APP, "the per-game app only reveals the game name");
        let context = format!("gameOnly {large:?} {small:?}");
        assert_absent(&text, &game_only_forbidden(), &context);
        assert!(text.contains(&TITLE.to_lowercase()), "{context}: {text}");
        let art = ART.iter().any(|a| text.contains(&a.to_lowercase()));
        assert!(art, "{context}: no art in {text}");
    }
}

#[test]
fn full_lets_the_markers_through() {
    let s = settings(Privacy::Full, LargeImage::Cover, SmallImage::Device);
    let (app, flash) = outgoing(&s, &run());
    let mut later = run();
    later.last_achievement.as_mut().unwrap().unlocked_at_unix_ms = NOW - 3_600_000;
    let (_, steady) = outgoing(&s, &later);
    assert_eq!(app, GAME_APP);
    let both = format!("{flash} {steady}");
    for marker in [
        TITLE,
        LOCALIZED,
        FIELD_VALUE,
        ACHIEVEMENT,
        UNLOCKED,
        TOTAL,
        PLAYTIME,
        DEVICE,
        PLATFORM,
        ART[0],
        STORE,
        WEBSITE,
        PARTY_MAX,
        GAME_APP,
    ] {
        assert!(
            both.contains(&marker.to_lowercase()),
            "`{marker}` missing in {both}"
        );
    }
}
