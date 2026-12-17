//! Linux on X11 (pure-Rust x11rb, no libxcb): the foreground process from the root window's
//! `_NET_ACTIVE_WINDOW` and that window's `_NET_WM_PID`, the idle time from the
//! MIT-SCREEN-SAVER extension.
//!
//! The display is `DISPLAY`, else `:0` (core starts sidecars with a cleared environment);
//! x11rb reads the cookie from `XAUTHORITY` or `$HOME/.Xauthority`. Native Wayland windows, or
//! no reachable X server, read as unknown. Any error drops the connection; a reconnect is
//! tried at most once a minute.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::screensaver::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use super::FocusProbe;

/// The display tried when `DISPLAY` is unset.
const DEFAULT_DISPLAY: &str = ":0";
/// The shortest time between two connection attempts.
const RECONNECT: Duration = Duration::from_secs(60);

struct Conn {
    conn: RustConnection,
    root: Window,
    active_window: u32,
    wm_pid: u32,
    has_screensaver: bool,
}

/// The X11 probe; connects on first use.
#[derive(Default)]
pub struct X11Probe {
    conn: Mutex<Option<Conn>>,
    last_attempt: Mutex<Option<Instant>>,
}

fn display_name() -> String {
    std::env::var("DISPLAY")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| DEFAULT_DISPLAY.to_owned())
}

fn open() -> Option<Conn> {
    let (conn, screen) = x11rb::connect(Some(&display_name())).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| -> Option<u32> {
        Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom)
    };
    let active_window = atom(b"_NET_ACTIVE_WINDOW")?;
    let wm_pid = atom(b"_NET_WM_PID")?;
    let has_screensaver = conn
        .extension_information(screensaver::X11_EXTENSION_NAME)
        .ok()
        .flatten()
        .is_some();
    Some(Conn {
        conn,
        root,
        active_window,
        wm_pid,
        has_screensaver,
    })
}

/// The first 32-bit value of a property, or `None`.
fn property(c: &Conn, window: Window, property: u32, kind: AtomEnum) -> Result<Option<u32>, ()> {
    let reply = c
        .conn
        .get_property(false, window, property, kind, 0, 1)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    Ok(reply.value32().and_then(|mut values| values.next()))
}

/// The foreground pid: `Err` is a connection failure, `Ok(None)` is simply unknown.
fn foreground(c: &Conn) -> Result<Option<u32>, ()> {
    let window = property(c, c.root, c.active_window, AtomEnum::WINDOW)?;
    match window.filter(|w| *w != 0) {
        Some(window) => Ok(property(c, window, c.wm_pid, AtomEnum::CARDINAL)
            .ok()
            .flatten()
            .filter(|pid| *pid != 0)),
        None => Ok(None),
    }
}

fn idle(c: &Conn) -> Result<Option<u64>, ()> {
    if !c.has_screensaver {
        return Ok(None);
    }
    let reply = c
        .conn
        .screensaver_query_info(c.root)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    Ok(Some(u64::from(reply.ms_since_user_input) / 1000))
}

impl X11Probe {
    /// Runs `read` on the connection, connecting first (at most once a minute); a failure
    /// drops the connection. The locks are only tried: a read still running (a hung X
    /// server) or a poisoned lock reads as unknown at once, so blocked probe threads never
    /// pile up.
    fn with<T>(&self, read: impl FnOnce(&Conn) -> Result<Option<T>, ()>) -> Option<T> {
        let mut slot = self.conn.try_lock().ok()?;
        if slot.is_none() {
            let mut last = self.last_attempt.try_lock().ok()?;
            if last.is_some_and(|at| at.elapsed() < RECONNECT) {
                return None;
            }
            *last = Some(Instant::now());
            *slot = open();
        }
        let conn = slot.as_ref()?;
        match read(conn) {
            Ok(value) => value,
            Err(()) => {
                *slot = None;
                None
            }
        }
    }
}

impl FocusProbe for X11Probe {
    fn foreground_pid(&self) -> Option<u32> {
        self.with(foreground)
    }

    fn idle_seconds(&self) -> Option<u64> {
        self.with(idle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_lock_reads_unknown() {
        let probe = X11Probe::default();
        let held = probe.conn.lock().unwrap();
        assert_eq!(probe.foreground_pid(), None);
        assert_eq!(probe.idle_seconds(), None);
        drop(held);
        let attempt = probe.last_attempt.lock().unwrap();
        assert_eq!(probe.foreground_pid(), None);
        drop(attempt);
    }
}
