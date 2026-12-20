//! Offline unit tests for launch-action discovery: PICS launch-metadata filtering, path
//! normalization, argument splitting and the fallback executable scan. Temp dirs only, no network.

use std::path::Path;

use tempfile::TempDir;

use crate::steaminfo::{AppInfo, LaunchEntry};

use super::{discover, normalize_rel_path, split_args};

fn create_file(root: &Path, rel: &str, size: usize) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent dir");
    }
    std::fs::write(&path, vec![b'x'; size]).expect("write fixture");
    make_executable(&path);
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let md = std::fs::metadata(path).expect("stat fixture");
    let mut perms = md.permissions();
    perms.set_mode(perms.mode() | 0o111);
    std::fs::set_permissions(path, perms).expect("set exec bit");
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

fn launch(executable: &str) -> LaunchEntry {
    LaunchEntry {
        executable: executable.to_owned(),
        arguments: String::new(),
        working_dir: String::new(),
        os_list: Vec::new(),
        os_arch: String::new(),
        kind: String::new(),
        description: String::new(),
    }
}

fn app_info(launches: Vec<LaunchEntry>) -> AppInfo {
    AppInfo {
        app_id: 0,
        name: String::new(),
        depots: Default::default(),
        launches,
        build_id: String::new(),
    }
}

#[cfg(windows)]
fn host_os() -> &'static str {
    "windows"
}

#[cfg(all(unix, not(target_os = "macos")))]
fn host_os() -> &'static str {
    "linux"
}

#[cfg(target_os = "macos")]
fn host_os() -> &'static str {
    "macos"
}

#[test]
fn blank_staging_dir_yields_no_actions() {
    assert!(discover(Path::new(""), "Title", None, "windows").is_empty());
    assert!(discover(Path::new("   "), "Title", None, "windows").is_empty());
}

#[test]
fn app_info_launches_filter_os_assign_primary_and_map_fields() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "game.exe", 10);
    create_file(staging, "server.exe", 10);

    let info = app_info(vec![
        // Filtered out: os_list does not contain the target OS.
        LaunchEntry {
            os_list: vec!["linux".into()],
            ..launch("game.exe")
        },
        // First game-kind launch becomes primary; trimmed description is the name.
        LaunchEntry {
            description: " Main Game ".into(),
            ..launch("game.exe")
        },
        // Server launch keeps its own name (file stem) and maps kind + arch.
        LaunchEntry {
            executable: "server.exe".into(),
            kind: "Server".into(),
            os_arch: "64".into(),
            ..launch("server.exe")
        },
    ]);

    let actions = discover(staging, "Some Title", Some(&info), "windows");
    assert_eq!(actions.len(), 2);

    let primary = &actions[0];
    assert_eq!(primary.id, "launch-1");
    assert_eq!(primary.name, "Main Game");
    assert_eq!(primary.executable, "game.exe");
    assert!(primary.is_primary);
    assert_eq!(primary.kind, "game");
    assert!(primary.os.is_empty());

    let secondary = &actions[1];
    assert_eq!(secondary.id, "launch-2");
    assert_eq!(secondary.name, "server");
    assert_eq!(secondary.executable, "server.exe");
    assert!(!secondary.is_primary);
    assert_eq!(secondary.kind, "server");
    assert_eq!(secondary.arch, "x64");
}

#[test]
fn app_info_name_falls_back_to_title_then_stem() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "game.exe", 4);
    create_file(staging, "server.exe", 4);

    let info = app_info(vec![launch("game.exe"), launch("server.exe")]);
    let actions = discover(staging, "Epic Title", Some(&info), "");
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].name, "Epic Title");
    assert_eq!(actions[1].name, "server");
}

#[test]
fn app_info_primary_without_title_uses_stem() {
    let dir = TempDir::new().expect("tempdir");
    create_file(dir.path(), "game.exe", 4);

    let info = app_info(vec![launch("game.exe")]);
    let actions = discover(dir.path(), "   ", Some(&info), "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].name, "game");
    assert!(actions[0].is_primary);
}

#[test]
fn app_info_os_filter_accepts_all_blank_and_case_insensitive() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "game.exe", 4);

    // "all" and blank target OS bypass the os_list filter entirely.
    let info = app_info(vec![LaunchEntry {
        os_list: vec!["linux".into()],
        ..launch("game.exe")
    }]);
    assert_eq!(discover(staging, "", Some(&info), "all").len(), 1);
    assert_eq!(discover(staging, "", Some(&info), "").len(), 1);

    // Matching is case-insensitive; emitted os entries are trimmed and lowercased.
    let info = app_info(vec![LaunchEntry {
        os_list: vec![" WINDOWS ".into(), "".into()],
        ..launch("game.exe")
    }]);
    let actions = discover(staging, "", Some(&info), "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].os, vec!["windows".to_owned()]);
}

#[test]
fn app_info_normalizes_paths_splits_args_and_maps_kind_arch() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "bin/game.exe", 8);
    std::fs::create_dir_all(staging.join("tools")).expect("workdir");

    let info = app_info(vec![LaunchEntry {
        arguments: r#"-w "Launch Option" 'c:\tools' "hi\"there""#.into(),
        working_dir: "./tools".into(),
        kind: " Config ".into(),
        os_arch: "32".into(),
        description: "  Custom Name  ".into(),
        ..launch("./bin\\game.exe")
    }]);

    let actions = discover(staging, "", Some(&info), "windows");
    assert_eq!(actions.len(), 1);
    let action = &actions[0];
    assert_eq!(action.id, "launch-1");
    assert_eq!(action.name, "Custom Name");
    assert_eq!(action.executable, "bin/game.exe");
    assert_eq!(action.working_dir, "tools");
    assert_eq!(action.kind, "config");
    assert_eq!(action.arch, "x86");
    assert_eq!(
        action.arguments,
        vec![
            "-w".to_owned(),
            "Launch Option".to_owned(),
            r"c:\tools".to_owned(),
            "hi\"there".to_owned(),
        ]
    );
}

#[test]
fn app_info_invalid_entries_are_skipped_and_fall_back_to_scan() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "game.exe", 4);

    let info = app_info(vec![
        launch("../outside.exe"),
        launch("C:\\games\\game.exe"),
        launch("/absolute.exe"),
        launch("missing.exe"),
        LaunchEntry {
            working_dir: "../out".into(),
            ..launch("game.exe")
        },
    ]);

    let actions = discover(staging, "", Some(&info), "windows");
    // Every app-info entry is invalid, so the fallback scan finds game.exe instead.
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].id, "detected-1");
    assert_eq!(actions[0].executable, "game.exe");
}

#[test]
fn empty_launches_fall_back_to_scan() {
    let dir = TempDir::new().expect("tempdir");
    create_file(dir.path(), "game.exe", 4);

    let info = app_info(vec![]);
    let actions = discover(dir.path(), "Title", Some(&info), "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].id, "detected-1");
    assert_eq!(actions[0].name, "Title");
}

#[test]
fn normalize_rel_path_rules() {
    assert_eq!(normalize_rel_path(""), Some(String::new()));
    assert_eq!(normalize_rel_path("   "), Some(String::new()));
    assert_eq!(normalize_rel_path("./"), Some(String::new()));
    assert_eq!(normalize_rel_path("a/b.exe").as_deref(), Some("a/b.exe"));
    assert_eq!(normalize_rel_path("./a\\b.exe").as_deref(), Some("a/b.exe"));
    assert_eq!(normalize_rel_path("././a.exe").as_deref(), Some("a.exe"));
    assert_eq!(normalize_rel_path("a//b/./c").as_deref(), Some("a/b/c"));
    assert_eq!(normalize_rel_path("tools/").as_deref(), Some("tools"));
    assert_eq!(normalize_rel_path("../a.exe"), None);
    assert_eq!(normalize_rel_path("a/../../b.exe"), None);
    assert_eq!(normalize_rel_path("/absolute/a.exe"), None);
    assert_eq!(normalize_rel_path("C:\\games\\a.exe"), None);
    assert_eq!(normalize_rel_path(r"\\server\share\a.exe"), None);
    assert_eq!(normalize_rel_path("//server/share"), None);
}

#[test]
fn split_args_tokenizer_matches_go() {
    assert!(split_args("").is_empty());
    assert!(split_args("  \t ").is_empty());
    assert_eq!(split_args("-a -b"), vec!["-a", "-b"]);
    assert_eq!(split_args(r#""a b" c"#), vec!["a b", "c"]);
    assert_eq!(split_args("'a b'"), vec!["a b"]);
    assert_eq!(split_args(r#""say \"hi\"" ok"#), vec![r#"say "hi""#, "ok"]);
    assert_eq!(split_args(r#""c:\\path""#), vec![r"c:\path"]);
    assert_eq!(split_args("'c:\\x'"), vec![r"c:\x"]);
    assert_eq!(split_args(r#""abc"#), vec!["abc"]);
    assert_eq!(split_args(r#"a "" b"#), vec!["a", "", "b"]);
}

#[test]
fn fallback_scan_orders_by_score_and_caps_at_four() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "hollow.exe", 5000);
    create_file(staging, "knight.exe", 2000);
    create_file(staging, "other.exe", 1000);
    create_file(staging, "extra1.exe", 500);
    create_file(staging, "extra2.exe", 100);

    let actions = discover(staging, "hollow knight", None, "windows");
    assert_eq!(actions.len(), 4);

    assert_eq!(actions[0].id, "detected-1");
    assert_eq!(actions[0].name, "hollow knight");
    assert_eq!(actions[0].executable, "hollow.exe");
    assert!(actions[0].is_primary);
    assert_eq!(actions[0].kind, "game");
    assert_eq!(actions[0].os, vec![host_os().to_owned()]);

    assert_eq!(actions[1].id, "detected-2");
    assert_eq!(actions[1].name, "knight");
    assert_eq!(actions[1].executable, "knight.exe");
    assert!(!actions[1].is_primary);

    assert_eq!(actions[2].executable, "other.exe");
    assert_eq!(actions[3].id, "detected-4");
    assert_eq!(actions[3].executable, "extra1.exe");
}

#[test]
fn fallback_skips_excluded_names_and_skipped_dirs() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "game.exe", 100);
    create_file(staging, "game_setup.exe", 100);
    create_file(staging, "CrashHandler.exe", 100);
    create_file(staging, "vc_redist.exe", 100);
    create_file(staging, "updater.exe", 100);

    for skipped in [".depotdownloader", "_commonredist", "redist", "support"] {
        create_file(staging, &format!("{skipped}/hidden.exe"), 100);
    }

    let actions = discover(staging, "", None, "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].executable, "game.exe");
    assert_eq!(actions[0].name, "game");
    assert!(actions[0].is_primary);
}

#[test]
fn fallback_respects_depth_limits() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "a/b/c/deep.exe", 50);
    create_file(staging, "a/b/c/d/toodeep.exe", 50);
    create_file(staging, "x/redist/y.exe", 50);

    let actions = discover(staging, "", None, "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].executable, "a/b/c/deep.exe");
    assert_eq!(actions[0].name, "deep");
}

#[test]
#[cfg(unix)]
fn fallback_on_unix_requires_exec_bit() {
    let dir = TempDir::new().expect("tempdir");
    let staging = dir.path();
    create_file(staging, "runnable", 10);
    std::fs::write(staging.join("plain.exe"), b"x".repeat(10)).expect("write plain file");

    let actions = discover(staging, "", None, "windows");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].executable, "runnable");
}
