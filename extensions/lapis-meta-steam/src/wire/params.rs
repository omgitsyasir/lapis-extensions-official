//! The params that hold numbers: limits, app ids and tag ids.

use super::{bad, Failure};

/// The most games one request may ask for.
const MAX_LIMIT: i64 = 50;
/// The longest decimal `u32`.
const MAX_TAG_DIGITS: usize = 10;

pub(super) fn limit(given: i64) -> Result<usize, Failure> {
    match usize::try_from(given) {
        Ok(limit) if (1..=MAX_LIMIT as usize).contains(&limit) => Ok(limit),
        _ => Err(bad("the limit is from 1 to 50")),
    }
}

/// The number in `steam:<digits>`.
pub(super) fn app_id(canonical_id: &str) -> Option<u32> {
    let key = canonical_id.strip_prefix("steam:")?;
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse().ok()
}

/// The app id in an `externalId`: `<digits>` or `steam:<digits>`, up to ten digits that make
/// a `u32`.
pub(super) fn external_app_id(external_id: &str) -> Option<u32> {
    let digits = external_id.strip_prefix("steam:").unwrap_or(external_id);
    tag_id_of(digits)
}

/// A Steam tag id: up to ten digits that make a `u32`.
pub(super) fn tag_id_of(tag_id: &str) -> Option<u32> {
    let plain = !tag_id.is_empty()
        && tag_id.len() <= MAX_TAG_DIGITS
        && tag_id.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| tag_id.parse().ok()).flatten()
}
