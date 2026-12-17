//! A failing peer-list read: when it is tried again and when that is logged.
//!
//! The retry has its own timer, 1, 2, 4, 8, 16, 32 and then 60 s after the last one. Reads
//! that daemon events ask for meanwhile do not move it. The first failure is logged, further
//! ones at most once per [`LOG_EVERY`], and the first successful read logs the recovery. All of
//! this holds across sessions: while the daemon is unavailable for the peer list, the reads
//! follow the reconnect delays instead.
//!
//! [`LogGate`] is that logging rule; the daemon line of `start.rs` uses it too.

use std::time::Duration;

use tokio::time::Instant;

const FIRST_DELAY: Duration = Duration::from_secs(1);
const MAX_DELAY: Duration = Duration::from_secs(60);
const LOG_EVERY: Duration = Duration::from_secs(60);

/// When a repeating failure is logged: the first one, further ones at most once per
/// [`LOG_EVERY`], and one success after them; the default is "not failing".
#[derive(Default)]
pub struct LogGate {
    logged_at: Option<Instant>,
}

impl LogGate {
    /// Records a failure; returns whether to log it.
    pub fn failed(&mut self, now: Instant) -> bool {
        let log = self.logged_at.is_none_or(|at| now - at >= LOG_EVERY);
        if log {
            self.logged_at = Some(now);
        }
        log
    }

    /// Records a success; returns whether there had been failures.
    pub fn succeeded(&mut self) -> bool {
        std::mem::take(self).logged_at.is_some()
    }
}

/// The reads that failed since the last successful one; the default is "none".
#[derive(Default)]
pub struct PeerReads {
    /// The delay before `retry_at` and that time.
    retry: Option<(Duration, Instant)>,
    log: LogGate,
}

impl PeerReads {
    pub fn retry_at(&self) -> Option<Instant> {
        self.retry.map(|(_, at)| at)
    }

    /// Records a failed read; returns whether to log it.
    pub fn failed(&mut self, now: Instant) -> bool {
        match self.retry {
            None => self.retry = Some((FIRST_DELAY, now + FIRST_DELAY)),
            Some((delay, at)) if now >= at => {
                let delay = (delay * 2).min(MAX_DELAY);
                self.retry = Some((delay, now + delay));
            }
            Some(_) => {}
        }
        self.log.failed(now)
    }

    /// Records a successful read; returns whether reads had been failing.
    pub fn succeeded(&mut self) -> bool {
        std::mem::take(self).retry.is_some()
    }
}
