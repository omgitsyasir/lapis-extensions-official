//! Flattening the received tree.

use std::fs;
use std::path::Path;

use lapis_p2p::actions::Action;
use lapis_p2p::finalize::finalize;
use tempfile::TempDir;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn action(executable: &str) -> Action {
    Action {
        name: "Play".to_owned(),
        executable: executable.to_owned(),
        arguments: None,
        working_dir: None,
        is_primary: Some(true),
        os: None,
        id: None,
        kind: None,
        arch: None,
    }
}

fn received(staging: &Path) -> std::path::PathBuf {
    let root = staging.join(".lapis-p2p/small-game");
    write(&root.join("game.sh"), "#!/bin/sh\n");
    write(&root.join("data/levels/level1.dat"), "x");
    write(&root.join("empty.txt"), "");
    root
}

#[test]
fn flattens_into_staging() {
    let dir = TempDir::new().unwrap();
    received(dir.path());
    finalize(dir.path(), &[action("game.sh")]).unwrap();
    assert!(dir.path().join("game.sh").is_file());
    assert!(dir.path().join("data/levels/level1.dat").is_file());
    assert!(dir.path().join("empty.txt").is_file());
    assert!(!dir.path().join(".lapis-p2p").exists());
}

#[test]
fn finishes_after_a_partial_move() {
    let dir = TempDir::new().unwrap();
    received(dir.path());
    // `game.sh` moved already; `data` exists in both places with different content.
    write(&dir.path().join("game.sh"), "moved");
    fs::remove_file(dir.path().join(".lapis-p2p/small-game/game.sh")).unwrap();
    write(&dir.path().join("data/stale.dat"), "stale");
    finalize(
        dir.path(),
        &[action("game.sh"), action("data/levels/level1.dat")],
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("game.sh")).unwrap(),
        "moved"
    );
    assert!(!dir.path().join("data/stale.dat").exists());
    assert!(dir.path().join("data/levels/level1.dat").is_file());
    assert!(!dir.path().join(".lapis-p2p").exists());
    // Finalizing again is a no-op that still checks the actions.
    finalize(dir.path(), &[action("game.sh")]).unwrap();
}

#[test]
fn vanilla_overlay_is_refused_in_any_case() {
    for name in [".lapis-vanilla", ".LAPIS-VANILLA"] {
        let dir = TempDir::new().unwrap();
        let root = received(dir.path());
        fs::create_dir_all(root.join(name)).unwrap();
        let error = finalize(dir.path(), &[]).unwrap_err();
        assert_eq!(error.code, "p2p.overlay-present");
        assert!(error.retryable);
        assert!(!dir.path().join("game.sh").exists());
    }
}

#[test]
fn lapis_files_are_stripped() {
    let dir = TempDir::new().unwrap();
    let root = received(dir.path());
    write(&root.join(".lancommander/x.json"), "{}");
    write(&root.join("lapis_tree.json"), "{}");
    finalize(dir.path(), &[]).unwrap();
    assert!(!dir.path().join(".lancommander").exists());
    assert!(!dir.path().join("lapis_tree.json").exists());
}

#[test]
fn two_folders_are_an_error() {
    let dir = TempDir::new().unwrap();
    received(dir.path());
    fs::create_dir_all(dir.path().join(".lapis-p2p/other")).unwrap();
    let error = finalize(dir.path(), &[]).unwrap_err();
    assert_eq!(error.code, "p2p.transfer-failed");
    assert!(error.retryable);
}

#[test]
fn missing_executable_is_a_bad_offer() {
    let dir = TempDir::new().unwrap();
    received(dir.path());
    let error = finalize(dir.path(), &[action("nope.exe")]).unwrap_err();
    assert_eq!(error.code, "p2p.bad-offer");
    assert!(!error.retryable);
    // A folder is not an executable either.
    let error = finalize(dir.path(), &[action("data")]).unwrap_err();
    assert_eq!(error.code, "p2p.bad-offer");
}

#[cfg(unix)]
#[test]
fn symlink_executable_is_a_bad_offer() {
    let dir = TempDir::new().unwrap();
    let root = received(dir.path());
    std::os::unix::fs::symlink("game.sh", root.join("link.sh")).unwrap();
    let error = finalize(dir.path(), &[action("link.sh")]).unwrap_err();
    assert_eq!(error.code, "p2p.bad-offer");
}
