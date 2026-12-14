//! Copies of the images in the staging folder, so the library can show them offline. The
//! address stays beside every copy, as the fallback. The logo and trailer posters are copied
//! too; screenshots and trailer streams keep only the address.

mod fetch;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::description::{Description, Image, ImageKind};
use crate::http::{Clock, Transport};

/// The artwork that is downloaded, in this order.
const ARTWORK: [ImageKind; 5] = [
    ImageKind::Poster,
    ImageKind::Hero,
    ImageKind::Header,
    ImageKind::Logo,
    ImageKind::Icon,
];
/// How much is downloaded. Tests make these small; [`LIMITS`] is what runs.
struct Limits {
    /// The most bytes of one artwork file, DLC header and achievement icon.
    artwork: u64,
    header: u64,
    icon: u64,
    /// The most bytes of all files together.
    total: u64,
    /// The most addresses of DLC headers and achievement icons, and of everything.
    dlc_headers: usize,
    achievement_icons: usize,
    files: usize,
}

const LIMITS: Limits = Limits {
    artwork: 8 * 1024 * 1024,
    header: 2 * 1024 * 1024,
    icon: 1024 * 1024,
    total: 128 * 1024 * 1024,
    dlc_headers: 128,
    achievement_icons: 2000,
    files: 2048,
};

/// The addresses to download, without repeats, the most wanted first.
#[derive(Default)]
struct Jobs<'a> {
    list: Vec<fetch::Job<'a>>,
    seen: HashSet<&'a str>,
}

impl<'a> Jobs<'a> {
    /// Takes up to `most` new addresses, each of at most `cap` bytes.
    fn add(&mut self, urls: impl Iterator<Item = &'a str>, cap: u64, most: usize) {
        let seen = &mut self.seen;
        let fresh = urls.filter(|url| seen.insert(url)).take(most);
        self.list.extend(fresh.map(|url| fetch::Job { url, cap }));
    }
}

fn addresses(image: &Image) -> impl Iterator<Item = &str> {
    [Some(image.remote_url.as_str()), image.thumb_url.as_deref()]
        .into_iter()
        .flatten()
}

fn wanted<'a>(description: &'a Description, limits: &Limits) -> Jobs<'a> {
    let mut jobs = Jobs::default();
    for kind in ARTWORK {
        let images = description.artwork.iter().filter(|i| i.kind == kind);
        jobs.add(images.flat_map(addresses), limits.artwork, limits.files);
    }
    // The logo is the Logo artwork's address, so it is fetched once.
    let logo = description.logo.iter().map(|m| m.remote_url.as_str());
    jobs.add(logo, limits.artwork, limits.files);
    let posters = description
        .trailers
        .iter()
        .filter_map(|t| t.poster.as_ref());
    let posters = posters.map(|m| m.remote_url.as_str());
    jobs.add(posters, limits.header, limits.files);
    let headers = description.dlc.iter().filter_map(|d| d.header.as_ref());
    let headers = headers.flat_map(addresses);
    jobs.add(headers, limits.header, limits.dlc_headers);
    let achievements = description.achievements.iter();
    let icons = achievements.flat_map(|a| [&a.icon, &a.icon_locked]);
    let icons = icons.flatten().flat_map(addresses);
    jobs.add(icons, limits.icon, limits.achievement_icons);
    jobs
}

/// Every image that may have a copy.
fn images(description: &mut Description) -> impl Iterator<Item = &mut Image> {
    let artwork = description.artwork.iter_mut();
    let artwork = artwork.filter(|i| i.kind != ImageKind::Screenshot);
    let headers = description.dlc.iter_mut();
    let headers = headers.filter_map(|d| d.header.as_mut());
    let achievements = description.achievements.iter_mut();
    let icons = achievements.flat_map(|a| [&mut a.icon, &mut a.icon_locked]);
    artwork.chain(headers).chain(icons.flatten())
}

/// Downloads what it can into `staging_dir` and names the files in `description`. Nothing
/// here fails the `describe`: an image without a copy keeps just its address.
pub(crate) fn stage(
    description: &mut Description,
    staging_dir: &Path,
    transport: &(dyn Transport + Sync),
    clock: &(dyn Clock + Sync),
) {
    stage_within(&LIMITS, description, staging_dir, transport, clock);
}

fn stage_within(
    limits: &Limits,
    description: &mut Description,
    staging_dir: &Path,
    transport: &(dyn Transport + Sync),
    clock: &(dyn Clock + Sync),
) {
    // The host makes the folder; one that is not there is not made here.
    if !staging_dir.is_absolute() || !staging_dir.is_dir() {
        return;
    }
    let mut jobs = wanted(description, limits);
    let asked = jobs.list.len();
    jobs.list.truncate(limits.files);
    let saved = fetch::all(&jobs.list, limits.total, staging_dir, transport, clock);
    let files: HashMap<String, String> = jobs
        .list
        .iter()
        .zip(saved)
        .filter_map(|(job, file)| Some((job.url.to_owned(), file?)))
        .collect();
    let left = asked - files.len();
    if left > 0 {
        eprintln!("warning: {left} of {asked} images could not be saved and keep their address");
    }
    for image in images(description) {
        image.file = files.get(&image.remote_url).cloned();
        let thumb = image.thumb_url.as_ref();
        image.thumb_file = thumb.and_then(|url| files.get(url)).cloned();
    }
    let posters = description
        .trailers
        .iter_mut()
        .filter_map(|t| t.poster.as_mut());
    for media in description.logo.iter_mut().chain(posters) {
        media.file = files.get(&media.remote_url).cloned();
    }
}

#[cfg(test)]
mod tests;
