//! The logo, screenshots and trailers. Screenshots and trailer streams are addresses only;
//! `media` copies the logo and the trailer posters.

use serde_json::Value;

use super::{given, is_web};
use crate::description::{Media, Screenshot, Trailer};
use crate::steam::appdetails::{AppData, Movie};

/// The host's caps on each list.
const MAX_SCREENSHOTS: usize = 64;
const MAX_TRAILERS: usize = 16;

/// The logo's media, when the app has a logo at `url`.
pub(crate) fn logo(url: Option<&str>) -> Option<Media> {
    url.map(|url| Media::new(url.to_owned()))
}

pub(crate) fn screenshots(data: Option<&AppData>) -> Vec<Screenshot> {
    let Some(data) = data else {
        return Vec::new();
    };
    let shots = data.screenshots.iter().filter(|s| is_web(&s.path_full));
    shots
        .map(|s| Screenshot {
            full: Media::new(s.path_full.clone()),
            thumb: (is_web(&s.path_thumbnail) && s.path_thumbnail != s.path_full)
                .then(|| Media::new(s.path_thumbnail.clone())),
        })
        .take(MAX_SCREENSHOTS)
        .collect()
}

/// The trailers that have at least one stream the host can play.
pub(crate) fn trailers(data: Option<&AppData>) -> Vec<Trailer> {
    let Some(data) = data else {
        return Vec::new();
    };
    data.movies
        .iter()
        .filter_map(trailer)
        .take(MAX_TRAILERS)
        .collect()
}

fn trailer(movie: &Movie) -> Option<Trailer> {
    let web = |value: &Value| value.as_str().filter(|u| is_web(u)).map(str::to_owned);
    let trailer = Trailer {
        name: movie.name.as_str().and_then(given),
        poster: web(&movie.thumbnail).map(Media::new),
        webm: stream(&movie.webm),
        mp4: stream(&movie.mp4),
        // DASH has no member: an `.mpd` is not HLS.
        hls: web(&movie.hls_h264),
    };
    (trailer.webm.is_some() || trailer.mp4.is_some() || trailer.hls.is_some()).then_some(trailer)
}

/// The older shape: a plain address, or an object of `max` and `480` addresses.
fn stream(value: &Value) -> Option<String> {
    let web = |value: &Value| value.as_str().filter(|u| is_web(u)).map(str::to_owned);
    web(value)
        .or_else(|| web(&value["max"]))
        .or_else(|| web(&value["480"]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::map::artwork;

    fn data(value: Value) -> AppData {
        serde_json::from_value(value).unwrap()
    }

    fn movies(list: Value) -> Vec<Trailer> {
        trailers(Some(&data(json!({ "movies": list }))))
    }

    #[test]
    fn the_logo_needs_an_address_found_for_it() {
        assert_eq!(logo(None), None);
        let url = artwork::logo_url(7, Some("abc/logo_2x.png"));
        let media = logo(Some(&url)).unwrap();
        assert!(media
            .remote_url
            .ends_with("/store_item_assets/steam/apps/7/abc/logo_2x.png"));
        assert_eq!(media.file, None);
    }

    #[test]
    fn the_new_shape_gives_hls_and_ignores_dash() {
        let found = movies(json!([{
            "name": "Trailer", "thumbnail": "https://a/t.jpg",
            "dash_av1": "https://a/x.mpd", "dash_h264": "https://a/y.mpd",
            "hls_h264": "https://a/z.m3u8", "highlight": true
        }]));
        let expected = Trailer {
            name: Some("Trailer".into()),
            poster: Some(Media::new("https://a/t.jpg".into())),
            webm: None,
            mp4: None,
            hls: Some("https://a/z.m3u8".into()),
        };
        assert_eq!(found, [expected]);
    }

    #[test]
    fn the_old_shape_prefers_max_and_falls_back_to_480() {
        let found = movies(json!([
            { "webm": { "480": "http://a/w480", "max": "http://a/wmax" },
              "mp4": { "480": "http://a/m480", "max": "not web" } },
            { "webm": { "480": "https://a/only480" } },
            { "mp4": "https://a/plain.mp4" },
        ]));
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].webm.as_deref(), Some("http://a/wmax"));
        assert_eq!(found[0].mp4.as_deref(), Some("http://a/m480"));
        assert_eq!(found[1].webm.as_deref(), Some("https://a/only480"));
        assert_eq!(found[2].mp4.as_deref(), Some("https://a/plain.mp4"));
    }

    #[test]
    fn a_movie_without_a_stream_is_dropped() {
        let found = movies(json!([
            { "name": "DASH", "dash_av1": "https://a/x.mpd", "dash_h264": "https://a/y.mpd" },
            { "webm": {} },
            { "webm": { "max": "ftp://a/x" } },
        ]));
        assert!(found.is_empty());
    }

    #[test]
    fn missing_or_null_movies_give_none() {
        assert!(trailers(None).is_empty());
        assert!(trailers(Some(&data(json!({})))).is_empty());
        assert!(movies(json!(null)).is_empty());
    }

    #[test]
    fn a_poster_needs_a_web_address_and_a_name_some_text() {
        let found = movies(json!([
            { "name": "  ", "thumbnail": "javascript:x", "hls_h264": "https://a/z.m3u8" },
            { "name": " Launch ", "thumbnail": "", "hls_h264": "https://a/z.m3u8" },
        ]));
        assert_eq!(found[0].name, None);
        assert_eq!(found[0].poster, None);
        assert_eq!(found[1].name.as_deref(), Some("Launch"));
    }

    #[test]
    fn a_movie_of_the_wrong_types_does_not_fail_the_page() {
        let page = data(json!({
            "movies": [
                { "webm": 5, "mp4": [1, 2], "name": 3, "hls_h264": false },
                { "webm": "https://a/ok.webm" },
            ]
        }));
        let found = trailers(Some(&page));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].webm.as_deref(), Some("https://a/ok.webm"));
    }

    #[test]
    fn at_most_16_trailers_are_kept() {
        let list: Vec<Value> = (0..20)
            .map(|n| json!({ "hls_h264": format!("https://a/{n}.m3u8") }))
            .collect();
        let found = movies(json!(list));
        assert_eq!(found.len(), MAX_TRAILERS);
        assert_eq!(found[15].hls.as_deref(), Some("https://a/15.m3u8"));
    }

    #[test]
    fn at_most_64_screenshots_are_kept() {
        let list: Vec<Value> = (0..70)
            .map(|n| json!({ "path_full": format!("https://a/{n}.jpg") }))
            .collect();
        let found = screenshots(Some(&data(json!({ "screenshots": list }))));
        assert_eq!(found.len(), MAX_SCREENSHOTS);
    }

    #[test]
    fn screenshots_need_a_web_full_size_and_may_lack_a_thumbnail() {
        let page = data(json!({ "screenshots": [
            { "path_full": "file:///x", "path_thumbnail": "https://a/t.jpg" },
            { "path_full": "https://a/f.jpg", "path_thumbnail": "nope" },
            { "path_full": "https://a/g.jpg", "path_thumbnail": "https://a/g.jpg" },
            { "path_full": "https://a/h.jpg", "path_thumbnail": "https://a/ht.jpg" },
        ]}));
        let found = screenshots(Some(&page));
        let fulls: Vec<&str> = found.iter().map(|s| s.full.remote_url.as_str()).collect();
        assert_eq!(
            fulls,
            ["https://a/f.jpg", "https://a/g.jpg", "https://a/h.jpg"]
        );
        assert_eq!(found[0].thumb, None);
        assert_eq!(found[1].thumb, None);
        assert_eq!(found[2].thumb, Some(Media::new("https://a/ht.jpg".into())));
    }
}
