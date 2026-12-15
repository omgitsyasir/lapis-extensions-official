//! The plaintext `lapis/v1/format.json`: layout version, encryption mode, KDF parameters
//! and the key verifier.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::config::EncryptionMode;
use crate::{Result, StoreError};

/// Plaintext sealed into the verifier; opening it proves the key is right.
pub const VERIFIER_PLAINTEXT: &[u8] = b"lapis-remote-store/v1/verifier";

/// Argon2id parameters: memory in KiB, iterations, parallelism.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_kib: 65536,
            t: 3,
            p: 1,
        }
    }
}

impl KdfParams {
    /// Bounds that keep a hostile bucket from making unlock allocate without limit.
    pub fn check(&self) -> Result<()> {
        let ok = (8..=1_048_576).contains(&self.m_kib)
            && (1..=16).contains(&self.t)
            && (1..=16).contains(&self.p)
            && self.m_kib >= 8 * self.p;
        if ok {
            Ok(())
        } else {
            Err(StoreError::format_mismatch(
                "remote KDF parameters are out of range",
            ))
        }
    }
}

/// The parsed format marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    pub v: u32,
    pub encryption: EncryptionMode,
    pub kdf: Option<(KdfParams, [u8; 16])>,
    pub verifier: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Wire {
    v: u32,
    encryption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kdf: Option<WireKdf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verifier: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct WireKdf {
    salt: String,
    m: u32,
    t: u32,
    p: u32,
}

fn mismatch(message: &str) -> StoreError {
    StoreError::format_mismatch(message)
}

impl Format {
    /// Parses `bytes` and checks it against the locally configured mode.
    pub fn parse(bytes: &[u8], expected: EncryptionMode) -> Result<Format> {
        let wire: Wire = serde_json::from_slice(bytes)
            .map_err(|_| mismatch("remote format marker is not valid JSON"))?;
        if wire.v != 1 {
            return Err(StoreError::format_mismatch(format!(
                "remote format v{} is not supported",
                wire.v
            )));
        }
        let encryption = match wire.encryption.as_str() {
            "none" => EncryptionMode::None,
            "xchacha20poly1305-argon2id" => EncryptionMode::XChaCha20Poly1305Argon2id,
            other => {
                return Err(StoreError::format_mismatch(format!(
                    "remote uses unknown encryption {other:?}"
                )))
            }
        };
        if encryption != expected {
            return Err(StoreError::format_mismatch(format!(
                "remote uses encryption {}, this config says {}",
                encryption.as_str(),
                expected.as_str()
            )));
        }
        if !encryption.is_encrypted() {
            return Ok(Format {
                v: 1,
                encryption,
                kdf: None,
                verifier: None,
            });
        }
        let (Some(kdf), Some(verifier)) = (wire.kdf, wire.verifier) else {
            return Err(mismatch("encrypted remote lacks kdf or verifier"));
        };
        let salt = STANDARD
            .decode(kdf.salt)
            .ok()
            .and_then(|s| <[u8; 16]>::try_from(s).ok())
            .ok_or_else(|| mismatch("remote KDF salt is malformed"))?;
        let params = KdfParams {
            m_kib: kdf.m,
            t: kdf.t,
            p: kdf.p,
        };
        params.check()?;
        let verifier = STANDARD
            .decode(verifier)
            .map_err(|_| mismatch("remote verifier is malformed"))?;
        Ok(Format {
            v: 1,
            encryption,
            kdf: Some((params, salt)),
            verifier: Some(verifier),
        })
    }

    pub fn to_json(&self) -> Vec<u8> {
        let wire = Wire {
            v: self.v,
            encryption: self.encryption.as_str().to_owned(),
            kdf: self.kdf.map(|(k, salt)| WireKdf {
                salt: STANDARD.encode(salt),
                m: k.m_kib,
                t: k.t,
                p: k.p,
            }),
            verifier: self.verifier.as_ref().map(|v| STANDARD.encode(v)),
        };
        serde_json::to_vec(&wire).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENC: EncryptionMode = EncryptionMode::XChaCha20Poly1305Argon2id;

    fn encrypted() -> Format {
        Format {
            v: 1,
            encryption: ENC,
            kdf: Some((
                KdfParams {
                    m_kib: 8,
                    t: 1,
                    p: 1,
                },
                [7; 16],
            )),
            verifier: Some(vec![1, 2, 3]),
        }
    }

    #[test]
    fn round_trips() {
        let f = encrypted();
        assert_eq!(Format::parse(&f.to_json(), ENC).unwrap(), f);
        let plain = Format {
            v: 1,
            encryption: EncryptionMode::None,
            kdf: None,
            verifier: None,
        };
        assert_eq!(plain.to_json(), br#"{"v":1,"encryption":"none"}"#);
        assert_eq!(
            Format::parse(&plain.to_json(), EncryptionMode::None).unwrap(),
            plain
        );
    }

    #[test]
    fn mismatches() {
        let is_mismatch = |bytes: &[u8], mode| {
            Format::parse(bytes, mode).unwrap_err().code == crate::ErrorCode::FormatMismatch
        };
        assert!(is_mismatch(b"nope", ENC));
        assert!(is_mismatch(
            br#"{"v":2,"encryption":"none"}"#,
            EncryptionMode::None
        ));
        assert!(is_mismatch(br#"{"v":1,"encryption":"none"}"#, ENC));
        assert!(is_mismatch(&encrypted().to_json(), EncryptionMode::None));
        assert!(is_mismatch(
            br#"{"v":1,"encryption":"xchacha20poly1305-argon2id"}"#,
            ENC
        ));
        let bad_salt = br#"{"v":1,"encryption":"xchacha20poly1305-argon2id","kdf":{"salt":"AAAA","m":8,"t":1,"p":1},"verifier":"AA=="}"#;
        assert!(is_mismatch(bad_salt, ENC));
        let mut big = encrypted();
        big.kdf = Some((
            KdfParams {
                m_kib: 2_000_000,
                t: 1,
                p: 1,
            },
            [0; 16],
        ));
        assert!(is_mismatch(&big.to_json(), ENC));
    }

    #[test]
    fn default_params_are_in_bounds() {
        assert!(KdfParams::default().check().is_ok());
        assert!(KdfParams {
            m_kib: 8,
            t: 1,
            p: 2
        }
        .check()
        .is_err());
        assert!(KdfParams {
            m_kib: 8,
            t: 17,
            p: 1
        }
        .check()
        .is_err());
    }
}
