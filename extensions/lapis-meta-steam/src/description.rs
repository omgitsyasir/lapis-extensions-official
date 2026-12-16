//! The result of `describe`, as written. The host ignores members it does not know, so a
//! misspelled name is silently lost; keep these in step with its types (lapis-core's
//! `DescribedMedia`, `DescribedScreenshot` and `DescribedTrailer` for the media members,
//! `lapis_domain::SavePathRule` for `savePaths`). `configPathHints` is the sidecar protocol's
//! member of that name since lapis-core v0.1.0-beta.8 (`[{rule: ConfigPathRule, reason}]`).

use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Description {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artwork: Vec<Image>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dlc: Vec<Dlc>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub achievements: Vec<Achievement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<Media>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screenshots: Vec<Screenshot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trailers: Vec<Trailer>,
    #[serde(rename = "savePaths", skip_serializing_if = "Vec::is_empty")]
    pub save_paths: Vec<SavePath>,
    #[serde(rename = "configPathHints", skip_serializing_if = "Vec::is_empty")]
    pub config_path_hints: Vec<ConfigPathHint>,
}

/// A config path the host may suggest to the player, never applies by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigPathHint {
    pub rule: ConfigRule,
    /// Display text, at most 256 bytes.
    pub reason: &'static str,
}

/// lapis-core's `lapis_domain::ConfigPathRule`: a file pattern from a fixed start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigRule {
    pub path: String,
    pub snapshot: bool,
}

/// Where the game keeps saves, in portable form: lapis-core's `lapis_domain::SavePathRule`,
/// with `kind`, `workingDir` and `isRegex` always left at their defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePath {
    pub path: String,
    /// `windows`, `linux`, `macos`; empty for all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub os: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub recursive: bool,
    /// The platform whose account fills `{StoreUserId}` and `{StoreAccountId}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<&'static str>,
}

/// An image whose kind is given by where it sits (logo, screenshot, trailer poster).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// A downloaded copy of `remote_url`, `/`-separated and below the staging folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub remote_url: String,
}

impl Media {
    pub fn new(remote_url: String) -> Self {
        Self {
            file: None,
            remote_url,
        }
    }
}

/// A screenshot: addresses only, never downloaded.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub full: Media,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb: Option<Media>,
}

/// A trailer: the streams are addresses only and are never downloaded; the poster is
/// copied like artwork.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trailer {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster: Option<Media>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mp4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hls: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub developers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub publishers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<&'static str>,
    /// RFC 3339.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released_on: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub singleplayer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_support: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ratings: Vec<Rating>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub compatibility: Vec<Compatibility>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<Language>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_rating: Option<AgeRating>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Rating {
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Compatibility {
    pub target: &'static str,
    /// `verified`, `playable` or `unsupported`.
    pub level: &'static str,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Language {
    pub code: &'static str,
    pub interface: bool,
    pub audio: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct AgeRating {
    pub board: &'static str,
    pub rating: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ImageKind {
    Poster,
    Hero,
    Logo,
    Header,
    Icon,
    Screenshot,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub kind: ImageKind,
    /// A downloaded copy of `remote_url`, `/`-separated and below the staging folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The same for `thumb_url`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb_file: Option<String>,
    pub remote_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumb_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}

impl Image {
    pub fn new(kind: ImageKind, remote_url: String) -> Self {
        Self {
            kind,
            file: None,
            thumb_file: None,
            remote_url,
            thumb_url: None,
            sort_order: None,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlc {
    pub canonical_id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Image>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Achievement {
    pub api_name: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_percent: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<Image>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_locked: Option<Image>,
}
