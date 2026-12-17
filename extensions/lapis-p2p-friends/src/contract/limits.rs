//! Size and time limits of the contract (P9-core-02 and P9-core-03).

use crate::error::FriendsError;

/// The largest message core may hand over: 46 KiB of decoded bytes.
pub const MAX_MESSAGE_BYTES: usize = 47_104;
/// The lapis-p2p app-message `data` limit once encoded (64 KiB).
pub const MAX_APP_DATA_BYTES: usize = 65_536;
/// One week, the longest queue lifetime of a message.
pub const MAX_TTL_SECONDS: u64 = 604_800;
/// Transports one `friend.send` may name.
pub const MAX_TRANSPORTS_PER_SEND: usize = 32;
/// Transport ids one `friend.transportIds` may carry.
pub const MAX_TRANSPORT_IDS: usize = 8;
/// Longest pairing string (an assumed limit of the invite payload).
pub const MAX_PAIRING_BYTES: usize = 2_048;
/// Version of the data wrapper `{v, m}`.
pub const WRAPPER_VERSION: u64 = 1;

/// A `ttlSeconds` must be 1 to 604800.
pub fn check_ttl(ttl: u64) -> Result<u64, FriendsError> {
    if (1..=MAX_TTL_SECONDS).contains(&ttl) {
        Ok(ttl)
    } else {
        Err(FriendsError::bad_request(format!(
            "ttlSeconds must be 1 to {MAX_TTL_SECONDS}"
        )))
    }
}

/// The cap is on decoded bytes, never on the length of the base64 text.
pub fn check_message_len(len: usize) -> Result<(), FriendsError> {
    if len <= MAX_MESSAGE_BYTES {
        Ok(())
    } else {
        Err(FriendsError::too_large(format!(
            "message is {len} bytes, the limit is {MAX_MESSAGE_BYTES}"
        )))
    }
}
