//! The limits of the downloads.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::description::{Achievement, Dlc, Media, Trailer};
use crate::http::{Options, Response, SystemClock, TransportError};

const MIB: u64 = 1024 * 1024;

/// Answers every address with a JPEG of the size its name ends in, and keeps the cap each
/// one was asked with.
#[derive(Default)]
struct Pictures {
    caps: Mutex<HashMap<String, u64>>,
}

impl Transport for Pictures {
    fn get(&self, url: &str, options: Options) -> Result<Response, TransportError> {
        let mut caps = self.caps.lock().unwrap();
        caps.insert(url.to_owned(), options.max_body);
        let size = url.rsplit_once('-').and_then(|(_, n)| n.parse().ok());
        let mut body = b"\xff\xd8\xff".to_vec();
        body.resize(size.unwrap_or(10), 0);
        Ok(Response {
            status: 200,
            retry_after: None,
            body,
        })
    }

    fn head(&self, _: &str, _: Options) -> Result<u16, TransportError> {
        Ok(404)
    }
}

fn url(name: &str) -> String {
    format!("https://steamcdn-a.akamaihd.net/{name}")
}

fn image(kind: ImageKind, name: &str) -> Image {
    Image::new(kind, url(name))
}

fn dlc(header: &str) -> Dlc {
    Dlc {
        canonical_id: "steam:1".into(),
        name: "More".into(),
        description: None,
        released_on: None,
        header: Some(image(ImageKind::Header, header)),
    }
}

fn achievement(icon: &str, locked: &str) -> Achievement {
    Achievement {
        api_name: icon.into(),
        name: icon.into(),
        description: None,
        hidden: false,
        global_percent: None,
        icon: Some(image(ImageKind::Icon, icon)),
        icon_locked: Some(image(ImageKind::Icon, locked)),
    }
}

/// Stages into a folder of its own, and returns which of the images have a file, in the
/// order artwork, DLC headers, achievement icons, with the caps asked and the files made.
fn staged(
    name: &str,
    limits: Limits,
    mut description: Description,
) -> (Vec<bool>, HashMap<String, u64>, usize) {
    let folder = format!("lapis-meta-steam-{}-limit-{name}", std::process::id());
    let dir: PathBuf = std::env::temp_dir().join(folder);
    fs::create_dir_all(&dir).unwrap();
    let transport = Pictures::default();
    stage_within(&limits, &mut description, &dir, &transport, &SystemClock);
    let files = fs::read_dir(dir.join("img")).unwrap().count();
    fs::remove_dir_all(&dir).unwrap();
    let saved = images(&mut description).map(|i| i.file.is_some()).collect();
    (saved, transport.caps.into_inner().unwrap(), files)
}

fn posters(names: &[&str]) -> Description {
    let poster = |name: &&str| image(ImageKind::Poster, name);
    Description {
        artwork: names.iter().map(poster).collect(),
        ..Description::default()
    }
}

#[test]
fn the_shipped_limits() {
    assert_eq!(LIMITS.artwork, 8 * MIB);
    assert_eq!(LIMITS.header, 2 * MIB);
    assert_eq!(LIMITS.icon, MIB);
    assert_eq!(LIMITS.total, 128 * MIB);
    assert_eq!(LIMITS.dlc_headers, 128);
    assert_eq!(LIMITS.achievement_icons, 2000);
    assert_eq!(LIMITS.files, 2048);
}

#[test]
fn each_kind_has_its_own_size_limit() {
    let fits = |cap: u64| format!("fits-{cap}");
    let over = |cap: u64| format!("over-{}", cap + 1);
    let (art, header, icon) = (LIMITS.artwork, LIMITS.header, LIMITS.icon);
    let mut description = posters(&[&fits(art), &over(art)]);
    description.dlc = vec![dlc(&fits(header)), dlc(&over(header))];
    description.achievements = vec![achievement(&fits(icon), &over(icon))];

    let (saved, caps, files) = staged("size", LIMITS, description);
    assert_eq!(saved, [true, false, true, false, true, false]);
    assert_eq!(files, 3);
    for (cap, names) in [
        (art, [fits(art), over(art)]),
        (header, [fits(header), over(header)]),
        (icon, [fits(icon), over(icon)]),
    ] {
        for name in names {
            assert_eq!(caps[&url(&name)], cap, "{name}");
        }
    }
}

#[test]
fn all_files_together_stay_within_the_total() {
    // Room for exactly three of the five, in whatever order they arrive.
    let limits = Limits {
        total: 300,
        ..LIMITS
    };
    let description = posters(&["a-100", "b-100", "c-100", "d-100", "e-100"]);
    let (saved, _, files) = staged("total", limits, description);
    assert_eq!(saved.iter().filter(|s| **s).count(), 3);
    assert_eq!(files, 3);
}

#[test]
fn only_so_many_files_are_made() {
    let limits = Limits { files: 3, ..LIMITS };
    let mut description = posters(&["a", "b"]);
    description.dlc = vec![dlc("c"), dlc("d")];
    let (saved, caps, files) = staged("files", limits, description);
    assert_eq!(saved, [true, true, true, false]);
    assert_eq!(files, 3);
    assert!(!caps.contains_key(&url("d")));
}

#[test]
fn only_so_many_dlc_headers_are_asked_for() {
    let limits = Limits {
        dlc_headers: 2,
        ..LIMITS
    };
    let description = Description {
        // A repeat takes no place.
        dlc: vec![dlc("a"), dlc("a"), dlc("b"), dlc("c")],
        ..Description::default()
    };
    let (saved, caps, files) = staged("headers", limits, description);
    assert_eq!(saved, [true, true, true, false]);
    assert_eq!(files, 2);
    assert!(!caps.contains_key(&url("c")));
}

#[test]
fn only_so_many_achievement_icons_are_asked_for() {
    let limits = Limits {
        achievement_icons: 3,
        ..LIMITS
    };
    let description = Description {
        achievements: vec![achievement("a", "b"), achievement("c", "d")],
        ..Description::default()
    };
    let (saved, caps, files) = staged("icons", limits, description);
    assert_eq!(saved, [true, true, true, false]);
    assert_eq!(files, 3);
    assert!(!caps.contains_key(&url("d")));
}

fn trailer(poster: &str) -> Trailer {
    Trailer {
        name: None,
        poster: Some(Media::new(url(poster))),
        webm: None,
        mp4: None,
        hls: Some("https://video.akamai.steamstatic.com/a.m3u8".into()),
    }
}

#[test]
fn the_logo_and_trailer_posters_are_copied() {
    let mut description = Description {
        artwork: vec![image(ImageKind::Logo, "logo")],
        logo: Some(Media::new(url("logo"))),
        trailers: vec![trailer("p1"), trailer("p2")],
        dlc: vec![dlc("h")],
        ..Description::default()
    };
    let jobs = wanted(&description, &LIMITS);
    let order: Vec<&str> = jobs.list.iter().map(|j| j.url).collect();
    let expected = ["logo", "p1", "p2", "h"].map(url);
    assert_eq!(
        order, expected,
        "the logo is fetched once, posters before headers"
    );

    let dir = std::env::temp_dir().join(format!("lapis-meta-steam-{}-media", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    stage_within(
        &LIMITS,
        &mut description,
        &dir,
        &Pictures::default(),
        &SystemClock,
    );
    fs::remove_dir_all(&dir).unwrap();
    let logo_file = description.artwork[0].file.clone();
    assert!(logo_file.is_some());
    assert_eq!(description.logo.unwrap().file, logo_file);
    for trailer in &description.trailers {
        assert!(trailer.poster.as_ref().unwrap().file.is_some());
    }
}
