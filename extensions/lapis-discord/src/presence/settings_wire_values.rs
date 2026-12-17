//! One mapper per stored value shape (the launcher's `DiscordSettings`). Each returns `None`
//! when the value does not map (wrong type, unknown enum value, out of range, too long): the
//! key then counts as unset at that layer.

use serde_json::Value;

use super::host::HostParams;
use super::settings::{
    ButtonKind, LargeImage, NameChoice, Privacy, Rule, RuleMatch, SmallImage, StatusTextSource,
    Timer, UnresolvedToken,
};
use super::settings_merge::{
    is_sendable_url, MAX_BUTTONS, MAX_BUTTON_LABEL, MAX_RULES, MAX_TEMPLATE,
};

/// Longest rule value, in characters.
pub(super) const MAX_RULE_VALUE: usize = 128;
/// Longest Steam rich-presence key in `steamKeys`, in characters.
pub(super) const MAX_STEAM_KEY: usize = 64;
/// Most entries in `steamKeys`.
pub(super) const MAX_STEAM_KEYS: usize = 64;

/// `clickable`: which part of the card links to the store page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Clickable {
    Off,
    Title,
    Line2,
    Art,
}

/// `steamFields`, before it is combined with `steamKeys`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SteamMode {
    None,
    Status,
    Keys,
}

/// The value of `table` named by the string `value`.
fn choose<T: Copy>(value: &Value, table: &[(&str, T)]) -> Option<T> {
    let name = value.as_str()?;
    table.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

pub(super) fn flag(value: &Value) -> Option<bool> {
    value.as_bool()
}

pub(super) fn privacy(value: &Value) -> Option<Privacy> {
    choose(
        value,
        &[
            ("full", Privacy::Full),
            ("gameOnly", Privacy::GameOnly),
            ("generic", Privacy::Generic),
            ("off", Privacy::Off),
        ],
    )
}

pub(super) fn member_list(value: &Value) -> Option<StatusTextSource> {
    choose(
        value,
        &[
            ("name", StatusTextSource::GameTitle),
            ("line1", StatusTextSource::Line1),
            ("line2", StatusTextSource::Line2),
            ("appName", StatusTextSource::AppName),
        ],
    )
}

pub(super) fn timer(value: &Value) -> Option<Timer> {
    choose(
        value,
        &[
            ("session", Timer::SessionElapsed),
            ("none", Timer::None),
            ("total", Timer::TotalPlaytime),
        ],
    )
}

pub(super) fn large_image(value: &Value) -> Option<LargeImage> {
    choose(
        value,
        &[
            ("cover", LargeImage::Cover),
            ("hero", LargeImage::Hero),
            ("icon", LargeImage::Icon),
            ("logo", LargeImage::Logo),
        ],
    )
}

pub(super) fn small_image(value: &Value) -> Option<SmallImage> {
    choose(
        value,
        &[
            ("lapis", SmallImage::LapisLogo),
            ("platform", SmallImage::PlatformIcon),
            ("device", SmallImage::Device),
            ("none", SmallImage::None),
        ],
    )
}

pub(super) fn unresolved(value: &Value) -> Option<UnresolvedToken> {
    choose(
        value,
        &[
            ("hide", UnresolvedToken::Hide),
            ("fallback", UnresolvedToken::Fallback),
            ("raw", UnresolvedToken::Raw),
        ],
    )
}

pub(super) fn name(value: &Value) -> Option<NameChoice> {
    choose(
        value,
        &[
            ("game", NameChoice::GameIfPossible),
            ("lapis", NameChoice::Lapis),
        ],
    )
}

pub(super) fn steam_fields(value: &Value) -> Option<SteamMode> {
    choose(
        value,
        &[
            ("none", SteamMode::None),
            ("status", SteamMode::Status),
            ("keys", SteamMode::Keys),
        ],
    )
}

pub(super) fn clickable(value: &Value) -> Option<Clickable> {
    choose(
        value,
        &[
            ("off", Clickable::Off),
            ("title", Clickable::Title),
            ("line2", Clickable::Line2),
            ("art", Clickable::Art),
        ],
    )
}

/// A string of at most `max` characters.
pub(super) fn text(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?;
    (text.chars().count() <= max).then(|| text.to_owned())
}

/// A `TextLine` (`{preset, template}`) as a template: the launcher preview's preset texts,
/// or the custom template (at most [`MAX_TEMPLATE`] characters; absent is empty).
pub(super) fn line(value: &Value) -> Option<String> {
    let line = value.as_object()?;
    let preset = match line.get("preset")?.as_str()? {
        "title" => "{title}",
        "status" => "{status}",
        "achievements" => "{achievements}",
        "playtime" => "{playtime} played",
        "none" => "",
        "custom" => {
            return match line.get("template") {
                None => Some(String::new()),
                Some(template) => text(template, MAX_TEMPLATE),
            }
        }
        _ => return None,
    };
    Some(preset.to_owned())
}

/// Most `idleHideMinutes` (the schemas' `maximum`).
pub(super) const MAX_IDLE_MINUTES: u32 = 1440;
/// Most `achievementFlashSeconds` (the schemas' `maximum`).
pub(super) const MAX_FLASH_SECONDS: u32 = 300;

/// `null` is off (`Some(None)`); a whole number of at least 1 is that count, at most `max`
/// (a larger one becomes `max`); anything else (0, negative, fractional, `5.0`, a string)
/// does not map.
pub(super) fn nullable_count(value: &Value, max: u32) -> Option<Option<u32>> {
    if value.is_null() {
        return Some(None);
    }
    let count = u32::try_from(value.as_u64()?).map_or(max, |n| n.min(max));
    (count >= 1).then_some(Some(count))
}

fn rule(item: &Value) -> Option<Rule> {
    let item = item.as_object()?;
    let raw = item.get("value")?.as_str()?;
    let value = raw.trim();
    if value.is_empty() || raw.chars().count() > MAX_RULE_VALUE {
        return None;
    }
    let privacy = privacy(item.get("privacy")?)?;
    let matcher = match item.get("kind")?.as_str()? {
        "tag" => RuleMatch::Tag(value.to_owned()),
        "collection" => RuleMatch::Collection(value.to_owned()),
        _ => return None,
    };
    Some(Rule { matcher, privacy })
}

/// `rules`, item by item: a bad item is skipped; at most [`MAX_RULES`] are kept.
pub(super) fn rules(value: &Value) -> Option<Vec<Rule>> {
    let items = value.as_array()?;
    Some(items.iter().filter_map(rule).take(MAX_RULES).collect())
}

/// `steamKeys`: non-empty trimmed strings of at most [`MAX_STEAM_KEY`] characters, first
/// occurrence kept, at most [`MAX_STEAM_KEYS`].
pub(super) fn steam_keys(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    let mut keys: Vec<String> = Vec::new();
    for item in items {
        let Some(raw) = item.as_str() else { continue };
        let key = raw.trim();
        if key.is_empty() || raw.chars().count() > MAX_STEAM_KEY || keys.iter().any(|k| k == key) {
            continue;
        }
        keys.push(key.to_owned());
        if keys.len() == MAX_STEAM_KEYS {
            break;
        }
    }
    Some(keys)
}

fn button(item: &Value) -> Option<ButtonKind> {
    let item = item.as_object()?;
    match item.get("kind")?.as_str()? {
        "store" => Some(ButtonKind::StorePage),
        "website" => Some(ButtonKind::Website),
        "pcgamingwiki" => Some(ButtonKind::PcGamingWiki),
        "custom" => {
            let label = item.get("label")?.as_str()?;
            let url = item.get("url")?.as_str()?;
            let fits = !label.trim().is_empty() && label.chars().count() <= MAX_BUTTON_LABEL;
            (fits && is_sendable_url(url)).then(|| ButtonKind::Custom {
                label: label.to_owned(),
                url: url.to_owned(),
            })
        }
        _ => None,
    }
}

/// `buttons`, item by item: `none`, an unknown kind or a custom button without a label of
/// 1 to [`MAX_BUTTON_LABEL`] characters or a sendable URL is skipped; at most
/// [`MAX_BUTTONS`] are kept.
pub(super) fn buttons(value: &Value) -> Option<Vec<ButtonKind>> {
    let items = value.as_array()?;
    Some(items.iter().filter_map(button).take(MAX_BUTTONS).collect())
}

/// A per-game `applicationId`: 17 to 20 ASCII digits; `""` or anything else is none.
pub(super) fn application_id(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|id| HostParams::is_application_id(id))
        .map(str::to_owned)
}
