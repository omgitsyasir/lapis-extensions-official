//! The documented side: `### `token`` entries in `docs/reference/<extension>/*.md`.

use std::fs;
use std::path::Path;

/// The template labels every entry carries (its heading is the Name).
pub const LABELS: [&str; 7] = [
    "Since", "Params", "Result", "Errors", "Events", "Example", "Notes",
];

/// One documented surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub token: String,
    /// Repo-relative, with `/` separators.
    pub file: String,
    /// 1-based line of the heading.
    pub line: usize,
    pub missing_labels: Vec<&'static str>,
}

/// The token of an entry heading: exactly `### ` + backtick + token + backtick.
fn entry_token(line: &str) -> Option<&str> {
    let inner = line.trim_end().strip_prefix("### `")?.strip_suffix('`')?;
    (!inner.is_empty() && !inner.contains('`')).then_some(inner)
}

fn ends_block(line: &str) -> bool {
    line.starts_with("# ") || line.starts_with("## ") || line.starts_with("### ")
}

fn finish(entry: Option<(Entry, String)>, into: &mut Vec<Entry>) {
    if let Some((mut entry, block)) = entry {
        entry.missing_labels = LABELS
            .into_iter()
            .filter(|label| !block.contains(&format!("**{label}")))
            .collect();
        into.push(entry);
    }
}

/// The entries of one markdown file. Lines inside ``` fences are never headings.
pub fn entries(markdown: &str, file: &str) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut current: Option<(Entry, String)> = None;
    let mut fenced = false;
    for (index, line) in markdown.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced && ends_block(line) {
            finish(current.take(), &mut found);
            if let Some(token) = entry_token(line) {
                let entry = Entry {
                    token: token.to_owned(),
                    file: file.to_owned(),
                    line: index + 1,
                    missing_labels: Vec::new(),
                };
                current = Some((entry, String::new()));
            }
            continue;
        }
        if let Some((_, block)) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    finish(current, &mut found);
    found
}

/// Every entry in `<root>/docs/reference/<dir_name>/*.md` (sorted, not recursive).
/// A missing folder has no entries.
pub fn read_extension_docs(root: &Path, dir_name: &str) -> Result<Vec<Entry>, String> {
    let dir = root.join("docs/reference").join(dir_name);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let listing = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths = Vec::new();
    for entry in listing {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_file() && path.extension().is_some_and(|x| x == "md") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let file = format!("docs/reference/{dir_name}/{name}");
        found.extend(entries(&text, &file));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = "**Since** a\n**Params** b\n**Result** c\n**Errors** d\n\
                        **Events** e\n**Example** f\n**Notes** g\n";

    #[test]
    fn only_exact_level_three_backticked_headings_count() {
        let md = format!(
            "# Title\n### `describe`\n{FULL}#### `nested`\n### `a` and more\n\
             ### plain\n```\n### `fenced`\n```\n### `search`  \n{FULL}"
        );
        let found = entries(&md, "x.md");
        let tokens: Vec<&str> = found.iter().map(|e| e.token.as_str()).collect();
        assert_eq!(tokens, ["describe", "search"]);
        assert_eq!(found[0].line, 2);
        assert_eq!(found[1].line, 16);
        assert!(found[1].missing_labels.is_empty());
    }

    #[test]
    fn missing_labels_are_listed() {
        let md = "### `x`\n**Since** 0.1.0\n**Notes** n/a\n";
        let found = entries(md, "x.md");
        assert_eq!(
            found[0].missing_labels,
            ["Params", "Result", "Errors", "Events", "Example"]
        );
    }

    #[test]
    fn a_block_ends_at_the_next_level_two_or_three_heading() {
        let md =
            format!("### `a`\n**Since** 1\n## Next\n{FULL}### `b`\n**Since** 1\n### c\n{FULL}");
        let found = entries(&md, "x.md");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].missing_labels.len(), 6);
        assert_eq!(found[1].missing_labels.len(), 6);
    }

    #[test]
    fn a_level_four_heading_stays_inside_the_block() {
        let md = format!("### `a`\n#### Detail\n{FULL}");
        assert!(entries(&md, "x.md")[0].missing_labels.is_empty());
    }
}
