//! Focus and idle policy (pure); the real probes are in `live_focus.rs` (ignored).

use std::collections::BTreeSet;

use lapis_discord::focus::{focused, idle_from_ticks, needs_probe, FocusProbe, NoProbe};
use lapis_discord::Settings;

fn pids(list: &[u32]) -> BTreeSet<u32> {
    list.iter().copied().collect()
}

#[test]
fn pid_in_the_run_is_focused() {
    assert_eq!(focused(Some(20), &pids(&[10, 20]), false), Some(true));
}

#[test]
fn pid_elsewhere_is_unfocused() {
    assert_eq!(focused(Some(99), &pids(&[10, 20]), false), Some(false));
}

#[test]
fn unknown_pid_no_pids_or_stale_pids_is_unknown() {
    assert_eq!(focused(None, &pids(&[10]), false), None);
    assert_eq!(focused(Some(10), &pids(&[]), false), None);
    assert_eq!(focused(Some(10), &pids(&[10]), true), None);
}

#[test]
fn probe_needed_only_for_hide_unfocused_or_idle_minutes() {
    assert!(!needs_probe(&Settings::default()));
    let unfocused = Settings {
        hide_when_unfocused: true,
        ..Settings::default()
    };
    assert!(needs_probe(&unfocused));
    let idle = Settings {
        hide_after_idle_minutes: Some(5),
        ..Settings::default()
    };
    assert!(needs_probe(&idle));
}

#[test]
fn idle_ticks_wrap_around() {
    assert_eq!(idle_from_ticks(10_000, 4_000), 6);
    // The 32-bit tick count wrapped after the last input.
    let now = (1u64 << 32) + 1_500;
    assert_eq!(idle_from_ticks(now, u32::MAX - 499), 2);
    // Only the low 32 bits of the 64-bit count matter.
    assert_eq!(idle_from_ticks((7u64 << 32) + 61_000, 1_000), 60);
}

#[test]
fn no_probe_reports_unknown() {
    assert_eq!(NoProbe.foreground_pid(), None);
    assert_eq!(NoProbe.idle_seconds(), None);
}
