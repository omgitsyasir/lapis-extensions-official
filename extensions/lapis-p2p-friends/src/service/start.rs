//! The connection loop: start sequence, then events, reconnect with backoff.
//!
//! One session is: capability probe, local id (`friend.transportIds` when new), topics (only
//! with app messages), event subscription, snapshot of peer state, then the event loop. Any
//! failure or loss ends the session; the next one starts after 1, 2, 4, 8, 16, 30 s (30 s from
//! then on), and a session that got as far as the event loop (`events.rs`) starts the schedule
//! over.

use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use super::status::{AppMessages, Problem, Status};
use super::{Notification, Shared, RETRY_AFTER};
use crate::channel::{AppChannel, ChannelError, Pairing, PeerId, Role, TopicSpec};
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
                ended = self.resend_while_lost() => ended,
            };
            // Also after a session that could not start.
            self.mark_lost();
            if ended == Ended::Lost {
                fails = 0;
            }
            let delay = backoff(fails);
            fails = fails.saturating_add(1);
            tokio::select! {
                () = stopped(&mut stop) => return,
                () = tokio::time::sleep(delay) => {}
                _ = self.resend_while_lost() => {}
            }
        }
    }

    /// Never returns. While there is no live session, or one hangs after a loss, offline
    /// reports that found the host queue full are sent again.
    async fn resend_while_lost(&self) -> Ended {
        loop {
            tokio::time::sleep(RETRY_AFTER).await;
            if !self.lock_state().live {
                self.report_owed();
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
                    let ended = self.daemon_down(&ChannelError::Unavailable);
                    return self.give_up(ended).await;
                }
                Err(e) => {
                    self.log(&format!("registering the topics failed: {e}"));
                    let problem = Problem {
                        code: ErrorCode::TopicsFailed,
                        message: "the daemon refused the friend topics".to_owned(),
                    };
                    self.set_status(Status::connected(AppMessages::Available, Some(problem)));
                    return self.give_up(Ended::Failed).await;
                }
            }
        }
        let topics = [TOPIC_FRIENDS.to_owned(), TOPIC_OWN.to_owned()];
        let mut events = match self.channel.subscribe(&topics).await {
            Ok(events) => events,
            Err(e) => {
                let ended = self.daemon_down(&e);
                return self.give_up(ended).await;
            }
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
        self.lock_state().live = true;
        self.resync_seen().await;
        if !self.lock_state().live {
            // A failed peer read has its own, rate-limited line.
            let ended = if self.lock_state().peer_reads.retry_at().is_some() {
                self.daemon_gone()
            } else {
                self.daemon_down(&ChannelError::Unavailable)
            };
            return self.give_up(ended).await;
        }
        self.lock_state().ready = app;
        self.event_loop(&mut events).await;
        self.lock_state().ready = false;
        self.set_status(Status::disconnected(
            ErrorCode::DaemonUnavailable,
            "the lapis-p2p daemon is not reachable",
        ));
        Ended::Lost
    }

    /// Ends a session that got no further than the topics or the subscription; the recorded
    /// forgets do not wait for those.
    async fn give_up(&self, ended: Ended) -> Ended {
        self.look_without_events().await;
        ended
    }

    fn daemon_down(&self, error: &ChannelError) -> Ended {
        if self.lock_state().daemon_log.failed(Instant::now()) {
            self.log(&format!("the lapis-p2p daemon is not usable: {error}"));
        }
        self.daemon_gone()
    }

    /// [`Self::daemon_down`] without the log line.
    fn daemon_gone(&self) -> Ended {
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
    pub(super) fn announce_pending(&self) {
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
}
