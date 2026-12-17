//! The file of held back forgets.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lapis_p2p_friends::channel::PeerId;
use lapis_p2p_friends::service::forget_store::{
    load, path, save, Deferred, SaveError, MAX_STORE_BYTES,
};
use serde_json::{json, Value};

fn peer(id: &str) -> PeerId {
    PeerId::parse(id).expect("valid device id")
}

fn ids(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// What `load` gives for `dir`, with its log lines.
fn loaded(dir: &Path) -> (Deferred, Vec<String>) {
    let lines = RefCell::new(Vec::new());
    let found = load(dir, &|line| lines.borrow_mut().push(line.to_owned()));
    (found, lines.into_inner())
}

fn write(dir: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(dir.join("friends")).unwrap();
    std::fs::write(path(dir), bytes).unwrap();
}

fn aside(dir: &Path) -> PathBuf {
    dir.join("friends").join("forget-pending.json.corrupt")
}

#[test]
fn store_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(loaded(dir.path()), (Deferred::new(), Vec::new()));
    let mut records = Deferred::new();
    records.insert(peer("BBBB-0002"), ids(&["m1", "m2"]));
    records.insert(peer("CCCC-0003"), ids(&["m3"]));
    save(dir.path(), &records).unwrap();
    assert_eq!(loaded(dir.path()), (records.clone(), Vec::new()));
    let text = std::fs::read(path(dir.path())).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&text).unwrap(),
        json!({ "v": 1, "peers": [
            { "deviceId": "BBBB-0002", "waitFor": ["m1", "m2"] },
            { "deviceId": "CCCC-0003", "waitFor": ["m3"] },
        ] })
    );
    // Replaced whole; no temp file stays behind.
    records.remove(&peer("BBBB-0002"));
    save(dir.path(), &records).unwrap();
    assert_eq!(loaded(dir.path()).0, records);
    let tmp = dir.path().join("friends").join("tmp");
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 0);
    // What could not be read back is not written.
    let long: BTreeSet<String> = (0..256).map(|n| format!("{n:0>128}")).collect();
    let big: Deferred = (0..40)
        .map(|n| (peer(&format!("D-{n}")), long.clone()))
        .collect();
    assert_eq!(save(dir.path(), &big), Err(SaveError::TooLarge));
    assert_eq!(loaded(dir.path()).0, records);
}

#[test]
fn a_corrupt_store_is_set_aside_and_starts_empty() {
    for bytes in [
        &b"not json"[..],
        // Partly written.
        br#"{"v":1,"peers":[{"deviceId":"BBBB-0002","waitFor":["m1""#,
        br#"{"v":2,"peers":[]}"#,
        br#"{"peers":[]}"#,
        br#"{"v":1,"peers":[{"deviceId":7,"waitFor":[]}]}"#,
        b"",
    ] {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), bytes);
        let (found, lines) = loaded(dir.path());
        assert!(found.is_empty());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!path(dir.path()).exists());
        assert_eq!(std::fs::read(aside(dir.path())).unwrap(), bytes);
    }
}

#[test]
fn a_store_over_1_mib_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = br#"{"v":1,"peers":[]}"#.to_vec();
    bytes.resize(usize::try_from(MAX_STORE_BYTES).unwrap() + 1, b' ');
    write(dir.path(), &bytes);
    let (found, lines) = loaded(dir.path());
    assert!(found.is_empty());
    assert_eq!(lines.len(), 1);
    assert!(aside(dir.path()).exists() && !path(dir.path()).exists());
}

#[test]
fn entries_with_invalid_ids_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let text = json!({ "v": 1, "peers": [
        { "deviceId": "not an id", "waitFor": ["m1"] },
        { "deviceId": "BBBB-0002", "waitFor": ["", "m2", "x".repeat(129)] },
        { "deviceId": "CCCC-0003", "waitFor": [""] },
        { "deviceId": "DDDD-0004", "waitFor": [] },
    ] });
    write(dir.path(), text.to_string().as_bytes());
    let (found, lines) = loaded(dir.path());
    assert_eq!(found, Deferred::from([(peer("BBBB-0002"), ids(&["m2"]))]));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("CCCC")), "{lines:?}");
}
