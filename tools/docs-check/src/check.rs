//! Compares the code surface of one extension with its documented entries.

use std::collections::BTreeMap;

use crate::docs::Entry;
use crate::extract::Surface;

/// The problems of one extension, one line each, sorted. `index` is the text of
/// `docs/reference/README.md`; `None` skips the index check (the caller reports it missing).
pub fn check(
    extension: &str,
    surfaces: &[Surface],
    entries: &[Entry],
    index: Option<&str>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut documented: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
    for entry in entries {
        documented
            .entry(entry.token.as_str())
            .or_default()
            .push(entry);
    }
    for surface in surfaces {
        if !documented.contains_key(surface.token.as_str()) {
            problems.push(format!(
                "missing {extension} {} `{}` (from {})",
                surface.category, surface.token, surface.source
            ));
        }
        if let Some(index) = index {
            if !index.contains(&format!("`{}`", surface.token)) {
                problems.push(format!("unindexed {extension} `{}`", surface.token));
            }
        }
    }
    for (token, found) in &documented {
        let first = found[0];
        if !surfaces.iter().any(|s| s.token == *token) {
            problems.push(format!(
                "stale {extension} `{token}` ({}:{}) is documented but not in the code",
                first.file, first.line
            ));
        }
        for extra in &found[1..] {
            problems.push(format!(
                "duplicate {extension} `{token}` ({}:{})",
                extra.file, extra.line
            ));
        }
        for entry in found {
            if !entry.missing_labels.is_empty() {
                problems.push(format!(
                    "incomplete {extension} `{token}` ({}:{}) lacks {}",
                    entry.file,
                    entry.line,
                    entry.missing_labels.join(", ")
                ));
            }
        }
    }
    problems.sort();
    problems.dedup();
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(category: &'static str, token: &str) -> Surface {
        Surface {
            extension: "ext".to_owned(),
            category,
            token: token.to_owned(),
            source: "extensions/ext/src/wire.rs".to_owned(),
        }
    }

    fn entry(token: &str, line: usize, missing: Vec<&'static str>) -> Entry {
        Entry {
            token: token.to_owned(),
            file: "docs/reference/ext/methods.md".to_owned(),
            line,
            missing_labels: missing,
        }
    }

    #[test]
    fn all_clear() {
        let surfaces = [surface("method", "acquire"), surface("rpc-code", "-32000")];
        let entries = [entry("acquire", 3, vec![]), entry("-32000", 20, vec![])];
        let problems = check("ext", &surfaces, &entries, Some("`acquire` `-32000`"));
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn missing() {
        let problems = check("ext", &[surface("method", "bogus")], &[], None);
        assert_eq!(
            problems,
            ["missing ext method `bogus` (from extensions/ext/src/wire.rs)"]
        );
    }

    #[test]
    fn stale() {
        let problems = check("ext", &[], &[entry("p2p.nope", 7, vec![])], None);
        assert_eq!(
            problems,
            ["stale ext `p2p.nope` (docs/reference/ext/methods.md:7) is documented but not in the code"]
        );
    }

    #[test]
    fn duplicate() {
        let entries = [entry("acquire", 3, vec![]), entry("acquire", 9, vec![])];
        let problems = check("ext", &[surface("method", "acquire")], &entries, None);
        assert_eq!(
            problems,
            ["duplicate ext `acquire` (docs/reference/ext/methods.md:9)"]
        );
    }

    #[test]
    fn incomplete() {
        let entries = [entry("acquire", 3, vec!["Example", "Notes"])];
        let problems = check("ext", &[surface("method", "acquire")], &entries, None);
        assert_eq!(
            problems,
            ["incomplete ext `acquire` (docs/reference/ext/methods.md:3) lacks Example, Notes"]
        );
    }

    #[test]
    fn unindexed() {
        let entries = [entry("acquire", 3, vec![])];
        let problems = check(
            "ext",
            &[surface("method", "acquire")],
            &entries,
            Some("acquire"),
        );
        assert_eq!(problems, ["unindexed ext `acquire`"]);
    }
}
