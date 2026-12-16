//! The data folder `<dataDir>/group/` and the JSON files of the share.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ids::{blob_rel, op_name, seq_file, valid_batch_id, valid_engine_device_id, valid_hash};
use super::{GroupError, Result, INDEX_PAGE};

/// Most hashes in one blob-index delta.
pub const DELTA_HASHES: usize = 4096;

/// Paths of the group data folder.
#[derive(Debug, Clone)]
pub struct GroupDirs {
    pub root: PathBuf,
}

impl GroupDirs {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("group"),
        }
    }
    pub fn share(&self) -> PathBuf {
        self.root.join("share")
    }
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
    pub fn outbox(&self) -> PathBuf {
        self.root.join("outbox.json")
    }
    pub fn hints(&self, peer: &str) -> PathBuf {
        self.root.join("hints").join(peer)
    }
    pub fn peer(&self, peer: &str) -> PathBuf {
        self.root.join("peers").join(peer)
    }
    pub fn peer_state(&self, peer: &str) -> PathBuf {
        self.peer(peer).join("state.json")
    }
    pub fn peer_head(&self, peer: &str) -> PathBuf {
        self.peer(peer).join("head.json")
    }
    pub fn peer_index(&self, peer: &str, page: u64) -> PathBuf {
        self.peer(peer).join("index").join(seq_file(page))
    }
    pub fn peer_blobs_idx(&self, peer: &str) -> PathBuf {
        self.peer(peer).join("blobs.idx")
    }
    pub fn inbox(&self, peer: &str) -> PathBuf {
        self.peer(peer).join("inbox")
    }
    /// `kind` is `heads`, `index`, `blobidx` or `ops`.
    pub fn incoming(&self, peer: &str, kind: &str) -> PathBuf {
        self.peer(peer).join("incoming").join(kind)
    }
    pub fn blob_incoming(&self, hash: &str) -> PathBuf {
        self.root.join("blob-incoming").join(hash)
    }
    /// A share file from its path relative to the share root.
    pub fn share_file(&self, rel: &str) -> PathBuf {
        rel.split('/').fold(self.share(), |p, seg| p.join(seg))
    }
}

/// Share-relative paths.
pub fn rel_head(seq: u64) -> String {
    format!("heads/{}", seq_file(seq))
}
pub fn rel_index(page: u64) -> String {
    format!("index/{}", seq_file(page))
}
pub fn rel_op(seq: u64, batch_id: &str) -> String {
    format!("ops/{}", op_name(seq, batch_id))
}
pub fn rel_blobidx(n: u64) -> String {
    format!("blobidx/{}", seq_file(n))
}
pub fn rel_blob(hash: &str) -> String {
    blob_rel(hash)
}

/// One op batch as a head or index page lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpEntry {
    pub seq: u64,
    pub batch_id: String,
    pub size: u64,
    pub blake3: String,
}

/// `heads/<seq:020>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Head {
    pub v: u32,
    pub device_id: String,
    pub seq: u64,
    pub created_at_ms: u64,
    pub pages: u64,
    pub ops: Vec<OpEntry>,
    pub blob_index: u64,
    /// The engine device id of the publishing device (absent in heads of 02a builds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_device_id: Option<String>,
}

impl Head {
    /// `engineDeviceId` when it is a valid lowercase UUID; an invalid value counts as absent.
    pub fn engine_id(&self) -> Option<&str> {
        self.engine_device_id
            .as_deref()
            .filter(|s| valid_engine_device_id(s))
    }
}

/// `index/<page:020>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexPage {
    pub v: u32,
    pub device_id: String,
    pub page: u64,
    pub ops: Vec<OpEntry>,
}

/// `blobidx/<n:020>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobIndexDelta {
    pub v: u32,
    pub device_id: String,
    pub n: u64,
    pub hashes: Vec<String>,
}

/// The content of a hint file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hint {
    pub v: u32,
    pub device_id: String,
    pub seq: u64,
}

fn bad(what: &str, why: impl std::fmt::Display) -> GroupError {
    GroupError::integrity(format!("{what}: {why}"))
}

fn parse<T: serde::de::DeserializeOwned>(what: &str, bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|e| bad(what, e))
}

/// Entries for consecutive seqs from `first`, each well formed.
fn check_entries(what: &str, ops: &[OpEntry], first: u64) -> Result<()> {
    for (i, op) in ops.iter().enumerate() {
        if op.seq != first + i as u64 {
            return Err(bad(what, "op seqs are not contiguous"));
        }
        if !valid_batch_id(&op.batch_id) || !valid_hash(&op.blake3) {
            return Err(bad(what, "malformed op entry"));
        }
    }
    Ok(())
}

/// Parses and checks a peer's head: version, device, seq, page count, a contiguous tail and a
/// blob index not below `min_blob_index`.
pub fn verify_head(bytes: &[u8], peer: &str, seq: u64, min_blob_index: u64) -> Result<Head> {
    let what = "head";
    let head: Head = parse(what, bytes)?;
    if head.v != 1 || head.device_id != peer || head.seq != seq {
        return Err(bad(what, "wrong version, device or seq"));
    }
    if head.pages != seq / INDEX_PAGE || head.ops.len() as u64 != seq % INDEX_PAGE {
        return Err(bad(what, "pages and ops do not match the seq"));
    }
    check_entries(what, &head.ops, head.pages * INDEX_PAGE + 1)?;
    if head.blob_index < min_blob_index {
        return Err(bad(what, "the blob index went backwards"));
    }
    Ok(head)
}

/// Parses and checks a full index page.
pub fn verify_page(bytes: &[u8], peer: &str, page: u64) -> Result<IndexPage> {
    let what = "index page";
    let p: IndexPage = parse(what, bytes)?;
    if p.v != 1 || p.device_id != peer || p.page != page || p.ops.len() as u64 != INDEX_PAGE {
        return Err(bad(what, "wrong version, device, page or size"));
    }
    check_entries(what, &p.ops, page * INDEX_PAGE + 1)?;
    Ok(p)
}

/// Parses and checks a blob-index delta.
pub fn verify_delta(bytes: &[u8], peer: &str, n: u64) -> Result<BlobIndexDelta> {
    let what = "blob index";
    let d: BlobIndexDelta = parse(what, bytes)?;
    if d.v != 1 || d.device_id != peer || d.n != n || d.hashes.len() > DELTA_HASHES {
        return Err(bad(what, "wrong version, device, number or size"));
    }
    if !d.hashes.iter().all(|h| valid_hash(h)) {
        return Err(bad(what, "malformed hash"));
    }
    Ok(d)
}

/// Serializes compactly (a failure is an I/O error, which cannot happen for these types).
pub fn to_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| GroupError::io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: &str = "DEVA-AAAA";

    fn entry(seq: u64) -> OpEntry {
        OpEntry {
            seq,
            batch_id: format!("b{seq}"),
            size: 1,
            blake3: "a".repeat(64),
        }
    }

    fn head(seq: u64, ops: Vec<OpEntry>, blob_index: u64) -> Vec<u8> {
        let h = Head {
            v: 1,
            device_id: DEV.into(),
            seq,
            created_at_ms: 1,
            pages: seq / INDEX_PAGE,
            ops,
            blob_index,
            engine_device_id: None,
        };
        to_bytes(&h).unwrap()
    }

    #[test]
    fn heads_verify() {
        let ok = head(3, (1..=3).map(entry).collect(), 2);
        assert_eq!(verify_head(&ok, DEV, 3, 2).unwrap().ops.len(), 3);
        assert!(verify_head(&ok, "DEVB-BBBB", 3, 0).is_err(), "device");
        assert!(verify_head(&ok, DEV, 4, 0).is_err(), "seq");
        assert!(verify_head(&ok, DEV, 3, 3).is_err(), "blob index decreased");
        let gap = head(3, vec![entry(1), entry(3), entry(4)], 0);
        assert!(verify_head(&gap, DEV, 3, 0).is_err(), "not contiguous");
        let short = head(3, vec![entry(1)], 0);
        assert!(verify_head(&short, DEV, 3, 0).is_err(), "tail size");
        let full = head(INDEX_PAGE + 1, vec![entry(INDEX_PAGE + 1)], 0);
        assert!(verify_head(&full, DEV, INDEX_PAGE + 1, 0).is_ok());
        assert!(verify_head(b"{", DEV, 1, 0).is_err());
        let mut h: Head = serde_json::from_slice(&ok).unwrap();
        assert_eq!(h.engine_id(), None);
        h.engine_device_id = Some("NOT-A-UUID".into());
        let odd = to_bytes(&h).unwrap();
        assert_eq!(verify_head(&odd, DEV, 3, 0).unwrap().engine_id(), None);
    }

    #[test]
    fn pages_and_deltas_verify() {
        let page = IndexPage {
            v: 1,
            device_id: DEV.into(),
            page: 1,
            ops: (INDEX_PAGE + 1..=2 * INDEX_PAGE).map(entry).collect(),
        };
        let bytes = to_bytes(&page).unwrap();
        assert!(verify_page(&bytes, DEV, 1).is_ok());
        assert!(verify_page(&bytes, DEV, 0).is_err());
        let delta = BlobIndexDelta {
            v: 1,
            device_id: DEV.into(),
            n: 1,
            hashes: vec!["b".repeat(64)],
        };
        let bytes = to_bytes(&delta).unwrap();
        assert!(verify_delta(&bytes, DEV, 1).is_ok());
        assert!(verify_delta(&bytes, DEV, 2).is_err());
    }

    #[test]
    fn paths() {
        let dirs = GroupDirs::new(Path::new("/data"));
        assert_eq!(rel_head(2), "heads/00000000000000000002.json");
        assert_eq!(rel_op(1, "b"), "ops/00000000000000000001-b.json");
        assert!(dirs
            .share_file("heads/x.json")
            .ends_with("share/heads/x.json"));
    }
}
