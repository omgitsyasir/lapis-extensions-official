//! Per-peer rate limit: 50 messages per virtual second across all topics.

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::channel::PeerId;

pub const LIMIT: u32 = 50;
const WINDOW: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct RateLimiter {
    windows: HashMap<(PeerId, PeerId), (Instant, u32)>,
}

impl RateLimiter {
    /// Counts one message from `from` to `to`; false when the window is already full.
    pub fn allow(&mut self, from: &PeerId, to: &PeerId, now: Instant) -> bool {
        let slot = self
            .windows
            .entry((from.clone(), to.clone()))
            .or_insert((now, 0));
        if now.saturating_duration_since(slot.0) >= WINDOW {
            *slot = (now, 0);
        }
        if slot.1 >= LIMIT {
            return false;
        }
        slot.1 += 1;
        true
    }
}
