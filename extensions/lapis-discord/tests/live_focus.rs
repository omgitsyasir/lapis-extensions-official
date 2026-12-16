//! The real focus probe of this desktop. `#[ignore]`: run by hand with
//! `cargo test -p lapis-discord --test live_focus -- --ignored --nocapture`.
//! Offline, no keys; it prints a pid and a number of seconds.

#[test]
#[ignore = "reads the real desktop; run by hand"]
fn live_probe_reads_this_desktop() {
    let probe = lapis_discord::focus::system_probe();
    let pid = probe.foreground_pid();
    let idle = probe.idle_seconds();
    println!("foreground pid: {pid:?}, idle seconds: {idle:?}");
    if cfg!(windows) {
        assert!(
            pid.is_some(),
            "an interactive Windows desktop has a foreground window"
        );
        assert!(idle.is_some());
    }
}
