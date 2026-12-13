//! Share-name encoding (DESIGN section 5).

/// `true` for 64 lowercase hex digits.
pub fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `true` for `tree:blake3:<64 lowercase hex>`.
pub fn is_tree_hash(s: &str) -> bool {
    s.strip_prefix("tree:blake3:").is_some_and(is_hex64)
}

/// `t-` plus the first 40 hex digits of the tree hash.
pub fn game_share(tree_hash: &str) -> Option<String> {
    let hex = tree_hash
        .strip_prefix("tree:blake3:")
        .filter(|h| is_hex64(h))?;
    Some(format!("t-{}", &hex[..40]))
}

fn is_label(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && bytes[0] != b'-'
        && bytes[bytes.len() - 1] != b'-'
}

/// `x-<id>-<version>` encoded as a DNS label, or `x-` plus 40 hex of the zip's BLAKE3.
pub fn extension_share(id: &str, version: &str, zip_blake3_hex: &str) -> String {
    let raw = format!("{id}-{version}").to_lowercase();
    let mut encoded = String::new();
    for c in raw.chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
            c
        } else {
            '-'
        };
        if c == '-' && encoded.ends_with('-') {
            continue;
        }
        encoded.push(c);
    }
    let candidate = format!("x-{}", encoded.trim_matches('-'));
    if is_label(&candidate) && candidate.len() > 2 {
        return candidate;
    }
    let take = zip_blake3_hex.len().min(40);
    format!("x-{}", &zip_blake3_hex[..take])
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str =
        "tree:blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ZIP: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    #[test]
    fn game_share_takes_40_hex() {
        assert_eq!(
            game_share(HASH).as_deref(),
            Some("t-0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(game_share("tree:blake3:ABC"), None);
    }

    #[test]
    fn extension_share_encodes() {
        assert_eq!(
            extension_share("lapis-meta-steam", "0.1.0", ZIP),
            "x-lapis-meta-steam-0-1-0"
        );
        assert_eq!(extension_share("My_Ext+", "1.0", ZIP), "x-my-ext-1-0");
        let long = "a".repeat(64);
        assert_eq!(
            extension_share(&long, "1.0.0", ZIP),
            "x-fedcba9876543210fedcba9876543210fedcba98"
        );
    }

    #[test]
    fn outputs_are_labels() {
        for (id, v) in [("a", "b"), ("A.B_C", "1+2"), ("x", "-"), ("é", "é")] {
            let s = extension_share(id, v, ZIP);
            assert!(is_label(&s) && s.len() <= 63, "{s}");
        }
    }
}
