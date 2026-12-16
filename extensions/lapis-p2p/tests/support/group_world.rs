//! A few devices on the fake mesh, each with its own data and receive folders and a
//! `GroupStore`, sharing one fake clock.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lapis_p2p::group::{GroupConfig, GroupStore, Limits};
use tempfile::TempDir;

use super::fake_mesh::{FakeNode, Mesh};
use super::FakeClock;

pub const IDS: [&str; 3] = ["DEVA-AAAA", "DEVB-BBBB", "DEVC-CCCC"];

/// Small limits for tests.
pub fn test_limits() -> Limits {
    Limits {
        keep_heads: 2,
        head_grace: Duration::ZERO,
        stale_after: Duration::from_secs(5),
        ..Limits::default()
    }
}

pub struct Device {
    pub id: String,
    pub data: TempDir,
    pub recv: TempDir,
    pub node: FakeNode,
    pub store: Option<GroupStore>,
}

pub struct World {
    pub mesh: Mesh,
    pub clock: Arc<FakeClock>,
    pub limits: Limits,
    pub devs: Vec<Device>,
}

impl World {
    /// `n` devices with stores but no trust, links or members.
    pub fn bare(n: usize, limits: Limits) -> World {
        let mesh = Mesh::new();
        let mut world = World {
            mesh: mesh.clone(),
            clock: FakeClock::new(),
            limits,
            devs: Vec::new(),
        };
        for id in &IDS[..n] {
            let (data, recv) = (TempDir::new().unwrap(), TempDir::new().unwrap());
            let node = mesh.add_device(id, recv.path());
            world.devs.push(Device {
                id: (*id).to_owned(),
                data,
                recv,
                node,
                store: None,
            });
        }
        for i in 0..n {
            world.open(i);
        }
        world
    }

    /// `n` devices, all linked and paired with role `full` on both sides (as the launcher
    /// leaves them), so every device is a member of every other's group.
    pub fn new(n: usize, limits: Limits) -> World {
        let mut world = World::bare(n, limits);
        let ids = &IDS[..n];
        for a in ids {
            for b in ids.iter().filter(|b| *b != a) {
                world.mesh.trust(a, b, "full");
            }
        }
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                world.mesh.link(a, b, true);
            }
        }
        for i in 0..n {
            world.store(i).pass().unwrap();
        }
        world
    }

    pub fn id(&self, i: usize) -> &str {
        &self.devs[i].id
    }

    pub fn recv(&self, i: usize) -> PathBuf {
        self.devs[i].recv.path().to_owned()
    }

    pub fn data(&self, i: usize) -> PathBuf {
        self.devs[i].data.path().to_owned()
    }

    pub fn store(&mut self, i: usize) -> &mut GroupStore {
        self.devs[i].store.as_mut().expect("store is open")
    }

    pub fn config(&self, i: usize) -> GroupConfig {
        GroupConfig {
            data_dir: self.data(i),
            self_id: self.devs[i].id.clone(),
            self_name: format!("device {i}"),
            engine_device_id: Some(engine_id(i)),
            limits: self.limits,
        }
    }

    fn open(&mut self, i: usize) {
        let node = self.devs[i].node.clone();
        let events = node.events();
        let store =
            GroupStore::open(self.config(i), Box::new(node), events, self.clock.clone()).unwrap();
        self.devs[i].store = Some(store);
    }

    /// Drops the store and opens it again from the same folders.
    pub fn reopen(&mut self, i: usize) {
        self.devs[i].store = None;
        self.open(i);
    }

    /// Runs `pass` on every store until nothing progresses; returns the rounds used.
    pub fn settle(&mut self, rounds: usize) -> usize {
        for round in 0..rounds {
            let mut progressed = false;
            for i in 0..self.devs.len() {
                let report = self.store(i).pass().unwrap();
                progressed |= report.progressed();
            }
            if !progressed {
                return round;
            }
        }
        rounds
    }

    /// Every file under device `i`'s share: (len, mtime, BLAKE3).
    pub fn share_snapshot(&self, i: usize) -> BTreeMap<String, (u64, SystemTime, String)> {
        let root = self.data(i).join("group").join("share");
        let mut out = BTreeMap::new();
        walk(&root, &root, &mut out);
        out
    }
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, (u64, SystemTime, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            let meta = std::fs::metadata(&path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let hash = blake3_hex(&bytes);
            out.insert(rel, (meta.len(), meta.modified().unwrap(), hash));
        }
    }
}

/// The engine device id device `i` publishes in its heads.
pub fn engine_id(i: usize) -> String {
    format!("9e2a0000-0000-4000-8000-00000000000{}", i + 1)
}

/// BLAKE3 hex of bytes (the library's helper).
pub fn blake3_hex(bytes: &[u8]) -> String {
    lapis_p2p::group::fsx::blake3_hex(bytes)
}
