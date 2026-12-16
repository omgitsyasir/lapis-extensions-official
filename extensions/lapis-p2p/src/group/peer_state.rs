//! The per-peer cursor, persisted in `peers/<id>/state.json`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::fsx::{read_capped, replace_atomic};
use super::layout::{rel_blob, rel_blobidx, rel_head, rel_index, rel_op, to_bytes, GroupDirs};
use super::{GroupError, Result, SHARE_NAME};

/// What a pending pull fetches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PullKind {
    Head {
        seq: u64,
    },
    Index {
        page: u64,
    },
    BlobIdx {
        n: u64,
    },
    Op {
        seq: u64,
        #[serde(rename = "batchId")]
        batch_id: String,
    },
    Blob {
        hash: String,
    },
}

impl PullKind {
    /// The path inside the peer's share.
    pub fn rel(&self) -> String {
        match self {
            PullKind::Head { seq } => rel_head(*seq),
            PullKind::Index { page } => rel_index(*page),
            PullKind::BlobIdx { n } => rel_blobidx(*n),
            PullKind::Op { seq, batch_id } => rel_op(*seq, batch_id),
            PullKind::Blob { hash } => rel_blob(hash),
        }
    }

    /// `lapis-sync/<rel>`.
    pub fn share_ref(&self) -> String {
        format!("{SHARE_NAME}/{}", self.rel())
    }

    /// The file name the pull delivers.
    pub fn basename(&self) -> String {
        let rel = self.rel();
        rel.rsplit('/').next().unwrap_or_default().to_owned()
    }

    /// The `incoming/<kind>` folder of a metadata or op pull; `None` for blobs.
    pub fn incoming_kind(&self) -> Option<&'static str> {
        match self {
            PullKind::Head { .. } => Some("heads"),
            PullKind::Index { .. } => Some("index"),
            PullKind::BlobIdx { .. } => Some("blobidx"),
            PullKind::Op { .. } => Some("ops"),
            PullKind::Blob { .. } => None,
        }
    }
}

/// A pull the daemon is working on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPull {
    pub id: String,
    pub kind: PullKind,
    /// Monotonic clock millis of the start or the last progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
}

/// What this device has fetched from one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerState {
    pub v: u32,
    pub device_id: String,
    /// The newest seq a hint announced.
    pub hint_max: u64,
    /// The newest verified head.
    pub known_head: u64,
    /// Full index pages of that head.
    pub pages: u64,
    /// `blobIndex` of that head.
    #[serde(default)]
    pub head_blob_index: u64,
    /// Blob-index deltas fetched (contiguous).
    pub blob_index_fetched: u64,
    /// Ops admitted to the inbox (contiguous).
    pub fetched_seq: u64,
    pub pending: Vec<PendingPull>,
    /// Ops pulled but waiting for a predecessor.
    #[serde(default)]
    pub arrived: BTreeSet<u64>,
    /// Hinted seqs above `known_head` (the newest few), so a head that turns out missing
    /// or bad falls back to the next newest hint instead of dropping them all.
    #[serde(default)]
    pub hints: BTreeSet<u64>,
    /// Wall-clock Unix millis of the last verified file admitted from this member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_pull_at_ms: Option<u64>,
    /// The valid `engineDeviceId` of its newest verified head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_device_id: Option<String>,
}

/// Hinted seqs kept per peer.
const KEEP_HINTS: usize = 16;

impl PeerState {
    pub fn new(device_id: &str) -> Self {
        Self {
            v: 1,
            device_id: device_id.to_owned(),
            hint_max: 0,
            known_head: 0,
            pages: 0,
            head_blob_index: 0,
            blob_index_fetched: 0,
            fetched_seq: 0,
            pending: Vec::new(),
            arrived: BTreeSet::new(),
            hints: BTreeSet::new(),
            last_pull_at_ms: None,
            engine_device_id: None,
        }
    }

    /// Records a hinted seq; `hint_max` is the newest one above `known_head`.
    pub fn note_hint(&mut self, seq: u64) {
        if seq > self.known_head {
            self.hints.insert(seq);
        }
        self.settle_hints();
    }

    /// Forgets a hinted seq whose head was missing or bad.
    pub fn drop_hint(&mut self, seq: u64) {
        self.hints.remove(&seq);
        self.settle_hints();
    }

    /// Drops hints at or below `known_head`, keeps the newest few and recomputes `hint_max`.
    pub fn settle_hints(&mut self) {
        let known = self.known_head;
        self.hints.retain(|s| *s > known);
        while self.hints.len() > KEEP_HINTS {
            self.hints.pop_first();
        }
        self.hint_max = self.hints.last().copied().unwrap_or(known).max(known);
    }

    /// Reads `state.json`; a missing file is a fresh state.
    pub fn load(dirs: &GroupDirs, device_id: &str) -> Result<Self> {
        let path = dirs.peer_state(device_id);
        if !path.exists() {
            return Ok(Self::new(device_id));
        }
        let state: Self = serde_json::from_slice(&read_capped(&path, 16 << 20)?)
            .map_err(|e| GroupError::io(format!("{}: {e}", path.display())))?;
        if state.v != 1 || state.device_id != device_id {
            return Err(GroupError::io(format!("{} is not usable", path.display())));
        }
        Ok(state)
    }

    pub fn save(&self, dirs: &GroupDirs) -> Result<()> {
        replace_atomic(
            &dirs.tmp(),
            &dirs.peer_state(&self.device_id),
            &to_bytes(self)?,
        )
    }

    pub fn is_pending(&self, kind: &PullKind) -> bool {
        self.pending.iter().any(|p| &p.kind == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_kind_tags() {
        let root = tempfile::tempdir().unwrap();
        let dirs = GroupDirs::new(root.path());
        let mut st = PeerState::new("DEVA-AAAA");
        assert_eq!(PeerState::load(&dirs, "DEVA-AAAA").unwrap(), st);
        st.pending.push(PendingPull {
            id: "t1".into(),
            kind: PullKind::Op {
                seq: 3,
                batch_id: "b".into(),
            },
            started_at_ms: Some(5),
        });
        st.arrived.insert(4);
        st.save(&dirs).unwrap();
        assert_eq!(PeerState::load(&dirs, "DEVA-AAAA").unwrap(), st);
        let json = serde_json::to_value(&st).unwrap();
        assert_eq!(
            json["pending"][0]["kind"],
            serde_json::json!({"type":"op","seq":3,"batchId":"b"})
        );
        assert_eq!(json["fetchedSeq"], 0);
        let kind = PullKind::Head { seq: 2 };
        assert_eq!(
            kind.share_ref(),
            "lapis-sync/heads/00000000000000000002.json"
        );
        assert_eq!(kind.basename(), "00000000000000000002.json");
        assert!(PeerState::load(&dirs, "DEVB-BBBB").is_ok());
        // A state file written before 02b (no lastPullAtMs, no engineDeviceId) still loads.
        let old = r#"{"v":1,"deviceId":"DEVC-CCCC","hintMax":0,"knownHead":0,"pages":0,
            "blobIndexFetched":0,"fetchedSeq":0,"pending":[]}"#;
        std::fs::create_dir_all(dirs.peer("DEVC-CCCC")).unwrap();
        std::fs::write(dirs.peer_state("DEVC-CCCC"), old).unwrap();
        let st = PeerState::load(&dirs, "DEVC-CCCC").unwrap();
        assert_eq!((st.last_pull_at_ms, st.engine_device_id), (None, None));
    }
}
