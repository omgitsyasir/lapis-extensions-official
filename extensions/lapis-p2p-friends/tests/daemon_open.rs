//! The opener over an in-memory connector: what it subscribes to, and where a send goes.

use std::io::{BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lapis_p2p::daemon::conn::{Conn, Connector};
use lapis_p2p_friends::daemon::opener_for;
use serde_json::{json, Value};

type Log = Arc<Mutex<Vec<(usize, Value)>>>;

/// Answers every request at once; the reader blocks until the next answer.
struct Fake {
    features: Vec<&'static str>,
    requests: Log,
    connections: AtomicUsize,
}

struct Writer {
    id: usize,
    features: Vec<&'static str>,
    requests: Log,
    answers: Sender<Vec<u8>>,
    line: Vec<u8>,
}

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.line.extend_from_slice(bytes);
        if self.line.ends_with(b"\n") {
            let request: Value = serde_json::from_slice(&self.line)?;
            self.line.clear();
            let result = match request["method"].as_str() {
                Some("v1.capabilities") => json!({ "features": self.features }),
                Some("v1.status") => json!({ "deviceId": "AAAA-0001" }),
                _ => json!({}),
            };
            let answer = json!({ "id": request["id"], "result": result });
            self.requests.lock().unwrap().push((self.id, request));
            let _ = self.answers.send(format!("{answer}\n").into_bytes());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Reader(Receiver<Vec<u8>>, Vec<u8>);

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            self.1 = self.0.recv().unwrap_or_default();
        }
        let n = out.len().min(self.1.len());
        out[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

impl Connector for Fake {
    fn connect(&self, _address: &str) -> std::io::Result<Conn> {
        let (answers, received) = channel();
        Ok(Conn {
            reader: Box::new(BufReader::new(Reader(received, Vec::new()))),
            writer: Box::new(Writer {
                id: self.connections.fetch_add(1, Ordering::SeqCst),
                features: self.features.clone(),
                requests: self.requests.clone(),
                answers,
                line: Vec::new(),
            }),
        })
    }
}

fn opened(features: Vec<&'static str>) -> (Value, Vec<(usize, Value)>) {
    let requests = Log::default();
    let fake = Fake {
        features,
        requests: requests.clone(),
        connections: AtomicUsize::new(0),
    };
    let open = opener_for("x".to_owned(), Arc::new(fake), Duration::from_secs(10));
    let daemon = open().unwrap().daemon;
    daemon.call("v1.app.send", json!({})).unwrap();
    daemon.call("v1.peers.list", json!({})).unwrap();
    let log = requests.lock().unwrap().clone();
    let subscribe = log
        .iter()
        .find(|(_, r)| r["method"] == "v1.events.subscribe")
        .map(|(_, r)| r["params"].clone())
        .unwrap();
    (subscribe, log)
}

#[test]
fn with_app_messages_the_app_events_are_subscribed_on_the_friends_topic() {
    let (subscribe, log) = opened(vec!["app.messages"]);
    assert_eq!(subscribe["topics"], json!(["lapis.friends"]));
    let types = subscribe["types"].as_array().unwrap();
    assert_eq!(types.len(), 8);
    assert!(types.contains(&json!("app.message")));
    // A send has a connection of its own.
    let of = |method: &str| log.iter().find(|(_, r)| r["method"] == method).unwrap().0;
    assert_ne!(of("v1.app.send"), of("v1.peers.list"));
}

#[test]
fn without_app_messages_there_is_no_topics_member_and_no_app_type() {
    let (subscribe, _) = opened(Vec::new());
    assert_eq!(
        subscribe,
        json!({ "types": ["peer.*", "pair.*", "config.changed", "events.dropped"] })
    );
}
