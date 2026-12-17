//! Source-scanning guards for the crate's rules (no dependencies). They read the files as
//! text with line endings normalised, so a CRLF checkout scans like an LF one.

use std::fs;
use std::path::{Path, PathBuf};

/// The one test file that runs a real process on the real clock.
const REAL_CLOCK_FILES: &[&str] = &["binary.rs"];

/// The longest a source or test file may be (the target is about 300).
const MAX_LINES: usize = 330;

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

fn files_in(sub: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join(sub), &mut files);
    files.sort();
    files
}

fn crate_files() -> Vec<PathBuf> {
    let mut files = files_in("src");
    files.extend(files_in("tests"));
    files
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Path relative to the crate, with `/` separators.
fn rel(path: &Path) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

/// The file's text with `\r\n` as `\n`.
fn read(path: &Path) -> String {
    normalise(&fs::read_to_string(path).unwrap_or_default())
}

fn normalise(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The attribute text of every `#[tokio::test...]` in `text` (normalised first).
fn tokio_test_attributes(text: &str) -> Vec<String> {
    let text = normalise(text);
    let marker = concat!("#[tokio", "::test");
    let mut found = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(marker) {
        let tail = &rest[at..];
        let end = tail.find("]\n").map_or(tail.len(), |e| e + 1);
        found.push(tail[..end].to_owned());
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
        let text = read(&path);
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

#[test]
fn the_guard_works_on_crlf_files() {
    let unpaused = concat!("#[tokio", "::test]\r\nasync fn x() {}\r\n");
    let attributes = tokio_test_attributes(unpaused);
    assert_eq!(attributes.len(), 1);
    assert!(
        !attributes[0].contains("start_paused = true"),
        "{attributes:?}"
    );
    assert!(!attributes[0].contains('\r'));
    let paused = concat!(
        "#[tokio",
        "::test(start_paused = true)]\r\nasync fn y() {}\r\n"
    );
    let attributes = tokio_test_attributes(paused);
    assert_eq!(attributes.len(), 1);
    assert!(attributes[0].contains("start_paused = true"));
    assert_eq!(normalise("a\r\nb\r\n"), "a\nb\n");
}

#[test]
fn no_source_file_is_over_330_lines() {
    let long: Vec<String> = crate_files()
        .iter()
        .filter_map(|p| {
            let lines = read(p).lines().count();
            (lines > MAX_LINES).then(|| format!("{}: {lines} lines", rel(p)))
        })
        .collect();
    assert!(long.is_empty(), "{long:#?}");
}

/// String literals that only the contract module (and, for method names, the wire) may spell.
#[test]
fn contract_member_names_appear_only_in_contract_wire_and_tests() {
    let members = [
        "\"transportIds\"",
        "\"lastSeenAtMs\"",
        "\"userId\"",
        "\"lapis.friends\"",
        "\"lapis.friends.own\"",
        "\"friend.send\"",
        "\"friend.pairStart\"",
        "\"friend.pairAccept\"",
        "\"friend.forgetPeer\"",
        "\"friend.received\"",
        "\"friend.peerSeen\"",
        "\"friend.transportIds\"",
    ];
    let mut bad = Vec::new();
    for path in files_in("src") {
        let at = rel(&path);
        let allowed = at.starts_with("src/contract/") || at == "src/wire.rs";
        // Test code at the end of a source file may spell anything.
        let text = read(&path);
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for member in members {
            if !allowed && code.contains(member) {
                bad.push(format!("{at}: {member}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_fake_has_no_v1_literals_and_no_wall_clock_calls() {
    let mut bad = Vec::new();
    for path in files_in("src/fake") {
        let text = read(&path);
        // The fake reads tokio's virtual clock only (`tokio::time::Instant`).
        for banned in ["\"v1.", "SystemTime", "std::time::Instant", "thread::sleep"] {
            if text.contains(banned) {
                bad.push(format!("{}: {banned}", rel(&path)));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Whether `code` has `needle` not directly after a letter (so `eprintln!` is not `println!`).
fn has_bare(code: &str, needle: &str) -> bool {
    code.match_indices(needle).any(|(at, _)| {
        !code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[test]
fn the_library_never_prints_to_stdout_outside_the_outbox() {
    let mut bad = Vec::new();
    for path in files_in("src") {
        let at = rel(&path);
        let text = read(&path);
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for banned in [
            concat!("print", "ln!("),
            concat!("print", "!("),
            concat!("d", "bg!("),
        ] {
            if has_bare(code, banned) {
                bad.push(format!("{at}: {banned}"));
            }
        }
        // Only `main.rs` touches the stdout handle (it hands it to `serve`).
        if at != "src/main.rs" && code.contains(concat!("io::std", "out()")) {
            bad.push(format!("{at}: opens stdout"));
        }
        // Protocol bytes are written by the outbox writer task and nowhere else.
        if code.contains("write_all(") && at != "src/wire/frame.rs" {
            bad.push(format!("{at}: writes bytes outside src/wire/frame.rs"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_print_guard_tells_stderr_from_stdout() {
    assert!(has_bare(
        concat!("print", "ln!(\"x\")"),
        concat!("print", "ln!(")
    ));
    assert!(!has_bare(
        concat!("eprint", "ln!(\"x\")"),
        concat!("print", "ln!(")
    ));
}

/// The text of every `log(...)` / `log_line(...)` call: from the name to its closing paren.
fn log_calls(text: &str) -> Vec<String> {
    let mut calls = Vec::new();
    for marker in ["log(", "log_line("] {
        for (at, _) in text.match_indices(marker) {
            let mut depth = 0usize;
            let mut end = at;
            for (i, c) in text[at..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = at + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            calls.push(text[at..=end.min(text.len() - 1)].to_owned());
        }
    }
    calls
}

#[test]
fn no_log_call_formats_message_or_data_values() {
    let mut bad = Vec::new();
    for path in files_in("src") {
        let text = read(&path);
        let code = text.split("#[cfg(test)]").next().unwrap_or("");
        for call in log_calls(code) {
            for banned in [
                ".message",
                ".data",
                "{message",
                "{data",
                "{bytes",
                "{text",
                "incoming.",
                "{incoming",
                "{params",
                "{peer",
            ] {
                if call.contains(banned) {
                    bad.push(format!("{}: {call}", rel(&path)));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_log_guard_sees_a_leaking_call() {
    let leaking = "self.log(&format!(\"got {}\", incoming.data));";
    assert_eq!(log_calls(leaking).len(), 1);
    assert!(log_calls(leaking)[0].contains(".data"));
    assert!(log_calls("self.log(\"fine\");")[0].contains("fine"));
}
