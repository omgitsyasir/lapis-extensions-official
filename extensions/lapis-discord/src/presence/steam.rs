//! Steam rich presence, formatted the way the Steam client does it: `steam_display` names a
//! localization token; in a token's text `%key%` is replaced by the rich-presence value, and a
//! `{...}` segment first gets its `%key%` values filled in, then is looked up as a token
//! (for example `{#Status_%gamemode%}`), recursively. Keys ignore ASCII case, tokens ignore
//! case. A `%...%` span is a key only when it holds `[A-Za-z0-9_]+`; any other `%` is literal.
//! A missing token or key, a token resolving to empty text, a cycle, or more than
//! [`MAX_DEPTH`] nested tokens leaves the status unresolved; the `unresolved` setting then
//! decides what shows.

use std::collections::BTreeMap;

use super::input::{Localization, RunState};
use super::settings::{Settings, SteamFields, UnresolvedToken};

/// Deepest token nesting resolved.
pub const MAX_DEPTH: usize = 8;

/// The key naming the localized status token.
pub const DISPLAY_KEY: &str = "steam_display";
/// The plain status key.
pub const STATUS_KEY: &str = "status";
/// The key holding the player group size.
pub const GROUP_SIZE_KEY: &str = "steam_player_group_size";

/// The value of `key`, ignoring case.
pub fn value<'a>(rp: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    rp.get(key)
        .or_else(|| {
            rp.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v)
        })
        .map(String::as_str)
}

/// The text of `token` (with or without `#`), fully expanded; `None` when unresolved.
pub fn resolve_token(
    token: &str,
    rp: &BTreeMap<String, String>,
    loc: &Localization,
) -> Option<String> {
    expand_token(token, rp, loc, &mut Vec::new())
}

fn expand_token(
    token: &str,
    rp: &BTreeMap<String, String>,
    loc: &Localization,
    stack: &mut Vec<String>,
) -> Option<String> {
    let key = token.trim().trim_start_matches('#').to_lowercase();
    if key.is_empty() || stack.len() >= MAX_DEPTH || stack.contains(&key) {
        return None;
    }
    let text = loc.get(&key)?;
    stack.push(key);
    let out = expand_text(text, rp, loc, stack);
    stack.pop();
    out
}

/// Whether `key` can be named between two `%`: one or more ASCII letters, digits or `_`.
fn is_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Replaces every `%key%` in `text`. A span is a key reference only when what lies between the
/// two `%` is a valid key; `%%` is a literal `%`. Any other `%` stays literal and scanning
/// goes on right after it, so a closing `%` may open the next span (`50% of 100%` is
/// unchanged). A missing key makes the text unresolved (`None`).
pub fn substitute_keys(text: &str, rp: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(tail) = after.strip_prefix('%') {
            out.push('%');
            rest = tail;
            continue;
        }
        match after.find('%').map(|end| &after[..end]) {
            Some(key) if is_key(key) => {
                out.push_str(value(rp, key)?);
                rest = &after[key.len() + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Some(out)
}

fn expand_text(
    text: &str,
    rp: &BTreeMap<String, String>,
    loc: &Localization,
    stack: &mut Vec<String>,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&substitute_keys(&rest[..open], rp)?);
        let after = &rest[open + 1..];
        let close = after.find('}')?;
        let name = substitute_keys(&after[..close], rp)?;
        out.push_str(&expand_token(&name, rp, loc, stack)?);
        rest = &after[close + 1..];
    }
    out.push_str(&substitute_keys(rest, rp)?);
    Some(out)
}

/// The status text: the localized `steam_display` token (unresolved per the setting, which
/// includes a token whose text is empty after trimming), else the plain `status` key. `None` when there is none or `steamFields` is `none`.
pub fn status_text(settings: &Settings, run: &RunState, loc: &Localization) -> Option<String> {
    if settings.steam_fields == SteamFields::None {
        return None;
    }
    let rp = &run.rich_presence;
    let text = match value(rp, DISPLAY_KEY) {
        Some(raw) => match resolve_token(raw, rp, loc).filter(|t| !t.trim().is_empty()) {
            Some(text) => Some(text),
            None => match settings.unresolved_token {
                UnresolvedToken::Hide => None,
                UnresolvedToken::Fallback => Some(settings.fallback_text.clone()),
                UnresolvedToken::Raw => Some(raw.to_owned()),
            },
        },
        None => value(rp, STATUS_KEY).map(str::to_owned),
    };
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// The fields `{field:<key>}` may show. `none` and `statusOnly` allow none; `keys` allows
/// the listed keys that are set. `steam_*` keys are never fields, except `steam_display`,
/// which shows the status text.
pub fn fields(settings: &Settings, run: &RunState, loc: &Localization) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let SteamFields::Keys(keys) = &settings.steam_fields else {
        return out;
    };
    for key in keys {
        let lower = key.to_ascii_lowercase();
        let text = if lower == DISPLAY_KEY {
            status_text(settings, run, loc)
        } else if lower.starts_with("steam_") {
            None
        } else {
            value(&run.rich_presence, key).map(str::to_owned)
        };
        if let Some(text) = text {
            out.insert(key.clone(), text);
        }
    }
    out
}

/// `(size, max)`: from the run's party when both are known and `1 <= size <= max`, else
/// `steam_player_group_size` when the run knows a max; otherwise none.
pub fn party(run: &RunState) -> Option<(u32, u32)> {
    let valid = |size: u32, max: u32| (1..=max).contains(&size).then_some((size, max));
    let max = run.party.and_then(|p| p.max)?;
    if let Some(size) = run.party.and_then(|p| p.size) {
        return valid(size, max);
    }
    let size = value(&run.rich_presence, GROUP_SIZE_KEY)?
        .trim()
        .parse()
        .ok()?;
    valid(size, max)
}
