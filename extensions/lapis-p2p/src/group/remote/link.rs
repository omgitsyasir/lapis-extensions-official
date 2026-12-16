//! The daemon connection of a `GroupRemote`: open through the opener, keep the store, and
//! reconnect with a doubling backoff after a failed open or a lost connection.

use std::time::Duration;

use super::{DaemonSource, GroupRemote};
use crate::group::{GroupConfig, GroupError, GroupErrorCode, GroupStore};

pub(crate) struct Link {
    pub store: Option<GroupStore>,
    /// Clock time of the next open attempt (`None`: at once).
    pub next_attempt: Option<Duration>,
    pub backoff: Duration,
    /// Why the last open failed or the connection was dropped.
    pub last_error: Option<GroupError>,
    /// Clock time of the last background pass.
    pub last_pass: Option<Duration>,
}

impl Link {
    pub fn new(backoff: Duration) -> Self {
        Self {
            store: None,
            next_attempt: None,
            backoff,
            last_error: None,
            last_pass: None,
        }
    }

    /// Whether an open attempt is allowed now.
    pub fn due(&self, now: Duration) -> bool {
        self.next_attempt.is_none_or(|at| now >= at)
    }

    /// The error to report while there is no store.
    pub fn offline_error(&self) -> GroupError {
        self.last_error
            .clone()
            .unwrap_or_else(|| GroupError::daemon_unavailable("the daemon is not connected yet"))
    }

    /// Whether the last failure means "not reachable" (as opposed to a store failure).
    pub fn unreachable(&self) -> bool {
        self.last_error
            .as_ref()
            .is_none_or(|e| e.code == GroupErrorCode::DaemonUnavailable)
    }
}

impl GroupRemote {
    /// Opens the daemon and the store now; a failure schedules the next attempt.
    pub(crate) fn connect(&mut self) {
        if !self.initialized || self.bound.is_none() || self.link.store.is_some() {
            return;
        }
        let DaemonSource::Configured(opener) = &mut self.source else {
            return;
        };
        let now = self.clock.now();
        let opened = opener()
            .map_err(GroupError::from)
            .and_then(|(daemon, events, id)| {
                let cfg = GroupConfig {
                    data_dir: self.data_dir.join(&id),
                    self_id: id.clone(),
                    self_name: String::new(),
                    engine_device_id: self.engine_device_id.clone(),
                    limits: self.limits,
                };
                let store = GroupStore::open(cfg, daemon, events, self.clock.clone())?;
                Ok(store)
            });
        self.notices.status_dirty = true;
        match opened {
            Ok(store) => {
                self.link.store = Some(store);
                self.link.last_error = None;
                self.link.next_attempt = None;
                self.link.backoff = self.timing.reconnect_min;
                self.link.last_pass = None;
            }
            Err(e) => self.fail_link(e, now),
        }
    }

    /// Drops the store and schedules a reconnect after the current backoff.
    pub(crate) fn fail_link(&mut self, error: GroupError, now: Duration) {
        self.link.store = None;
        self.link.last_error = Some(error);
        self.link.next_attempt = Some(now + self.link.backoff);
        self.link.backoff = (self.link.backoff * 2).min(self.timing.reconnect_max);
        self.notices.status_dirty = true;
    }
}
