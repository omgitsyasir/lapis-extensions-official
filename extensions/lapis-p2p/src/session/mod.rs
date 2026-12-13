//! The transfer loop of one acquire (DESIGN section 7, steps 3 to 8).

mod start;

use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::json;

use crate::clock::{Clock, Timing};
use crate::daemon::types::clamp;
use crate::daemon::{Daemon, Event, RpcError, TransferStatus};
use crate::error::AcquireError;
use crate::failure::{classify, is_id_clash};
use crate::finalize::RECEIVE_DIR;
use crate::progress::{ProgressLine, ProgressTracker};
use crate::state::{DriverState, Phase};
use crate::wire::Out;

/// What the session loop reacts to.
pub enum Input {
    /// The host asked to stop.
    Cancel,
    /// A daemon event.
    Event(Event),
    /// The events connection ended.
    DaemonLost,
}

/// Why an acquire stopped without a result.
#[derive(Debug, thiserror::Error)]
pub enum Stop {
    #[error("{0}")]
    Failed(#[from] AcquireError),
    #[error("output failed: {0}")]
    Io(#[from] io::Error),
}

/// One acquire's connection to the daemon.
pub struct Session<'a, W: Write> {
    pub daemon: &'a dyn Daemon,
    pub out: &'a mut Out<W>,
    pub inputs: &'a Receiver<Input>,
    pub clock: &'a dyn Clock,
    pub timing: &'a Timing,
    pub state: &'a mut DriverState,
    pub staging: &'a Path,
    tracker: ProgressTracker,
    waiting_since: Option<Duration>,
    pulls: u32,
}

/// The most pulls one acquire starts. lapis-p2p v0.1.0 can send a pending
/// pull twice on connect; the sharer rejects the copy with "ID in use" and
/// that rejection ends the puller's own live transfer. A new pull fixes it.
const MAX_PULLS: u32 = 3;

enum Seen {
    Running,
    Completed,
    /// Our transfer was killed by the daemon's duplicate-pull race.
    Clashed(String),
}

fn lost(error: &RpcError) -> AcquireError {
    AcquireError::daemon_unavailable(error.to_string())
}

impl<'a, W: Write> Session<'a, W> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        daemon: &'a dyn Daemon,
        out: &'a mut Out<W>,
        inputs: &'a Receiver<Input>,
        clock: &'a dyn Clock,
        timing: &'a Timing,
        state: &'a mut DriverState,
        staging: &'a Path,
    ) -> Self {
        Self {
            daemon,
            out,
            inputs,
            clock,
            timing,
            state,
            staging,
            tracker: ProgressTracker::new(timing),
            waiting_since: None,
            pulls: 0,
        }
    }

    fn emit(&mut self, line: Option<ProgressLine>) -> io::Result<()> {
        match line {
            Some(l) => self.out.progress(l.done, l.total, l.rate),
            None => Ok(()),
        }
    }

    fn save(&mut self) -> io::Result<()> {
        self.out.driver_state(self.state)
    }

    fn receive_dir(&self) -> String {
        self.staging
            .join(RECEIVE_DIR)
            .to_string_lossy()
            .into_owned()
    }

    fn apply(&mut self, status: &TransferStatus) -> Result<Seen, Stop> {
        let now = self.clock.now();
        match status.state.as_str() {
            "completed" => return Ok(Seen::Completed),
            "failed" | "cancelled" | "rejected" => {
                let reason = status.error.clone().unwrap_or_default();
                if is_id_clash(&status.state, &reason) {
                    return Ok(Seen::Clashed(reason));
                }
                return Err(classify(&status.state, &reason, false).into());
            }
            "waiting" => {
                self.waiting_since.get_or_insert(now);
            }
            _ => self.waiting_since = None,
        }
        let total = (status.bytes_total > 0).then(|| clamp(status.bytes_total));
        let line = self.tracker.update(clamp(status.bytes_done), total, now);
        self.emit(line)?;
        Ok(Seen::Running)
    }

    fn poll(&mut self, id: &str) -> Result<Seen, Stop> {
        let list = self.list().map_err(|e| self.daemon_lost(&e))?;
        match list.into_iter().find(|s| s.id == id) {
            Some(status) => self.apply(&status),
            None => Err(
                AcquireError::transfer_failed("the transfer disappeared from the daemon").into(),
            ),
        }
    }

    /// Cancels the clashed transfer and pulls again, up to `MAX_PULLS`.
    fn repull(&mut self, old: &str, reason: &str) -> Result<TransferStatus, Stop> {
        if self.pulls >= MAX_PULLS {
            return Err(classify("rejected", reason, false).into());
        }
        let _ = self.daemon.call("v1.transfer.cancel", json!({"id": old}));
        self.state.transfer_id = None;
        self.save()?;
        self.out.log(
            "the daemon reported a transfer id clash (lapis-p2p duplicate pull); pulling again",
        )?;
        self.pull()
    }

    fn daemon_lost(&mut self, error: &RpcError) -> Stop {
        match self.save() {
            Ok(()) => lost(error).into(),
            Err(e) => e.into(),
        }
    }

    /// Cancels our transfer and forgets it, then fails with `error`.
    fn abandon(&mut self, id: &str, error: AcquireError) -> Stop {
        let _ = self.daemon.call("v1.transfer.cancel", json!({"id": id}));
        self.state.transfer_id = None;
        self.state.phase = Phase::Pull;
        match self.save() {
            Ok(()) => error.into(),
            Err(e) => e.into(),
        }
    }

    fn event(&mut self, event: &Event, id: &str) -> Result<Seen, Stop> {
        match event.kind.as_str() {
            "transfer.accepted" | "transfer.progress" | "transfer.completed" => {
                let Some(data) = event.transfer().filter(|d| d.id == id) else {
                    return Ok(Seen::Running);
                };
                if event.kind == "transfer.completed" {
                    return Ok(Seen::Completed);
                }
                self.waiting_since = None;
                let total = (data.bytes_total > 0).then(|| clamp(data.bytes_total));
                let line = self
                    .tracker
                    .update(clamp(data.bytes_done), total, self.clock.now());
                self.emit(line)?;
            }
            "transfer.failed" => {
                if let Some(data) = event.failed().filter(|d| d.id == id) {
                    if is_id_clash(&data.state, &data.reason) {
                        return Ok(Seen::Clashed(data.reason.clone()));
                    }
                    return Err(classify(&data.state, &data.reason, false).into());
                }
            }
            "transfer.source" => {
                if let Some(data) = event.source().filter(|d| d.id == id) {
                    let reason = if data.reason.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", data.reason)
                    };
                    self.out.log(&format!(
                        "source {}: {}{reason}",
                        data.device_id, data.state
                    ))?;
                }
            }
            "events.dropped" => return self.poll(id),
            _ => {}
        }
        Ok(Seen::Running)
    }

    /// Handles one `Seen`: `Ok(true)` when done, re-pulling on a clash.
    fn settle(
        &mut self,
        seen: Seen,
        id: &mut String,
        last_poll: &mut Duration,
    ) -> Result<bool, Stop> {
        let mut seen = seen;
        loop {
            match seen {
                Seen::Running => return Ok(false),
                Seen::Completed => return Ok(true),
                Seen::Clashed(reason) => {
                    let status = self.repull(id, &reason)?;
                    *id = status.id.clone();
                    self.waiting_since = None;
                    *last_poll = self.clock.now();
                    seen = self.apply(&status)?;
                }
            }
        }
    }

    /// Runs until the transfer completes. Errors carry the answer to send.
    pub fn run(&mut self) -> Result<(), Stop> {
        let line = self.tracker.update(0, None, self.clock.now());
        self.emit(line)?;
        let status = self.start()?;
        let mut id = status.id.clone();
        self.state.transfer_id = Some(id.clone());
        let mut last_poll = self.clock.now();
        let seen = self.apply(&status)?;
        if self.settle(seen, &mut id, &mut last_poll)? {
            return Ok(());
        }
        loop {
            let mut seen = Seen::Running;
            match self.inputs.recv_timeout(self.timing.tick) {
                Ok(Input::Cancel) => return Err(self.abandon(&id, AcquireError::cancelled())),
                Ok(Input::DaemonLost) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(self.daemon_lost(&RpcError::Unavailable(
                        "the control connection closed".to_owned(),
                    )))
                }
                Ok(Input::Event(event)) => seen = self.event(&event, &id)?,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.settle(seen, &mut id, &mut last_poll)? {
                return Ok(());
            }
            let now = self.clock.now();
            if now.saturating_sub(last_poll) >= self.timing.poll {
                last_poll = now;
                let seen = self.poll(&id)?;
                if self.settle(seen, &mut id, &mut last_poll)? {
                    return Ok(());
                }
            }
            if self
                .waiting_since
                .is_some_and(|since| now.saturating_sub(since) >= self.timing.waiting_limit)
            {
                return Err(self.abandon(&id, AcquireError::peer_offline()));
            }
            let line = self.tracker.tick(now);
            self.emit(line)?;
        }
    }
}
