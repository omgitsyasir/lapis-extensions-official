//! `achievements`, from either source.

use std::collections::HashSet;

use super::artwork::CDN;
use super::{given, is_web};
use crate::description::{Achievement, Image, ImageKind};
use crate::steam::achievements::{IconSource, Raw};

const MAX_ACHIEVEMENTS: usize = 10_000;
const MAX_API_NAME_BYTES: usize = 256;

/// In Steam's order. Entries without a usable api name, and repeats, are left out. The api
/// name is kept as it is, since the game asks for it exactly.
pub(crate) fn build(app_id: u32, raw: Vec<Raw>) -> Vec<Achievement> {
    let mut seen = HashSet::new();
    let mut usable = move |name: &str| {
        !name.trim().is_empty() && name.len() <= MAX_API_NAME_BYTES && seen.insert(name.to_owned())
    };
    raw.into_iter()
        .filter(|a| usable(&a.api_name))
        .take(MAX_ACHIEVEMENTS)
        .map(|a| Achievement {
            name: given(&a.name)
                .or_else(|| given(&a.api_name))
                .unwrap_or_default(),
            description: given(&a.description),
            hidden: a.hidden,
            global_percent: a.percent.as_deref().and_then(percent),
            icon: a.icon.and_then(|i| icon(app_id, i)),
            icon_locked: a.icon_locked.and_then(|i| icon(app_id, i)),
            api_name: a.api_name,
        })
        .collect()
}

/// `contains` is false for NaN and the infinities.
fn percent(text: &str) -> Option<f32> {
    let percent: f32 = text.trim().parse().ok()?;
    (0.0..=100.0).contains(&percent).then_some(percent)
}

fn icon(app_id: u32, source: IconSource) -> Option<Image> {
    let url = match source {
        IconSource::File(file) => {
            let plain = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
            if file.is_empty() || file.contains("..") || !file.bytes().all(plain) {
                return None;
            }
            format!("{CDN}/community_assets/images/apps/{app_id}/{file}")
        }
        IconSource::Url(url) => {
            if !url.starts_with("https://") || !is_web(&url) {
                return None;
            }
            url
        }
    };
    Some(Image::new(ImageKind::Icon, url))
}
