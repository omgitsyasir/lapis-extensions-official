//! The Discord `SET_ACTIVITY` payload, with Discord's field limits applied when building.

use serde::{Deserialize, Serialize};

/// Shortest and longest text field (name, details, state, image texts), in characters.
pub const MIN_TEXT: usize = 2;
pub const MAX_TEXT: usize = 128;
/// Longest button label, in characters.
pub const MAX_LABEL: usize = 32;
/// Longest button or image URL, in bytes.
pub const MAX_BUTTON_URL: usize = 512;
/// Longest `details_url`, `state_url`, `large_url` or `small_url`, in characters.
pub const MAX_LINK_URL: usize = 256;
/// The activity type "Playing".
pub const TYPE_PLAYING: u8 = 0;

/// `status_display_type` values: which field the member list shows.
pub const DISPLAY_NAME: u8 = 0;
pub const DISPLAY_STATE: u8 = 1;
pub const DISPLAY_DETAILS: u8 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timestamps {
    /// Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    /// Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assets {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub large_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// `[current, max]`, both at least 1.
    pub size: [u32; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    pub url: String,
}

/// One activity. `None` fields and empty lists are left out of the JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub kind: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_display_type: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<Timestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<Assets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party: Option<Party>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
}

/// Cuts `text` to `max` characters, ending in `…` when cut.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// A text field: trimmed, cut to [`MAX_TEXT`], dropped under [`MIN_TEXT`] characters.
pub fn text_field(text: &str) -> Option<String> {
    let text = text.trim();
    (text.chars().count() >= MIN_TEXT).then(|| truncate(text, MAX_TEXT))
}

/// The activity name: trimmed, 1 to [`MAX_TEXT`] characters, dropped when empty.
pub fn name_field(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| truncate(text, MAX_TEXT))
}

/// A button label: trimmed, cut to [`MAX_LABEL`], dropped when empty.
pub fn label_field(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| truncate(text, MAX_LABEL))
}

/// Whether `url` is `https://` with at least a host character.
fn is_https(url: &str) -> bool {
    url.strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty())
}

/// A button or image URL: https only, at most [`MAX_BUTTON_URL`] bytes.
pub fn button_url(url: &str) -> Option<String> {
    let url = url.trim();
    (is_https(url) && url.len() <= MAX_BUTTON_URL).then(|| url.to_owned())
}

/// A `*_url` field: https only, at most [`MAX_LINK_URL`] characters.
pub fn link_url(url: &str) -> Option<String> {
    let url = url.trim();
    (is_https(url) && url.chars().count() <= MAX_LINK_URL).then(|| url.to_owned())
}
