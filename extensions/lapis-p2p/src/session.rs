//! The transfer loop of one acquire (DESIGN section 7, steps 3 to 8).

use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::{json, Value};

use crate::clock::{Clock, Timing};
use crate::daemon::types::clamp;
use crate::daemon::{Daemon, Event, RpcError, TransferStatus};
use crate::error::AcquireError;
use crate::failure::classify;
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
}

enum Seen {
    Running,
    Completed,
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

    fn list(&self) -> Result<Vec<TransferStatus>, RpcError> {
        let value = self.daemon.call("v1.transfer.list", json!({}))?;
        let items = match &value {
            Value::Object(o) => o.get("transfers").cloned().unwrap_or(Value::Null),
            other => other.clone(),
        };
        let Value::Array(items) = items else {
            return Ok(Vec::new());
        };
        Ok(items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    fn ours(&self, status: &TransferStatus) -> bool {
        status.peer == self.state.peer
            && status.share.as_deref() == Some(self.state.share.as_str())
            && status
                .directory
                .as_deref()
                .is_some_and(|d| Path::new(d) == Path::new(&self.receive_dir()))
    }

    fn pull(&mut self) -> Result<TransferStatus, Stop> {
        let directory = self.receive_dir();
        std::fs::create_dir_all(&directory)
            .map_err(|e| AcquireError::disk(format!("{directory}: {e}")))?;
        let params = json!({"peer": self.state.peer, "share": self.state.share,
            "directory": directory, "autoSources": true});
        let value = match self.daemon.call("v1.transfer.pull", params) {
            Ok(v) => v,
            Err(RpcError::Rpc { message, .. }) => {
                return Err(classify("failed", &message, false).into())
            }
            Err(e) => return Err(lost(&e).into()),
        };
        let status: TransferStatus = serde_json::from_value(value)
            .map_err(|e| AcquireError::transfer_failed(format!("unreadable pull answer: {e}")))?;
        if status.id.is_empty() {
            return Err(AcquireError::transfer_failed("the daemon returned no transfer id").into());
        }
        self.state.transfer_id = Some(status.id.clone());
        self.save()?;
        Ok(status)
    }

    /// Attaches to the saved transfer or starts a pull; returns its status.
    fn start(&mut self) -> Result<TransferStatus, Stop> {
        if let Some(id) = self.state.transfer_id.clone() {
            let found = self
                .list()
                .map_err(|e| lost(&e))?
                .into_iter()
                .find(|s| s.id == id && self.ours(s));
            if let Some(status) = found {
                if matches!(
                    status.state.as_str(),
                    "requested" | "offered" | "pending" | "active" | "waiting" | "completed"
                ) {
                    return Ok(status);
                }
            }
        }
        self.pull()
    }

    fn apply(&mut self, status: &TransferStatus) -> Result<Seen, Stop> {
        let now = self.clock.now();
        match status.state.as_str() {
            "completed" => return Ok(Seen::Completed),
            "failed" | "cancelled" | "rejected" => {
                let reason = status.error.clone().unwrap_or_default();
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

    /// Runs until the transfer completes. Errors carry the answer to send.
    pub fn run(&mut self) -> Result<(), Stop> {
        let line = self.tracker.update(0, None, self.clock.now());
        self.emit(line)?;
        let status = self.start()?;
        let id = status.id.clone();
        self.state.transfer_id = Some(id.clone());
        if matches!(self.apply(&status)?, Seen::Completed) {
            return Ok(());
        }
        let mut last_poll = self.clock.now();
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
            if matches!(seen, Seen::Completed) {
                return Ok(());
            }
            let now = self.clock.now();
            if now.saturating_sub(last_poll) >= self.timing.poll {
                last_poll = now;
                if matches!(self.poll(&id)?, Seen::Completed) {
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
