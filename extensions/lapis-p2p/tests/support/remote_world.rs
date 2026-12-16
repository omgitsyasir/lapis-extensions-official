//! Devices on the fake mesh, each with a `GroupRemote` (one bound instance [`RID`]) whose
//! opener hands out the device's fake daemon and can be made to fail.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use lapis_p2p::daemon::{Daemon, RpcError};
use lapis_p2p::group::{
    DaemonSource, GroupRemote, Limits, Opener, RemoteEvent, RemoteTiming, StatusKind,
};
use tempfile::TempDir;

use super::fake_mesh::{FakeNode, Mesh};
use super::group_world::{engine_id, IDS};
use super::FakeClock;

pub const RID: &str = "3c1d0000-0000-4000-8000-000000000001";

pub struct RDev {
    pub id: String,
    pub data: TempDir,
    pub recv: TempDir,
    pub node: FakeNode,
    /// While set, the opener fails as if the daemon were down.
    pub fail: Arc<AtomicBool>,
    /// Opener calls so far.
    pub opens: Arc<AtomicUsize>,
    pub remote: GroupRemote,
}

pub struct RemoteWorld {
    pub mesh: Mesh,
    pub clock: Arc<FakeClock>,
    pub timing: RemoteTiming,
    pub devs: Vec<RDev>,
}

fn opener(node: FakeNode, fail: Arc<AtomicBool>, opens: Arc<AtomicUsize>) -> Opener {
    Box::new(move || {
        opens.fetch_add(1, Ordering::SeqCst);
        if fail.load(Ordering::SeqCst) {
            return Err(RpcError::Unavailable("cannot connect: test".into()));
        }
        let events = node.events();
        let daemon: Box<dyn Daemon + Send> = Box::new(node.clone());
        Ok((daemon, events, node.id.clone()))
    })
}

impl RemoteWorld {
    /// `n` devices paired `full` both ways and linked, each initialized and configured.
    pub fn new(n: usize, limits: Limits) -> RemoteWorld {
        let mesh = Mesh::new();
        let clock = FakeClock::new();
        let timing = RemoteTiming::default();
        let mut devs = Vec::new();
        for (i, id) in IDS[..n].iter().enumerate() {
            let (data, recv) = (TempDir::new().unwrap(), TempDir::new().unwrap());
            let node = mesh.add_device(id, recv.path());
            let fail = Arc::new(AtomicBool::new(false));
            let opens = Arc::new(AtomicUsize::new(0));
            let source =
                DaemonSource::Configured(opener(node.clone(), fail.clone(), opens.clone()));
            let mut remote = GroupRemote::new(
                data.path().to_owned(),
                source,
                clock.clone(),
                timing,
                limits,
            );
            remote.initialize(Some(&engine_id(i)), &[RID.to_owned()]);
            devs.push(RDev {
                id: (*id).to_owned(),
                data,
                recv,
                node,
                fail,
                opens,
                remote,
            });
        }
        for a in &IDS[..n] {
            for b in IDS[..n].iter().filter(|b| *b != a) {
                mesh.trust(a, b, "full");
            }
        }
        for (i, a) in IDS[..n].iter().enumerate() {
            for b in &IDS[i + 1..n] {
                mesh.link(a, b, true);
            }
        }
        let mut world = RemoteWorld {
            mesh,
            clock,
            timing,
            devs,
        };
        for i in 0..n {
            world.remote(i).configure(RID).unwrap();
        }
        world
    }

    pub fn remote(&mut self, i: usize) -> &mut GroupRemote {
        &mut self.devs[i].remote
    }

    pub fn id(&self, i: usize) -> &str {
        &self.devs[i].id
    }

    /// `<dataDir>/<deviceId>/group` of device `i`.
    pub fn group(&self, i: usize) -> PathBuf {
        self.devs[i]
            .data
            .path()
            .join(&self.devs[i].id)
            .join("group")
    }

    /// Advances the clock by one pass interval and ticks every device, `rounds` times;
    /// returns every event per device.
    pub fn run(&mut self, rounds: usize) -> Vec<Vec<RemoteEvent>> {
        let mut all = vec![Vec::new(); self.devs.len()];
        for _ in 0..rounds {
            self.clock.advance(self.timing.pass_interval);
            for (i, d) in self.devs.iter_mut().enumerate() {
                all[i].extend(d.remote.tick());
            }
        }
        all
    }

    /// The status kind of device `i`.
    pub fn kind(&mut self, i: usize) -> StatusKind {
        self.remote(i).status(RID).unwrap().kind
    }
}

/// A batch text of `n` ops `{"n":k}`.
pub fn batch(tag: &str, n: usize) -> String {
    let ops: Vec<String> = (0..n).map(|k| format!("{{\"{tag}\":{k}}}")).collect();
    format!("[{}]", ops.join(","))
}

/// A lowercase UUID batch id ending in `n`.
pub fn batch_id(n: u32) -> String {
    format!("7f9c0000-0000-4000-8000-{n:012}")
}
