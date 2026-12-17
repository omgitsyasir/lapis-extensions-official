//! The file of unfinished forgets.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use lapis_p2p_friends::channel::PeerId;
use lapis_p2p_friends::service::forget_store::{
    load, path, save, Records, MAX_RECORDS, MAX_STORE_BYTES,
};
use serde_json::{json, Value};

fn peer(id: &str) -> PeerId {
    PeerId::parse(id).expect("valid device id")
}

/// What `load` gives for `dir`, with its log lines.
fn loaded(dir: &Path) -> (Records, Vec<String>) {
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
    assert_eq!(loaded(dir.path()), (Records::new(), Vec::new()));
    let mut records = Records::new();
    records.insert(peer("BBBB-0002"));
    records.insert(peer("CCCC-0003"));
    save(dir.path(), &records).unwrap();
    assert_eq!(loaded(dir.path()), (records.clone(), Vec::new()));
    let text = std::fs::read(path(dir.path())).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&text).unwrap(),
        json!({ "v": 1, "peers": [{ "deviceId": "BBBB-0002" }, { "deviceId": "CCCC-0003" }] })
    );
    // Replaced whole; no temp file stays behind.
    records.remove(&peer("BBBB-0002"));
    save(dir.path(), &records).unwrap();
    assert_eq!(loaded(dir.path()).0, records);
    let tmp = dir.path().join("friends").join("tmp");
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 0);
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
    write_entries(dir.path(), ["not an id", "BBBB-0002"].map(entry).into());
    let (found, lines) = loaded(dir.path());
    assert_eq!(found, Records::from([peer("BBBB-0002")]));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("not an id")), "{lines:?}");
}

#[test]
fn members_of_an_older_record_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let old = json!({ "deviceId": "BBBB-0002", "cause": "block", "waitFor": ["m1"] });
    write_entries(dir.path(), vec![old]);
    let want = Records::from([peer("BBBB-0002")]);
    assert_eq!(loaded(dir.path()), (want, Vec::new()));
}

/// Entries as the file holds them.
fn write_entries(dir: &Path, entries: Vec<Value>) {
    let text = json!({ "v": 1, "peers": entries });
    write(dir, text.to_string().as_bytes());
}

fn entry(id: &str) -> Value {
    json!({ "deviceId": id })
}

#[test]
fn entries_over_the_record_cap_are_not_loaded_and_the_count_is_logged() {
    let dir = tempfile::tempdir().unwrap();
    let entries = (0..MAX_RECORDS + 6).map(|n| entry(&format!("D-{n:05}")));
    write_entries(dir.path(), entries.collect());
    let (found, lines) = loaded(dir.path());
    assert_eq!(found.len(), MAX_RECORDS);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("6 unfinished forget(s)"), "{lines:?}");
    assert!(lines[0].contains("stay trusted until core asks again"));
    assert!(!lines[0].contains("D-"), "{lines:?}");
}
