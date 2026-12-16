//! Windows: the foreground window's process (`GetForegroundWindow`,
//! `GetWindowThreadProcessId`) and the last input time (`GetLastInputInfo`), through
//! winsafe's safe wrappers.

use super::{idle_from_ticks, FocusProbe};

/// Reads the interactive desktop of this session.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsProbe;

impl FocusProbe for WindowsProbe {
    fn foreground_pid(&self) -> Option<u32> {
        let hwnd = winsafe::HWND::GetForegroundWindow()?;
        let (_, pid) = hwnd.GetWindowThreadProcessId();
        (pid != 0).then_some(pid)
    }

    fn idle_seconds(&self) -> Option<u64> {
        let info = winsafe::GetLastInputInfo().ok()?;
        Some(idle_from_ticks(winsafe::GetTickCount64(), info.dwTime))
    }
}
