//! Guards on how tests wait: never on a real timeout (paused time or an explicit channel),
//! and the one real-process test cleans up after itself. Text scans, no dependencies.

use std::fs;
use std::path::{Path, PathBuf};

/// The one test file that runs a real process on the real clock.
const REAL_CLOCK_FILES: &[&str] = &["binary.rs"];

/// Waits on a real clock that the paused-time guard does not name (a blocking thread that
/// times out).
const REAL_WAITS: [&str; 3] = [
    concat!("recv_", "timeout("),
    concat!("park_", "timeout("),
    concat!("wait_", "timeout("),
];

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn test_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            test_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

/// The real-clock waits found in `text`.
fn real_waits(text: &str) -> Vec<&'static str> {
    REAL_WAITS
        .into_iter()
        .filter(|w| text.contains(w))
        .collect()
}

#[test]
fn no_test_waits_on_a_real_timeout_except_the_binary_smoke_test() {
    let mut files = Vec::new();
    test_files(&tests_dir(), &mut files);
    let mut bad = Vec::new();
    for path in files {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        if file.starts_with("guards") || REAL_CLOCK_FILES.contains(&file.as_str()) {
            continue;
        }
        for wait in real_waits(&read(&path)) {
            bad.push(format!("{file}: {wait}"));
        }
    }
    assert!(bad.is_empty(), "wait on paused time or a channel: {bad:#?}");
}

#[test]
fn the_real_wait_guard_sees_a_blocking_timeout() {
    let sample = concat!("let _ = rx.recv_", "timeout(Duration::from_millis(50));");
    assert_eq!(real_waits(sample).len(), 1);
    assert!(real_waits("let _ = rx.recv();").is_empty());
}

#[test]
fn the_binary_smoke_test_kills_its_sidecar_when_dropped() {
    let text = read(&tests_dir().join("binary.rs"));
    let at = text.find("impl Drop for Sidecar").expect("a drop guard");
    assert!(text[at..].contains("child.kill()"));
}
