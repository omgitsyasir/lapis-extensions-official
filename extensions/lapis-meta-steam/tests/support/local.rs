//! Time and data folders of the tests' own.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lapis_meta_steam::http::Clock;
use serde_json::{json, Value};

/// 2025-12-13 00:00:00 UTC.
const STARTED: u64 = 1_765_584_000;

/// Time that stands still.
pub struct NoSleep(Instant, SystemTime);

impl NoSleep {
    /// Stands still at `wall`.
    pub fn at(wall: SystemTime) -> Self {
        Self(Instant::now(), wall)
    }
}

impl Default for NoSleep {
    fn default() -> Self {
        Self::at(UNIX_EPOCH + Duration::from_secs(STARTED))
    }
}

impl Clock for NoSleep {
    fn now(&self) -> Instant {
        self.0
    }

    fn sleep(&self, _: Duration) {}

    fn wall(&self) -> SystemTime {
        self.1
    }
}

/// A data folder of its own, removed when dropped.
pub struct DataDir(pub PathBuf);

impl DataDir {
    pub fn new(name: &str) -> Self {
        let folder = format!("lapis-meta-steam-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(folder);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn with_key(name: &str, key: &str) -> Self {
        Self::with_config(name, json!({ "webApiKey": key }))
    }

    /// With `config` as its `config.json`.
    pub fn with_config(name: &str, config: Value) -> Self {
        let dir = Self::new(name);
        fs::write(dir.0.join("config.json"), config.to_string()).unwrap();
        dir
    }

    /// Makes the staging folder that [`params`] names, as the host does.
    pub fn staged(self) -> Self {
        fs::create_dir_all(self.staging()).unwrap();
        self
    }

    pub fn staging(&self) -> PathBuf {
        self.0.join("staging")
    }
}

impl Drop for DataDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
