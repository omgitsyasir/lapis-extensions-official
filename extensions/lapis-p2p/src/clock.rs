//! Time source and the timing knobs of a session.

use std::time::{Duration, Instant};

/// A monotonic clock (since an arbitrary origin).
pub trait Clock: Send + Sync {
    fn now(&self) -> Duration;
}

/// The real clock.
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// Intervals used by a session; tests shorten `tick` and `rpc_timeout`.
#[derive(Debug, Clone)]
pub struct Timing {
    /// How long the session waits for input before it checks timers (real time).
    pub tick: Duration,
    /// Progress lines for changed values are at least this far apart (clock time).
    pub min_progress_gap: Duration,
    /// A progress line is sent at least this often (clock time).
    pub heartbeat: Duration,
    /// `v1.transfer.list` is polled this often (clock time).
    pub poll: Duration,
    /// How long `waiting` may last before the pull is cancelled (clock time).
    pub waiting_limit: Duration,
    /// How long one daemon request may take (real time).
    pub rpc_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(1),
            min_progress_gap: Duration::from_secs(1),
            heartbeat: Duration::from_secs(15),
            poll: Duration::from_secs(10),
            waiting_limit: Duration::from_secs(15 * 60),
            rpc_timeout: Duration::from_secs(10),
        }
    }
}
