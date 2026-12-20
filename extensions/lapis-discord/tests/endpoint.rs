//! Endpoint candidates, with an injected environment.

use std::collections::HashMap;

use lapis_discord::ipc::endpoint::{
    detect_local_discord, uid_from_proc_status, unix_candidates, unix_candidates_for,
    windows_candidates, UNIX_SUBDIRS,
};

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |key| map.get(key).cloned()
}

#[test]
fn windows_pipe_names() {
    let names = windows_candidates();
    assert_eq!(names.len(), 10);
    assert_eq!(names[0], r"\\.\pipe\discord-ipc-0");
    assert_eq!(names[9], r"\\.\pipe\discord-ipc-9");
}

#[test]
fn detect_local_discord_smoke() {
    let _ = detect_local_discord();
}

#[test]
fn unix_order_is_base_then_subdir_then_number() {
    let found = unix_candidates(env(&[
        ("XDG_RUNTIME_DIR", "/run/user/1000/"),
        ("TMPDIR", "/var/tmp"),
    ]));
    // Three bases (XDG, TMPDIR, /tmp) x five sub-folders x ten numbers.
    assert_eq!(found.len(), 3 * UNIX_SUBDIRS.len() * 10);
    assert_eq!(found[0], "/run/user/1000/discord-ipc-0");
    assert_eq!(found[9], "/run/user/1000/discord-ipc-9");
    assert_eq!(
        found[10],
        "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
    );
    assert_eq!(found[20], "/run/user/1000/snap.discord/discord-ipc-0");
    assert_eq!(
        found[30],
        "/run/user/1000/.flatpak/com.discordapp.Discord/xdg-run/discord-ipc-0"
    );
    assert_eq!(
        found[40],
        "/run/user/1000/.flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-0"
    );
    assert_eq!(found[50], "/var/tmp/discord-ipc-0");
    assert_eq!(found[100], "/tmp/discord-ipc-0");
}

#[test]
fn unix_bases_are_deduplicated_and_unset_ones_skipped() {
    let found = unix_candidates(env(&[("TMPDIR", "/tmp/"), ("TMP", "/tmp"), ("TEMP", "")]));
    assert_eq!(found.len(), UNIX_SUBDIRS.len() * 10);
    assert_eq!(found[0], "/tmp/discord-ipc-0");
    let none = unix_candidates(env(&[]));
    assert_eq!(none, found);
}

#[test]
fn run_user_uid_is_the_first_base_when_xdg_runtime_dir_is_missing() {
    for vars in [
        vec![("TMPDIR", "/var/tmp")],
        vec![("XDG_RUNTIME_DIR", ""), ("TMPDIR", "/var/tmp")],
    ] {
        let found = unix_candidates_for(env(&vars), Some(1000));
        assert_eq!(found.len(), 3 * UNIX_SUBDIRS.len() * 10);
        assert_eq!(found[0], "/run/user/1000/discord-ipc-0");
        assert_eq!(
            found[10],
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
        );
        assert_eq!(found[50], "/var/tmp/discord-ipc-0");
        assert_eq!(found[100], "/tmp/discord-ipc-0");
    }
    // Without a uid nothing changes.
    let none = unix_candidates_for(env(&[]), None);
    assert_eq!(none, unix_candidates(env(&[])));
}

#[test]
fn run_user_is_not_added_when_xdg_runtime_dir_is_set() {
    let vars = [("XDG_RUNTIME_DIR", "/custom/run")];
    let found = unix_candidates_for(env(&vars), Some(1000));
    assert_eq!(found, unix_candidates(env(&vars)));
    assert_eq!(found[0], "/custom/run/discord-ipc-0");
    assert!(!found.iter().any(|p| p.starts_with("/run/user/")));
}

#[test]
fn uid_is_read_from_proc_status() {
    let status = "Name:\tlapis-discord\nUmask:\t0022\nUid:\t1000\t1001\t1000\t1000\nGid:\t1000\n";
    assert_eq!(uid_from_proc_status(status), Some(1000));
    assert_eq!(uid_from_proc_status("Uid:\t0\t0\t0\t0"), Some(0));
    assert_eq!(uid_from_proc_status("Name:\tx\nGid:\t5\n"), None);
    assert_eq!(uid_from_proc_status("Uid:\tabc\n"), None);
}
