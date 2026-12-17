//! The connection loop: start sequence, events, reconnect with backoff.
//!
//! One session is: capability probe, local id (`friend.transportIds` when new), topics (only
//! with app messages), event subscription, snapshot of peer state, then the event loop. Any
//! failure or loss ends the session; the next one starts after 1, 2, 4, 8, 16, 30 s (30 s from
//! then on), and a session that got as far as the event loop starts the schedule over.
//!
//! The event loop also looks at the held back forgets: all of them when a session starts and
//! every [`RECHECK_EVERY`] while there are any, one when a message to its peer is delivered or
//! expires. One peer is looked at per turn and only when no event waits.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::time::{sleep_until, Instant};

use super::status::{AppMessages, Problem, Status};
use super::{Notification, Shared, RECHECK_EVERY, RETRY_AFTER};
use crate::channel::{AppChannel, ChannelError, ChannelEvent, Pairing, PeerId, Role, TopicSpec};
use crate::contract::notify::TransportIdsParams;
use crate::contract::topics::{REGISTRATIONS, TOPIC_FRIENDS, TOPIC_OWN};
use crate::contract::TransportId;
use crate::error::ErrorCode;

/// The reconnect delays; the last one repeats.
pub const BACKOFF_SECONDS: [u64; 6] = [1, 2, 4, 8, 16, 30];

/// The delay after `fails` failed attempts in a row.
pub fn backoff(fails: u32) -> Duration {
    let last = BACKOFF_SECONDS.len() - 1;
    let index = usize::try_from(fails).map_or(last, |n| n.min(last));
    Duration::from_secs(BACKOFF_SECONDS[index])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// The session never reached the event loop.
    Failed,
    /// The connection to the daemon ended after a good start.
    Lost,
}

async fn stopped(rx: &mut watch::Receiver<bool>) {
    while !*rx.borrow() {
        if rx.changed().await.is_err() {
            break;
        }
    }
}

impl<C: AppChannel, P: Pairing> Shared<C, P> {
    pub(super) async fn run(&self) {
        let mut stop = self.stop.subscribe();
        if let Some(why) = self.deps.not_configured.clone() {
            self.log(&why);
            self.set_status(Status::disconnected(ErrorCode::DaemonNotConfigured, &why));
            stopped(&mut stop).await;
            return;
        }
        let mut fails = 0u32;
        loop {
            let ended = tokio::select! {
                () = stopped(&mut stop) => return,
                ended = self.session() => ended,
            };
            if ended == Ended::Lost {
                fails = 0;
            }
            let delay = backoff(fails);
            fails = fails.saturating_add(1);
            tokio::select! {
                () = stopped(&mut stop) => return,
                () = tokio::time::sleep(delay) => {}
            }
        }
    }

    async fn session(&self) -> Ended {
        let features = match self.channel.features().await {
            Ok(features) => features,
            Err(e) => return self.daemon_down(&e),
        };
        match self.channel.local_id().await {
            Ok(id) => self.announce(&id),
            Err(e) => return self.daemon_down(&e),
        }
        let mut app = features.app_messages;
        let mut unsupported = false;
        if app {
            match self.register_topics().await {
                Ok(()) => {}
                Err(ChannelError::Missing) => app = false,
                Err(ChannelError::Unsupported) => {
                    app = false;
                    unsupported = true;
                }
                Err(ChannelError::Unavailable) => {
                    return self.daemon_down(&ChannelError::Unavailable)
                }
                Err(e) => {
                    self.log(&format!("registering the topics failed: {e}"));
                    let problem = Problem {
                        code: ErrorCode::TopicsFailed,
                        message: "the daemon refused the friend topics".to_owned(),
                    };
                    self.set_status(Status::connected(AppMessages::Available, Some(problem)));
                    return Ended::Failed;
                }
            }
        }
        let topics = [TOPIC_FRIENDS.to_owned(), TOPIC_OWN.to_owned()];
        let mut events = match self.channel.subscribe(&topics).await {
            Ok(events) => events,
            Err(e) => return self.daemon_down(&e),
        };
        if app {
            self.set_status(Status::connected(AppMessages::Available, None));
        } else if unsupported {
            let problem = Problem {
                code: ErrorCode::AppMessagesUnsupportedClient,
                message: "the daemon has app messages but this sidecar cannot use them yet; sends are unreachable"
                    .to_owned(),
            };
            self.set_status(Status::connected(AppMessages::Available, Some(problem)));
        } else {
            let problem = Problem {
                code: ErrorCode::AppMessagesMissing,
                message: "the lapis-p2p daemon has no app messages; sends are unreachable"
                    .to_owned(),
            };
            self.set_status(Status::connected(AppMessages::Missing, Some(problem)));
        }
        self.begin_seen().await;
        self.lock_state().ready = app;
        self.event_loop(&mut events).await;
        self.lock_state().ready = false;
        self.set_status(Status::disconnected(
            ErrorCode::DaemonUnavailable,
            "the lapis-p2p daemon is not reachable",
        ));
        Ended::Lost
    }

    fn daemon_down(&self, error: &ChannelError) -> Ended {
        self.log(&format!("the lapis-p2p daemon is not usable: {error}"));
        self.lock_state().ready = false;
        self.set_status(Status::disconnected(
            ErrorCode::DaemonUnavailable,
            "the lapis-p2p daemon is not reachable",
        ));
        Ended::Failed
    }

    async fn register_topics(&self) -> Result<(), ChannelError> {
        for registration in REGISTRATIONS {
            let roles = registration.roles.iter().map(|r| Role::new(*r)).collect();
            let spec = TopicSpec {
                topic: registration.topic.to_owned(),
                roles,
            };
            self.channel.set_topic(spec).await?;
        }
        Ok(())
    }

    /// `friend.transportIds`, only when this device's id is new to core. Never empty: a lost
    /// connection says nothing (core re-issues certificates on every change).
    fn announce(&self, id: &PeerId) {
        self.lock_state().local_id = Some(id.clone());
        self.announce_pending();
    }

    /// Sends the announcement if the current id is not the announced one; recorded as
    /// announced only once queued.
    fn announce_pending(&self) {
        let id = {
            let state = self.lock_state();
            match &state.local_id {
                Some(id) if state.announced_id.as_ref() != Some(id) => id.clone(),
                _ => return,
            }
        };
        let ids = vec![TransportId::p2p(&id)];
        if self.emit(Notification::TransportIds(TransportIdsParams { ids })) {
            self.lock_state().announced_id = Some(id);
        } else {
            self.mark_dirty();
        }
    }

    /// The host queue was full: send the latest of every state notification again.
    async fn resend_state(&self) {
        self.lock_state().dirty = false;
        self.announce_pending();
        self.resend_status();
        self.resync_seen().await;
    }

    async fn event_loop(&self, events: &mut UnboundedReceiver<ChannelEvent>) {
        // The state re-send is due a fixed RETRY_AFTER after the notification found no room;
        // events arriving meanwhile do not move it.
        let mut due: Option<Instant> = None;
        // Held back forgets: the ones to look at now, and when all are due again.
        let mut recheck = self.deferred_peers();
        let mut tick: Option<Instant> = None;
        loop {
            if self.lock_state().dirty {
                due.get_or_insert_with(|| Instant::now() + RETRY_AFTER);
            } else {
                due = None;
            }
            if self.lock_state().deferred.is_empty() {
                tick = None;
            } else {
                tick.get_or_insert_with(|| Instant::now() + RECHECK_EVERY);
            }
            let event = tokio::select! {
                // Events first: a pairing that ends a held back forget is handled before the
                // next recheck.
                biased;
                event = events.recv() => event,
                () = sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    due = None;
                    self.resend_state().await;
                    continue;
                }
                () = sleep_until(tick.unwrap_or_else(Instant::now)), if tick.is_some() => {
                    tick = None;
                    recheck = self.deferred_peers();
                    continue;
                }
                () = self.deferred_added.notified() => continue,
                () = std::future::ready(()), if !recheck.is_empty() => {
                    if let Some(peer) = recheck.pop_front() {
                        self.reconcile(&peer).await;
                    }
                    continue;
                }
            };
            let Some(event) = event else { return };
            match event {
                ChannelEvent::Message(incoming) => self.on_message(incoming).await,
                ChannelEvent::PeerOnline(peer) => self.on_peer_state(&peer, true),
                ChannelEvent::PeerOffline(peer) => self.on_peer_state(&peer, false),
                ChannelEvent::PeersChanged => self.resync_seen().await,
                ChannelEvent::Lost => return,
                ChannelEvent::Delivered { device_id, .. }
                | ChannelEvent::Expired { device_id, .. } => {
                    let held = self.lock_state().deferred.contains_key(&device_id);
                    if held && !recheck.contains(&device_id) {
                        recheck.push_back(device_id);
                    }
                }
                ChannelEvent::Paired(peer) => self.drop_deferred(&peer),
                ChannelEvent::Denied { .. } => {}
            }
        }
    }

    fn deferred_peers(&self) -> VecDeque<PeerId> {
        self.lock_state().deferred.keys().cloned().collect()
    }
}
