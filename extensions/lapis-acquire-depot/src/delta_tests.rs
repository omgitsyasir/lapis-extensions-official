use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::*;

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, text).expect("write");
}

#[test]
fn safe_relative_normalizes_and_rejects_escapes() {
    assert_eq!(
        safe_relative("bin\\game.exe").as_deref(),
        Some("bin/game.exe")
    );
    assert_eq!(safe_relative("./a/./b.txt").as_deref(), Some("a/b.txt"));
    for bad in ["", "/abs", "../x", "a/../b", "C:/x", "a/C:/b", "C:\\x", "/"] {
        assert_eq!(safe_relative(bad), None, "{bad}");
    }
}

#[test]
fn seed_copies_only_listed_files_and_never_overwrites_staging() {
    let dir = tempfile::tempdir().expect("tempdir");
    let existing = dir.path().join("existing");
    let staging = dir.path().join("staging");
    write(&existing.join("game.exe"), "old-exe");
    write(&existing.join("data/pack.bin"), "old-pack");
    write(&existing.join("stale/removed.dll"), "old-dll");
    write(&existing.join("mods/user.txt"), "user-mod");
    write(&existing.join(".DepotDownloader/depots.json"), "{}");
    write(&existing.join(".DepotDownloader/1_2.manifest"), "m");
    write(&staging.join("game.exe"), "partial-new");

    let listed: BTreeSet<String> = ["game.exe", "data/pack.bin", "missing/new.bin", "../escape"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let report = seed_baseline(&existing, &staging, &listed);

    assert_eq!(
        report.copied_files, 3,
        "game copy skipped, pack + 2 state files"
    );
    assert_eq!(report.missing_files, 1);
    assert_eq!(report.skipped_unsafe, 1);
    assert_eq!(
        fs::read_to_string(staging.join("game.exe")).expect("read"),
        "partial-new"
    );
    assert_eq!(
        fs::read_to_string(staging.join("data/pack.bin")).expect("read"),
        "old-pack"
    );
    assert!(!staging.join("stale/removed.dll").exists());
    assert!(!staging.join("mods/user.txt").exists());
    assert_eq!(
        fs::read_to_string(staging.join(".DepotDownloader/depots.json")).expect("read"),
        "{}"
    );
    // The existing install is read-only for the extension.
    assert_eq!(
        fs::read_to_string(existing.join("game.exe")).expect("read"),
        "old-exe"
    );
}

#[test]
fn seed_with_missing_existing_install_is_a_noop() {
    let dir = tempfile::tempdir().expect("tempdir");
    let staging = dir.path().join("staging");
    let report = seed_baseline(
        &dir.path().join("nope"),
        &staging,
        &BTreeSet::from(["game.exe".to_owned()]),
    );
    assert_eq!(report.copied_files, 0);
    assert_eq!(report.missing_files, 1);
}

#[cfg(unix)]
#[test]
fn seed_skips_symlinks_in_the_existing_install() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().expect("tempdir");
    let existing = dir.path().join("existing");
    let staging = dir.path().join("staging");
    fs::create_dir_all(&existing).expect("mkdir");
    symlink("/etc/hostname", existing.join("link.bin")).expect("symlink");
    let report = seed_baseline(
        &existing,
        &staging,
        &BTreeSet::from(["link.bin".to_owned()]),
    );
    assert_eq!(report.copied_files, 0);
    assert_eq!(report.missing_files, 1);
    assert!(!staging.join("link.bin").exists());
}
