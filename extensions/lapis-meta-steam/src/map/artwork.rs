//! Image addresses on Steam's CDN; `media` downloads them.

use super::is_web;
use crate::description::{Image, ImageKind};
use crate::steam::appdetails::AppData;
use crate::steam::store_items::Assets;

pub(crate) const CDN: &str = "https://shared.fastly.steamstatic.com";
const MAX_IMAGES: usize = 256;

/// A relative path that stays on the CDN.
pub(crate) fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains("..")
        && !name.contains([':', '\\'])
        && !name.chars().any(char::is_control)
}

/// The URL of a store asset, from `asset_url_format` and a file name of `assets`.
pub(crate) fn asset_url(assets: &Assets, file: Option<&str>) -> Option<String> {
    let format = assets.asset_url_format.as_deref()?;
    let file = file?;
    if !safe(format) || !safe(file) || !format.contains("${FILENAME}") {
        return None;
    }
    let path = format.replace("${FILENAME}", file);
    Some(format!("{CDN}/store_item_assets/{path}"))
}

/// The larger file, with the smaller as its thumbnail; either alone does.
fn sized(
    kind: ImageKind,
    assets: &Assets,
    large: &Option<String>,
    small: &Option<String>,
) -> Option<Image> {
    let large = asset_url(assets, large.as_deref());
    let small = asset_url(assets, small.as_deref());
    match (large, small) {
        (Some(large), small) => Some(Image {
            thumb_url: small.filter(|s| *s != large),
            ..Image::new(kind, large)
        }),
        (None, small) => small.map(|url| Image::new(kind, url)),
    }
}

fn icon(app_id: u32, assets: &Assets) -> Option<Image> {
    let hash = assets.community_icon.as_deref()?;
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let url = format!("{CDN}/community_assets/images/apps/{app_id}/{hash}.jpg");
    Some(Image::new(ImageKind::Icon, url))
}

/// The library logo's address. `file` is the `library_assets_full.library_logo` path from
/// the app info (`<hash>/logo_2x.png`, or `logo_2x.png` for older apps); without one the
/// plain `logo.png` path is used, which only older apps still have.
pub(crate) fn logo_url(app_id: u32, file: Option<&str>) -> String {
    let file = file.filter(|name| safe(name)).unwrap_or("logo.png");
    format!("{CDN}/store_item_assets/steam/apps/{app_id}/{file}")
}

/// `logo` is the logo's address when the app has one.
pub(crate) fn build(
    app_id: u32,
    data: Option<&AppData>,
    assets: Option<&Assets>,
    logo: Option<&str>,
) -> Vec<Image> {
    let mut images = Vec::new();
    let mut header = None;
    if let Some(assets) = assets {
        images.extend(sized(
            ImageKind::Poster,
            assets,
            &assets.library_capsule_2x,
            &assets.library_capsule,
        ));
        images.extend(sized(
            ImageKind::Hero,
            assets,
            &assets.library_hero_2x,
            &assets.library_hero,
        ));
        // The Header slot is the landscape capsule (616x353), which already carries the
        // game's title; the 2x capsule comes first, then the older header sizes.
        header = sized(
            ImageKind::Header,
            assets,
            &assets.main_capsule_2x,
            &assets.main_capsule,
        )
        .or_else(|| sized(ImageKind::Header, assets, &assets.header_2x, &assets.header));
    }
    let page_header = || {
        let url = data?.header_image.clone().filter(|u| is_web(u))?;
        Some(Image::new(ImageKind::Header, url))
    };
    images.extend(header.or_else(page_header));
    images.extend(assets.and_then(|a| icon(app_id, a)));
    if let Some(url) = logo {
        images.push(Image::new(ImageKind::Logo, url.to_owned()));
    }
    let screenshots = data.map(|d| d.screenshots.as_slice()).unwrap_or_default();
    let screenshots = screenshots.iter().filter(|s| is_web(&s.path_full));
    let room = MAX_IMAGES - images.len();
    images.extend(
        (0..)
            .zip(screenshots)
            .take(room)
            .map(|(order, shot)| Image {
                thumb_url: Some(shot.path_thumbnail.clone()).filter(|u| is_web(u)),
                sort_order: Some(order),
                ..Image::new(ImageKind::Screenshot, shot.path_full.clone())
            }),
    );
    images
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::appdetails::Screenshot;

    fn assets(format: &str) -> Assets {
        Assets {
            asset_url_format: Some(format.into()),
            ..Assets::default()
        }
    }

    #[test]
    fn asset_urls_fill_in_the_file_name_and_stay_on_the_cdn() {
        let good = assets("steam/apps/1/${FILENAME}?t=2");
        let url = asset_url(&good, Some("abc/header.jpg"));
        assert_eq!(
            url.as_deref(),
            Some(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1/abc/header.jpg?t=2"
            )
        );
        for bad in ["../x", "http://x", "a\\b", "/x", "a\nb", ""] {
            assert_eq!(asset_url(&good, Some(bad)), None, "{bad:?}");
        }
        assert_eq!(asset_url(&assets("steam/apps/1/x"), Some("a")), None);
        assert_eq!(asset_url(&assets("https://e/${FILENAME}"), Some("a")), None);
    }

    #[test]
    fn at_most_256_images() {
        let shot = |i: u32| Screenshot {
            path_thumbnail: String::new(),
            path_full: format!("https://example.invalid/{i}.jpg"),
        };
        let data = AppData {
            header_image: Some("https://example.invalid/h.jpg".into()),
            screenshots: (0..300).map(shot).collect(),
            ..AppData::default()
        };
        let images = build(
            1,
            Some(&data),
            None,
            Some("https://example.invalid/logo.png"),
        );
        assert_eq!(images.len(), MAX_IMAGES);
        assert_eq!(images[0].kind, ImageKind::Header);
        assert_eq!(images[1].kind, ImageKind::Logo);
    }

    #[test]
    fn the_header_prefers_the_616x353_store_capsule_then_the_older_sizes() {
        let base = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1/";
        let mut capsule = assets("steam/apps/1/${FILENAME}?t=2");
        capsule.main_capsule_2x = Some("a/capsule_616x353_2x.jpg".into());
        capsule.main_capsule = Some("a/capsule_616x353.jpg".into());
        capsule.header_2x = Some("b/header_2x.jpg".into());
        capsule.header = Some("b/header.jpg".into());
        let images = build(1, None, Some(&capsule), None);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].kind, ImageKind::Header);
        assert_eq!(
            images[0].remote_url,
            format!("{base}a/capsule_616x353_2x.jpg?t=2")
        );
        assert_eq!(
            images[0].thumb_url.as_deref(),
            Some(format!("{base}a/capsule_616x353.jpg?t=2").as_str())
        );

        let mut small = assets("steam/apps/1/${FILENAME}?t=2");
        small.main_capsule = Some("a/capsule_616x353.jpg".into());
        small.header_2x = Some("b/header_2x.jpg".into());
        let images = build(1, None, Some(&small), None);
        assert_eq!(
            images[0].remote_url,
            format!("{base}a/capsule_616x353.jpg?t=2")
        );
        assert_eq!(images[0].thumb_url, None);

        let mut older = assets("steam/apps/1/${FILENAME}?t=2");
        older.header_2x = Some("b/header_2x.jpg".into());
        older.header = Some("b/header.jpg".into());
        let images = build(1, None, Some(&older), None);
        assert_eq!(images[0].remote_url, format!("{base}b/header_2x.jpg?t=2"));
        assert_eq!(
            images[0].thumb_url.as_deref(),
            Some(format!("{base}b/header.jpg?t=2").as_str())
        );
    }

    #[test]
    fn the_logo_uses_the_hashed_fastly_path_or_the_plain_one() {
        let hashed = logo_url(4150720, Some("46dde/logo_2x.png"));
        assert_eq!(
            hashed,
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/4150720/46dde/logo_2x.png"
        );
        let plain = logo_url(7, None);
        assert_eq!(
            plain,
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/7/logo.png"
        );
        assert!(!logo_url(7, Some("../x")).contains(".."));
    }
}
