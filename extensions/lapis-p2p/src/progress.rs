//! Progress coalescing, heartbeats and rate.

use std::collections::VecDeque;
use std::time::Duration;

use crate::clock::Timing;

const SAMPLES: usize = 5;

/// One progress line to send.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressLine {
    pub done: u64,
    pub total: Option<u64>,
    pub rate: Option<f64>,
}

/// Decides when a progress line is due.
pub struct ProgressTracker {
    min_gap: Duration,
    heartbeat: Duration,
    done: u64,
    total: Option<u64>,
    dirty: bool,
    last_sent: Option<Duration>,
    samples: VecDeque<(Duration, u64)>,
}

impl ProgressTracker {
    pub fn new(timing: &Timing) -> Self {
        Self {
            min_gap: timing.min_progress_gap,
            heartbeat: timing.heartbeat,
            done: 0,
            total: None,
            dirty: false,
            last_sent: None,
            samples: VecDeque::new(),
        }
    }

    /// Records new totals; a line is returned when one is due.
    pub fn update(&mut self, done: u64, total: Option<u64>, now: Duration) -> Option<ProgressLine> {
        if done != self.done || total != self.total || self.last_sent.is_none() {
            self.dirty = true;
        }
        self.done = done;
        self.total = total;
        if self.samples.back().is_none_or(|(_, d)| *d != done) {
            if self.samples.len() == SAMPLES {
                self.samples.pop_front();
            }
            self.samples.push_back((now, done));
        }
        self.tick(now)
    }

    /// Checks timers; a line is returned when one is due.
    pub fn tick(&mut self, now: Duration) -> Option<ProgressLine> {
        let since = self.last_sent.map(|t| now.saturating_sub(t));
        let due = match since {
            None => true,
            Some(gap) => (self.dirty && gap >= self.min_gap) || gap >= self.heartbeat,
        };
        if !due {
            return None;
        }
        self.last_sent = Some(now);
        self.dirty = false;
        Some(ProgressLine {
            done: self.done,
            total: self.total,
            rate: self.rate(),
        })
    }

    fn rate(&self) -> Option<f64> {
        let (t0, d0) = *self.samples.front()?;
        let (t1, d1) = *self.samples.back()?;
        let secs = t1.checked_sub(t0)?.as_secs_f64();
        if secs <= 0.0 || d1 < d0 {
            return None;
        }
        let rate = (d1 - d0) as f64 / secs;
        rate.is_finite().then_some(rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn first_line_is_immediate_and_changes_coalesce() {
        let mut t = ProgressTracker::new(&Timing::default());
        assert!(t.update(0, Some(100), Duration::ZERO).is_some());
        assert!(t
            .update(10, Some(100), Duration::from_millis(300))
            .is_none());
        assert!(t
            .update(20, Some(100), Duration::from_millis(600))
            .is_none());
        let line = t.tick(secs(1)).unwrap();
        assert_eq!(line.done, 20);
    }

    #[test]
    fn heartbeat_never_leaves_a_gap_over_15s() {
        let mut t = ProgressTracker::new(&Timing::default());
        let mut last = 0;
        t.update(5, Some(10), Duration::ZERO);
        for s in 1..=120 {
            if t.tick(secs(s)).is_some() {
                assert!(s - last <= 15);
                last = s;
            }
        }
        assert!(120 - last <= 15);
    }

    #[test]
    fn rate_is_computed_from_deltas() {
        let mut t = ProgressTracker::new(&Timing::default());
        t.update(0, None, Duration::ZERO);
        let line = t.update(1000, None, secs(2)).unwrap();
        assert_eq!(line.rate, Some(500.0));
    }

    #[test]
    fn rate_unknown_without_samples() {
        let mut t = ProgressTracker::new(&Timing::default());
        assert_eq!(t.update(0, None, Duration::ZERO).unwrap().rate, None);
    }
}
