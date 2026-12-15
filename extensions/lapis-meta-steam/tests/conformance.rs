//! The result read with the host's own types. It drops a member it does not know without a
//! word, so what is sent is looked for on the other side.

mod support;

use lapis_domain::{ArtworkKind, ControllerSupport, Os};
use lapis_extensions::{DescribedImage, Description};
use serde_json::Value;
use support::{
    assert_engine_rules, celeste, describe_in, terraria, DataDir, FixtureTransport, FAKE_KEY,
};

/// The `result` of one describe with a staging folder, as the host reads it.
fn read(transport: &FixtureTransport, app: u32, dir: DataDir) -> Description {
    let dir = dir.staged();
    let result: Value = describe_in(transport, app, "en", &dir);
    assert_engine_rules(&result, &dir.staging());
    serde_json::from_value(result).expect("the host can read it")
}

fn assert_copied(image: &DescribedImage) {
    assert!(image.remote_url.is_some());
    assert!(image.file.is_some());
    assert_eq!(image.thumb_url.is_some(), image.thumb_file.is_some());
}

fn assert_achievements(description: &Description) {
    assert_eq!(description.achievements.len(), 3);
    for achievement in &description.achievements {
        assert!(!achievement.api_name.is_empty() && !achievement.name.is_empty());
        assert!(achievement.description.is_some());
        assert!(achievement.hidden.is_some());
        assert!(achievement.global_percent.is_some());
        assert_copied(achievement.icon.as_ref().expect("an icon"));
        assert_copied(achievement.icon_locked.as_ref().expect("a locked icon"));
    }
}

#[test]
fn a_keyless_description_arrives_whole() {
    let transport = terraria();
    transport.images(Some(105600));
    let description = read(&transport, 105600, DataDir::new("conform"));

    let metadata = description.metadata.as_ref().expect("metadata");
    assert!(metadata.description.is_some() && metadata.short_description.is_some());
    for list in [
        &metadata.developers,
        &metadata.publishers,
        &metadata.genres,
        &metadata.categories,
        &metadata.platforms,
    ] {
        assert!(!list.is_empty());
    }
    assert!(metadata.released_on.is_some() && metadata.singleplayer);
    assert!(metadata.store_url.is_some() && metadata.website.is_some());
    assert_eq!(metadata.controller_support, Some(ControllerSupport::Full));
    assert!(!metadata.ratings.is_empty() && !metadata.compatibility.is_empty());
    assert!(!metadata.languages.is_empty());
    let age = metadata.age_rating.as_ref().expect("an age rating");
    assert_eq!((age.board.as_str(), age.rating.as_str()), ("ESRB", "T"));

    let mut screenshots = Vec::new();
    for image in &description.artwork {
        if image.kind == ArtworkKind::Screenshot {
            assert!(image.remote_url.is_some() && image.thumb_url.is_some());
            screenshots.push(image.sort_order);
        } else {
            assert_copied(image);
        }
    }
    assert_eq!(screenshots, [0, 1]);

    assert!(!description.dlc.is_empty());
    for dlc in &description.dlc {
        assert!(dlc.canonical_id.is_some() && !dlc.name.is_empty());
    }
    assert!(description.dlc.iter().any(|d| d.description.is_some()));
    assert!(description.dlc.iter().any(|d| d.released_on.is_some()));
    let headers = description.dlc.iter().filter_map(|d| d.header.as_ref());
    headers.for_each(assert_copied);
    assert_achievements(&description);

    let logo = description.logo.as_ref().expect("a logo");
    assert!(logo.file.is_some() && logo.remote_url.is_some());
    assert_eq!(description.screenshots.len(), 2);
    for shot in &description.screenshots {
        assert!(shot.full.remote_url.is_some() && shot.full.file.is_none());
        let thumb = shot.thumb.as_ref().expect("a thumbnail");
        assert!(thumb.remote_url.is_some() && thumb.file.is_none());
    }
    assert_eq!(description.trailers.len(), 2);
    assert!(description.save_paths.is_empty());
    for trailer in &description.trailers {
        assert!(trailer.hls.is_some() && trailer.webm.is_none() && trailer.mp4.is_none());
        assert!(trailer.poster.as_ref().expect("a poster").file.is_some());
    }
}

#[test]
fn a_key_first_description_arrives_whole() {
    let transport = celeste();
    transport.keyed(504230);
    transport.images(None);
    let dir = DataDir::with_key("conform-keyed", FAKE_KEY);
    let description = read(&transport, 504230, dir);
    assert_achievements(&description);
    let icon = description.achievements[0].icon.as_ref().unwrap();
    let url = icon.remote_url.as_deref().unwrap();
    assert!(url.starts_with("https://steamcdn-a.akamaihd.net/"), "{url}");

    assert!(description.logo.is_none());
    assert_eq!(description.trailers.len(), 2);
    let (first, second) = (&description.trailers[0], &description.trailers[1]);
    for stream in [&first.webm, &first.mp4] {
        assert!(stream.as_deref().unwrap().contains("movie_max"));
    }
    assert!(first.poster.as_ref().unwrap().file.is_some());
    assert!(second.webm.as_deref().unwrap().contains("movie480"));
    assert!(second.mp4.is_none() && second.hls.is_none());
    assert!(second.name.is_none() && second.poster.is_none());

    let saves = &description.save_paths;
    assert_eq!(saves.len(), 2);
    assert!(saves.iter().all(|rule| rule.include_is_valid()));
    assert_eq!(saves[0].path, "{InstallDir}/Saves");
    assert_eq!(saves[0].os, [Os::Windows]);
    assert_eq!(saves[1].path, "$XDG_DATA_HOME/Celeste/Saves");
    assert_eq!(saves[1].os, [Os::Linux]);
}
