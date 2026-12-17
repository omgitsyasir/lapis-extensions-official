//! The file of unfinished forgets.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lapis_p2p_friends::channel::PeerId;
use lapis_p2p_friends::contract::forget::Cause;
use lapis_p2p_friends::service::forget_store::{
    load, path, save, Record, Records, SaveError, MAX_RECORDS, MAX_STORE_BYTES,
};
use lapis_p2p_friends::service::MAX_WAIT_IDS;
use serde_json::{json, Value};

fn peer(id: &str) -> PeerId {
    PeerId::parse(id).expect("valid device id")
}

fn ids(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn held(cause: Cause, names: &[&str]) -> Record {
    Record {
        cause,
        wait_for: ids(names),
    }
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
    records.insert(peer("BBBB-0002"), held(Cause::Remove, &["m1", "m2"]));
    records.insert(peer("CCCC-0003"), Record::due(Cause::Block));
    records.insert(peer("DDDD-0004"), Record::due(Cause::Remove));
    save(dir.path(), &records).unwrap();
    assert_eq!(loaded(dir.path()), (records.clone(), Vec::new()));
    let text = std::fs::read(path(dir.path())).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&text).unwrap(),
        json!({ "v": 1, "peers": [
            { "deviceId": "BBBB-0002", "cause": "remove", "waitFor": ["m1", "m2"] },
            { "deviceId": "CCCC-0003", "cause": "block", "waitFor": [] },
            { "deviceId": "DDDD-0004", "cause": "remove", "waitFor": [] },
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
    let big: Records = (0..40)
        .map(|n| {
            let record = Record {
                cause: Cause::Remove,
                wait_for: long.clone(),
            };
            (peer(&format!("D-{n}")), record)
        })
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
    // Without a usable id to wait for, the removal is due.
    let want = Records::from([
        (peer("BBBB-0002"), held(Cause::Remove, &["m2"])),
        (peer("CCCC-0003"), Record::due(Cause::Remove)),
        (peer("DDDD-0004"), Record::due(Cause::Remove)),
    ]);
    assert_eq!(found, want);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains("CCCC")), "{lines:?}");
}

/// Entries as the file holds them.
fn write_entries(dir: &Path, entries: Vec<Value>) {
    let text = json!({ "v": 1, "peers": entries });
    write(dir, text.to_string().as_bytes());
}

fn entry(id: &str, cause: &str, wait_for: &[&str]) -> Value {
    json!({ "deviceId": id, "cause": cause, "waitFor": wait_for })
}

/// The one record of a file with `entry`, and the log lines.
fn one(entry: Value) -> (Record, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    write_entries(dir.path(), vec![entry]);
    let (found, lines) = loaded(dir.path());
    assert_eq!(found.len(), 1);
    (found[&peer("BBBB-0002")].clone(), lines)
}

#[test]
fn entries_over_the_record_cap_are_not_loaded_and_the_count_is_logged() {
    let dir = tempfile::tempdir().unwrap();
    let entries = (0..MAX_RECORDS + 6).map(|n| entry(&format!("D-{n:05}"), "remove", &[]));
    write_entries(dir.path(), entries.collect());
    let (found, lines) = loaded(dir.path());
    assert_eq!(found.len(), MAX_RECORDS);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("6 held back forget(s)"), "{lines:?}");
    assert!(lines[0].contains("stay trusted until core asks again"));
    assert!(!lines[0].contains("D-"), "{lines:?}");
}

#[test]
fn the_cap_keeps_block_then_due_then_deferred_records() {
    let dir = tempfile::tempdir().unwrap();
    // By id the deferred ones come first and the blocks last.
    let deferred = (0..MAX_RECORDS - 24).map(|n| entry(&format!("A-{n:05}"), "remove", &["m1"]));
    let due = (0..20).map(|n| entry(&format!("B-{n:05}"), "remove", &[]));
    let block = (0..10).map(|n| entry(&format!("C-{n:05}"), "block", &[]));
    write_entries(dir.path(), deferred.chain(due).chain(block).collect());
    let (found, _) = loaded(dir.path());
    assert_eq!(found.len(), MAX_RECORDS);
    let of = |prefix: &str| {
        found
            .keys()
            .filter(|p| p.as_str().starts_with(prefix))
            .count()
    };
    assert_eq!((of("C-"), of("B-"), of("A-")), (10, 20, MAX_RECORDS - 30));
    // Within a class by id: the last deferred ones are dropped.
    assert!(found.contains_key(&peer("A-00000")));
    assert!(!found.contains_key(&peer(&format!("A-{:05}", MAX_RECORDS - 25))));
}

#[test]
fn an_entry_waiting_for_more_than_256_ids_loads_as_due() {
    let ids: Vec<String> = (0..=MAX_WAIT_IDS).map(|n| format!("m{n}")).collect();
    let (record, lines) = one(json!({
        "deviceId": "BBBB-0002", "cause": "remove", "waitFor": ids,
    }));
    assert_eq!(record, Record::due(Cause::Remove));
    assert!(lines.is_empty(), "{lines:?}");
    let (record, _) = one(json!({
        "deviceId": "BBBB-0002", "cause": "remove", "waitFor": ids[..MAX_WAIT_IDS],
    }));
    assert_eq!(record.wait_for.len(), MAX_WAIT_IDS);
}

#[test]
fn an_entry_without_cause_loads_as_remove() {
    let (record, lines) = one(json!({ "deviceId": "BBBB-0002", "waitFor": ["m1"] }));
    assert_eq!(record, held(Cause::Remove, &["m1"]));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn an_unknown_cause_loads_as_block() {
    for cause in [json!("ban"), json!("Remove"), json!(""), json!(7)] {
        let (record, _) = one(json!({
            "deviceId": "BBBB-0002", "cause": cause, "waitFor": ["m1"],
        }));
        // A block waits for nothing.
        assert_eq!(record, Record::due(Cause::Block), "{cause}");
    }
}

#[test]
fn an_empty_wait_list_loads_as_due() {
    let (record, lines) = one(entry("BBBB-0002", "remove", &[]));
    assert_eq!(record, Record::due(Cause::Remove));
    assert!(!record.is_deferred());
    assert!(lines.is_empty(), "{lines:?}");
}
