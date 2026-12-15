//! `describe` end to end against the fixtures.

mod support;

use std::collections::HashSet;

use serde_json::Value;
use support::{celeste, describe, fixture_json, list, result, terraria, SCHEMA};

fn assert_matches(actual: &Value, fixture: &str) {
    let expected = fixture_json(fixture);
    let shown = serde_json::to_string_pretty(actual).unwrap();
    assert_eq!(actual, &expected, "{fixture} differs from:\n{shown}");
}

#[test]
fn terraria_is_described() {
    let actual = result(describe(&terraria(), 105600, "en-US"));
    assert_matches(&actual, "105600/expected_description.json");
}

#[test]
fn celeste_is_described_in_german() {
    let transport = celeste();
    let actual = result(describe(&transport, 504230, "de-DE"));
    assert_matches(&actual, "504230/expected_description.json");

    let urls = transport.urls();
    assert!(urls[0].contains("&l=german&"), "{}", urls[0]);
    assert!(urls[1].contains("%22language%22%3A%22german%22"));
    assert!(urls[2].ends_with("&language=german"), "{}", urls[2]);
}

#[test]
fn no_request_carries_a_key_without_a_config_file() {
    let transport = terraria();
    describe(&transport, 105600, "en");
    let urls = transport.urls();
    assert!(urls.iter().all(|url| !url.contains("key=")));
    assert!(urls.iter().all(|url| !url.starts_with(SCHEMA)));
}

fn assert_keys(value: &Value, allowed: &[&str]) {
    for key in value.as_object().expect("an object").keys() {
        assert!(allowed.contains(&key.as_str()), "unknown member {key}");
    }
}

const IMAGE: &[&str] = &[
    "kind",
    "file",
    "thumbFile",
    "remoteUrl",
    "thumbUrl",
    "sortOrder",
];

/// The host drops members it does not know without a word, so the names are spelled out.
#[test]
fn only_members_the_host_knows_are_sent() {
    for (transport, app) in [(terraria(), 105600), (celeste(), 504230)] {
        let description = result(describe(&transport, app, "en"));
        assert_keys(
            &description,
            &[
                "metadata",
                "artwork",
                "dlc",
                "achievements",
                "logo",
                "screenshots",
                "trailers",
                "savePaths",
            ],
        );
        for rule in list(&description, "savePaths") {
            assert_keys(rule, &["path", "os", "include", "recursive", "store"]);
        }
        let metadata = &description["metadata"];
        assert_keys(
            metadata,
            &[
                "description",
                "shortDescription",
                "developers",
                "publishers",
                "genres",
                "categories",
                "platforms",
                "releasedOn",
                "singleplayer",
                "storeUrl",
                "website",
                "controllerSupport",
                "ratings",
                "compatibility",
                "languages",
                "ageRating",
            ],
        );
        for rating in list(metadata, "ratings") {
            assert_keys(rating, &["source", "score", "percent", "count", "label"]);
        }
        for entry in list(metadata, "compatibility") {
            assert_keys(entry, &["target", "level"]);
        }
        for language in list(metadata, "languages") {
            assert_keys(language, &["code", "interface", "audio"]);
        }
        for image in list(&description, "artwork") {
            assert_keys(image, IMAGE);
        }
        for dlc in list(&description, "dlc") {
            let allowed = ["canonicalId", "name", "description", "releasedOn", "header"];
            assert_keys(dlc, &allowed);
        }
        for achievement in list(&description, "achievements") {
            let allowed = [
                "apiName",
                "name",
                "description",
                "hidden",
                "globalPercent",
                "icon",
                "iconLocked",
            ];
            assert_keys(achievement, &allowed);
        }
        let media = ["file", "remoteUrl"];
        if let Some(logo) = description.get("logo") {
            assert_keys(logo, &media);
        }
        for shot in list(&description, "screenshots") {
            assert_keys(shot, &["full", "thumb"]);
            assert_keys(&shot["full"], &media);
            if let Some(thumb) = shot.get("thumb") {
                assert_keys(thumb, &media);
            }
        }
        for trailer in list(&description, "trailers") {
            assert_keys(trailer, &["name", "poster", "webm", "mp4", "hls"]);
            if let Some(poster) = trailer.get("poster") {
                assert_keys(poster, &media);
            }
        }
    }
}

fn assert_web(url: &Value) {
    let url = url.as_str().expect("an address");
    assert!(
        url.starts_with("https://") || url.starts_with("http://"),
        "{url}"
    );
    assert!(!url.chars().any(char::is_control));
}

fn assert_image(image: &Value) {
    assert_web(&image["remoteUrl"]);
    if let Some(thumb) = image.get("thumbUrl") {
        assert_web(thumb);
    }
    assert!(image["kind"].is_string());
}

/// What the engine checks before it takes any of a description.
#[test]
fn the_engine_rules_hold() {
    for (transport, app) in [(terraria(), 105600), (celeste(), 504230)] {
        let description = result(describe(&transport, app, "en"));
        assert_web(&description["metadata"]["storeUrl"]);
        assert_web(&description["metadata"]["website"]);

        let artwork = list(&description, "artwork");
        assert!(artwork.len() <= 256);
        artwork.iter().for_each(assert_image);

        let mut ids = HashSet::new();
        for dlc in list(&description, "dlc") {
            assert!(ids.insert(dlc["canonicalId"].as_str().unwrap().to_owned()));
            assert!(!dlc["name"].as_str().unwrap().trim().is_empty());
            dlc.get("header").map(assert_image);
        }

        let mut names = HashSet::new();
        for achievement in list(&description, "achievements") {
            let api_name = achievement["apiName"].as_str().unwrap();
            assert!(!api_name.is_empty() && api_name.len() <= 256);
            assert!(names.insert(api_name.to_owned()));
            assert!(!achievement["name"].as_str().unwrap().trim().is_empty());
            if let Some(percent) = achievement.get("globalPercent") {
                assert!((0.0..=100.0).contains(&percent.as_f64().unwrap()));
            }
            achievement.get("icon").map(assert_image);
            achievement.get("iconLocked").map(assert_image);
        }

        if let Some(logo) = description.get("logo") {
            assert_web(&logo["remoteUrl"]);
        }
        let shots = list(&description, "screenshots");
        assert!(shots.len() <= 64);
        for shot in shots {
            assert_web(&shot["full"]["remoteUrl"]);
            if let Some(thumb) = shot.get("thumb") {
                assert_web(&thumb["remoteUrl"]);
            }
        }
        let trailers = list(&description, "trailers");
        assert!(trailers.len() <= 16);
        for trailer in trailers {
            if let Some(poster) = trailer.get("poster") {
                assert_web(&poster["remoteUrl"]);
            }
            let streams: Vec<&Value> = ["webm", "mp4", "hls"]
                .iter()
                .filter_map(|member| trailer.get(member))
                .collect();
            assert!(!streams.is_empty());
            streams.into_iter().for_each(assert_web);
        }
    }
}
