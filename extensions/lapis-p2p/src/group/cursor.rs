//! The consumer cursor of `pull_ops`: opaque compact JSON
//! `{"v":1,"heads":{"<deviceId>":<lastSeq>}}`, at most 64 KiB.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::ids::valid_device_id;
use super::{GroupError, Result};

const MAX_LEN: usize = 65536;

/// The last seq returned per device.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cursor {
    pub heads: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    v: u32,
    heads: BTreeMap<String, u64>,
}

impl Cursor {
    pub fn encode(&self) -> String {
        let wire = Wire {
            v: 1,
            heads: self.heads.clone(),
        };
        serde_json::to_string(&wire).unwrap_or_default()
    }

    /// `None` or `""` is the start; anything malformed is `group.bad-request`.
    pub fn decode(text: Option<&str>) -> Result<Cursor> {
        let text = match text {
            None | Some("") => return Ok(Cursor::default()),
            Some(t) => t,
        };
        let bad = || GroupError::bad_request("cursor is not valid");
        if text.len() > MAX_LEN {
            return Err(bad());
        }
        let wire: Wire = serde_json::from_str(text).map_err(|_| bad())?;
        if wire.v != 1 || wire.heads.keys().any(|d| !valid_device_id(d)) {
            return Err(bad());
        }
        Ok(Cursor { heads: wire.heads })
    }

    /// Moves `device` to `seq` unless it is already past it.
    pub fn advance(&mut self, device: &str, seq: u64) {
        let at = self.heads.entry(device.to_owned()).or_insert(0);
        *at = (*at).max(seq);
    }

    /// The last seq returned for `device` (0 if none).
    pub fn last(&self, device: &str) -> u64 {
        self.heads.get(device).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_determinism() {
        let mut c = Cursor::default();
        c.heads.insert("DEVB-BBBB".into(), 3);
        c.heads.insert("DEVA-AAAA".into(), 9);
        let text = c.encode();
        assert_eq!(text, r#"{"v":1,"heads":{"DEVA-AAAA":9,"DEVB-BBBB":3}}"#);
        assert_eq!(Cursor::decode(Some(&text)).unwrap(), c);
        assert_eq!(c.last("DEVA-AAAA"), 9);
        assert_eq!(c.last("DEVC-CCCC"), 0);
    }

    #[test]
    fn advance_never_goes_back() {
        let mut c = Cursor::default();
        c.advance("DEVA-AAAA", 3);
        c.advance("DEVA-AAAA", 2);
        c.advance("DEVB-BBBB", 1);
        assert_eq!((c.last("DEVA-AAAA"), c.last("DEVB-BBBB")), (3, 1));
    }

    #[test]
    fn empty_garbage_and_limits() {
        assert_eq!(Cursor::decode(None).unwrap(), Cursor::default());
        assert_eq!(Cursor::decode(Some("")).unwrap(), Cursor::default());
        for bad in [
            "garbage",
            r#"{"v":2,"heads":{}}"#,
            r#"{"v":1,"heads":{"lower":1}}"#,
            r#"{"v":1,"heads":{"DEVA-AAAA":-1}}"#,
            r#"{"v":1}"#,
        ] {
            let err = Cursor::decode(Some(bad)).unwrap_err();
            assert_eq!(err.code, super::super::GroupErrorCode::BadRequest, "{bad}");
        }
        let long = format!(r#"{{"v":1,"heads":{{}},"x":"{}"}}"#, "a".repeat(MAX_LEN));
        assert!(Cursor::decode(Some(&long)).is_err());
    }
}
