//! Relative-path rules for friend-supplied paths. Stricter than `lapis_fs::safe_relative_path`:
//! backslashes and every `:` are rejected outright.

/// `true` when `s` holds a control character.
pub fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// Accepts only a plain `/`-separated relative path that is safe on every platform.
pub fn check_relative(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("empty path");
    }
    if path.contains('\\') {
        return Err("backslash");
    }
    if path.starts_with('/') {
        return Err("absolute path");
    }
    if path.contains(':') {
        return Err("':' (drive or stream)");
    }
    if has_control(path) {
        return Err("control character");
    }
    for segment in path.split('/') {
        match segment {
            "" => return Err("empty segment"),
            "." | ".." => return Err("'.' or '..' segment"),
            _ if segment.ends_with(['.', ' ']) => return Err("trailing dot or space"),
            _ if is_reserved(segment) => return Err("reserved Windows name"),
            _ => {}
        }
    }
    Ok(())
}

fn is_reserved(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "..",
            "a/../b",
            "/abs",
            "C:/x",
            "C:x",
            "\\\\srv\\share\\a.exe",
            "a\\b.exe",
            "",
            "a//b",
            "a/",
            "./a",
            "nul.txt",
            "a\u{7}b",
            "a.",
            "a /b",
        ] {
            assert!(check_relative(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn accepts_plain_paths() {
        for good in ["game.exe", "bin/x64/game.exe", "data/levels/level1.dat"] {
            assert!(check_relative(good).is_ok(), "{good:?}");
        }
    }
}
