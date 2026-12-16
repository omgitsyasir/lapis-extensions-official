//! The pieces of [`super::build`]: images, buttons, links, timer and the header fields.

use super::activity::{
    button_url, label_field, link_url, name_field, text_field, Activity, Button, Timestamps,
    DISPLAY_DETAILS, DISPLAY_NAME, DISPLAY_STATE,
};
use super::input::{Art, GameFacts, RunState};
use super::settings::{
    ButtonKind, LargeImage, NameChoice, Settings, SmallImage, StatusTextSource, Timer,
};
use super::template::{format_playtime, render, Vars};

/// The Lapis logo asset key of the Discord application.
pub const ASSET_LAPIS: &str = "lapis";
/// The device asset key.
pub const ASSET_DEVICE: &str = "device";
/// Prefix of a platform icon asset key: `platform-<platform>`.
pub const ASSET_PLATFORM_PREFIX: &str = "platform-";
/// Hover text of the Lapis logo where the game must not show.
pub const LAPIS_TEXT: &str = "Lapis";

/// The large image: the chosen art, then cover, hero, icon, logo (remote https URLs only),
/// then the Lapis logo asset.
pub fn large_image(choice: LargeImage, art: &Art) -> String {
    let chosen = match choice {
        LargeImage::Cover => &art.cover,
        LargeImage::Hero => &art.hero,
        LargeImage::Icon => &art.icon,
        LargeImage::Logo => &art.logo,
    };
    [chosen, &art.cover, &art.hero, &art.icon, &art.logo]
        .into_iter()
        .flatten()
        .find_map(|url| button_url(url))
        .unwrap_or_else(|| ASSET_LAPIS.to_owned())
}

/// `platform-<platform>`: lowercase, spaces and `_` as `-`, other characters dropped.
pub fn platform_asset(platform: &str) -> Option<String> {
    let slug: String = platform
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'a'..='z' | '0'..='9' | '-' => Some(c),
            ' ' | '_' => Some('-'),
            _ => None,
        })
        .collect();
    (!slug.is_empty()).then(|| format!("{ASSET_PLATFORM_PREFIX}{slug}"))
}

/// The small image key and hover text.
pub fn small_image(
    settings: &Settings,
    facts: &GameFacts,
    run: &RunState,
    vars: &Vars,
) -> (Option<String>, Option<String>) {
    match settings.small_image {
        SmallImage::LapisLogo => (
            Some(ASSET_LAPIS.to_owned()),
            text_field(&render(&settings.small_image_text, vars)),
        ),
        SmallImage::PlatformIcon => match facts.platform.as_deref().and_then(platform_asset) {
            Some(key) => (Some(key), facts.platform.as_deref().and_then(text_field)),
            None => (None, None),
        },
        SmallImage::Device => match run.device.as_deref() {
            Some(device) => (Some(ASSET_DEVICE.to_owned()), text_field(device)),
            None => (None, None),
        },
        SmallImage::None => (None, None),
    }
}

/// The store page, else the website, as a `*_url` value.
pub fn store_link(facts: &GameFacts) -> Option<String> {
    let links = &facts.links;
    links
        .store
        .as_deref()
        .and_then(link_url)
        .or_else(|| links.website.as_deref().and_then(link_url))
}

/// The PCGamingWiki page: the link, else the lookup by Steam app id.
pub fn pcgamingwiki(facts: &GameFacts) -> Option<String> {
    facts.links.pcgamingwiki.clone().or_else(|| {
        facts
            .steam_app_id
            .map(|id| format!("https://www.pcgamingwiki.com/api/appid.php?appid={id}"))
    })
}

/// At most two buttons; a button without a link is skipped.
pub fn buttons(settings: &Settings, facts: &GameFacts) -> Vec<Button> {
    settings
        .buttons
        .iter()
        .filter_map(|kind| {
            let (label, url) = match kind {
                ButtonKind::StorePage => ("Store page", facts.links.store.clone()),
                ButtonKind::Website => ("Website", facts.links.website.clone()),
                ButtonKind::PcGamingWiki => ("PCGamingWiki", pcgamingwiki(facts)),
                ButtonKind::Custom { label, url } => (label.as_str(), Some(url.clone())),
            };
            Some(Button {
                label: label_field(label)?,
                url: button_url(&url?)?,
            })
        })
        .take(2)
        .collect()
}

/// `timestamps.start` (seconds) for the session timer; none otherwise.
pub fn timestamps(timer: Timer, run: &RunState) -> Option<Timestamps> {
    (timer == Timer::SessionElapsed).then_some(Timestamps {
        start: Some(run.started_at_unix_ms / 1000),
        end: None,
    })
}

/// Line 2 with ` · <playtime> played` appended (or as the whole line when empty).
pub fn with_playtime(line2: &str, seconds: u64) -> String {
    let played = format!("{} played", format_playtime(seconds));
    if line2.trim().is_empty() {
        played
    } else {
        format!("{line2} · {played}")
    }
}

/// The header: `name` and `status_display_type`. Kept in one place because Discord's
/// handling of the header may change (see the docs).
///
/// - `title` is `None` (Generic) or `name` is `lapis`: both omitted, Discord shows the
///   application's name.
/// - `appName`: name omitted (the application's name), type 0.
/// - Otherwise name = title, and a line whose text equals the name is dropped (with its
///   link), so the card never shows the title twice.
/// - `gameTitle`: type 0 (the name, which is the title).
/// - `line1`: type 2 when there are details, else 0.
/// - `line2`: type 1 when there is a state, else 0.
pub fn header_fields(activity: &mut Activity, settings: &Settings, title: Option<&str>) {
    activity.name = None;
    activity.status_display_type = None;
    let Some(title) = title.and_then(name_field) else {
        return;
    };
    if settings.name == NameChoice::Lapis {
        return;
    }
    if settings.status_text_source == StatusTextSource::AppName {
        activity.status_display_type = Some(DISPLAY_NAME);
        return;
    }
    if activity.details.as_deref().map(str::trim) == Some(title.as_str()) {
        activity.details = None;
        activity.details_url = None;
    }
    if activity.state.as_deref().map(str::trim) == Some(title.as_str()) {
        activity.state = None;
        activity.state_url = None;
    }
    let kind = match settings.status_text_source {
        StatusTextSource::Line1 if activity.details.is_some() => DISPLAY_DETAILS,
        StatusTextSource::Line2 if activity.state.is_some() => DISPLAY_STATE,
        _ => DISPLAY_NAME,
    };
    activity.name = Some(title);
    activity.status_display_type = Some(kind);
}
