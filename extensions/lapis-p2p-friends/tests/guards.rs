//! Source-scanning guards for the plan's rules (no dependencies). More are added in P9.

use std::fs;
use std::path::{Path, PathBuf};

/// The one test file that runs a real process on the real clock.
const REAL_CLOCK_FILES: &[&str] = &["binary.rs"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn crate_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("tests"), &mut files);
    files.sort();
    files
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The attribute text of every `#[tokio::test...]` in `text`.
fn tokio_test_attributes(text: &str) -> Vec<&str> {
    let marker = concat!("#[tokio", "::test");
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(marker) {
        let tail = &rest[at..];
        let end = tail.find("]\n").map_or(tail.len(), |e| e + 1);
        found.push(&tail[..end]);
        rest = &tail[marker.len()..];
    }
    found
}

#[test]
fn every_async_test_uses_paused_time_except_the_binary_smoke_test() {
    let mut bad = Vec::new();
    for path in crate_files() {
        let file = name(&path);
        if file == "guards.rs" || REAL_CLOCK_FILES.contains(&file.as_str()) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap_or_default();
        for attribute in tokio_test_attributes(&text) {
            if !attribute.contains("start_paused = true") {
                bad.push(format!("{file}: {attribute}"));
            }
        }
        // No wall clock either: tests and the library read tokio's clock or an injected one.
        for banned in [
            concat!("std::time::", "SystemTime"),
            concat!("SystemTime", "::now"),
            concat!("std::time::", "Instant::now"),
            concat!("std::thread::", "sleep"),
            concat!("thread::", "sleep("),
        ] {
            if text.contains(banned) {
                bad.push(format!("{file}: uses {banned}"));
            }
        }
    }
    assert!(bad.is_empty(), "real-clock timing found: {bad:#?}");
}

#[test]
fn the_guard_sees_an_unpaused_async_test() {
    let sample = concat!("#[tokio", "::test]\nasync fn x() {}\n");
    let attributes = tokio_test_attributes(sample);
    assert_eq!(attributes.len(), 1);
    assert!(!attributes[0].contains("start_paused = true"));
    let paused = concat!("#[tokio", "::test(start_paused = true)]\nasync fn y() {}\n");
    assert!(tokio_test_attributes(paused)[0].contains("start_paused = true"));
}
