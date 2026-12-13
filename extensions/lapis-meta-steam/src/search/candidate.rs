//! A game as a candidate: what a search or a tag offers the host.

use std::collections::HashMap;

use chrono::{DateTime, Datelike};

use super::{address, cut, Artwork, Candidate};
use super::{MAX_DESCRIPTION_CHARS, MAX_TAGS, MAX_TAG_CHARS, MAX_TITLE_CHARS};
use crate::map::artwork::asset_url;
use crate::map::given;
use crate::steam::store_items::{Assets, Item};
use crate::steam::storesearch::Hit;
use crate::text;

const FIRST_YEAR: i32 = 1900;
const LAST_YEAR: i32 = 2200;

/// The candidate for an app, from what GetItems or a query found (`item`) and what the
/// search box found (`hit`). `None` when there is no title.
pub(crate) fn build(
    app_id: u32,
    item: Option<&Item>,
    hit: Option<&Hit>,
    names: &HashMap<u32, String>,
) -> Option<Candidate> {
    let title = item
        .and_then(|i| i.name.as_deref())
        .and_then(given)
        .or_else(|| hit.and_then(|h| given(&h.name)))?;
    let assets = item.and_then(|i| i.assets.as_ref());
    let tiny = hit.and_then(|h| h.tiny_image.clone());
    let description = item
        .and_then(|i| i.basic_info.as_ref())
        .and_then(|b| b.short_description.as_deref())
        .and_then(|d| given(&text::plain(d)));
    Some(Candidate {
        canonical_id: format!("steam:{app_id}"),
        title: cut(&title, MAX_TITLE_CHARS),
        release_year: item.and_then(year),
        tags: item.map(|i| tags(i, names)).unwrap_or_default(),
        artwork: artwork(assets, tiny),
        short_description: description.map(|d| cut(&d, MAX_DESCRIPTION_CHARS)),
    })
}

fn artwork(assets: Option<&Assets>, tiny: Option<String>) -> Artwork {
    let url = |file: fn(&Assets) -> Option<&String>| {
        let assets = assets?;
        asset_url(assets, file(assets).map(String::as_str))
    };
    let capsule = url(|a| a.main_capsule.as_ref());
    let tiny = tiny.filter(|t| t.starts_with("https://"));
    Artwork {
        capsule_url: capsule.or(tiny).and_then(address),
        cover_url: url(|a| a.library_capsule_2x.as_ref())
            .or_else(|| url(|a| a.library_capsule.as_ref()))
            .and_then(address),
        header_url: url(|a| a.header.as_ref()).and_then(address),
        hero_url: url(|a| a.library_hero_2x.as_ref())
            .or_else(|| url(|a| a.library_hero.as_ref()))
            .and_then(address),
    }
}

/// The year of release, when it is a believable one.
fn year(item: &Item) -> Option<u16> {
    let release = item.release.as_ref()?;
    let seconds = release
        .steam_release_date
        .or(release.original_release_date)?;
    let year = DateTime::from_timestamp(seconds, 0)?.year();
    u16::try_from(year)
        .ok()
        .filter(|_| (FIRST_YEAR..=LAST_YEAR).contains(&year))
}

/// The names of the tags with the most votes first; tags without a known name are left out.
fn tags(item: &Item, names: &HashMap<u32, String>) -> Vec<String> {
    let mut voted: Vec<_> = item.tags.iter().collect();
    voted.sort_by_key(|t| std::cmp::Reverse(t.weight));
    let named = voted.into_iter().filter_map(|t| names.get(&t.tagid));
    let named = named
        .filter_map(|n| given(n))
        .map(|n| cut(&n, MAX_TAG_CHARS));
    named.take(MAX_TAGS).collect()
}

/// The picture of a game for a tag's card: its cover, else its header, else its capsule.
pub(crate) fn art_url(item: &Item) -> Option<String> {
    let artwork = artwork(item.assets.as_ref(), None);
    artwork
        .cover_url
        .or(artwork.header_url)
        .or(artwork.capsule_url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::store_items::{BasicInfo, Release, TagRef};

    fn names() -> HashMap<u32, String> {
        let pairs = [(1, "Indie"), (2, "Action"), (3, "  "), (4, "Co-op")];
        pairs.into_iter().map(|(i, n)| (i, n.to_owned())).collect()
    }

    fn assets() -> Assets {
        Assets {
            asset_url_format: Some("steam/apps/7/${FILENAME}?t=2".into()),
            main_capsule: Some("a/capsule_616x353.jpg".into()),
            header: Some("header.jpg".into()),
            library_capsule: Some("lc.jpg".into()),
            library_hero: Some("lh.jpg".into()),
            library_hero_2x: Some("lh2.jpg".into()),
            ..Assets::default()
        }
    }

    fn item() -> Item {
        let tag = |tagid, weight| TagRef { tagid, weight };
        Item {
            id: 7,
            success: 1,
            name: Some(" Seven ".into()),
            basic_info: Some(BasicInfo {
                short_description: Some("A &amp; B <b>game</b>".into()),
            }),
            release: Some(Release {
                steam_release_date: Some(1_516_898_280),
                ..Release::default()
            }),
            assets: Some(assets()),
            tags: vec![tag(1, 5), tag(2, 50), tag(3, 40), tag(99, 30), tag(4, 10)],
            ..Item::default()
        }
    }

    fn hit(tiny: Option<&str>) -> Hit {
        Hit {
            kind: "app".into(),
            name: "Hit name".into(),
            id: 7,
            tiny_image: tiny.map(str::to_owned),
        }
    }

    #[test]
    fn an_item_becomes_a_candidate() {
        let c = build(7, Some(&item()), Some(&hit(None)), &names()).unwrap();
        assert_eq!(c.canonical_id, "steam:7");
        assert_eq!(c.title, "Seven");
        assert_eq!(c.release_year, Some(2018));
        assert_eq!(c.tags, ["Action", "Co-op", "Indie"]);
        assert_eq!(c.short_description.as_deref(), Some("A & B game"));
        let art = c.artwork;
        let base = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/7/";
        assert_eq!(
            art.capsule_url,
            Some(format!("{base}a/capsule_616x353.jpg?t=2"))
        );
        assert_eq!(art.cover_url, Some(format!("{base}lc.jpg?t=2")));
        assert_eq!(art.header_url, Some(format!("{base}header.jpg?t=2")));
        assert_eq!(art.hero_url, Some(format!("{base}lh2.jpg?t=2")));
    }

    #[test]
    fn a_hit_alone_gives_a_title_and_a_capsule() {
        let tiny = "https://shared.akamai.steamstatic.com/x/capsule_231x87.jpg";
        let c = build(7, None, Some(&hit(Some(tiny))), &names()).unwrap();
        assert_eq!(c.title, "Hit name");
        assert_eq!(c.artwork.capsule_url.as_deref(), Some(tiny));
        assert!(c.tags.is_empty() && c.release_year.is_none());
        let plain = build(7, None, Some(&hit(Some("http://x/y.jpg"))), &names()).unwrap();
        assert_eq!(plain.artwork, Artwork::default());
    }

    #[test]
    fn without_a_title_there_is_no_candidate() {
        let mut blank = item();
        blank.name = Some("  ".into());
        assert!(build(7, Some(&blank), None, &names()).is_none());
    }

    #[test]
    fn the_year_comes_from_the_other_date_and_must_be_believable() {
        let mut it = item();
        it.release = Some(Release {
            original_release_date: Some(0),
            ..Release::default()
        });
        assert_eq!(year(&it), Some(1970).filter(|y| *y >= 1900));
        it.release = Some(Release {
            original_release_date: Some(1_000_000_000),
            ..Release::default()
        });
        assert_eq!(year(&it), Some(2001));
        it.release = None;
        assert_eq!(year(&it), None);
    }

    #[test]
    fn at_most_32_tags_each_cut_to_64_characters() {
        let mut it = item();
        let many: HashMap<u32, String> = (0..40).map(|i| (i, "é".repeat(80))).collect();
        it.tags = (0..40).map(|tagid| TagRef { tagid, weight: 1 }).collect();
        let tags = tags(&it, &many);
        assert_eq!(tags.len(), 32);
        assert!(tags.iter().all(|t| t.chars().count() == 64));
    }

    #[test]
    fn a_tag_card_prefers_the_cover() {
        let it = item();
        assert!(art_url(&it).unwrap().contains("lc.jpg"));
        let mut bare = item();
        bare.assets.as_mut().unwrap().library_capsule = None;
        assert!(art_url(&bare).unwrap().contains("header.jpg"));
        bare.assets = None;
        assert_eq!(art_url(&bare), None);
    }
}
