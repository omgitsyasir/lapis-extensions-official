//! Steam's HTML as plain text.

/// Tags that start or end a line.
const BREAKING: &[&str] = &["br", "p", "li", "h1", "h2", "h3", "h4", "h5", "h6"];
/// The longest entity name or number looked for between `&` and `;`.
const MAX_ENTITY: usize = 10;

/// Removes tags, decodes entities once and tidies blank lines. Malformed input is kept as
/// text where it cannot be read as markup.
pub(crate) fn plain(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let taken = if rest.starts_with('<') {
            tag(rest, &mut text)
        } else {
            entity(rest, &mut text)
        };
        match taken {
            Some(length) => rest = &rest[length..],
            None => {
                text.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    tidy(&text)
}

/// The length of the tag at the start of `rest`.
fn tag(rest: &str, text: &mut String) -> Option<usize> {
    let second = rest[1..].chars().next()?;
    if !(second.is_ascii_alphabetic() || second == '/' || second == '!') {
        return None;
    }
    let end = rest.find('>')?;
    let inside = rest[1..end].trim_start_matches('/');
    let name = inside
        .split(|c: char| !c.is_ascii_alphanumeric())
        .next()
        .unwrap_or_default();
    if BREAKING.iter().any(|b| b.eq_ignore_ascii_case(name)) {
        text.push('\n');
    }
    Some(end + 1)
}

/// The length of the entity at the start of `rest`.
fn entity(rest: &str, text: &mut String) -> Option<usize> {
    let end = rest.bytes().take(MAX_ENTITY + 2).position(|b| b == b';')?;
    let name = &rest[1..end];
    let decoded = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => numeric(name.strip_prefix('#')?)?,
    };
    text.push(decoded);
    Some(end + 1)
}

fn numeric(number: &str) -> Option<char> {
    let code = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    char::from_u32(code.ok()?)
}

/// No control characters but newline, no spaces at line ends, at most one blank line in a row.
fn tidy(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line: String = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .collect();
        let line = line.trim();
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line.to_owned());
        }
    }
    lines.join("\n").trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_go_and_block_tags_break_lines() {
        let html = "<h2 class=\"a\">Title</h2><p>One<br/>Two</p><ul><li>Three</li></ul><b>bo</b>ld";
        assert_eq!(plain(html), "Title\n\nOne\nTwo\n\nThree\nbold");
    }

    #[test]
    fn entities_are_decoded_once() {
        let html = "A &amp;lt; B &lt;x&gt; &quot;q&quot; &apos;s&#39; &#x263A;&nbsp;!";
        assert_eq!(plain(html), "A &lt; B <x> \"q\" 's' \u{263a} !");
    }

    #[test]
    fn malformed_and_non_ascii_input_is_kept() {
        assert_eq!(plain("2 < 3 & 4 > 1"), "2 < 3 & 4 > 1");
        assert_eq!(plain("<b unclosed"), "<b unclosed");
        assert_eq!(
            plain("&héllo wörld; &#xD800; &"),
            "&héllo wörld; &#xD800; &"
        );
        assert_eq!(plain("&日本語日本語;<日>"), "&日本語日本語;<日>");
        assert_eq!(plain("<"), "<");
    }

    #[test]
    fn control_characters_and_blank_runs_are_removed() {
        assert_eq!(
            plain("\r\n\r\na\u{0}\tb\r\n\r\n\r\n\r\nc&#7;\n"),
            "a b\n\nc"
        );
    }
}
