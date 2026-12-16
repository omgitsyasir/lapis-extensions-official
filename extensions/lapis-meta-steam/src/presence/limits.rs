//! The contract's limits on a presence table, kept here so the host never sees more: tokens
//! too large are dropped, names are unique ignoring case, a table holds at most 4096 tokens,
//! and the response line stays within 1 MiB. Only counts are logged, never a token.

use std::collections::{BTreeMap, HashSet};

use super::PresenceText;
use crate::steam::richpresence::Table;

pub(crate) const MAX_TOKENS: usize = 4096;
pub(crate) const MAX_NAME_BYTES: usize = 128;
pub(crate) const MAX_VALUE_BYTES: usize = 1024;
pub(crate) const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Room for the JSON-RPC envelope around the result and the newline: `{"jsonrpc":"2.0","id":1,
/// "result":` + `}` + newline is 35 bytes. The 64-byte allowance assumes the response id stays
/// 1 (`wire::REQUEST_ID`); a larger id needs this re-checked.
pub(crate) const ENVELOPE_HEADROOM: usize = 64;

/// The tokens of `table` within the limits: (1) without empty or oversize names and oversize
/// values, (2) with the first of names equal ignoring case, (3) the first 4096, in Steam's
/// order.
pub(crate) fn trim_table(table: Table) -> BTreeMap<String, String> {
    let given = table.tokens.len();
    let sized: Vec<(String, String)> = table
        .tokens
        .into_iter()
        .filter(|(name, value)| {
            !name.is_empty() && name.len() <= MAX_NAME_BYTES && value.len() <= MAX_VALUE_BYTES
        })
        .collect();
    let dropped = given - sized.len() + table.unusable;
    if dropped > 0 {
        eprintln!("presenceText: dropped {dropped} tokens over the size limits or not text");
    }
    let sized_count = sized.len();
    let mut seen = HashSet::new();
    let unique: Vec<(String, String)> = sized
        .into_iter()
        .filter(|(name, _)| seen.insert(name.to_lowercase()))
        .collect();
    let duplicates = sized_count - unique.len();
    if duplicates > 0 {
        eprintln!("presenceText: dropped {duplicates} duplicate token names");
    }
    let unique_count = unique.len();
    if unique_count > MAX_TOKENS {
        eprintln!("presenceText: kept the first {MAX_TOKENS} of {unique_count} tokens");
    }
    unique.into_iter().take(MAX_TOKENS).collect()
}

/// Leaves out the fallback, then the tokens, while the response line would pass 1 MiB.
pub(crate) fn fit_line(text: &mut PresenceText) {
    if fits(text) {
        return;
    }
    if text.fallback.take().is_some() {
        eprintln!("presenceText: left out the English fallback to stay under 1 MiB");
        if fits(text) {
            return;
        }
    }
    text.tokens.clear();
    eprintln!("presenceText: emptied the tokens to stay under 1 MiB");
}

fn fits(text: &PresenceText) -> bool {
    serde_json::to_vec(text).is_ok_and(|bytes| bytes.len() + ENVELOPE_HEADROOM <= MAX_LINE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(tokens: &[(&str, &str)]) -> Table {
        Table {
            language: "german".into(),
            tokens: tokens
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            unusable: 0,
        }
    }

    #[test]
    fn exact_bounds_pass_and_one_over_is_dropped() {
        let name_max = "n".repeat(MAX_NAME_BYTES);
        let name_over = "o".repeat(MAX_NAME_BYTES + 1);
        let value_max = "v".repeat(MAX_VALUE_BYTES);
        let value_over = "w".repeat(MAX_VALUE_BYTES + 1);
        // 64 two-byte characters are 128 bytes; one more is over.
        let wide_max = "ü".repeat(MAX_NAME_BYTES / 2);
        let wide_over = format!("{wide_max}x");
        let tokens = table(&[
            (&name_max, "a"),
            (&name_over, "b"),
            ("#value", &value_max),
            ("#over", &value_over),
            (&wide_max, "c"),
            (&wide_over, "d"),
            ("", "e"),
        ]);
        let kept = trim_table(tokens);
        let names: Vec<&str> = kept.keys().map(String::as_str).collect();
        let mut expected = vec!["#value", name_max.as_str(), wide_max.as_str()];
        expected.sort_unstable();
        assert_eq!(names, expected);
    }

    #[test]
    fn dedupe_is_case_insensitive_and_keeps_the_first() {
        let kept = trim_table(table(&[("#A_x", "first"), ("#b", "b"), ("#a_X", "second")]));
        assert_eq!(kept.len(), 2);
        assert_eq!(kept["#A_x"], "first");
        assert!(!kept.contains_key("#a_X"));
    }

    #[test]
    fn cap_keeps_steams_order() {
        // Names that sort in the opposite order to Steam's, so the cap must follow Steam's.
        let names: Vec<String> = (0..MAX_TOKENS + 10)
            .rev()
            .map(|i| format!("#t{i:05}"))
            .collect();
        let pairs: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "v")).collect();
        let kept = trim_table(table(&pairs));
        assert_eq!(kept.len(), MAX_TOKENS);
        for name in &names[..MAX_TOKENS] {
            assert!(kept.contains_key(name), "{name}");
        }
        for name in &names[MAX_TOKENS..] {
            assert!(!kept.contains_key(name), "{name}");
        }
    }
}
