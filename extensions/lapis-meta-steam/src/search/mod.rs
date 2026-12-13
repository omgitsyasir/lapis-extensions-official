//! `search` and `discover`: what the host is told, and how it is found.
//!
//! The limits repeat what the host keeps of an answer (lapis-core's `search_check`), so that
//! nothing sent is thrown away there.

pub(crate) mod candidate;
mod curated;
pub(crate) mod discover;
pub(crate) mod find;

use serde::Serialize;

/// The most tags of one candidate.
const MAX_TAGS: usize = 32;
const MAX_TAG_CHARS: usize = 64;
const MAX_TITLE_CHARS: usize = 256;
const MAX_DESCRIPTION_CHARS: usize = 1024;
const MAX_NAME_CHARS: usize = 128;
/// The most art addresses of one tag.
pub(crate) const MAX_ART: usize = 4;
const MAX_URL_BYTES: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    pub canonical_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_year: Option<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Artwork::is_empty")]
    pub artwork: Artwork,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Artwork {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capsule_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hero_url: Option<String>,
}

impl Artwork {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SearchResult {
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct TagsResult {
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Group {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: &'static str,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Tag {
    /// Steam's tag id, in decimal.
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_count: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub art_urls: Vec<String>,
}

/// The first `max` characters of `text`.
fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// An address the host keeps: on the web, whole and short enough.
fn address(url: String) -> Option<String> {
    let fits = url.len() <= MAX_URL_BYTES && crate::map::is_web(&url);
    fits.then_some(url)
}

/// A source that failed only takes away what it would have added.
fn left_out(error: &crate::error::Error) {
    eprintln!("warning: part of the answer is left out: {error}");
}
