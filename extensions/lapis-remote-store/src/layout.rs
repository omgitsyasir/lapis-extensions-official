//! Object keys of the bucket layout, relative to the operator root:
//! `lapis/v1/{format.json, devices/, ops/, blobs/}`.

use crate::config::validate_id;

pub const PREFIX: &str = "lapis/v1/";

/// The plaintext format marker.
pub fn format_key() -> &'static str {
    "lapis/v1/format.json"
}

/// Keys of one remote; encrypted objects end in `.json.enc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub encrypted: bool,
}

impl Layout {
    pub fn ext(&self) -> &'static str {
        if self.encrypted {
            ".json.enc"
        } else {
            ".json"
        }
    }

    pub fn devices_dir(&self) -> &'static str {
        "lapis/v1/devices/"
    }

    pub fn device_key(&self, id: &str) -> String {
        format!("{PREFIX}devices/{id}{}", self.ext())
    }

    pub fn ops_dir(&self, dev: &str) -> String {
        format!("{PREFIX}ops/{dev}/")
    }

    pub fn op_key(&self, dev: &str, seq: u64, batch_id: &str) -> String {
        format!("{}{seq:020}-{batch_id}{}", self.ops_dir(dev), self.ext())
    }

    /// An exclusive `start_after` that skips every op with seq <= `last_seq`.
    pub fn ops_start_after(&self, dev: &str, last_seq: u64) -> String {
        format!("{}{:020}", self.ops_dir(dev), last_seq.saturating_add(1))
    }

    /// `lapis/v1/blobs/<name[0..2]>/<name>`; `name` is 64 lowercase hex.
    pub fn blob_key(&self, name: &str) -> String {
        let shard = name.get(..2).unwrap_or("00");
        format!("{PREFIX}blobs/{shard}/{name}")
    }
}

/// `(seq, batchId)` of an op file name, or `None` for anything else.
pub fn parse_op_file(file_name: &str, encrypted: bool) -> Option<(u64, String)> {
    let stem = file_name.strip_suffix(Layout { encrypted }.ext())?;
    let (seq, batch_id) = stem.split_at_checked(20)?;
    let batch_id = batch_id.strip_prefix('-')?;
    if !seq.bytes().all(|b| b.is_ascii_digit()) || validate_id("batch", batch_id).is_err() {
        return None;
    }
    Some((seq.parse().ok()?, batch_id.to_owned()))
}

/// The device id of a device record file name.
pub fn parse_device_file(file_name: &str, encrypted: bool) -> Option<String> {
    let id = file_name.strip_suffix(Layout { encrypted }.ext())?;
    validate_id("device", id).ok()?;
    Some(id.to_owned())
}

/// 64 lowercase hex characters.
pub fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Layout = Layout { encrypted: false };
    const ENC: Layout = Layout { encrypted: true };

    #[test]
    fn key_formats() {
        assert_eq!(format_key(), "lapis/v1/format.json");
        assert_eq!(PLAIN.device_key("a"), "lapis/v1/devices/a.json");
        assert_eq!(ENC.device_key("a"), "lapis/v1/devices/a.json.enc");
        assert_eq!(PLAIN.ops_dir("a"), "lapis/v1/ops/a/");
        assert_eq!(
            ENC.op_key("a", 7, "b1"),
            "lapis/v1/ops/a/00000000000000000007-b1.json.enc"
        );
        let h = "ab".repeat(32);
        assert_eq!(PLAIN.blob_key(&h), format!("lapis/v1/blobs/ab/{h}"));
    }

    #[test]
    fn parse_round_trip_and_rejects() {
        for layout in [PLAIN, ENC] {
            let key = layout.op_key("d", 42, "batch-1");
            let name = key.rsplit('/').next().unwrap();
            assert_eq!(
                parse_op_file(name, layout.encrypted),
                Some((42, "batch-1".to_owned()))
            );
            let dev = layout.device_key("dev_1");
            let name = dev.rsplit('/').next().unwrap();
            assert_eq!(
                parse_device_file(name, layout.encrypted).as_deref(),
                Some("dev_1")
            );
        }
        assert_eq!(parse_op_file("00000000000000000001-b.json", true), None);
        assert_eq!(
            parse_op_file("00000000000000000001-b.json.enc", false),
            None
        );
        assert_eq!(parse_op_file("0001-b.json", false), None);
        assert_eq!(parse_op_file("0000000000000000000x-b.json", false), None);
        assert_eq!(parse_op_file("00000000000000000001-.json", false), None);
        assert_eq!(parse_device_file("a b.json", false), None);
    }

    #[test]
    fn start_after_ordering() {
        for n in [0, 1, 9, 99, 12345] {
            let low = PLAIN.op_key("d", n, "zz");
            let start = PLAIN.ops_start_after("d", n);
            let high = PLAIN.op_key("d", n + 1, "0");
            assert!(low < start && start < high, "{n}");
        }
    }

    #[test]
    fn hashes() {
        assert!(is_hash(&"0f".repeat(32)));
        assert!(!is_hash(&"0F".repeat(32)));
        assert!(!is_hash("abc"));
    }
}
