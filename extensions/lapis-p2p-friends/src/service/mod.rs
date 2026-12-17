//! The friends service: the contract's behaviour on the [`AppChannel`] and [`Pairing`] seam,
//! free of JSON-RPC. Requests are methods ([`Service::send`], [`Service::pair_start`],
//! [`Service::pair_accept`], [`Service::forget_peer`], [`Service::status`]); everything the
//! sidecar tells core arrives as a [`Notification`] on the receiver `new` returns.
//!
//! [`Service::start`] runs the connection loop: capability probe, local id, topics, event
//! subscription, snapshot of peer state, then events; after a loss it starts again with the
//! backoff 1, 2, 4, 8, 16, 30 s (see `start.rs` and `events.rs`). Topics stay registered when
//! the service stops (lapis-p2p v0.2.0 A2): without a live subscription a sender gets
//! `no receiver`. Unfinished forgets are looked at again by the same loop (see `forget.rs`).

mod events;
mod forget;
mod forget_records;
mod forget_retry;
pub mod forget_store;
mod pair;
mod peer_reads;
mod receive;
mod seen;
mod send;
mod start;
mod state;
pub mod status;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

pub use events::MAX_EVENT_BURST;
pub use forget::{MAX_CAS_ATTEMPTS, MAX_WAIT_IDS, RECHECK_EVERY};
pub use forget_records::RETRY_BACKOFF_SECONDS;
pub use status::{AppMessages, DaemonState, Problem, Status};

use crate::channel::{AppChannel, Pairing};
use crate::contract::notify::{PeerSeenParams, ReceivedParams, TransportIdsParams};
use state::State;

/// How long after a full host queue the latest state is sent again.
pub const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(1);

/// Where log lines go. Lines never carry message bytes or peer names.
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

/// What the sidecar tells core.
#[derive(Debug, Clone, PartialEq)]
pub enum Notification {
    /// `friend.received`
    Received(ReceivedParams),
    /// `friend.peerSeen`
    PeerSeen(PeerSeenParams),
    /// `friend.transportIds`
    TransportIds(TransportIdsParams),
    /// `statusChanged`
    StatusChanged(Status),
}

/// Injected behaviour.
#[derive(Clone)]
pub struct Deps {
    pub log: LogFn,
    /// Notifications that wait for the host; further ones are dropped (newest first) and counted.
    pub queue: usize,
    /// Set when there is no usable daemon address: the service never connects and its status
    /// names `p2p.daemon-not-configured`.
    pub not_configured: Option<String>,
    /// The extension's data directory, where unfinished forgets are kept. `None` keeps them
    /// in memory only.
    pub state_dir: Option<PathBuf>,
    /// The most peers whose removal is held back; further ones are removed at once.
    pub max_deferred: usize,
}

impl Deps {
    pub const DEFAULT_QUEUE: usize = 256;
    pub const DEFAULT_MAX_DEFERRED: usize = 256;

    pub fn new(log: LogFn) -> Self {
        Self {
            log,
            queue: Self::DEFAULT_QUEUE,
            not_configured: None,
            state_dir: None,
            max_deferred: Self::DEFAULT_MAX_DEFERRED,
        }
    }

    /// Logs nothing.
    pub fn silent() -> Self {
        Self::new(Arc::new(|_| {}))
    }
}

pub(crate) struct Shared<C, P> {
    pub channel: C,
    pub pairing: P,
    state: Mutex<State>,
    /// Serialises the operations that add or remove a trusted peer.
    peer_ops: tokio::sync::Mutex<()>,
    /// Told when the event loop has a new record or write to look after.
    records_changed: tokio::sync::Notify,
    notices: mpsc::Sender<Notification>,
    deps: Deps,
    stop: watch::Sender<bool>,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// The service; cloning shares it.
pub struct Service<C, P> {
    pub(crate) shared: Arc<Shared<C, P>>,
}

impl<C, P> Clone for Service<C, P> {
    fn clone(&self) -> Self {
        Self {
            shared: self.shared.clone(),
        }
    }
}

impl<C: AppChannel, P: Pairing> Service<C, P> {
    pub fn new(channel: C, pairing: P, deps: Deps) -> (Self, mpsc::Receiver<Notification>) {
        let (notices, receiver) = mpsc::channel(deps.queue.max(1));
        let mut state = State::new();
        if let Some(dir) = &deps.state_dir {
            state.pending = forget_store::load(dir, &*deps.log);
            if !state.pending.is_empty() {
                let found = state.pending.len();
                (deps.log)(&format!("{found} unfinished forget(s) were loaded"));
            }
        }
        let shared = Shared {
            channel,
            pairing,
            state: Mutex::new(state),
            peer_ops: tokio::sync::Mutex::new(()),
            records_changed: tokio::sync::Notify::new(),
            notices,
            deps,
            stop: watch::channel(false).0,
            task: Mutex::new(None),
        };
        (
            Self {
                shared: Arc::new(shared),
            },
            receiver,
        )
    }

    /// Starts the connection loop in the background (once).
    pub fn start(&self) {
        let mut task = self.shared.task_slot();
        if task.is_none() {
            let shared = self.shared.clone();
            *task = Some(tokio::spawn(async move { shared.run().await }));
        }
    }

    /// Stops the loop and waits for it. Registered topics stay; the event subscription ends.
    /// Records that could not be written are written now, and every peer core was told is
    /// online is reported offline (waiting at most 1 s for room).
    pub async fn stop(&self) {
        let _ = self.shared.stop.send(true);
        let task = self.shared.task_slot().take();
        if let Some(task) = task {
            let _ = task.await;
        }
        self.shared.save_if_dirty();
        self.shared.mark_lost();
        self.shared.flush_owed().await;
    }

    /// The current status object.
    pub fn status(&self) -> Status {
        self.shared.lock_state().status.clone()
    }
}

impl<C, P> Shared<C, P> {
    pub(crate) fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn task_slot(&self) -> MutexGuard<'_, Option<JoinHandle<()>>> {
        self.task.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn log(&self, line: &str) {
        (self.deps.log)(line);
    }

    /// Queues a notification; when the host is slow and the queue is full the newest is
    /// dropped and counted (the count is logged at 1, 2, 4, 8, ...). Returns whether it was
    /// queued: state notifications are recorded as sent only then, and sent again later.
    pub(crate) fn emit(&self, notification: Notification) -> bool {
        match self.notices.try_send(notification) {
            Ok(()) => true,
            Err(_) => {
                let dropped = {
                    let mut state = self.lock_state();
                    state.dropped += 1;
                    state.dropped
                };
                if dropped.is_power_of_two() {
                    self.log(&format!(
                        "the host is not keeping up: {dropped} notification(s) dropped"
                    ));
                }
                false
            }
        }
    }

    /// Remembers that a state notification was not queued; the event loop sends the latest
    /// state again after [`RETRY_AFTER`].
    pub(crate) fn mark_dirty(&self) {
        self.lock_state().dirty = true;
    }
}
