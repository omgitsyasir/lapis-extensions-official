//! Steam's endpoints: their addresses and the parts of their answers that are used.

pub(crate) mod achievements;
pub(crate) mod appdetails;
pub(crate) mod appinfo;
pub(crate) mod pics;
pub(crate) mod populartags;
pub(crate) mod query;
pub(crate) mod richpresence;
pub(crate) mod schema;
pub(crate) mod store_items;
pub(crate) mod storesearch;

use serde::{Deserialize, Deserializer};

pub(crate) const STORE: &str = "https://store.steampowered.com";
pub(crate) const API: &str = "https://api.steampowered.com";

/// Percent-encodes a query value.
pub(crate) fn encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `null` and a missing member both read as the default.
pub(crate) fn nullable<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn query_values_are_percent_encoded() {
        let encoded = super::encode("{\"a\": 1&é}");
        assert_eq!(encoded, "%7B%22a%22%3A%201%26%C3%A9%7D");
    }
}
