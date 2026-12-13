//! A transfer killed by lapis-p2p v0.1.0's duplicate-pull race is pulled again.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_p2p::daemon::{Daemon, Event, RpcError};
use lapis_p2p::session::{Input, Session, Stop};
use lapis_p2p::state::{Content, DriverState, Phase};
use lapis_p2p::wire::Out;
use lapis_p2p::{Clock, Timing};
use serde_json::{json, Value};

const CLASH: &str = "transfer: ID in use by the peer";
const HASH: &str = "tree:blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const SHARE: &str = "t-0123456789abcdef0123456789abcdef01234567";

#[derive(Default)]
struct ScriptedDaemon {
    pulls: Mutex<Vec<Value>>,
    cancels: Mutex<Vec<String>>,
    /// id -> (state, error) reported by `v1.transfer.list`.
    listing: Mutex<HashMap<String, (String, String)>>,
}

impl Daemon for ScriptedDaemon {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "v1.transfer.pull" => {
                let mut pulls = self.pulls.lock().unwrap();
                pulls.push(params.clone());
                let id = format!("t{}", pulls.len());
                Ok(json!({"id": id, "direction": "in", "state": "requested",
                    "peer": params["peer"], "share": params["share"],
                    "directory": params["directory"]}))
            }
            "v1.transfer.cancel" => {
                let id = params["id"].as_str().unwrap_or_default().to_owned();
                self.cancels.lock().unwrap().push(id);
                Ok(json!({}))
            }
            "v1.transfer.list" => {
                let pulls = self.pulls.lock().unwrap();
                let listing = self.listing.lock().unwrap();
                let items: Vec<Value> = listing
                    .iter()
                    .map(|(id, (state, error))| {
                        let p = &pulls[0];
                        json!({"id": id, "state": state, "error": error,
                            "peer": p["peer"], "share": p["share"],
                            "directory": p["directory"]})
                    })
                    .collect();
                Ok(json!({"transfers": items}))
            }
            other => Err(RpcError::Unavailable(format!("unexpected {other}"))),
        }
    }
}

/// Moves `step` forward on every read.
struct StepClock(AtomicU64, u64);

impl Clock for StepClock {
    fn now(&self) -> Duration {
        Duration::from_secs(self.0.fetch_add(self.1, Ordering::SeqCst))
    }
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn failed(id: &str, reason: &str) -> Input {
    Input::Event(Event {
        kind: "transfer.failed".to_owned(),
        data: json!({"id": id, "state": "rejected", "reason": reason}),
    })
}

fn completed(id: &str) -> Input {
    Input::Event(Event {
        kind: "transfer.completed".to_owned(),
        data: json!({"id": id}),
    })
}

struct Outcome {
    result: Result<(), Stop>,
    daemon: ScriptedDaemon,
    state: DriverState,
    output: String,
}

fn drive(inputs: Vec<Input>, listing: &[(&str, &str, &str)], clock_step: u64) -> Outcome {
    let daemon = ScriptedDaemon::default();
    for (id, state, error) in listing {
        daemon
            .listing
            .lock()
            .unwrap()
            .insert((*id).to_owned(), ((*state).to_owned(), (*error).to_owned()));
    }
    let (tx, rx): (Sender<Input>, _) = channel();
    for input in inputs {
        tx.send(input).unwrap();
    }
    let staging = tempfile::TempDir::new().unwrap();
    let mut state = DriverState {
        v: 1,
        peer: "peer-1".to_owned(),
        share: SHARE.to_owned(),
        tree_hash: HASH.to_owned(),
        content: Content {
            actions: Vec::new(),
            version: Value::Null,
        },
        transfer_id: None,
        phase: Phase::Pull,
    };
    let sink = Sink::default();
    let mut out = Out::new(sink.clone());
    let clock = StepClock(AtomicU64::new(0), clock_step);
    let timing = Timing {
        tick: Duration::from_millis(10),
        ..Timing::default()
    };
    let result = Session::new(
        &daemon,
        &mut out,
        &rx,
        &clock,
        &timing,
        &mut state,
        staging.path(),
    )
    .run();
    let output = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    drop(tx);
    Outcome {
        result,
        daemon,
        state,
        output,
    }
}

fn pulls(o: &Outcome) -> usize {
    o.daemon.pulls.lock().unwrap().len()
}

fn failure_of(o: &Outcome) -> &lapis_p2p::error::AcquireError {
    match &o.result {
        Err(Stop::Failed(e)) => e,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn clash_once_pulls_again() {
    let o = drive(vec![failed("t1", CLASH), completed("t2")], &[], 0);
    assert!(o.result.is_ok(), "{:?}", o.result);
    assert_eq!(pulls(&o), 2);
    assert_eq!(o.state.transfer_id.as_deref(), Some("t2"));
    assert_eq!(*o.daemon.cancels.lock().unwrap(), vec!["t1".to_owned()]);
    assert!(o.output.contains("pulling again"), "{}", o.output);
    assert!(o.output.contains("transferId\\\":\\\"t2"), "{}", o.output);
}

#[test]
fn clash_every_time_gives_up_after_three_pulls() {
    let inputs = vec![
        failed("t1", CLASH),
        failed("t2", CLASH),
        failed("t3", CLASH),
    ];
    let o = drive(inputs, &[], 0);
    let e = failure_of(&o);
    assert_eq!(e.code, "p2p.cancelled-by-peer");
    assert!(e.message.contains("ID in use"), "{}", e.message);
    assert_eq!(pulls(&o), 3);
}

#[test]
fn real_rejection_is_not_retried() {
    let o = drive(vec![failed("t1", "declined by the peer")], &[], 0);
    assert_eq!(failure_of(&o).code, "p2p.cancelled-by-peer");
    assert_eq!(pulls(&o), 1);
    assert!(!o.output.contains("pulling again"));
}

#[test]
fn clash_seen_by_polling() {
    let listing = [("t1", "rejected", CLASH), ("t2", "completed", "")];
    let o = drive(Vec::new(), &listing, 20);
    assert!(o.result.is_ok(), "{:?}", o.result);
    assert_eq!(pulls(&o), 2);
    assert_eq!(o.state.transfer_id.as_deref(), Some("t2"));
}
