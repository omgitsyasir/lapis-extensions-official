//! The copies of images in the staging folder.

mod support;

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use lapis_meta_steam::http::{Clock, Options, Response, Transport, TransportError};
use lapis_meta_steam::{AppInfoError, AppInfoSource};
use serde_json::{json, Value};
use support::{
    answer, assert_engine_rules, copyable, describe_in, exchange, fixture, list, ok, output_with,
    params, request, result, terraria, DataDir, FixtureTransport, FAKE_KEY, JPEG, PERCENTAGES, PNG,
    SCHEMA,
};

const ICONS: &str = "https://steamcdn-a.akamaihd.net/";
const MIB: usize = 1024 * 1024;

fn staged(name: &str) -> DataDir {
    DataDir::new(name).staged()
}

fn pictured() -> FixtureTransport {
    let transport = terraria();
    transport.images(Some(105600));
    transport
}

#[test]
fn every_image_but_the_screenshots_has_a_copy() {
    let transport = pictured();
    let dir = staged("copies");
    let description = describe_in(&transport, 105600, "en", &dir);
    assert_engine_rules(&description, &dir.staging());

    let images = copyable(&description);
    let kinds: Vec<_> = list(&description, "artwork")
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    for kind in ["Poster", "Hero", "Header", "Logo", "Icon"] {
        assert!(kinds.contains(&kind), "{kind}");
    }
    assert!(list(&description, "dlc")
        .iter()
        .any(|d| d["header"].is_object()));
    for image in images {
        let url = image["remoteUrl"].as_str().expect("the address stays");
        let expected = if url.ends_with("logo.png") { PNG } else { JPEG };
        let file = dir.staging().join(image["file"].as_str().expect(url));
        assert_eq!(fs::read(file).unwrap(), expected, "{url}");
        assert_eq!(
            image.get("thumbUrl").is_some(),
            image.get("thumbFile").is_some()
        );
    }
}

#[test]
fn screenshots_are_never_requested() {
    let transport = pictured();
    let description = describe_in(&transport, 105600, "en", &staged("shots"));
    let asked = transport.image_gets();
    let shots: Vec<_> = list(&description, "artwork")
        .iter()
        .filter(|i| i["kind"] == "Screenshot")
        .collect();
    assert!(!shots.is_empty());
    for shot in shots {
        assert!(shot.get("file").is_none() && shot.get("thumbFile").is_none());
        for member in ["remoteUrl", "thumbUrl"] {
            let url = shot[member].as_str().unwrap();
            assert!(asked.iter().all(|a| a != url), "{url}");
        }
    }
    for shot in list(&description, "screenshots") {
        for url in [&shot["full"]["remoteUrl"], &shot["thumb"]["remoteUrl"]] {
            let url = url.as_str().unwrap();
            assert!(asked.iter().all(|a| a != url), "{url}");
        }
    }
    let streams = ["video.akamai", ".webm", ".mp4", ".m3u8"];
    for url in transport.urls() {
        assert!(streams.iter().all(|s| !url.contains(s)), "{url}");
    }
}

#[test]
fn an_image_that_cannot_be_saved_keeps_only_its_address() {
    let url = |name: &str| format!("{ICONS}{name}.jpg");
    let cases = [
        ("missing", url("missing"), Some(answer(404, JPEG))),
        ("html", url("html"), Some(ok("<html></html>"))),
        ("big", url("big"), Some(ok(picture(MIB + 1)))),
        ("moved", url("moved"), Some(answer(302, JPEG))),
        ("elsewhere", "https://example.invalid/a.jpg".into(), None),
        (
            "port",
            "https://steamcdn-a.akamaihd.net:444/a.jpg".into(),
            None,
        ),
        ("good", url("good"), Some(ok(picture(MIB)))),
    ];
    let transport = pictured();
    transport.on(PERCENTAGES, "", vec![ok("{}")]);
    let entries: Vec<_> = cases
        .iter()
        .map(|(name, url, _)| json!({"name": name, "icon": url}))
        .collect();
    let schema = json!({"game": {"availableGameStats": {"achievements": entries}}});
    transport.on(SCHEMA, "", vec![ok(schema.to_string())]);
    for (_, url, response) in &cases {
        if let Some(response) = response {
            transport.on(url, "", vec![response.clone()]);
        }
    }
    let dir = DataDir::with_key("broken", FAKE_KEY).staged();
    let description = describe_in(&transport, 105600, "en", &dir);
    assert_engine_rules(&description, &dir.staging());

    let asked = transport.image_gets();
    let achievements = list(&description, "achievements");
    assert_eq!(achievements.len(), cases.len());
    for (achievement, (name, url, response)) in achievements.iter().zip(&cases) {
        let icon = &achievement["icon"];
        assert_eq!(icon["remoteUrl"], url.as_str());
        assert_eq!(icon.get("file").is_some(), *name == "good", "{name}");
        assert_eq!(asked.contains(url), response.is_some(), "{name}");
    }
}

/// A JPEG of `size` bytes.
fn picture(size: usize) -> Vec<u8> {
    let mut body = JPEG.to_vec();
    body.resize(size, 0);
    body
}

#[test]
fn one_address_is_downloaded_once() {
    let entry = |name: &str| json!({"internal_name": name, "icon": "x.jpg", "icon_gray": "x.jpg"});
    let body = json!({"response": {"achievements": [entry("A"), entry("B")]}});
    let transport = pictured();
    transport.achievements(105600, vec![ok(body.to_string())]);
    let description = describe_in(&transport, 105600, "en", &staged("once"));

    let asked = transport.image_gets();
    assert_eq!(asked.iter().filter(|u| u.ends_with("/x.jpg")).count(), 1);
    let achievements = list(&description, "achievements");
    let file = &achievements[0]["icon"]["file"];
    assert!(file.is_string());
    for achievement in achievements {
        assert_eq!(&achievement["icon"]["file"], file);
        assert_eq!(&achievement["iconLocked"]["file"], file);
    }
}

#[test]
fn without_a_usable_staging_folder_nothing_is_downloaded() {
    // Not there, relative though there, and not given.
    let dir = DataDir::new("no-staging");
    let folders = [Some(json!(dir.staging())), Some(json!(".")), None];
    for folder in folders {
        let transport = pictured();
        let mut params = params("steam:105600", "en", &dir.0);
        match folder {
            Some(folder) => params["stagingDir"] = folder,
            None => drop(params.as_object_mut().unwrap().remove("stagingDir")),
        }
        let description = result(exchange(&transport, &request(params)));
        assert!(transport.image_gets().is_empty());
        assert!(copyable(&description)
            .iter()
            .all(|i| i.get("file").is_none()));
    }
    assert!(!dir.staging().exists());
}

/// Each image takes 100 seconds.
struct Slow {
    inner: FixtureTransport,
    seconds: AtomicU64,
    start: Instant,
}

impl Transport for Slow {
    fn get(&self, url: &str, options: Options) -> Result<Response, TransportError> {
        // Only images take time.
        if !url.contains(".steampowered.com/") && !url.starts_with(support::PICS) {
            self.seconds.fetch_add(100, Ordering::SeqCst);
        }
        self.inner.get(url, options)
    }

    fn head(&self, url: &str, options: Options) -> Result<u16, TransportError> {
        self.inner.head(url, options)
    }
}

impl AppInfoSource for Slow {
    fn app_info(&self, app_id: u32) -> Result<Option<Value>, AppInfoError> {
        self.inner.app_info(app_id)
    }
}

impl Clock for Slow {
    fn now(&self) -> Instant {
        self.start + Duration::from_secs(self.seconds.load(Ordering::SeqCst))
    }

    fn sleep(&self, _: Duration) {}

    fn wall(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH
    }
}

#[test]
fn downloads_stop_when_their_time_is_up() {
    let slow = Slow {
        inner: pictured(),
        seconds: AtomicU64::new(0),
        start: Instant::now(),
    };
    slow.inner
        .achievements(105600, vec![ok(fixture("105600/achievements.json"))]);
    let dir = staged("slow");
    let line = request(params("steam:105600", "en", &dir.0));
    let written = output_with(&slow, &slow, &line);
    let description: Value = result(serde_json::from_str(&written).unwrap());

    // At most one for each of the four workers.
    let asked = slow.inner.image_gets().len();
    assert!((1..=4).contains(&asked), "{asked}");
    let images = copyable(&description);
    let saved = images.iter().filter(|i| i.get("file").is_some()).count();
    assert!(saved < images.len());
    assert!(images.iter().all(|i| i["remoteUrl"].is_string()));
    assert_engine_rules(&description, &dir.staging());
}
