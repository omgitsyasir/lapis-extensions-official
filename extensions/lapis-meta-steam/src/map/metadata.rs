//! `metadata`, from `appdetails` with `GetItems` filling in.

use chrono::{DateTime, SecondsFormat};

use super::{given, is_web};
use crate::description::{AgeRating, Compatibility, Language, Metadata, Rating};
use crate::language::tag_of;
use crate::steam::appdetails::AppData;
use crate::steam::store_items::{Item, Summary};
use crate::steam::STORE;
use crate::text::plain;

const SINGLEPLAYER: u32 = 2;

/// RFC 3339 for a release that has happened: the original date if Steam has one, else the
/// date on Steam. The localized date text is never read.
pub(crate) fn released_on(item: &Item) -> Option<String> {
    let release = item.release.as_ref()?;
    if release.coming_soon {
        return None;
    }
    let dates = [release.original_release_date, release.steam_release_date];
    let seconds = dates.into_iter().flatten().find(|&s| s > 0)?;
    let date = DateTime::from_timestamp(seconds, 0)?;
    Some(date.to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// `language` is the Steam name the texts were asked in.
pub(crate) fn build(
    app_id: u32,
    data: Option<&AppData>,
    item: Option<&Item>,
    language: &str,
) -> Metadata {
    let mut metadata = Metadata {
        store_url: Some(format!("{STORE}/app/{app_id}/")),
        ..Metadata::default()
    };
    if let Some(data) = data {
        from_page(&mut metadata, data);
        // Only the English list can be read back to tags.
        if language == "english" {
            metadata.languages = languages(&data.supported_languages);
        }
    }
    if let Some(item) = item {
        from_item(&mut metadata, item);
    }
    // Both say whether it is out; either saying not is believed.
    if data.is_some_and(|d| d.release_date.as_ref().is_some_and(|r| r.coming_soon)) {
        metadata.released_on = None;
    }
    if let Some(score) = data.and_then(|d| d.metacritic.as_ref()).map(|m| m.score) {
        metadata.ratings.push(Rating {
            source: "metacritic",
            score: Some(score),
            percent: None,
            count: None,
            label: None,
        });
    }
    metadata
}

fn from_page(metadata: &mut Metadata, data: &AppData) {
    let text = |html: &str| Some(plain(html)).filter(|t| !t.is_empty());
    metadata.description = text(&data.about_the_game);
    metadata.short_description = text(&data.short_description);
    metadata.developers = data.developers.iter().filter_map(|d| given(d)).collect();
    metadata.publishers = data.publishers.iter().filter_map(|p| given(p)).collect();
    let genres = data.genres.iter();
    metadata.genres = genres.filter_map(|g| given(&g.description)).collect();
    let categories = data.categories.iter();
    metadata.categories = categories.filter_map(|c| given(&c.description)).collect();
    metadata.singleplayer = data.categories.iter().any(|c| c.id == SINGLEPLAYER);
    let platforms = data.platforms;
    metadata.platforms = platform_names(platforms.windows, platforms.mac, platforms.linux);
    metadata.website = data.website.clone().filter(|url| is_web(url));
    metadata.controller_support = match data.controller_support.as_deref() {
        Some("full") => Some("full"),
        Some("partial") => Some("partial"),
        _ => None,
    };
    metadata.age_rating = age_rating(data);
}

fn from_item(metadata: &mut Metadata, item: &Item) {
    if metadata.short_description.is_none() {
        let info = item.basic_info.as_ref();
        let short = info.and_then(|i| i.short_description.as_deref());
        metadata.short_description = short.map(plain).filter(|t| !t.is_empty());
    }
    metadata.released_on = released_on(item);
    let reviews = item.reviews.as_ref();
    let summary = reviews.and_then(|r| r.summary_filtered.as_ref());
    let rated = |s: &&Summary| s.review_count > 0 && s.percent_positive <= 100;
    if let Some(summary) = summary.filter(rated) {
        metadata.ratings.push(Rating {
            source: "steam",
            score: None,
            percent: Some(summary.percent_positive),
            count: Some(summary.review_count),
            label: summary.review_score_label.as_deref().and_then(given),
        });
    }
    let Some(platforms) = &item.platforms else {
        return;
    };
    if metadata.platforms.is_empty() {
        metadata.platforms =
            platform_names(platforms.windows, platforms.mac, platforms.steamos_linux);
    }
    let targets = [
        ("steamdeck", platforms.steam_deck_compat_category),
        ("steamos", platforms.steam_os_compat_category),
    ];
    let level = |(target, category)| {
        let level = match category {
            3 => "verified",
            2 => "playable",
            1 => "unsupported",
            _ => return None,
        };
        Some(Compatibility { target, level })
    };
    metadata.compatibility = targets.into_iter().filter_map(level).collect();
}

fn platform_names(windows: bool, mac: bool, linux: bool) -> Vec<&'static str> {
    let all = [(windows, "windows"), (mac, "macos"), (linux, "linux")];
    all.into_iter()
        .filter_map(|(has, name)| has.then_some(name))
        .collect()
}

/// ESRB's rating, else PEGI's.
fn age_rating(data: &AppData) -> Option<AgeRating> {
    [("esrb", "ESRB"), ("pegi", "PEGI")]
        .into_iter()
        .find_map(|(key, board)| {
            let rating = given(data.ratings.get(key)?.rating.as_deref()?)?;
            // The store writes them in lower case.
            let mut rating = rating.to_uppercase();
            if board == "ESRB" && rating == "E10" {
                rating.push('+');
            }
            Some(AgeRating { board, rating })
        })
}

/// Reads `English<strong>*</strong>, German<br><strong>*</strong>languages with full audio
/// support`. Unknown names are left out.
fn languages(html: &str) -> Vec<Language> {
    let list = html.split("<br").next().unwrap_or_default();
    let language = |part: &str| {
        let audio = part.contains('*');
        let name = plain(&part.replace('*', ""));
        Some(Language {
            code: tag_of(&name)?,
            interface: true,
            audio,
        })
    };
    list.split(',').filter_map(language).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steam::store_items::Release;

    #[test]
    fn supported_languages_become_tags() {
        let html = "English<strong>*</strong>, Klingon, Simplified Chinese\
                    <br><strong>*</strong>languages with full audio support";
        let found = languages(html);
        let found: Vec<_> = found.iter().map(|l| (l.code, l.audio)).collect();
        assert_eq!(found, [("en", true), ("zh-Hans", false)]);
    }

    #[test]
    fn age_ratings_are_written_as_the_boards_do() {
        let rated = |board: &str, rating: &str| {
            let json = serde_json::json!({"ratings": {board: {"rating": rating}}});
            let data: AppData = serde_json::from_value(json).unwrap();
            age_rating(&data).map(|a| a.rating)
        };
        assert_eq!(rated("esrb", "t").as_deref(), Some("T"));
        assert_eq!(rated("esrb", " e10 ").as_deref(), Some("E10+"));
        assert_eq!(rated("esrb", "m").as_deref(), Some("M"));
        assert_eq!(rated("pegi", "16").as_deref(), Some("16"));
    }

    #[test]
    fn a_release_date_prefers_the_original_and_needs_to_be_out() {
        let item = |original, coming_soon| Item {
            release: Some(Release {
                steam_release_date: Some(1_305_568_320),
                original_release_date: original,
                coming_soon,
            }),
            ..Item::default()
        };
        let date = |original, coming_soon| released_on(&item(original, coming_soon));
        assert_eq!(date(None, false).as_deref(), Some("2011-05-16T17:52:00Z"));
        assert_eq!(date(Some(0), false), date(None, false));
        let original = date(Some(86_400), false);
        assert_eq!(original.as_deref(), Some("1970-01-02T00:00:00Z"));
        assert_eq!(date(None, true), None);
    }
}
