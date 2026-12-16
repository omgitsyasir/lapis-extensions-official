//! `tick`: reconnects when due, runs background passes, settles parked `getBlob`s and emits
//! the coalesced notifications (`remoteChanged` at most every 2 s, `statusChanged` on a
//! change of kind or member states at most every 5 s with the last change always sent, one
//! `log` line per second).

use std::collections::VecDeque;
use std::time::Duration;

use super::view::{StatusKind, StatusView};
use super::{GroupRemote, RemoteFailure};
use crate::group::{GroupErrorCode, MemberState};

/// Log lines kept while waiting for their gap.
const MAX_LOGS: usize = 16;

/// What the wire should send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteEvent {
    /// The answer of a parked `getBlob`: its size, or why it failed.
    BlobDone {
        request: u64,
        result: Result<u64, RemoteFailure>,
    },
    /// New ops of the instance arrived (`remoteChanged {remoteId}`).
    RemoteChanged(String),
    StatusChanged(String, StatusView),
    Log(String),
}

type StatusKey = (StatusKind, Vec<(String, MemberState)>);

#[derive(Default)]
pub(crate) struct Notices {
    changed: bool,
    last_changed: Option<Duration>,
    /// Something that may change the status happened since the last check.
    pub status_dirty: bool,
    sent_key: Option<StatusKey>,
    pending: Option<StatusView>,
    last_status: Option<Duration>,
    logs: VecDeque<String>,
    last_log: Option<Duration>,
    seen_notes: Vec<String>,
}

fn gap_ok(last: Option<Duration>, now: Duration, gap: Duration) -> bool {
    last.is_none_or(|t| now.saturating_sub(t) >= gap)
}

impl Notices {
    /// Queues a log line (the oldest is dropped past the cap).
    pub fn log(&mut self, line: String) {
        if self.logs.len() >= MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    /// Logs a store note the first time it is seen.
    pub fn note(&mut self, note: &str) {
        if !self.seen_notes.iter().any(|n| n == note) {
            self.seen_notes.push(note.to_owned());
            if self.seen_notes.len() > 64 {
                self.seen_notes.remove(0);
            }
            self.log(note.to_owned());
        }
    }

    /// Forgets what was sent (a new or forgotten instance starts over).
    pub fn reset_status(&mut self) {
        self.sent_key = None;
        self.pending = None;
        self.status_dirty = true;
    }
}

impl GroupRemote {
    /// Runs what is due; call it often (the wire calls it every 250 ms).
    pub fn tick(&mut self) -> Vec<RemoteEvent> {
        let mut events = Vec::new();
        let Some(remote_id) = self.bound.clone().filter(|_| self.initialized) else {
            return events;
        };
        let now = self.clock.now();
        if self.link.store.is_none() && self.link.due(now) {
            self.connect();
        }
        self.background_pass(now);
        if !self.parked.is_empty() {
            for (request, result) in self.settle_parked() {
                events.push(RemoteEvent::BlobDone { request, result });
            }
        }
        self.emit(&remote_id, now, &mut events);
        events
    }

    fn background_pass(&mut self, now: Duration) {
        let interval = if self.parked.is_empty() {
            self.timing.pass_interval
        } else {
            self.timing.parked_interval
        };
        if !gap_ok(self.link.last_pass, now, interval) {
            return;
        }
        let Some(store) = self.link.store.as_mut() else {
            return;
        };
        self.link.last_pass = Some(now);
        match store.pass() {
            Ok(report) => {
                if report.ops_admitted > 0 {
                    self.notices.changed = true;
                }
                // Member online states change without progress: re-check after each pass.
                self.notices.status_dirty = true;
            }
            Err(e) if e.code == GroupErrorCode::DaemonUnavailable => self.fail_link(e, now),
            Err(e) => self.notices.log(format!("a sync pass failed: {e}")),
        }
    }

    fn emit(&mut self, remote_id: &str, now: Duration, events: &mut Vec<RemoteEvent>) {
        let gap = self.timing.remote_changed_gap;
        if self.notices.changed && gap_ok(self.notices.last_changed, now, gap) {
            self.notices.changed = false;
            self.notices.last_changed = Some(now);
            events.push(RemoteEvent::RemoteChanged(remote_id.to_owned()));
        }
        if std::mem::take(&mut self.notices.status_dirty) {
            let view = self.view();
            let key = view.key();
            if self.notices.sent_key.as_ref() == Some(&key) {
                self.notices.pending = None;
            } else {
                self.notices.pending = Some(view);
            }
        }
        let status_gap = self.timing.status_gap;
        if self.notices.pending.is_some() && gap_ok(self.notices.last_status, now, status_gap) {
            if let Some(view) = self.notices.pending.take() {
                self.notices.sent_key = Some(view.key());
                self.notices.last_status = Some(now);
                events.push(RemoteEvent::StatusChanged(remote_id.to_owned(), view));
            }
        }
        if gap_ok(self.notices.last_log, now, self.timing.log_gap) {
            if let Some(line) = self.notices.logs.pop_front() {
                self.notices.last_log = Some(now);
                events.push(RemoteEvent::Log(line));
            }
        }
    }
}
