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

impl Activity {
    /// Returns a copy stripped of extended fields (`name`, `status_display_type`, `*_url`)
    /// for Discord local RPC clients that reject them, or `None` when none are present.
    pub fn standard_rpc_fallback(&self) -> Option<Activity> {
        let has_extended = self.name.is_some()
            || self.status_display_type.is_some()
            || self.details_url.is_some()
            || self.state_url.is_some()
            || self
                .assets
                .as_ref()
                .is_some_and(|a| a.large_url.is_some() || a.small_url.is_some());
        if !has_extended {
            return None;
        }
        let mut fallback = self.clone();
        if fallback.details.is_none() {
            fallback.details = self.name.as_deref().and_then(text_field);
        }
        fallback.name = None;
        fallback.status_display_type = None;
        fallback.details_url = None;
        fallback.state_url = None;
        if let Some(assets) = fallback.assets.as_mut() {
            assets.large_url = None;
            assets.small_url = None;
        }
        Some(fallback)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_rpc_fallback_returns_none_without_extended_fields() {
        assert_eq!(Activity::default().standard_rpc_fallback(), None);

        let plain = Activity {
            kind: TYPE_PLAYING,
            details: Some("Hollow Knight".to_owned()),
            state: Some("Exploring Greenpath".to_owned()),
            timestamps: Some(Timestamps {
                start: Some(1_700_000_000),
                end: None,
            }),
            assets: Some(Assets {
                large_image: Some("https://cdn.example.com/cover.jpg".to_owned()),
                large_text: Some("Hollow Knight".to_owned()),
                large_url: None,
                small_image: Some("https://cdn.example.com/icon.png".to_owned()),
                small_text: Some("Steam".to_owned()),
                small_url: None,
            }),
            party: Some(Party {
                id: Some("p1".to_owned()),
                size: [1, 4],
            }),
            buttons: vec![Button {
                label: "Store".to_owned(),
                url: "https://store.steampowered.com/app/367520".to_owned(),
            }],
            ..Activity::default()
        };
        assert_eq!(plain.standard_rpc_fallback(), None);
    }

    #[test]
    fn standard_rpc_fallback_strips_extended_fields_and_preserves_standard_ones() {
        let activity = Activity {
            name: Some("Hollow Knight".to_owned()),
            kind: TYPE_PLAYING,
            status_display_type: Some(DISPLAY_DETAILS),
            details: Some("Boss fight".to_owned()),
            details_url: Some("https://store.steampowered.com/app/367520".to_owned()),
            state: Some("Exploring Greenpath".to_owned()),
            state_url: Some("https://www.hollowknight.com".to_owned()),
            timestamps: Some(Timestamps {
                start: Some(1_700_000_000),
                end: Some(1_700_003_600),
            }),
            assets: Some(Assets {
                large_image: Some("https://cdn.example.com/cover.jpg".to_owned()),
                large_text: Some("Cover".to_owned()),
                large_url: Some("https://example.com/large".to_owned()),
                small_image: Some("https://cdn.example.com/small.png".to_owned()),
                small_text: Some("Small".to_owned()),
                small_url: Some("https://example.com/small".to_owned()),
            }),
            party: Some(Party {
                id: Some("party-1".to_owned()),
                size: [2, 4],
            }),
            buttons: vec![Button {
                label: "Website".to_owned(),
                url: "https://www.hollowknight.com".to_owned(),
            }],
        };

        let fallback = activity.standard_rpc_fallback().expect("fallback expected");
        assert_eq!(fallback.name, None);
        assert_eq!(fallback.status_display_type, None);
        assert_eq!(fallback.details_url, None);
        assert_eq!(fallback.state_url, None);
        // Existing details is preserved, not overwritten by name.
        assert_eq!(fallback.details.as_deref(), Some("Boss fight"));
        assert_eq!(fallback.state.as_deref(), Some("Exploring Greenpath"));
        assert_eq!(fallback.timestamps, activity.timestamps);
        assert_eq!(fallback.party, activity.party);
        assert_eq!(fallback.buttons, activity.buttons);
        let assets = fallback.assets.expect("assets preserved");
        assert_eq!(
            assets.large_image.as_deref(),
            Some("https://cdn.example.com/cover.jpg")
        );
        assert_eq!(assets.large_text.as_deref(), Some("Cover"));
        assert_eq!(assets.large_url, None);
        assert_eq!(
            assets.small_image.as_deref(),
            Some("https://cdn.example.com/small.png")
        );
        assert_eq!(assets.small_text.as_deref(), Some("Small"));
        assert_eq!(assets.small_url, None);
    }

    #[test]
    fn standard_rpc_fallback_restores_details_from_name_with_text_field_limits() {
        let normal = Activity {
            name: Some("  Hollow Knight  ".to_owned()),
            details: None,
            ..Activity::default()
        };
        assert_eq!(
            normal.standard_rpc_fallback().and_then(|a| a.details),
            Some("Hollow Knight".to_owned())
        );

        let too_short = Activity {
            name: Some("X".to_owned()),
            details: None,
            ..Activity::default()
        };
        assert_eq!(
            too_short.standard_rpc_fallback().and_then(|a| a.details),
            None
        );

        let long_name = "A".repeat(MAX_TEXT + 10);
        let too_long = Activity {
            name: Some(long_name),
            details: None,
            ..Activity::default()
        };
        let restored = too_long
            .standard_rpc_fallback()
            .and_then(|a| a.details)
            .expect("truncated details");
        assert_eq!(restored.chars().count(), MAX_TEXT);
        assert!(restored.ends_with('…'));
    }
}
