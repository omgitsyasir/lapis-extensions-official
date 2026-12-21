//! Smoke tests against the real endpoints: `cargo test -- --ignored`. They need the
//! internet. The keyed one takes a key from `STEAM_WEB_API_KEY`, else from a secrets file
//! outside the repository, and is skipped without one. The key is never printed: nothing
//! here may format a value that could hold it.

mod support;

use std::env;
use std::fs;

use lapis_meta_steam::http::SystemClock;
use lapis_meta_steam::http_ureq::UreqTransport;
use lapis_meta_steam::serve;
use serde_json::Value;
use support::{assert_engine_rules, copyable, list, params, request, result, DataDir};

const KEY_FILE: &str = r"F:\Projects\.secrets\steam-webapi-key.txt";

/// The one response line of a describe in English, with the real network.
fn answer(app: u32, dir: &DataDir) -> String {
    let line = request(params(&format!("steam:{app}"), "en", &dir.0));
    let mut written = Vec::new();
    let transport = UreqTransport::new();
    serve(line.as_bytes(), &mut written, &SystemClock, &transport).unwrap();
    String::from_utf8(written).unwrap()
}

/// The result of a response line, checked as the host would.
fn checked(line: &str, dir: &DataDir) -> Value {
    let description = result(serde_json::from_str(line).unwrap());
    assert_engine_rules(&description, &dir.staging());
    let read = serde_json::from_value::<lapis_extensions::Description>(description.clone());
    assert!(read.is_ok(), "the host cannot read it");
    description
}

/// Poster, hero, header and both icons of every achievement have their file.
fn assert_files(description: &Value) {
    let artwork = list(description, "artwork");
    for kind in ["Poster", "Hero", "Header"] {
        let filed = |i: &Value| i["kind"] == kind && i["file"].is_string();
        assert!(artwork.iter().any(filed), "{kind}");
    }
    let filed = |a: &Value| a["icon"]["file"].is_string() && a["iconLocked"]["file"].is_string();
    let achievements = list(description, "achievements");
    assert!(!achievements.is_empty() && achievements.iter().all(filed));
}

#[test]
#[ignore = "needs the internet"]
fn terraria_from_steam() {
    // No config file, so no key.
    let dir = DataDir::new("live").staged();
    let description = checked(&answer(105600, &dir), &dir);

    let metadata = &description["metadata"];
    for member in ["description", "shortDescription", "releasedOn", "storeUrl"] {
        assert!(metadata[member].is_string(), "{member}");
    }
    for member in ["developers", "genres", "platforms", "ratings", "languages"] {
        assert!(!list(metadata, member).is_empty(), "{member}");
    }
    let artwork = list(&description, "artwork");
    for kind in ["Poster", "Hero", "Logo", "Header", "Icon", "Screenshot"] {
        assert!(artwork.iter().any(|i| i["kind"] == kind), "{kind}");
    }
    assert!(!list(&description, "dlc").is_empty());
    assert!(description["logo"]["remoteUrl"].is_string());
    assert!(description["logo"]["file"].is_string());
    let screenshots = list(&description, "screenshots").len();
    assert!((1..=64).contains(&screenshots));
    // The streams are checked by `assert_engine_rules`.
    let trailers = list(&description, "trailers").len();
    assert!((1..=16).contains(&trailers));
    let achievements = list(&description, "achievements");
    assert!(achievements.len() > 100);
    let complete = |a: &Value| a["icon"].is_object() && a["globalPercent"].is_number();
    assert!(achievements.iter().all(complete));
    assert_files(&description);
}

#[test]
#[ignore = "needs the internet"]
fn a_hashed_library_logo_comes_from_pics() {
    // PUKEY GODDESS SHOT TRICK: PICS names its library logo under a hash folder.
    let dir = DataDir::new("live-pics").staged();
    let description = checked(&answer(4150720, &dir), &dir);
    let logo = description["logo"]["remoteUrl"]
        .as_str()
        .unwrap_or_default();
    assert!(
        logo.starts_with(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/4150720/"
        ),
        "{logo}"
    );
    assert!(logo.ends_with("/logo_2x.png"), "{logo}");
    assert!(!list(&description, "savePaths").is_empty());
}

/// The variable's key, else the file's. A blank one counts as none.
fn key() -> Option<String> {
    let given = |text: String| {
        let key = text.trim_start_matches('\u{feff}').trim();
        (!key.is_empty()).then(|| key.to_owned())
    };
    let variable = env::var("STEAM_WEB_API_KEY").ok().and_then(given);
    variable.or_else(|| fs::read_to_string(KEY_FILE).ok().and_then(given))
}

#[test]
#[ignore = "needs the internet and a Web API key"]
fn celeste_from_steam_with_a_key() {
    let Some(key) = key() else {
        println!("skipped: no key");
        return;
    };
    // The data folder, and the config file with it, is removed on drop.
    let dir = DataDir::with_key("live-keyed", &key).staged();
    let line = answer(504230, &dir);
    assert!(!line.contains(&key), "the response holds the key");
    let description = checked(&line, &dir);

    let achievements = list(&description, "achievements");
    assert!(!achievements.is_empty());
    // Only the keyed schema has its icons on this host.
    let keyed = |a: &Value| {
        ["icon", "iconLocked"].iter().all(|icon| {
            let url = a[icon]["remoteUrl"].as_str();
            url.is_some_and(|u| u.starts_with("https://steamcdn-a.akamaihd.net/"))
        })
    };
    assert!(achievements.iter().all(keyed), "not the keyed schema");
    let hidden: Vec<_> = achievements
        .iter()
        .filter(|a| a["hidden"] == true)
        .collect();
    assert!(!hidden.is_empty());
    assert!(hidden.iter().all(|a| a["description"].is_string()));
    assert!(achievements.iter().all(|a| a["globalPercent"].is_number()));
    assert_files(&description);
    let copies = copyable(&description);
    assert!(copies.iter().all(|i| i["file"].is_string()));
}
