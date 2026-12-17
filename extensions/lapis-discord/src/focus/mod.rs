//! Which process owns the foreground window, and how long the user has been idle: real probes
//! for Windows (winsafe) and Linux X11 (x11rb), [`NoProbe`] elsewhere. Unknown (`None`) never
//! hides a presence.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crate::presence::Settings;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

/// How often the probe is read while a setting needs it.
pub const POLL: Duration = Duration::from_secs(2);
/// How long one probe read may take; a slower read counts as unknown.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Reads the desktop. Calls may block (they run on a blocking thread).
pub trait FocusProbe: Send + Sync {
    /// The process id owning the foreground window; `None` when unknown.
    fn foreground_pid(&self) -> Option<u32>;
    /// Seconds since the last user input; `None` when unknown.
    fn idle_seconds(&self) -> Option<u64>;
}

/// One probe reading; `None` parts are unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sample {
    pub pid: Option<u32>,
    pub idle_seconds: Option<u64>,
}

/// Reads `probe` on a blocking thread; a read slower than [`PROBE_TIMEOUT`] is unknown.
pub async fn sample(probe: Arc<dyn FocusProbe>) -> Sample {
    let read = tokio::task::spawn_blocking(move || Sample {
        pid: probe.foreground_pid(),
        idle_seconds: probe.idle_seconds(),
    });
    match tokio::time::timeout(PROBE_TIMEOUT, read).await {
        Ok(Ok(sample)) => sample,
        _ => Sample::default(),
    }
}

/// Knows nothing: other platforms, or a platform probe that cannot be built.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoProbe;

impl FocusProbe for NoProbe {
    fn foreground_pid(&self) -> Option<u32> {
        None
    }
    fn idle_seconds(&self) -> Option<u64> {
        None
    }
}

/// Whether the run's window is in front: `None` (unknown) when the foreground pid is unknown,
/// the run has no pids, or its pids are stale after `eventsDropped`.
pub fn focused(probe_pid: Option<u32>, pids: &BTreeSet<u32>, stale: bool) -> Option<bool> {
    let pid = probe_pid?;
    if pids.is_empty() || stale {
        return None;
    }
    Some(pids.contains(&pid))
}

/// Whether the settings read focus or idle time (`hideUnfocused`, `idleHideMinutes`).
pub fn needs_probe(settings: &Settings) -> bool {
    settings.hide_when_unfocused || settings.hide_after_idle_minutes.is_some()
}

/// Idle seconds from 32-bit millisecond tick counts (Windows `GetLastInputInfo` against the
/// low 32 bits of `GetTickCount64`), correct across the 49.7-day wrap.
pub fn idle_from_ticks(now_ticks: u64, last_input_ticks: u32) -> u64 {
    // Truncation to the low 32 bits is the point: both counters wrap together.
    let now = (now_ticks & u64::from(u32::MAX)) as u32;
    u64::from(now.wrapping_sub(last_input_ticks)) / 1000
}

/// The probe for this platform.
pub fn system_probe() -> Arc<dyn FocusProbe> {
    #[cfg(windows)]
    {
        Arc::new(windows::WindowsProbe)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux::X11Probe::default())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Arc::new(NoProbe)
    }
}
