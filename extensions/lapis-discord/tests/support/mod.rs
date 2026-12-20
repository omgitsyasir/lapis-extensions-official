//! Shared offline helpers: a fake Discord on `tokio::io::duplex`, never a real Discord.
#![allow(dead_code)]

pub mod core_fixture;
pub mod engine;
pub mod events;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_discord::ipc::frame::{read_frame, write_frame, Opcode};
use lapis_discord::presence::{Art, Links, RunParty};
use lapis_discord::{Connector, DiscordError, FocusProbe, GameFacts, IpcClient, RunState};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::sync::Notify;
use tokio::time::Instant;

pub const APP: &str = "123456789012345678";
pub const APP2: &str = "223456789012345678";
pub const NOW: u64 = 1_700_000_600_000;
pub const STARTED: u64 = 1_700_000_000_000;

/// What the fake Discord saw.
#[derive(Debug, Default)]
pub struct World {
    pub up: bool,
    pub attempts: Vec<(String, Instant)>,
    pub handshakes: Vec<String>,
    /// `(application id, activity JSON)` per SET_ACTIVITY.
    pub activities: Vec<(String, Value)>,
    /// Answer SET_ACTIVITY with an ERROR event.
    pub reject: bool,
    /// Answer SET_ACTIVITY with an ERROR event only when extended fields are present.
    pub reject_extended: bool,
}

#[derive(Clone, Default)]
pub struct Fake {
    pub world: Arc<Mutex<World>>,
    pub kill: Arc<Notify>,
    pub detected: Arc<AtomicBool>,
}

impl Fake {
    pub fn set_up(&self, up: bool) {
        self.world.lock().unwrap().up = up;
    }
    pub fn set_detected(&self, detected: bool) {
        self.detected.store(detected, Ordering::SeqCst);
    }
    pub fn attempts(&self) -> usize {
        self.world.lock().unwrap().attempts.len()
    }
    pub fn activities(&self) -> Vec<(String, Value)> {
        self.world.lock().unwrap().activities.clone()
    }
    /// Discord quits: every open session ends.
    pub fn crash(&self) {
        self.set_up(false);
        self.kill.notify_waiters();
    }
}

fn has_extended_fields(activity: &Value) -> bool {
    let has = |obj: &Value, key: &str| obj.get(key).is_some_and(|v| !v.is_null());
    has(activity, "name")
        || has(activity, "status_display_type")
        || has(activity, "details_url")
        || has(activity, "state_url")
        || activity
            .get("assets")
            .is_some_and(|a| has(a, "large_url") || has(a, "small_url"))
}

/// Serves one session: handshake, READY, then SET_ACTIVITY replies.
pub async fn serve(mut stream: DuplexStream, world: Arc<Mutex<World>>, kill: Arc<Notify>) {
    let killed = kill.notified();
    tokio::pin!(killed);
    let Ok(hello) = read_frame(&mut stream).await else {
        return;
    };
    let id = hello.payload["client_id"].as_str().unwrap_or("").to_owned();
    world.lock().unwrap().handshakes.push(id.clone());
    let ready = json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1}});
    if write_frame(&mut stream, Opcode::Frame, &ready)
        .await
        .is_err()
    {
        return;
    }
    loop {
        let frame = tokio::select! {
            f = read_frame(&mut stream) => f,
            _ = &mut killed => return,
        };
        let Ok(frame) = frame else { return };
        if frame.opcode == Opcode::Close {
            return;
        }
        if frame.payload["cmd"] != "SET_ACTIVITY" {
            continue;
        }
        let activity = frame.payload["args"]["activity"].clone();
        let reject = {
            let mut w = world.lock().unwrap();
            w.activities.push((id.clone(), activity.clone()));
            w.reject || (w.reject_extended && has_extended_fields(&activity))
        };
        let nonce = frame.payload["nonce"].clone();
        let reply = if reject {
            json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": nonce,
                   "data": {"code": 4000, "message": "bad activity"}})
        } else {
            json!({"cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce, "data": activity})
        };
        if write_frame(&mut stream, Opcode::Frame, &reply)
            .await
            .is_err()
        {
            return;
        }
    }
}

impl Connector for Fake {
    type Stream = DuplexStream;

    async fn connect(
        &mut self,
        application_id: &str,
    ) -> lapis_discord::Result<IpcClient<DuplexStream>> {
        let up = {
            let mut w = self.world.lock().unwrap();
            w.attempts.push((application_id.to_owned(), Instant::now()));
            w.up
        };
        if !up {
            return Err(DiscordError::not_running("fake Discord is down"));
        }
        let (client, server) = tokio::io::duplex(1 << 16);
        tokio::spawn(serve(server, self.world.clone(), self.kill.clone()));
        IpcClient::handshake(client, application_id).await
    }
}

/// Waits (in paused time) until `cond` holds; panics after a simulated hour.
pub async fn until(mut cond: impl FnMut() -> bool) {
    for _ in 0..360_000 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition never held");
}

pub fn facts() -> GameFacts {
    GameFacts {
        title: "Hollow Knight".to_owned(),
        tags: vec!["Metroidvania".to_owned()],
        collections: vec!["Favorites".to_owned()],
        art: Art {
            cover: Some("https://cdn.example.com/hk/cover.jpg".to_owned()),
            hero: Some("https://cdn.example.com/hk/hero.jpg".to_owned()),
            icon: None,
            logo: None,
        },
        links: Links {
            store: Some("https://store.steampowered.com/app/367520".to_owned()),
            website: Some("https://www.hollowknight.com".to_owned()),
            pcgamingwiki: None,
        },
        steam_app_id: Some(367520),
        platform: Some("Steam".to_owned()),
        total_playtime_seconds: 34 * 3600 + 120,
        achievements: Some(lapis_discord::presence::Achievements {
            unlocked: 12,
            total: 40,
        }),
    }
}

pub fn run() -> RunState {
    RunState {
        started_at_unix_ms: STARTED,
        device: Some("Desk PC".to_owned()),
        rich_presence: BTreeMap::from([("status".to_owned(), "Exploring Greenpath".to_owned())]),
        party: Some(RunParty {
            size: Some(1),
            max: Some(4),
        }),
        ..RunState::default()
    }
}

/// A focus probe the test sets; counts its reads. While `hang` is set a read blocks its
/// thread like a hung desktop, until [`FakeProbe::release`] or at most 5 s of real time.
#[derive(Clone, Default)]
pub struct FakeProbe {
    pub pid: Arc<Mutex<Option<u32>>>,
    pub idle: Arc<Mutex<Option<u64>>>,
    pub reads: Arc<AtomicUsize>,
    pub hang: Arc<std::sync::atomic::AtomicBool>,
    gate: Arc<(Mutex<()>, std::sync::Condvar)>,
}

impl FakeProbe {
    /// Ends a hang: blocked reads return, later reads do not block.
    pub fn release(&self) {
        self.hang.store(false, Ordering::SeqCst);
        let _guard = self.gate.0.lock().unwrap();
        self.gate.1.notify_all();
    }
    pub fn set(&self, pid: Option<u32>, idle: Option<u64>) {
        *self.pid.lock().unwrap() = pid;
        *self.idle.lock().unwrap() = idle;
    }
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

impl FocusProbe for FakeProbe {
    fn foreground_pid(&self) -> Option<u32> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut guard = self.gate.0.lock().unwrap();
        while self.hang.load(Ordering::SeqCst) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            guard = self.gate.1.wait_timeout(guard, left).unwrap().0;
        }
        drop(guard);
        *self.pid.lock().unwrap()
    }
    fn idle_seconds(&self) -> Option<u64> {
        *self.idle.lock().unwrap()
    }
}
