//! At most 20 engine requests per rolling second (the engine answers more with
//! `extension.rateLimited`): a request waits for its slot, it is never dropped.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

/// The rolling window.
pub(crate) const WINDOW: Duration = Duration::from_secs(1);
/// Requests allowed per window.
pub(crate) const MAX_PER_WINDOW: usize = 20;

#[derive(Debug, Default)]
pub(crate) struct RateGate {
    sent: VecDeque<Instant>,
}

impl RateGate {
    /// Waits until one more request fits the window, then counts it.
    pub(crate) async fn acquire(&mut self) {
        loop {
            let now = Instant::now();
            while self.sent.front().is_some_and(|at| now - *at >= WINDOW) {
                self.sent.pop_front();
            }
            match self.sent.front() {
                Some(oldest) if self.sent.len() >= MAX_PER_WINDOW => {
                    tokio::time::sleep_until(*oldest + WINDOW).await;
                }
                _ => break,
            }
        }
        self.sent.push_back(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn twenty_per_rolling_second() {
        let start = Instant::now();
        let mut gate = RateGate::default();
        let mut times = Vec::new();
        for _ in 0..45 {
            gate.acquire().await;
            times.push(Instant::now() - start);
        }
        assert!(times[..20].iter().all(|t| *t == Duration::ZERO));
        assert!(times[20..40].iter().all(|t| *t == WINDOW));
        assert!(times[40..].iter().all(|t| *t == 2 * WINDOW));
        // Every one-second window holds at most 20 sends.
        for (i, t) in times.iter().enumerate() {
            let in_window = times[i..].iter().filter(|u| **u - *t < WINDOW).count();
            assert!(in_window <= MAX_PER_WINDOW);
        }
    }
}
