//! Plain-text scanning of Rust sources: comment and test stripping, string literals, and
//! the token shapes `docs-check` looks for.

/// The code of a Rust file without comment lines and without anything from the first
/// `#[cfg(test)]` line on.
pub fn code_of(source: &str) -> String {
    let mut code = String::new();
    for line in source.lines() {
        if line.trim() == "#[cfg(test)]" {
            break;
        }
        if line.trim_start().starts_with("//") {
            continue;
        }
        code.push_str(line);
        code.push('\n');
    }
    code
}

/// Reads the string literal whose opening quote is at byte `start`; returns it and the
/// byte offset after its closing quote. Only `\"` and `\\` are unescaped.
pub fn literal_at(code: &str, start: usize) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut chars = code[start + 1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((text, start + 1 + i + 1)),
            '\\' => match chars.next() {
                Some((_, e @ ('"' | '\\'))) => text.push(e),
                Some((_, e)) => {
                    text.push('\\');
                    text.push(e);
                }
                None => return None,
            },
            _ => text.push(c),
        }
    }
    None
}

/// Every double-quoted string literal in `code`, in order. Raw strings and the
/// The string literals of `const <NAME>: &[&str] = &[...];` (optionally `pub` or
/// `pub(crate)`); `None` when there is no such const.
pub fn const_names(wire: &str, name: &str) -> Option<Vec<String>> {
    let code = code_of(wire);
    let head = format!("const {name}");
    let mut offset = 0;
    for line in code.lines() {
        let trimmed = line.trim_start();
        let bare = trimmed
            .strip_prefix("pub(crate) ")
            .or_else(|| trimmed.strip_prefix("pub "))
            .unwrap_or(trimmed);
        let named = bare
            .strip_prefix(&head)
            .is_some_and(|rest| rest.starts_with(':') || rest.starts_with(' '));
        if named {
            let rest = &code[offset..];
            let statement = rest.find("];").map_or(rest, |end| &rest[..end]);
            return Some(
                statement
                    .find('=')
                    .map(|eq| string_literals(&statement[eq..]))
                    .unwrap_or_default(),
            );
        }
        offset += line.len() + 1;
    }
    None
}

/// character literal `'"'` are skipped.
pub fn string_literals(code: &str) -> Vec<String> {
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' if bytes.get(i + 1) == Some(&b'"') && bytes.get(i + 2) == Some(&b'\'') => {
                i += 3;
            }
            b'r' if matches!(bytes.get(i + 1), Some(b'"' | b'#'))
                && (i == 0 || !is_ident(bytes[i - 1])) =>
            {
                let hashes = bytes[i + 1..].iter().take_while(|b| **b == b'#').count();
                if bytes.get(i + 1 + hashes) != Some(&b'"') {
                    // A raw identifier such as `r#type`.
                    i += 1;
                    continue;
                }
                let close = format!("\"{}", "#".repeat(hashes));
                let body = i + 1 + hashes + 1;
                i = match code.get(body..).and_then(|rest| rest.find(&close)) {
                    Some(end) => body + end + close.len(),
                    None => bytes.len(),
                };
            }
            b'"' => match literal_at(code, i) {
                Some((text, next)) => {
                    found.push(text);
                    i = next;
                }
                None => break,
            },
            _ => i += 1,
        }
    }
    found
}

pub fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `^[a-z][a-z0-9]*\.[a-z0-9][a-z0-9-]*$`
pub fn is_error_code(text: &str) -> bool {
    let Some((prefix, rest)) = text.split_once('.') else {
        return false;
    };
    let prefix_ok = prefix
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase())
        && prefix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let rest_ok = rest
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    prefix_ok && rest_ok
}

/// `^v1\.[a-z][A-Za-z.]*$`
pub fn is_daemon_rpc(text: &str) -> bool {
    text.strip_prefix("v1.").is_some_and(|rest| {
        rest.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
            && rest.bytes().all(|b| b.is_ascii_alphabetic() || b == b'.')
    })
}
