//! What `search` and `discover` keep between runs: Steam's answers, for a while, in
//! `<dataDir>/cache/`, and in memory for the rest of one run. `describe` uses it only for the
//! PICS app info behind its save path hints and library logo, kept trimmed to what is read,
//! and only while `saveHints` is on.
//!
//! The folder is only a speed-up. Anything wrong with it (a corrupt, stale or foreign file, a
//! folder that cannot be written) costs a request, never the answer.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::http::{self, Client, Clock, MAX_API_BODY};

/// How long the names of the popular tags are kept.
pub(crate) const POPULAR_TAGS: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a list of games by tag is kept.
pub(crate) const TAG_LISTS: Duration = Duration::from_secs(6 * 60 * 60);
/// How long the answers to a search are kept.
pub(crate) const SEARCH: Duration = Duration::from_secs(30 * 60);
/// How long the app info behind the save path hints is kept.
pub(crate) const APP_INFO: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// More entries than this are pruned, down to [`KEEP`].
const MAX_ENTRIES: usize = 500;
const KEEP: usize = 400;
/// A temporary file older than this was left by a run that did not finish.
const STRAY_AFTER: Duration = Duration::from_secs(60 * 60);
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    v: u32,
    url: String,
    /// Seconds since the Unix epoch.
    stored_at: u64,
    body: String,
}

pub(crate) struct Cache<'a> {
    dir: PathBuf,
    clock: &'a dyn Clock,
    memo: Mutex<HashMap<String, Vec<u8>>>,
    /// The folder could not be made, so nothing more is tried.
    disabled: AtomicBool,
    warned: AtomicBool,
}

/// FNV-1a, 64 bits.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The name of the file for a URL.
pub(crate) fn file_name(url: &str) -> String {
    format!("{:016x}.json", fnv1a(url))
}

impl<'a> Cache<'a> {
    pub fn new(data_dir: &Path, clock: &'a dyn Clock) -> Self {
        Self {
            dir: data_dir.join("cache"),
            clock,
            memo: Mutex::default(),
            disabled: AtomicBool::new(false),
            warned: AtomicBool::new(false),
        }
    }

    /// The JSON answer for `url`: from memory, from a file younger than `ttl`, or from Steam.
    /// An answer is kept only when it is a success that reads as `T`.
    pub fn get_json<T: DeserializeOwned>(
        &self,
        client: &Client<'_>,
        url: &str,
        ttl: Duration,
    ) -> Result<T, Error> {
        if let Some(value) = self.lookup(url, ttl) {
            return Ok(value);
        }
        let response = client.get(url)?;
        let value = http::json(&response)?;
        self.store(url, response.body);
        Ok(value)
    }

    /// The value kept for `key`: from memory, from a file younger than `ttl`, or from `load`.
    /// Only a value that `load` returned is kept, written out as `T` holds it, so members `T`
    /// does not hold are not kept; a failed load is not kept.
    pub fn get_or_load<T, E>(
        &self,
        key: &str,
        ttl: Duration,
        load: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E>
    where
        T: DeserializeOwned + Serialize,
    {
        if let Some(value) = self.lookup(key, ttl) {
            return Ok(value);
        }
        let value = load()?;
        if let Ok(body) = serde_json::to_vec(&value) {
            self.store(key, body);
        }
        Ok(value)
    }

    /// The answer for `url` from memory or from a file younger than `ttl`.
    fn lookup<T: DeserializeOwned>(&self, url: &str, ttl: Duration) -> Option<T> {
        let remembered = self.memo.lock().ok().and_then(|m| m.get(url).cloned());
        if let Some(value) = remembered.and_then(|body| serde_json::from_slice(&body).ok()) {
            return Some(value);
        }
        let body = self.read(url, ttl)?;
        let value = serde_json::from_slice(&body).ok()?;
        self.remember(url, body);
        Some(value)
    }

    fn remember(&self, url: &str, body: Vec<u8>) {
        if let Ok(mut memo) = self.memo.lock() {
            memo.insert(url.to_owned(), body);
        }
    }

    fn now(&self) -> Option<u64> {
        let since = self.clock.wall().duration_since(UNIX_EPOCH).ok()?;
        Some(since.as_secs())
    }

    fn read(&self, url: &str, ttl: Duration) -> Option<Vec<u8>> {
        let bytes = fs::read(self.dir.join(file_name(url))).ok()?;
        let entry: Entry = serde_json::from_slice(&bytes).ok()?;
        let age = self.now()?.checked_sub(entry.stored_at)?;
        let fresh = entry.v == VERSION && entry.url == url && age < ttl.as_secs();
        fresh.then(|| entry.body.into_bytes())
    }

    fn store(&self, url: &str, body: Vec<u8>) {
        let too_large = body.len() as u64 > MAX_API_BODY;
        let Some(stored_at) = self.now().filter(|_| !too_large) else {
            return;
        };
        let Ok(text) = String::from_utf8(body) else {
            return;
        };
        self.remember(url, text.clone().into_bytes());
        let entry = Entry {
            v: VERSION,
            url: url.to_owned(),
            stored_at,
            body: text,
        };
        if self.write(url, &entry).is_err() {
            self.warn();
        }
    }

    fn write(&self, url: &str, entry: &Entry) -> Result<(), ()> {
        if self.disabled.load(Ordering::Relaxed) {
            return Ok(());
        }
        if fs::create_dir_all(&self.dir).is_err() {
            self.disabled.store(true, Ordering::Relaxed);
            return Err(());
        }
        let bytes = serde_json::to_vec(entry).map_err(drop)?;
        let name = file_name(url);
        let target = self.dir.join(&name);
        let temporary = self.dir.join(format!("{name}.tmp-{}", std::process::id()));
        let written = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, &target));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(());
        }
        self.prune();
        Ok(())
    }

    fn warn(&self) {
        if !self.warned.swap(true, Ordering::Relaxed) {
            eprintln!("warning: the cache could not be written; answers are not kept");
        }
    }

    /// Keeps the folder small: the oldest entries go when there are too many, and temporary
    /// files that nobody finished go too.
    fn prune(&self) {
        let Ok(listing) = fs::read_dir(&self.dir) else {
            return;
        };
        let now = self.clock.wall();
        let mut entries = Vec::new();
        for file in listing.flatten() {
            let Ok(modified) = file.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            let path = file.path();
            let name = file.file_name().to_string_lossy().into_owned();
            if name.contains(".tmp-") {
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age > STRAY_AFTER {
                    let _ = fs::remove_file(&path);
                }
            } else if name.ends_with(".json") {
                entries.push((modified, path));
            }
        }
        if entries.len() > MAX_ENTRIES {
            entries.sort_by_key(|(modified, _)| *modified);
            let excess = entries.len() - KEEP;
            for (_, path) in entries.into_iter().take(excess) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
