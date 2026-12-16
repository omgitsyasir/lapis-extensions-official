//! `GroupRemote`: the device group as one instance of a Remote (lapis-sync.md section 6). It
//! owns the daemon connection (opened through a caller-supplied opener, reconnected with
//! backoff), binds at most one `remoteId`, runs background passes on `tick`, pages pulls,
//! parks `getBlob` until a member delivers, and queues the notifications the wire sends.
//!
//! The wire (`lapis-p2p-sync`) maps [`RemoteFailure`] and [`StatusKind`] to `remote.*` codes;
//! this module names no wire code.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use super::ids::valid_engine_device_id;
use super::{GroupError, Limits};
use crate::clock::Clock;
use crate::daemon::{Daemon, DaemonInput, RpcError};

mod blobs;
mod instance;
mod link;
mod ops;
mod tick;
mod view;

pub use blobs::GetOutcome;
pub use ops::Page;
pub use tick::RemoteEvent;
pub use view::{rfc3339, StatusKind, StatusView};

use link::Link;
use tick::Notices;

/// The timers of a `GroupRemote` (clock time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteTiming {
    /// A background pass runs this often while an instance is bound and connected.
    pub pass_interval: Duration,
    /// ... and this often while a `getBlob` is parked.
    pub parked_interval: Duration,
    /// The first reconnect delay, doubled after each failure up to `reconnect_max`.
    pub reconnect_min: Duration,
    pub reconnect_max: Duration,
    /// A parked `getBlob` not delivered by then is answered blob-unavailable.
    pub get_blob_deadline: Duration,
    /// At most one `remoteChanged` per gap.
    pub remote_changed_gap: Duration,
    /// At most one `statusChanged` per gap (the last change is always sent).
    pub status_gap: Duration,
    /// At most one `log` line per gap.
    pub log_gap: Duration,
}

impl Default for RemoteTiming {
    fn default() -> Self {
        Self {
            pass_interval: Duration::from_secs(5),
            parked_interval: Duration::from_secs(1),
            reconnect_min: Duration::from_secs(1),
            reconnect_max: Duration::from_secs(30),
            get_blob_deadline: Duration::from_secs(600),
            remote_changed_gap: Duration::from_secs(2),
            status_gap: Duration::from_secs(5),
            log_gap: Duration::from_secs(1),
        }
    }
}

/// A daemon connection: the request client, its events and the daemon's own device id.
pub type Opened = (Box<dyn Daemon + Send>, Receiver<DaemonInput>, String);
/// Opens the daemon (called again on every reconnect).
pub type Opener = Box<dyn FnMut() -> Result<Opened, RpcError> + Send>;

/// Where the daemon is.
pub enum DaemonSource {
    Configured(Opener),
    /// No usable daemon address; the text says why (for people).
    NotConfigured(String),
}

/// Why an instance call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteFailure {
    /// The `remoteId` is not the bound instance.
    UnknownInstance,
    /// The daemon address is missing or invalid.
    NotConfigured(String),
    /// The cursor is empty, unreadable or not one this group issued.
    CursorExpired,
    /// No reachable member can deliver the blob now.
    BlobUnavailable(String),
    /// Every member is online with its blob index fetched, and none lists the blob.
    BlobNotFound(String),
    Group(GroupError),
}

impl From<GroupError> for RemoteFailure {
    fn from(e: GroupError) -> Self {
        RemoteFailure::Group(e)
    }
}

/// The device group as a Remote with at most one instance.
pub struct GroupRemote {
    data_dir: PathBuf,
    source: DaemonSource,
    clock: Arc<dyn Clock>,
    timing: RemoteTiming,
    limits: Limits,
    engine_device_id: Option<String>,
    initialized: bool,
    bound: Option<String>,
    link: Link,
    parked: Vec<blobs::Parked>,
    /// Why the bound id is not in `instance.json` (status reports it as `Failed`).
    unsaved: Option<String>,
    notices: Notices,
}

impl GroupRemote {
    /// `data_dir` is the extension data folder (absolute); the bound instance is read from
    /// `<data_dir>/instance.json`. Nothing connects before `initialize`.
    pub fn new(
        data_dir: PathBuf,
        source: DaemonSource,
        clock: Arc<dyn Clock>,
        timing: RemoteTiming,
        limits: Limits,
    ) -> Self {
        let bound = instance::load(&data_dir);
        let link = Link::new(timing.reconnect_min);
        Self {
            data_dir,
            source,
            clock,
            timing,
            limits,
            engine_device_id: None,
            initialized: false,
            bound,
            link,
            parked: Vec::new(),
            unsaved: None,
            notices: Notices::default(),
        }
    }

    /// `initialize`: keeps the engine device id (a lowercase UUID, else none) and forgets the
    /// bound instance locally when the engine no longer lists it. Returns the parked `getBlob`
    /// requests that forget dropped (the caller answers them `UnknownInstance`).
    pub fn initialize(
        &mut self,
        engine_device_id: Option<&str>,
        remote_ids: &[String],
    ) -> Vec<u64> {
        self.engine_device_id = engine_device_id
            .filter(|id| valid_engine_device_id(id))
            .map(str::to_owned);
        self.initialized = true;
        if let Some(bound) = self.bound.clone() {
            if !remote_ids.contains(&bound) {
                return self.forget(&bound);
            }
        }
        Vec::new()
    }

    /// `configure`: binds `remote_id` (core enforces `maxInstances` 1, so the last configured
    /// id wins) and tries to connect. Never fails: an unreachable or unconfigured daemon is a
    /// status, and an `instance.json` that cannot be written is reported by status and retried
    /// at the next configure (the id stays bound for this run).
    pub fn configure(&mut self, remote_id: &str) {
        let changed = self.bound.as_deref() != Some(remote_id);
        if changed || self.unsaved.is_some() {
            match instance::save(&self.data_dir, remote_id) {
                Ok(()) => self.unsaved = None,
                Err(e) => {
                    let why = format!(
                        "the bound instance could not be saved to instance.json: {e}; it is forgotten at the next start"
                    );
                    self.notices.log(why.clone());
                    self.unsaved = Some(why);
                }
            }
        }
        if changed {
            self.bound = Some(remote_id.to_owned());
            self.notices.reset_status();
        }
        self.notices.status_dirty = true;
        if self.initialized && self.link.store.is_none() {
            self.connect();
        }
    }

    /// `forget`: deletes local state only (never unpairs); an unknown id is fine. Returns the
    /// parked `getBlob` requests it dropped, in parking order; the caller answers them
    /// `UnknownInstance`.
    pub fn forget(&mut self, remote_id: &str) -> Vec<u64> {
        if self.bound.as_deref() != Some(remote_id) {
            return Vec::new();
        }
        let dropped = std::mem::take(&mut self.parked)
            .into_iter()
            .map(|p| p.request)
            .collect();
        self.forget_local();
        instance::remove(&self.data_dir);
        self.bound = None;
        self.unsaved = None;
        self.notices.reset_status();
        dropped
    }

    /// The bound instance, or `UnknownInstance`.
    fn check(&self, remote_id: &str) -> Result<(), RemoteFailure> {
        if self.bound.as_deref() == Some(remote_id) {
            Ok(())
        } else {
            Err(RemoteFailure::UnknownInstance)
        }
    }

    /// `test`: `(ok, message)`; connects now when not connected.
    pub fn test(&mut self, remote_id: &str) -> Result<(bool, Option<String>), RemoteFailure> {
        self.check(remote_id)?;
        if let DaemonSource::NotConfigured(why) = &self.source {
            return Ok((false, Some(why.clone())));
        }
        if self.link.store.is_none() {
            self.connect();
        }
        let view = self.view();
        Ok(match view.kind {
            StatusKind::Ok | StatusKind::Degraded => (true, None),
            _ => (false, view.message),
        })
    }

    /// `status` of the bound instance; never fails for it.
    pub fn status(&mut self, remote_id: &str) -> Result<StatusView, RemoteFailure> {
        self.check(remote_id)?;
        Ok(self.view())
    }

    /// Every member (uncut). With a `remote_id`, it must be the bound instance.
    pub fn members(
        &mut self,
        remote_id: Option<&str>,
    ) -> Result<Vec<super::MemberView>, RemoteFailure> {
        if let Some(id) = remote_id {
            self.check(id)?;
        }
        Ok(match self.link.store.as_mut() {
            Some(store) => store.status().members,
            None => Vec::new(),
        })
    }

    /// Drops the daemon connection (pulls in flight are cancelled by the next open). Parked
    /// `getBlob`s are dropped unanswered (core fails calls pending at shutdown).
    pub fn shutdown(&mut self) {
        self.parked.clear();
        self.link.store = None;
    }

    /// The configured or not-configured failure for data calls, then the open store.
    fn store(&mut self, remote_id: &str) -> Result<&mut super::GroupStore, RemoteFailure> {
        self.check(remote_id)?;
        if let DaemonSource::NotConfigured(why) = &self.source {
            return Err(RemoteFailure::NotConfigured(why.clone()));
        }
        if self.link.store.is_none() && self.link.due(self.clock.now()) {
            self.connect();
        }
        let error = self.link.offline_error();
        self.link.store.as_mut().ok_or(RemoteFailure::Group(error))
    }
}
