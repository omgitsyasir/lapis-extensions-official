//! What `search` and `discover` keep in the data folder, and when they ask Steam again.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use support::search::{
    expected, on_storesearch, search_request, search_transport, tags_request, POPULARTAGS,
};
use support::{answer, ok, output_with, result, DataDir, FixtureTransport, NoSleep};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
/// 2025-12-13 00:00:00 UTC, where `NoSleep` starts.
const START: u64 = 1_765_584_000;

/// Spoils every file of a folder in its own way.
type Spoil = Box<dyn Fn(&DataDir)>;

fn at(seconds: u64) -> NoSleep {
    NoSleep::at(UNIX_EPOCH + Duration::from_secs(seconds))
}

fn run(transport: &FixtureTransport, clock: &NoSleep, line: &str) -> Value {
    let response = output_with(transport, clock, line);
    result(serde_json::from_str(&response).unwrap())
}

/// A search for "celeste" at `seconds` after the start; the requests it made.
fn celeste(transport: &FixtureTransport, dir: &DataDir, seconds: u64) -> usize {
    let before = transport.urls().len();
    let found = run(
        transport,
        &at(START + seconds),
        &search_request("celeste", 10, &dir.0),
    );
    assert_eq!(found, expected("expected_search_celeste.json"));
    transport.urls().len() - before
}

fn cache_files(dir: &DataDir) -> Vec<PathBuf> {
    let Ok(listing) = fs::read_dir(dir.0.join("cache")) else {
        return vec![];
    };
    let mut files: Vec<_> = listing.flatten().map(|e| e.path()).collect();
    files.sort();
    files
}

fn entry(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn rewrite(dir: &DataDir, change: impl Fn(&mut Value)) {
    for path in cache_files(dir) {
        let mut value = entry(&path);
        change(&mut value);
        fs::write(path, value.to_string()).unwrap();
    }
}

#[test]
fn entries_are_named_by_a_hash_of_the_url() {
    let transport = search_transport();
    let dir = DataDir::new("cache-names");
    assert_eq!(celeste(&transport, &dir, 0), 3);
    let files = cache_files(&dir);
    assert_eq!(files.len(), 3);
    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let (stem, extension) = name.split_once('.').unwrap();
        assert_eq!(extension, "json", "{name}");
        assert!(
            stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_hexdigit()),
            "{name}"
        );
        let kept = entry(path);
        assert_eq!(kept["v"], 1);
        assert_eq!(kept["storedAt"], START);
        assert!(kept["url"].as_str().unwrap().starts_with("https://"));
        assert!(serde_json::from_str::<Value>(kept["body"].as_str().unwrap()).is_ok());
    }
    assert!(!files.iter().any(|f| f.to_string_lossy().contains(".tmp-")));
}

#[test]
fn a_search_is_kept_for_thirty_minutes() {
    let transport = search_transport();
    let dir = DataDir::new("cache-search");
    assert_eq!(celeste(&transport, &dir, 0), 3);
    assert_eq!(celeste(&transport, &dir, 29 * MINUTE), 0);
    assert_eq!(celeste(&transport, &dir, 31 * MINUTE), 2);
}

#[test]
fn the_tag_names_are_kept_for_a_day() {
    let transport = search_transport();
    let dir = DataDir::new("cache-names-ttl");
    celeste(&transport, &dir, 0);
    let before = transport.urls().len();
    celeste(&transport, &dir, 23 * HOUR);
    let urls = transport.urls();
    assert_eq!(urls.len() - before, 2);
    assert!(!urls[before..].iter().any(|u| u.starts_with(POPULARTAGS)));
    celeste(&transport, &dir, 48 * HOUR);
    let urls = transport.urls();
    assert!(urls[before + 2..]
        .iter()
        .any(|u| u.starts_with(POPULARTAGS)));
}

#[test]
fn tags_are_kept_for_six_hours() {
    let transport = support::search::discover_transport();
    let dir = DataDir::new("cache-tags");
    let line = tags_request(&dir.0);
    let first = run(&transport, &at(START), &line);
    let cold = transport.urls().len();
    assert_eq!(run(&transport, &at(START + 5 * HOUR), &line), first);
    assert_eq!(transport.urls().len(), cold);
    run(&transport, &at(START + 7 * HOUR), &line);
    let again = transport.urls().len() - cold;
    // Everything but the tag names, which are kept for a day.
    assert_eq!(again, cold - 1);
}

#[test]
fn unreadable_entries_are_asked_for_again_and_overwritten() {
    let corrupt: [(&str, Spoil); 5] = [
        (
            "garbage",
            Box::new(|dir| {
                for path in cache_files(dir) {
                    fs::write(path, b"\xff\x00 not json").unwrap();
                }
            }),
        ),
        (
            "url",
            Box::new(|dir| {
                rewrite(dir, |v| v["url"] = json!("https://elsewhere.example/"));
            }),
        ),
        (
            "future",
            Box::new(|dir| {
                rewrite(dir, |v| v["storedAt"] = json!(START + 10_000));
            }),
        ),
        (
            "version",
            Box::new(|dir| {
                rewrite(dir, |v| v["v"] = json!(2));
            }),
        ),
        (
            "body",
            Box::new(|dir| {
                rewrite(dir, |v| v["body"] = json!("[1, 2, 3]"));
            }),
        ),
    ];
    for (name, spoil) in corrupt {
        let transport = search_transport();
        let dir = DataDir::new(&format!("cache-{name}"));
        celeste(&transport, &dir, 0);
        spoil(&dir);
        assert_eq!(celeste(&transport, &dir, MINUTE), 3, "{name}");
        // Overwritten with good entries.
        assert_eq!(celeste(&transport, &dir, 2 * MINUTE), 0, "{name}");
        assert_eq!(cache_files(&dir).len(), 3, "{name}");
    }
}

#[test]
fn a_cache_folder_that_cannot_be_made_costs_only_the_cache() {
    let transport = search_transport();
    let dir = DataDir::new("cache-blocked");
    fs::write(dir.0.join("cache"), "a file where the folder should be").unwrap();
    assert_eq!(celeste(&transport, &dir, 0), 3);
    assert!(dir.0.join("cache").is_file());
}

#[test]
fn an_old_folder_is_pruned_to_the_bound() {
    let transport = search_transport();
    let dir = DataDir::new("cache-prune");
    let cache = dir.0.join("cache");
    fs::create_dir_all(&cache).unwrap();
    for n in 0..510u64 {
        fs::write(cache.join(format!("{n:016x}.json")), "{}").unwrap();
    }
    let stray = cache.join("0123456789abcdef.json.tmp-1");
    let fresh = cache.join("fedcba9876543210.json.tmp-1");
    for (path, age) in [(&stray, 2 * HOUR), (&fresh, 10 * MINUTE)] {
        fs::write(path, "x").unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(START + 2 * HOUR - age))
            .unwrap();
    }
    celeste(&transport, &dir, 2 * HOUR);
    let json = |p: &PathBuf| p.extension().is_some_and(|e| e == "json");
    let files = cache_files(&dir);
    let kept = files.iter().filter(|p| json(p)).count();
    assert!(kept <= 500, "{kept}");
    assert!(kept >= 300, "{kept}");
    // The newest entries survive the pruning.
    assert_eq!(celeste(&transport, &dir, 2 * HOUR + MINUTE), 0);
    // Temporary files that nobody finished go, once they are an hour old.
    assert!(!stray.exists());
    assert!(fresh.exists());
}

#[test]
fn failures_are_not_kept() {
    let transport = search_transport();
    on_storesearch(&transport, "celeste", vec![answer(500, "")]);
    let dir = DataDir::new("cache-failed");
    let line = search_request("celeste", 10, &dir.0);
    let response = output_with(&transport, &at(START), &line);
    assert!(response.contains("steam.unavailable"));
    assert!(cache_files(&dir).is_empty());

    let transport = search_transport();
    on_storesearch(&transport, "celeste", vec![ok("not json")]);
    output_with(&transport, &at(START), &line);
    assert!(cache_files(&dir).is_empty());
}

/// `describe` keeps only the app info behind its save path hints, and nothing without them.
#[test]
fn describe_keeps_only_the_app_info() {
    let transport = support::terraria();
    let dir = DataDir::new("cache-describe");
    support::describe_in(&transport, 105600, "en", &dir);
    let files = cache_files(&dir);
    assert_eq!(files.len(), 1, "{files:?}");
    let kept = fs::read_to_string(&files[0]).unwrap();
    assert!(kept.contains(support::STEAMCMD), "{kept}");

    let transport = support::terraria();
    let dir = DataDir::with_config("cache-describe-off", json!({"saveHints": false}));
    support::describe_in(&transport, 105600, "en", &dir);
    assert!(!dir.0.join("cache").exists());
}
