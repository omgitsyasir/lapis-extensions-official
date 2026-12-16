//! Verifying and admitting pulled files: heads and index pages into the peer's local copy,
//! blob-index deltas into `blobs.idx`, ops (in seq order) into the inbox, and blobs into
//! this device's own share.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;

use super::engine;
use super::fsx::{blake3_file, names, read_capped, remove_quiet, replace_atomic};
use super::ids::{op_name, parse_op_name};
use super::layout::{verify_delta, verify_head, verify_page, GroupDirs, Head, OpEntry};
use super::peer_state::{PeerState, PullKind};
use super::store::{now_ms, GroupStore, PassReport};
use super::{GroupError, Result, INDEX_PAGE};

/// A member's cursor plus the op entries known locally.
#[derive(Debug, Clone)]
pub struct PeerRt {
    pub state: PeerState,
    pub head: Option<Head>,
    pub pages: BTreeMap<u64, Vec<OpEntry>>,
}

impl PeerRt {
    /// Loads the state, the local head and the index pages still needed.
    pub fn load(dirs: &GroupDirs, id: &str) -> Result<PeerRt> {
        let mut state = PeerState::load(dirs, id)?;
        // head.json and the inbox may be ahead of state.json after a crash.
        let head = match fs::read(dirs.peer_head(id)) {
            Ok(bytes) => {
                let seq = serde_json::from_slice::<Head>(&bytes).map_or(0, |h| h.seq);
                let head = verify_head(&bytes, id, seq, 0)?;
                if head.seq >= state.known_head {
                    state.known_head = head.seq;
                    state.pages = head.pages;
                    state.head_blob_index = head.blob_index;
                }
                Some(head).filter(|h| h.seq == state.known_head)
            }
            Err(_) => None,
        };
        let inbox: std::collections::BTreeSet<u64> = names(&dirs.inbox(id))?
            .iter()
            .filter_map(|n| parse_op_name(n).map(|(seq, _)| seq))
            .collect();
        while inbox.contains(&(state.fetched_seq + 1)) {
            state.fetched_seq += 1;
        }
        let mut rt = PeerRt {
            state,
            head,
            pages: BTreeMap::new(),
        };
        for page in rt.state.fetched_seq / INDEX_PAGE..rt.state.pages {
            if let Ok(bytes) = fs::read(dirs.peer_index(id, page)) {
                rt.pages.insert(page, verify_page(&bytes, id, page)?.ops);
            }
        }
        rt.state.arrived = names(&dirs.incoming(id, "ops"))?
            .iter()
            .filter_map(|n| parse_op_name(n))
            .map(|(seq, _)| seq)
            .filter(|seq| *seq > rt.state.fetched_seq)
            .collect();
        Ok(rt)
    }

    /// The entry of op `seq`, when the local head or index pages list it.
    pub fn entry(&self, seq: u64) -> Option<OpEntry> {
        if seq == 0 || seq > self.state.known_head {
            return None;
        }
        let page = (seq - 1) / INDEX_PAGE;
        let i = usize::try_from((seq - 1) % INDEX_PAGE).ok()?;
        if page >= self.state.pages {
            self.head.as_ref()?.ops.get(i).cloned()
        } else {
            self.pages.get(&page)?.get(i).cloned()
        }
    }
}

impl GroupStore {
    fn incoming_file(&self, peer: &str, kind: &PullKind) -> std::path::PathBuf {
        match kind {
            PullKind::Blob { hash } => self.dirs.blob_incoming(hash).join(hash),
            _ => self
                .dirs
                .incoming(peer, kind.incoming_kind().unwrap_or("ops"))
                .join(kind.basename()),
        }
    }

    /// Removes what a cancelled or failed pull may have left.
    pub(crate) fn discard(&self, peer: &str, kind: &PullKind) {
        match kind {
            PullKind::Blob { hash } => {
                let _ = fs::remove_dir_all(self.dirs.blob_incoming(hash));
            }
            _ => remove_quiet(&self.incoming_file(peer, kind)),
        }
    }

    /// Verifies and admits a completed pull. A bad file is dropped and noted.
    pub(crate) fn admit_file(
        &mut self,
        peer: &str,
        kind: &PullKind,
        report: &mut PassReport,
    ) -> Result<()> {
        let path = self.incoming_file(peer, kind);
        let admitted = self.admit_inner(peer, kind, &path, report);
        if !matches!(kind, PullKind::Op { .. }) {
            remove_quiet(&path);
        }
        if let PullKind::Blob { hash } = kind {
            let _ = fs::remove_dir_all(self.dirs.blob_incoming(hash));
        }
        match admitted {
            Ok(()) => {
                if let Some(rt) = self.peers.get_mut(peer) {
                    rt.state.last_pull_at_ms = Some(now_ms());
                }
                Ok(())
            }
            Err(e) => {
                if let (PullKind::Head { seq }, Some(rt)) = (kind, self.peers.get_mut(peer)) {
                    // Treat a bad head like a pruned one: fall back to the other hints.
                    rt.state.drop_hint(*seq);
                }
                if let PullKind::Blob { hash } = kind {
                    self.blob_failures.insert(hash.clone(), e.message.clone());
                }
                self.note(e)
            }
        }
    }

    fn admit_inner(
        &mut self,
        peer: &str,
        kind: &PullKind,
        path: &std::path::Path,
        report: &mut PassReport,
    ) -> Result<()> {
        let limits = self.cfg.limits;
        let dirs = self.dirs.clone();
        let Some(rt) = self.peers.get_mut(peer) else {
            return Ok(());
        };
        match kind {
            PullKind::Head { seq } => {
                let bytes = read_capped(path, limits.max_meta_bytes)?;
                let head = verify_head(&bytes, peer, *seq, rt.state.head_blob_index)?;
                if *seq > rt.state.known_head {
                    replace_atomic(&dirs.tmp(), &dirs.peer_head(peer), &bytes)?;
                    rt.state.known_head = *seq;
                    rt.state.pages = head.pages;
                    rt.state.head_blob_index = head.blob_index;
                    rt.state.engine_device_id = head.engine_id().map(str::to_owned);
                    rt.head = Some(head);
                    rt.state.settle_hints();
                }
            }
            PullKind::Index { page } => {
                let bytes = read_capped(path, limits.max_meta_bytes)?;
                let p = verify_page(&bytes, peer, *page)?;
                replace_atomic(&dirs.tmp(), &dirs.peer_index(peer, *page), &bytes)?;
                rt.pages.insert(*page, p.ops);
            }
            PullKind::BlobIdx { n } => {
                let bytes = read_capped(path, limits.max_meta_bytes)?;
                let delta = verify_delta(&bytes, peer, *n)?;
                if *n == rt.state.blob_index_fetched + 1 {
                    let mut text = String::new();
                    for h in &delta.hashes {
                        text.push_str(h);
                        text.push('\n');
                    }
                    let mut file = OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(dirs.peer_blobs_idx(peer))?;
                    file.write_all(text.as_bytes())?;
                    file.sync_all()?;
                    rt.state.blob_index_fetched = *n;
                }
            }
            PullKind::Op { seq, .. } => {
                rt.state.arrived.insert(*seq);
            }
            PullKind::Blob { hash } => {
                let (got, _) = blake3_file(path, limits.max_blob_bytes)?;
                if got != *hash {
                    return Err(GroupError::integrity(format!(
                        "blob {hash} from {peer} hashes to {got}"
                    )));
                }
                self.outbox.admit_blob(&dirs, hash, path)?;
                report.blobs_admitted += 1;
            }
        }
        Ok(())
    }

    /// Moves arrived ops into the inbox in seq order, at most `max_ops_per_pass` per pass.
    pub(crate) fn admit_ops(&mut self, report: &mut PassReport) -> Result<()> {
        let limits = self.cfg.limits;
        let dirs = self.dirs.clone();
        for (peer, rt) in self.peers.iter_mut() {
            let room = limits.max_ops_per_pass.saturating_sub(report.ops_admitted);
            for seq in engine::admissible(&rt.state, room) {
                let Some(entry) = rt.entry(seq) else {
                    rt.state.arrived.remove(&seq);
                    break;
                };
                let name = op_name(seq, &entry.batch_id);
                let path = dirs.incoming(peer, "ops").join(&name);
                let ok = matches!(
                    blake3_file(&path, limits.max_batch_bytes),
                    Ok((hash, size)) if hash == entry.blake3 && size == entry.size
                );
                if !ok {
                    remove_quiet(&path);
                    rt.state.arrived.remove(&seq);
                    self.last_error = Some(GroupError::integrity(format!(
                        "op {seq} from {peer} does not match its entry"
                    )));
                    break;
                }
                fs::create_dir_all(dirs.inbox(peer))?;
                fs::rename(&path, dirs.inbox(peer).join(&name))?;
                engine::admitted(&mut rt.state, seq);
                report.ops_admitted += 1;
            }
        }
        Ok(())
    }

    /// Hashes of `peer`'s published blob index (as fetched so far).
    pub(crate) fn peer_blobs(&self, peer: &str) -> Vec<String> {
        fs::read_to_string(self.dirs.peer_blobs_idx(peer))
            .map(|t| t.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }
}
