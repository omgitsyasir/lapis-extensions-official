//! Client-side encryption: Argon2id -> HKDF-SHA256 -> XChaCha20-Poly1305, with
//! HMAC-SHA256 blob names so the bucket never sees plaintext content hashes.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

use crate::format::KdfParams;
use crate::{Result, StoreError};

/// Object envelope: `MAGIC || nonce (24) || ciphertext+tag (16)`.
pub const MAGIC: &[u8; 4] = b"LRS1";
pub const OVERHEAD: usize = 4 + 24 + 16;
const HEADER: usize = 4 + 24;

/// The 32-byte key derived from the passphrase; wiped on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct MasterKey([u8; 32]);

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(<redacted>)")
    }
}

impl Drop for MasterKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl MasterKey {
    pub fn to_base64(&self) -> String {
        STANDARD.encode(self.0)
    }

    pub fn from_base64(text: &str) -> Result<Self> {
        let bytes = Zeroizing::new(STANDARD.decode(text).unwrap_or_default());
        let key = <[u8; 32]>::try_from(bytes.as_slice())
            .map_err(|_| StoreError::locked("stored key is malformed"))?;
        Ok(MasterKey(key))
    }
}

/// Subkeys for object encryption and blob naming; wiped on drop.
#[derive(Clone)]
pub struct Keys {
    enc: [u8; 32],
    name: [u8; 32],
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.enc.zeroize();
        self.name.zeroize();
    }
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(<redacted>)")
    }
}

/// Argon2id over the passphrase; blocking and memory-hungry, so call it off the runtime.
pub fn derive_master(passphrase: &str, salt: &[u8; 16], p: &KdfParams) -> Result<MasterKey> {
    if passphrase.is_empty() {
        return Err(StoreError::bad_request("passphrase is empty"));
    }
    let bad = |_| StoreError::format_mismatch("KDF parameters are not usable");
    let params = Params::new(p.m_kib, p.t, p.p, Some(32)).map_err(bad)?;
    let mut key = MasterKey([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut key.0)
        .map_err(bad)?;
    Ok(key)
}

impl Keys {
    pub fn from_master(master: &MasterKey) -> Self {
        let hk = Hkdf::<Sha256>::new(None, &master.0);
        let mut keys = Keys {
            enc: [0u8; 32],
            name: [0u8; 32],
        };
        // 32 bytes is far below the HKDF-SHA256 output limit, so expand cannot fail.
        let _ = hk.expand(b"lapis-remote-store/v1/enc", &mut keys.enc);
        let _ = hk.expand(b"lapis-remote-store/v1/name", &mut keys.name);
        keys
    }
}

/// Encrypts `plaintext`, bound to `aad` (the object key).
pub fn seal(keys: &Keys, aad: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<24>()?;
    let cipher = XChaCha20Poly1305::new((&keys.enc).into());
    let payload = Payload {
        msg: plaintext,
        aad: aad.as_bytes(),
    };
    let body = cipher
        .encrypt(XNonce::from_slice(&nonce), payload)
        .map_err(|_| StoreError::io("encryption failed"))?;
    let mut out = Vec::with_capacity(HEADER + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decrypts what [`seal`] produced under the same `aad`.
pub fn open(keys: &Keys, aad: &str, data: &[u8]) -> Result<Vec<u8>> {
    let bad = || StoreError::integrity(format!("object {aad} failed authentication"));
    if data.len() < OVERHEAD || &data[..4] != MAGIC {
        return Err(bad());
    }
    let cipher = XChaCha20Poly1305::new((&keys.enc).into());
    let payload = Payload {
        msg: &data[HEADER..],
        aad: aad.as_bytes(),
    };
    cipher
        .decrypt(XNonce::from_slice(&data[4..HEADER]), payload)
        .map_err(|_| bad())
}

/// Lowercase hex of HMAC-SHA256(name key, BLAKE3 hex).
pub fn blob_name(keys: &Keys, blake3_hex: &str) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&keys.name)
        .unwrap_or_else(|_| unreachable!("HMAC accepts any key length"));
    mac.update(blake3_hex.as_bytes());
    hex(&mac.finalize().into_bytes())
}

pub fn blake3_hex(bytes: &[u8]) -> String {
    hex(blake3::hash(bytes).as_bytes())
}

/// `N` random bytes from the OS.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).map_err(|_| StoreError::io("the OS random source failed"))?;
    Ok(buf)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    const FAST: KdfParams = KdfParams {
        m_kib: 8,
        t: 1,
        p: 1,
    };

    fn keys() -> Keys {
        Keys::from_master(&derive_master("pw", &[1; 16], &FAST).unwrap())
    }

    #[test]
    fn seal_open_round_trip_and_tamper() {
        let k = keys();
        let sealed = seal(&k, "a/b", b"hello").unwrap();
        assert_eq!(sealed.len(), 5 + OVERHEAD);
        assert_eq!(&sealed[..4], MAGIC);
        assert_eq!(open(&k, "a/b", &sealed).unwrap(), b"hello");
        assert_eq!(
            open(&k, "a/c", &sealed).unwrap_err().code,
            ErrorCode::Integrity
        );
        let mut flipped = sealed.clone();
        flipped[HEADER] ^= 1;
        assert_eq!(
            open(&k, "a/b", &flipped).unwrap_err().code,
            ErrorCode::Integrity
        );
        assert_eq!(
            open(&k, "a/b", b"LRS1").unwrap_err().code,
            ErrorCode::Integrity
        );
    }

    #[test]
    fn subkeys_and_names() {
        let k = keys();
        assert_ne!(k.enc, k.name);
        let h = blake3_hex(b"x");
        let n = blob_name(&k, &h);
        assert_eq!(n.len(), 64);
        assert!(crate::layout::is_hash(&n));
        assert_ne!(n, h);
        assert_eq!(format!("{k:?}"), "Keys(<redacted>)");
    }

    #[test]
    fn derivation_is_salted_and_deterministic() {
        let a = derive_master("pw", &[1; 16], &FAST).unwrap();
        assert_eq!(a, derive_master("pw", &[1; 16], &FAST).unwrap());
        assert_ne!(a, derive_master("pw", &[2; 16], &FAST).unwrap());
        assert_eq!(MasterKey::from_base64(&a.to_base64()).unwrap(), a);
        assert_eq!(format!("{a:?}"), "MasterKey(<redacted>)");
        assert_eq!(
            derive_master("", &[1; 16], &FAST).unwrap_err().code,
            ErrorCode::BadRequest
        );
        assert_eq!(
            MasterKey::from_base64("AAAA").unwrap_err().code,
            ErrorCode::Locked
        );
    }
}
