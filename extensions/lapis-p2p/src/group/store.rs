//! `GroupStore`: the Store-like API of the device group (sync, `&mut self`, pass-driven).

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::Value;

use super::admit::PeerRt;
use super::cursor::Cursor;
use super::fsx::{names, read_capped};
use super::ids::{check_batch_id, check_device_id, parse_op_name};
use super::layout::GroupDirs;
use super::membership::{delete_legacy_record, Membership};
use super::outbox::Outbox;
use super::{share, GroupConfig, GroupError, GroupErrorCode, Result};
use crate::clock::Clock;
use crate::daemon::api::{config_get, peers_list};
use crate::daemon::{Daemon, DaemonInput, RpcError};

pub use super::outbox_blobs::PutOutcome;

/// One op batch of another member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpBatch {
    pub device_id: String,
    pub seq: u64,
    pub batch_id: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullResult {
    pub batches: Vec<OpBatch>,
    pub cursor: String,
    pub more: bool,
}

/// What one `pass` did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassReport {
    pub hints_sent: usize,
    pub hints_seen: usize,
    pub pulls_started: usize,
    pub pulls_cancelled: usize,
    pub ops_admitted: usize,
    pub blobs_admitted: usize,
}

impl PassReport {
    /// Whether anything happened.
    pub fn progressed(&self) -> bool {
        *self != PassReport::default()
    }
}

/// Wall-clock Unix millis.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The device group on this device.
pub struct GroupStore {
    pub(crate) cfg: GroupConfig,
    pub(crate) dirs: GroupDirs,
    pub(crate) daemon: Box<dyn Daemon + Send>,
    pub(crate) events: Receiver<DaemonInput>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) outbox: Outbox,
    pub(crate) members: Membership,
    pub(crate) peers: BTreeMap<String, PeerRt>,
    pub(crate) transfer_dir: Option<PathBuf>,
    pub(crate) blob_failures: HashMap<String, String>,
    /// Monotonic time each in-flight hint (by transfer id) was sent or found on open.
    pub(crate) hint_started: HashMap<String, std::time::Duration>,
    /// The receive folder learned from incoming hint records in events-only mode.
    pub(crate) learned_dir: Option<PathBuf>,
    /// Ids of incoming hint transfers seen in events-only mode this pass.
    pub(crate) event_hints: Vec<String>,
    /// Problems that do not stop the store (skipped members, a failed prune).
    pub(crate) notes: Vec<String>,
    pub(crate) lost: bool,
    pub(crate) last_error: Option<GroupError>,
}

impl GroupStore {
    /// Creates the folders, registers the share (closing it if open), recovers the outbox, reads the members from
    /// `v1.peers.list` and loads their cursors (cancelling pulls a previous process left),
    /// deletes a leftover 02a member record and reads `transfer.directory`.
    pub fn open(
        cfg: GroupConfig,
        daemon: Box<dyn Daemon + Send>,
        events: Receiver<DaemonInput>,
        clock: Arc<dyn Clock>,
    ) -> Result<GroupStore> {
        check_device_id(&cfg.self_id)?;
        if !cfg.data_dir.is_absolute() {
            return Err(GroupError::bad_request("the data folder must be absolute"));
        }
        let dirs = GroupDirs::new(&cfg.data_dir);
        fs::create_dir_all(dirs.share())?;
        fs::create_dir_all(dirs.tmp())?;
        let registered = share::register(&*daemon, &dirs.share())?;
        let outbox = Outbox::open(
            &dirs,
            &cfg.self_id,
            cfg.engine_device_id.clone(),
            &cfg.limits,
        )?;
        let members = Membership::from_peers(&cfg.self_id, &peers_list(&*daemon)?);
        let mut notes = Vec::new();
        if registered == share::Registered::Repaired {
            notes.push(share::REPAIRED_NOTE.to_owned());
        }
        if members.skipped > 0 {
            notes.push(format!(
                "{} member peers with an invalid device id were skipped",
                members.skipped
            ));
        }
        notes.extend(delete_legacy_record(&*daemon));
        let transfer_dir = match config_get(&*daemon, Some("transfer.directory")) {
            Ok(Value::String(dir)) if Path::new(&dir).is_absolute() => Some(PathBuf::from(dir)),
            Err(e @ RpcError::Unavailable(_)) => return Err(e.into()),
            Err(RpcError::Rpc { code, message }) if !message.contains("config path not found") => {
                notes.push(format!("transfer.directory unreadable ({code}: {message})"));
                None
            }
            _ => None,
        };
        let mut store = GroupStore {
            cfg,
            dirs,
            daemon,
            events,
            clock,
            outbox,
            members,
            peers: BTreeMap::new(),
            transfer_dir,
            blob_failures: HashMap::new(),
            hint_started: HashMap::new(),
            learned_dir: None,
            event_hints: Vec::new(),
            notes,
            lost: false,
            last_error: None,
        };
        store.ensure_peers()?;
        let stale: Vec<(String, String)> = store
            .peers
            .iter()
            .flat_map(|(peer, rt)| {
                rt.state
                    .pending
                    .iter()
                    .map(|p| (peer.clone(), p.id.clone()))
            })
            .collect();
        for (peer, id) in stale {
            store.cancel(&peer, &id);
        }
        // Hints a previous process left in flight: their end event went to that process.
        if store
            .outbox
            .hints
            .peers
            .values()
            .any(|h| h.in_flight.is_some())
        {
            store.reconcile(&mut PassReport::default())?;
            store.outbox.save(&store.dirs)?;
        }
        let now = store.clock.now();
        for h in store.outbox.hints.peers.values() {
            if let Some(f) = &h.in_flight {
                store.hint_started.insert(f.transfer_id.clone(), now);
            }
        }
        store.save_peers()?;
        Ok(store)
    }

    /// Publishes one op batch; a known batch id returns its seq without writing.
    pub fn push_ops(&mut self, batch_id: &str, bytes: &[u8]) -> Result<u64> {
        check_batch_id(batch_id)?;
        if let Some(seq) = self.outbox.seq_of(batch_id) {
            return Ok(seq);
        }
        let max = self.cfg.limits.max_batch_bytes;
        if bytes.len() as u64 > max {
            return Err(GroupError::too_large(format!(
                "a batch may hold at most {max} bytes"
            )));
        }
        let daemon_up = self.guard_publish()?;
        let seq = self
            .outbox
            .push(&self.dirs, batch_id, bytes, &self.cfg.limits)?;
        if let Some(why) = self.outbox.prune_error.take() {
            eprintln!("lapis-p2p group: pruning old heads failed: {why}");
            self.note_once(format!("pruning old heads failed: {why}"));
        }
        if let Some(Ok(online)) = daemon_up.then(|| self.online()) {
            let mut report = PassReport::default();
            if let Err(e) = self.send_hints(&online, &mut report) {
                self.last_error = Some(e);
            }
        }
        Ok(seq)
    }

    /// Runs one pass, then returns other members' batches after `cursor`, devices by id and
    /// seqs ascending. A daemon that is down does not stop local results.
    pub fn pull_ops(&mut self, cursor: Option<&str>) -> Result<PullResult> {
        let mut next = Cursor::decode(cursor)?;
        if let Err(e) = self.pass() {
            if e.code != GroupErrorCode::DaemonUnavailable {
                return Err(e);
            }
        }
        let max = self.cfg.limits.max_pull_batches;
        let (mut batches, mut more) = (Vec::new(), false);
        for id in self.members.ids() {
            let inbox = self.dirs.inbox(&id);
            let mut ops: Vec<(u64, String)> = names(&inbox)?
                .iter()
                .filter_map(|n| parse_op_name(n))
                .filter(|(seq, _)| *seq > next.last(&id))
                .collect();
            ops.sort();
            for (seq, batch_id) in ops {
                if batches.len() >= max {
                    more = true;
                    break;
                }
                let path = inbox.join(super::ids::op_name(seq, &batch_id));
                let bytes = read_capped(&path, self.cfg.limits.max_batch_bytes)?;
                next.heads.insert(id.clone(), seq);
                batches.push(OpBatch {
                    device_id: id.clone(),
                    seq,
                    batch_id,
                    bytes,
                });
            }
        }
        Ok(PullResult {
            batches,
            cursor: next.encode(),
            more,
        })
    }

    /// Checks the share is closed, drains events, scans the mailbox, admits ops, sends due
    /// hints and drives every member, within the per-pass bounds. Never blocks on the network.
    pub fn pass(&mut self) -> Result<PassReport> {
        let mut report = PassReport::default();
        self.last_error = None;
        // Before anything is sent or pulled, and before the events are taken off the queue.
        self.guard_share()?;
        let events = self.drain_events();
        if self.lost {
            return Err(GroupError::daemon_unavailable(
                "the daemon events connection was lost",
            ));
        }
        let list = peers_list(&*self.daemon)?;
        self.refresh_members(&list)?;
        let online = super::driver::online_of(&list);
        for event in &events {
            self.on_event(event, &mut report)?;
        }
        let hint_ids = std::mem::take(&mut self.event_hints);
        if let Err(e) = self.learn_mailbox(&hint_ids) {
            self.note(e)?;
        }
        self.scan(&mut report)?;
        self.admit_ops(&mut report)?;
        self.send_hints(&online, &mut report)?;
        self.drive(&online, &mut report)?;
        self.save_peers()?;
        Ok(report)
    }
}
