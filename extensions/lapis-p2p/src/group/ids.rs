//! Validators and file-name helpers. Rejected input is `group.bad-request`.

use super::{GroupError, Result, HINT_PREFIX};

/// A daemon device id: 1 to 80 of `A-Z`, `2-7`, `0-9` and `-`, not starting or ending in `-`.
pub fn valid_device_id(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=80).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'-')
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// A batch id: 1 to 64 of `A-Z a-z 0-9 _ -` (as `lapis-remote-store`).
pub fn valid_batch_id(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A BLAKE3 hash: 64 lowercase hex digits.
pub fn valid_hash(s: &str) -> bool {
    crate::share::is_hex64(s)
}

/// An engine device id: a lowercase UUID (36 chars, hex digits and dashes at 8, 13, 18, 23).
pub fn valid_engine_device_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// A lapis-p2p share name (a DNS label).
pub fn valid_share_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=63).contains(&b.len())
        && b.iter()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// Fails with `group.bad-request` unless `ok`.
pub fn require(ok: bool, what: &str, value: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GroupError::bad_request(format!(
            "invalid {what}: {value:?}"
        )))
    }
}

pub fn check_device_id(s: &str) -> Result<()> {
    require(valid_device_id(s), "device id", s)
}

pub fn check_batch_id(s: &str) -> Result<()> {
    require(valid_batch_id(s), "batch id", s)
}

pub fn check_hash(s: &str) -> Result<()> {
    require(valid_hash(s), "blob hash", s)
}

/// `<seq:020>`.
pub fn seq_name(seq: u64) -> String {
    format!("{seq:020}")
}

/// `<seq:020>.json`.
pub fn seq_file(seq: u64) -> String {
    format!("{seq:020}.json")
}

/// `<seq:020>-<batchId>.json`.
pub fn op_name(seq: u64, batch_id: &str) -> String {
    format!("{seq:020}-{batch_id}.json")
}

/// Reads `<seq:020>-<batchId>.json`.
pub fn parse_op_name(name: &str) -> Option<(u64, String)> {
    let stem = name.strip_suffix(".json")?;
    let (digits, batch) = (stem.get(..20)?, stem.get(20..)?);
    let batch = batch.strip_prefix('-')?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) || !valid_batch_id(batch) {
        return None;
    }
    Some((digits.parse().ok()?, batch.to_owned()))
}

/// Reads `<n:020>.json`.
pub fn parse_seq_file(name: &str) -> Option<u64> {
    let digits = name.strip_suffix(".json")?;
    if digits.len() != 20 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `blobs/<hash[0..2]>/<hash>`.
pub fn blob_rel(hash: &str) -> String {
    format!("blobs/{}/{hash}", &hash[..2.min(hash.len())])
}

/// `lapis-sync-<deviceId>-<seq>.json`.
pub fn hint_name(device_id: &str, seq: u64) -> String {
    format!("{HINT_PREFIX}{device_id}-{seq}.json")
}

/// Reads `lapis-sync-<deviceId>-<seq>.json`; the stem splits at its last `-`.
pub fn parse_hint_name(name: &str) -> Option<(String, u64)> {
    let stem = name.strip_prefix(HINT_PREFIX)?.strip_suffix(".json")?;
    let (device, seq) = stem.rsplit_once('-')?;
    let digits_ok = (1..=20).contains(&seq.len()) && seq.bytes().all(|b| b.is_ascii_digit());
    if !digits_ok || !valid_device_id(device) {
        return None;
    }
    let seq: u64 = seq.parse().ok()?;
    (seq > 0).then(|| (device.to_owned(), seq))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_ids() {
        assert!(valid_device_id("DEVA-AAAA"));
        assert!(valid_device_id("ABCDEF2-345"));
        for bad in ["", "-AB", "AB-", "ab", "A B", &"A".repeat(81)] {
            assert!(!valid_device_id(bad), "{bad}");
        }
    }

    #[test]
    fn batch_ids_hashes_and_share_names() {
        assert!(valid_batch_id("b_1-X"));
        assert!(!valid_batch_id("") && !valid_batch_id("a.b") && !valid_batch_id(&"a".repeat(65)));
        assert!(valid_hash(&"a".repeat(64)) && !valid_hash(&"A".repeat(64)));
        assert!(valid_share_name(super::super::SHARE_NAME));
        assert!(!valid_share_name(&"a".repeat(64)));
        assert!(check_batch_id("a/b").is_err());
    }

    #[test]
    fn engine_device_ids() {
        assert!(valid_engine_device_id(
            "9e2a0000-0000-4000-8000-000000000001"
        ));
        for bad in [
            "",
            "9E2A0000-0000-4000-8000-000000000001",
            "9e2a0000-0000-4000-8000-00000000000",
            "9e2a0000x0000-4000-8000-000000000001",
            "9e2a0000-0000-4000-8000-00000000000g",
        ] {
            assert!(!valid_engine_device_id(bad), "{bad}");
        }
    }

    #[test]
    fn op_names_round_trip() {
        let name = op_name(42, "batch-1");
        assert_eq!(name, "00000000000000000042-batch-1.json");
        assert_eq!(parse_op_name(&name), Some((42, "batch-1".into())));
        assert_eq!(parse_op_name("42-b.json"), None);
        assert_eq!(parse_op_name("00000000000000000042-.json"), None);
        assert_eq!(parse_seq_file(&seq_file(7)), Some(7));
        assert_eq!(parse_seq_file("7.json"), None);
        assert_eq!(seq_name(3), "00000000000000000003");
    }

    #[test]
    fn hint_names_round_trip() {
        let name = hint_name("DEVA-AAAA-BB", 12);
        assert_eq!(name, "lapis-sync-DEVA-AAAA-BB-12.json");
        assert_eq!(parse_hint_name(&name), Some(("DEVA-AAAA-BB".into(), 12)));
        for bad in [
            "lapis-sync-DEVA-0.json",
            "lapis-sync-deva-1.json",
            "lapis-sync-DEVA-.json",
            "lapis-sync-DEVA-1.txt",
            "lapis-sync-1.json",
            "other-DEVA-1.json",
            "lapis-sync-DEVA-123456789012345678901.json",
        ] {
            assert_eq!(parse_hint_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn blob_paths() {
        let h = "ab".repeat(32);
        assert_eq!(blob_rel(&h), format!("blobs/ab/{h}"));
    }
}
