//! Line templates: `{title}`, `{status}`, `{field:<key>}`, `{achievements}`, `{playtime}`,
//! `{session}`, `{platform}` and `{device}`. `{{` and `}}` are literal braces; an unknown
//! variable renders verbatim; a variable without a value renders empty, then repeated
//! whitespace collapses and leading or trailing separators (`·`, `-`, `|`) are trimmed.

use std::collections::BTreeMap;

use super::input::Achievements;

/// The values a template may use; `None` means "no value" (renders empty).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Vars {
    pub title: Option<String>,
    pub status: Option<String>,
    /// The rich-presence fields the field filter allows.
    pub fields: BTreeMap<String, String>,
    pub achievements: Option<Achievements>,
    pub playtime_seconds: Option<u64>,
    pub session_seconds: Option<u64>,
    pub platform: Option<String>,
    pub device: Option<String>,
}

/// Separators trimmed from the ends of a rendered line.
pub const SEPARATORS: [&str; 3] = ["·", "-", "|"];

/// `34 h`, or `45 min` under an hour.
pub fn format_playtime(seconds: u64) -> String {
    let hours = seconds / 3600;
    if hours >= 1 {
        format!("{hours} h")
    } else {
        format!("{} min", seconds / 60)
    }
}

/// `1 h 05 min`, or `5 min` under an hour.
pub fn format_session(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours >= 1 {
        format!("{hours} h {minutes:02} min")
    } else {
        format!("{minutes} min")
    }
}

impl Vars {
    /// `Some(value)` for a known variable (`Some(None)` when it has no value), `None` for
    /// an unknown one.
    fn lookup(&self, name: &str) -> Option<Option<String>> {
        if let Some(key) = name.strip_prefix("field:") {
            return Some(self.fields.get(key).cloned());
        }
        let value = match name {
            "title" => self.title.clone(),
            "status" => self.status.clone(),
            "achievements" => self
                .achievements
                .map(|a| format!("{}/{}", a.unlocked, a.total)),
            "playtime" => self.playtime_seconds.map(format_playtime),
            "session" => self.session_seconds.map(format_session),
            "platform" => self.platform.clone(),
            "device" => self.device.clone(),
            _ => return None,
        };
        Some(value)
    }
}

/// Renders `template` with `vars`, then tidies the result (see the module docs).
pub fn render(template: &str, vars: &Vars) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
        } else if let Some(after) = tail.strip_prefix('}') {
            out.push('}');
            rest = after;
        } else if let Some(end) = tail.find('}') {
            let name = &tail[1..end];
            match vars.lookup(name) {
                Some(value) => out.push_str(value.as_deref().unwrap_or("")),
                None => out.push_str(&tail[..=end]),
            }
            rest = &tail[end + 1..];
        } else {
            out.push_str(tail);
            rest = "";
        }
    }
    out.push_str(rest);
    tidy(&out)
}

/// Collapses whitespace, drops a separator that directly follows another, and trims
/// separators from both ends.
pub fn tidy(text: &str) -> String {
    let mut words: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        let is_sep = SEPARATORS.contains(&word);
        if is_sep && words.last().is_some_and(|w| SEPARATORS.contains(w)) {
            continue;
        }
        words.push(word);
    }
    while words.first().is_some_and(|w| SEPARATORS.contains(w)) {
        words.remove(0);
    }
    while words.last().is_some_and(|w| SEPARATORS.contains(w)) {
        words.pop();
    }
    words.join(" ")
}
