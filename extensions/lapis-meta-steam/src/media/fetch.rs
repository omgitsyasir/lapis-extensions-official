//! The downloads: a few at a time, only from Steam's image hosts, within limits of size and
//! time.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::http::{Clock, Options, Transport};

/// The only hosts an image is downloaded from.
const HOSTS: &[&str] = &[
    "shared.akamai.steamstatic.com",
    "cdn.akamai.steamstatic.com",
    "shared.cloudflare.steamstatic.com",
    "cdn.cloudflare.steamstatic.com",
    "shared.fastly.steamstatic.com",
    "steamcdn-a.akamaihd.net",
];
/// The folder in the staging folder that holds the files.
const FOLDER: &str = "img";
const WORKERS: usize = 4;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest all downloads of one `describe` may take.
const BUDGET: Duration = Duration::from_secs(60);

pub(super) struct Job<'a> {
    pub url: &'a str,
    /// The most bytes its file may have.
    pub cap: u64,
}

/// What the workers share.
struct Run<'a> {
    jobs: &'a [Job<'a>],
    staging_dir: &'a Path,
    transport: &'a (dyn Transport + Sync),
    clock: &'a (dyn Clock + Sync),
    deadline: Instant,
    next: AtomicUsize,
    /// The bytes saved, and the most there may be.
    total: AtomicU64,
    max_total: u64,
}

/// One answer for each job: its file, relative to the staging folder, or `None`.
pub(super) fn all(
    jobs: &[Job<'_>],
    max_total: u64,
    staging_dir: &Path,
    transport: &(dyn Transport + Sync),
    clock: &(dyn Clock + Sync),
) -> Vec<Option<String>> {
    let mut saved = vec![None; jobs.len()];
    if jobs.is_empty() || !folder(&staging_dir.join(FOLDER)) {
        return saved;
    }
    let run = Run {
        jobs,
        staging_dir,
        transport,
        clock,
        deadline: clock.now() + BUDGET,
        next: AtomicUsize::new(0),
        total: AtomicU64::new(0),
        max_total,
    };
    thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(jobs.len()))
            .map(|_| scope.spawn(|| run.work()))
            .collect();
        for worker in workers {
            // A worker that failed only loses its images.
            for (index, file) in worker.join().unwrap_or_default() {
                saved[index] = Some(file);
            }
        }
    });
    saved
}

/// Makes the folder. A link in its place is not written through.
fn folder(path: &Path) -> bool {
    // It may already be there.
    let _ = fs::create_dir(path);
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

impl Run<'_> {
    fn work(&self) -> Vec<(usize, String)> {
        let mut saved = Vec::new();
        loop {
            let index = self.next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = self.jobs.get(index) else {
                return saved;
            };
            let left = self.deadline.saturating_duration_since(self.clock.now());
            if left.is_zero() {
                return saved;
            }
            if let Some(file) = self.one(index, job, left) {
                saved.push((index, file));
            }
        }
    }

    /// One attempt at one image.
    fn one(&self, index: usize, job: &Job<'_>, left: Duration) -> Option<String> {
        if !allowed(job.url) {
            return None;
        }
        let options = Options {
            timeout: left.min(REQUEST_TIMEOUT),
            follow_redirects: false,
            max_body: job.cap,
        };
        let response = self.transport.get(job.url, options).ok()?;
        let size = response.body.len() as u64;
        if response.status != 200 || size > job.cap {
            return None;
        }
        // The name holds nothing of Steam's.
        let file = format!("{FOLDER}/{index}.{}", extension(&response.body)?);
        if self.total.fetch_add(size, Ordering::Relaxed) + size > self.max_total {
            self.total.fetch_sub(size, Ordering::Relaxed);
            return None;
        }
        let path = self.staging_dir.join(&file);
        write(&path, |out| out.write_all(&response.body)).then_some(file)
    }
}

/// Whether the address is HTTPS on one of [`HOSTS`], with no user or port.
fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    HOSTS.contains(&authority)
}

/// The file extension for the image that `body` begins like.
fn extension(body: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| body.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if starts(b"\xff\xd8\xff") {
        Some("jpg")
    } else if starts(b"RIFF") && body.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("webp")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("gif")
    } else if starts(b"\0\0\x01\0") {
        Some("ico")
    } else {
        None
    }
}

/// Makes a new file and `fill`s it; a partly written one is removed.
fn write(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> bool {
    let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(path) else {
        return false;
    };
    let written = fill(&mut file).is_ok();
    drop(file);
    if !written {
        let _ = fs::remove_file(path);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_steams_image_hosts_are_asked() {
        assert!(allowed("https://steamcdn-a.akamaihd.net/a/b.jpg"));
        assert!(allowed("https://shared.akamai.steamstatic.com/a.png?t=1"));
        assert!(allowed(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/4150720/26c47eaf07ba6e9b51fd7f0065a17a3617ada8c8/page_bg_v6.jpg?t=1797536596"
        ));
        for bad in [
            "http://steamcdn-a.akamaihd.net/a.jpg",
            "https://example.invalid/a.jpg",
            "https://steamcdn-a.akamaihd.net:444/a.jpg",
            "https://user@steamcdn-a.akamaihd.net/a.jpg",
            "https://steamcdn-a.akamaihd.net@example.invalid/a.jpg",
            "https://steamcdn-a.akamaihd.net.example.invalid/a.jpg",
            "https://example.invalid\\@steamcdn-a.akamaihd.net/a.jpg",
            "https://steamcdn-a.akamaihd.net\\@example.invalid/a.jpg",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn a_partly_written_file_is_removed() {
        let name = format!("lapis-meta-steam-write-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_file(&path);
        let full = |out: &mut File| {
            out.write_all(b"part")?;
            Err(io::Error::other("the disk is full"))
        };
        assert!(!write(&path, full));
        assert!(!path.exists());

        assert!(write(&path, |out| out.write_all(b"whole")));
        // A file that is already there is neither written over nor removed.
        assert!(!write(&path, full));
        assert_eq!(fs::read(&path).unwrap(), b"whole");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_extension_comes_from_the_content() {
        let known: &[(&[u8], &str)] = &[
            (b"\x89PNG\r\n\x1a\n....", "png"),
            (b"\xff\xd8\xff\xe0", "jpg"),
            (b"RIFF\0\0\0\0WEBPVP8 ", "webp"),
            (b"GIF89a", "gif"),
            (b"\0\0\x01\0\x01", "ico"),
        ];
        for (body, name) in known {
            assert_eq!(extension(body), Some(*name));
        }
        for body in [&b""[..], b"<html>", b"RIFF\0\0\0\0WAVE", b"\x89PNG"] {
            assert_eq!(extension(body), None);
        }
    }
}
