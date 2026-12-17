//! Admission of requests: at most [`MAX_IN_FLIGHT`] run at once, at most [`MAX_WAITING`] more
//! wait for a slot, and the rest are refused with the retryable `friends.busy`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Requests that run at once.
pub const MAX_IN_FLIGHT: usize = 8;
/// Requests that wait for a free slot; a request past this is refused.
pub const MAX_WAITING: usize = 64;

#[derive(Clone)]
pub struct Slots {
    running: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
}

/// Holds one place in the waiting queue; it frees the place when dropped, so a cancelled
/// (aborted) waiter gives it back too.
struct Place(Arc<AtomicUsize>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How a request got in.
pub enum Admission {
    Running(OwnedSemaphorePermit),
    Waiting(Waiter),
}

pub struct Waiter {
    running: Arc<Semaphore>,
    place: Place,
}

impl Waiter {
    /// Waits for a slot, then frees the place in the queue.
    pub async fn slot(self) -> Option<OwnedSemaphorePermit> {
        let permit = self.running.acquire_owned().await.ok();
        drop(self.place);
        permit
    }
}

impl Slots {
    pub fn new() -> Self {
        Self {
            running: Arc::new(Semaphore::new(MAX_IN_FLIGHT)),
            waiting: Arc::default(),
        }
    }

    /// A slot now, a place in the queue, or `None` when the queue is full.
    pub fn admit(&self) -> Option<Admission> {
        if let Ok(permit) = self.running.clone().try_acquire_owned() {
            return Some(Admission::Running(permit));
        }
        if self.waiting.fetch_add(1, Ordering::SeqCst) >= MAX_WAITING {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Admission::Waiting(Waiter {
            running: self.running.clone(),
            place: Place(self.waiting.clone()),
        }))
    }
}

impl Default for Slots {
    fn default() -> Self {
        Self::new()
    }
}
