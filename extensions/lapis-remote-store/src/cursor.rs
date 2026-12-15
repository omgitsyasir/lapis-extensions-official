//! The opaque pull cursor: base64url (no padding) of
//! `{"v":1,"heads":{"<deviceId>":<lastSeq>}}`.

use std::collections::BTreeMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::config::validate_id;
use crate::{Result, StoreError};

const MAX_LEN: usize = 65536;

/// The last pulled seq per device.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub heads: BTreeMap<String, u64>,
}

#[derive(Serialize, Deserialize)]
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
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&wire).unwrap_or_default())
    }

    /// `None` or `""` is the start; anything malformed is `store.bad-request`.
    pub fn decode(text: Option<&str>) -> Result<Cursor> {
        let text = match text {
            None | Some("") => return Ok(Cursor::default()),
            Some(t) => t,
        };
        let bad = || StoreError::bad_request("cursor is not valid");
        if text.len() > MAX_LEN {
            return Err(bad());
        }
        let bytes = URL_SAFE_NO_PAD.decode(text).map_err(|_| bad())?;
        let wire: Wire = serde_json::from_slice(&bytes).map_err(|_| bad())?;
        if wire.v != 1 || wire.heads.keys().any(|d| validate_id("device", d).is_err()) {
            return Err(bad());
        }
        Ok(Cursor { heads: wire.heads })
    }

    /// The last seq pulled from `dev` (0 if none).
    pub fn last(&self, dev: &str) -> u64 {
        self.heads.get(dev).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_determinism() {
        let mut c = Cursor::default();
        c.heads.insert("b".into(), 3);
        c.heads.insert("a".into(), 9);
        let text = c.encode();
        assert_eq!(Cursor::decode(Some(&text)).unwrap(), c);
        let mut d = Cursor::default();
        d.heads.insert("a".into(), 9);
        d.heads.insert("b".into(), 3);
        assert_eq!(d.encode(), text);
        assert_eq!(c.last("a"), 9);
        assert_eq!(c.last("zz"), 0);
    }

    #[test]
    fn empty_and_garbage() {
        assert_eq!(Cursor::decode(None).unwrap(), Cursor::default());
        assert_eq!(Cursor::decode(Some("")).unwrap(), Cursor::default());
        let bad = |t: &str| Cursor::decode(Some(t)).unwrap_err().code;
        assert_eq!(bad("!!!"), crate::ErrorCode::BadRequest);
        assert_eq!(
            bad(&URL_SAFE_NO_PAD.encode("{}")),
            crate::ErrorCode::BadRequest
        );
        let v2 = URL_SAFE_NO_PAD.encode(r#"{"v":2,"heads":{}}"#);
        assert_eq!(bad(&v2), crate::ErrorCode::BadRequest);
        let bad_dev = URL_SAFE_NO_PAD.encode(r#"{"v":1,"heads":{"../x":1}}"#);
        assert_eq!(bad(&bad_dev), crate::ErrorCode::BadRequest);
    }
}
