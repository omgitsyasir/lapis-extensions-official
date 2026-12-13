//! Runs `lapis_p2p::run` against the fake daemon and returns the stamped output.

use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lapis_p2p::daemon::{Conn, Connector};
use lapis_p2p::{Input, Timing};
use serde_json::{json, Value};
use tempfile::TempDir;

use super::fake_daemon::{self as fake, State, TestConnector};
use super::FakeClock;

pub const PEER: &str = "PEER-AAAA";
pub const HASH: &str =
    "tree:blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub const SHARE: &str = "t-0123456789abcdef0123456789abcdef01234567";

pub enum DaemonFile {
    Good,
    Missing,
    WrongDevice,
}

pub struct Case {
    pub scenario: Option<&'static str>,
    /// Replaces the scenario file.
    pub inline: Option<Value>,
    pub state: Option<Value>,
    pub daemon_file: DaemonFile,
    /// A transfer the daemon already knows, in this state.
    pub preexisting: Option<&'static str>,
    pub cancel_after_events: Option<u64>,
    /// The connector panics when used: the run must not need a daemon.
    pub no_connect: bool,
    /// The daemon refuses connections.
    pub refuse: bool,
    pub unix_socket: bool,
    pub prestage: Option<fn(&Path)>,
}

impl Case {
    pub fn new(scenario: &'static str) -> Self {
        Self {
            scenario: Some(scenario),
            inline: None,
            state: Some(initial_state()),
            daemon_file: DaemonFile::Good,
            preexisting: None,
            cancel_after_events: None,
            no_connect: false,
            refuse: false,
            unix_socket: false,
            prestage: None,
        }
    }
}

pub fn initial_state() -> Value {
    json!({"v":1,"peer":PEER,"share":SHARE,"treeHash":HASH,
        "content":{"actions":[{"name":"Play","executable":"game.sh","isPrimary":true}],
        "version":{"label":"1.0"}},"transferId":null,"phase":"pull"})
}

pub struct Outcome {
    pub lines: Vec<(Duration, Value)>,
    pub staging: TempDir,
    pub data: TempDir,
    pub daemon: State,
}

impl Outcome {
    pub fn methods(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|(_, v)| v["method"].as_str().unwrap_or("response").to_owned())
            .collect()
    }

    pub fn response(&self) -> &Value {
        &self.lines.last().unwrap().1
    }

    pub fn error_data(&self) -> &Value {
        &self.response()["error"]["data"]
    }

    pub fn driver_states(&self) -> Vec<Value> {
        self.lines
            .iter()
            .filter(|(_, v)| v["method"] == "driverState")
            .map(|(_, v)| serde_json::from_str(v["params"]["state"].as_str().unwrap()).unwrap())
            .collect()
    }
}

struct Stamper {
    clock: Arc<FakeClock>,
    pending: Vec<u8>,
    lines: Arc<Mutex<Vec<(Duration, Value)>>>,
}

impl Write for Stamper {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        use lapis_p2p::Clock;
        self.pending.extend_from_slice(buf);
        while let Some(i) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=i).collect();
            let value = serde_json::from_slice(&line).expect("every line is JSON");
            self.lines.lock().unwrap().push((self.clock.now(), value));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Panicking;

impl Connector for Panicking {
    fn connect(&self, _: &str) -> io::Result<Conn> {
        panic!("the daemon must not be used");
    }
}

struct Refusing;

impl Connector for Refusing {
    fn connect(&self, _: &str) -> io::Result<Conn> {
        Err(io::Error::from(io::ErrorKind::ConnectionRefused))
    }
}

fn address() -> &'static str {
    if cfg!(windows) {
        r"\\.\pipe\fake-lapis-p2p"
    } else {
        "/tmp/fake-lapis-p2p.sock"
    }
}

/// Waits for the run to finish. Once the script has ended and a grace period has passed, keeps
/// moving the fake clock so a timer that started late (slow runner) still expires. Never blocks
/// unboundedly: panics after `DEADLINE` of real time.
fn wait_for_worker<T>(worker: &thread::JoinHandle<T>, shared: &State, clock: &Arc<FakeClock>) {
    const GRACE: Duration = Duration::from_secs(2);
    const DEADLINE: Duration = Duration::from_secs(120);
    let start = Instant::now();
    let mut done_since: Option<Instant> = None;
    while !worker.is_finished() {
        assert!(
            start.elapsed() < DEADLINE,
            "the run was still going after {DEADLINE:?} of real time (fake daemon script done: {})",
            fake::lock(shared).script_done
        );
        if fake::lock(shared).script_done {
            let since = *done_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= GRACE {
                clock.advance(Duration::from_secs(30));
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn run(case: Case) -> Outcome {
    let staging = TempDir::new().unwrap();
    let data = TempDir::new().unwrap();
    if let Some(prestage) = case.prestage {
        prestage(staging.path());
    }
    let clock = FakeClock::new();
    let shared: State = Arc::default();
    {
        let mut s = fake::lock(&shared);
        s.device_id = "DEV-1".to_owned();
        s.scenario = case
            .inline
            .or_else(|| case.scenario.map(fake::load))
            .unwrap_or(Value::Null);
        if let Some(state) = case.preexisting {
            s.preexisting = true;
            s.list_state = state.to_owned();
            s.peer = PEER.to_owned();
            s.share = SHARE.to_owned();
            s.directory = staging
                .path()
                .join(".lapis-p2p")
                .to_string_lossy()
                .into_owned();
            s.done = 500;
            s.total = 1000;
        }
    }
    #[allow(unused_mut)]
    let mut control = address().to_owned();
    #[allow(unused_mut)]
    let mut connector: Box<dyn Connector> = Box::new(Panicking);
    if case.refuse {
        connector = Box::new(Refusing);
    } else if !case.no_connect {
        if case.unix_socket {
            #[cfg(unix)]
            {
                let path = data.path().join("c.sock");
                fake::serve_unix(&shared, &clock, &path);
                control = path.to_string_lossy().into_owned();
                connector = Box::new(lapis_p2p::SystemConnector);
            }
        } else {
            connector = Box::new(TestConnector {
                port: fake::serve_tcp(&shared, &clock),
            });
        }
    }
    let device = match case.daemon_file {
        DaemonFile::WrongDevice => "OTHER",
        _ => "DEV-1",
    };
    if !matches!(case.daemon_file, DaemonFile::Missing) {
        let info = json!({"v":1,"controlAddress":control,"deviceId":device,"version":"v0.1.0"});
        std::fs::write(data.path().join("daemon.json"), info.to_string()).unwrap();
    }
    let params = json!({"protocolVersion":1,"capability":"acquisition:p2p","jobId":"j1",
        "canonicalId":"steam:70","title":"Game","stagingDir":staging.path(),
        "dataDir":data.path(),"driverState":case.state.map(|v| v.to_string()),"attempt":1});
    let request = json!({"jsonrpc":"2.0","id":1,"method":"acquire","params":params});

    let lines = Arc::new(Mutex::new(Vec::new()));
    let mut out = Stamper {
        clock: clock.clone(),
        pending: Vec::new(),
        lines: lines.clone(),
    };
    let (tx, rx) = channel();
    let cancel = tx.clone();
    let timing = Timing {
        tick: Duration::from_millis(5),
        rpc_timeout: Duration::from_secs(5),
        ..Timing::default()
    };
    let line = format!("{request}\n").into_bytes();
    let worker_clock = clock.clone();
    let worker = thread::spawn(move || {
        lapis_p2p::run(
            &line,
            (tx, rx),
            &mut out,
            connector.as_ref(),
            &*worker_clock,
            &timing,
        )
    });
    if let Some(events) = case.cancel_after_events {
        for _ in 0..1000 {
            if fake::lock(&shared).seq >= events {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(150));
        cancel.send(Input::Cancel).unwrap();
    }
    wait_for_worker(&worker, &shared, &clock);
    worker
        .join()
        .expect("the run panicked")
        .expect("stdout failed");
    let lines = lines.lock().unwrap().clone();
    Outcome {
        lines,
        staging,
        data,
        daemon: shared,
    }
}
