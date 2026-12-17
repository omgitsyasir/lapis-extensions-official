//! Two real lapis-p2p daemons on loopback (needs `LAPIS_P2P_BIN`; no internet).

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use lapis_p2p::daemon::{Conn, Connector, SystemConnector};
use serde_json::{json, Value};

/// The daemon binary, or `None` (with a message) when the test should be skipped.
pub fn binary() -> Option<PathBuf> {
    match std::env::var_os("LAPIS_P2P_BIN") {
        Some(path) => Some(PathBuf::from(path)),
        None => {
            eprintln!("skipped: set LAPIS_P2P_BIN to a lapis-p2p v0.2.0 binary");
            None
        }
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn cli(bin: &Path, home: &Path, profile: &str, args: &[&str]) {
    let status = Command::new(bin)
        .arg("--home")
        .arg(home)
        .args(["--profile", profile])
        .args(args)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "lapis-p2p {args:?} failed");
}

/// A running daemon and one control connection to it.
pub struct Profile {
    child: Child,
    conn: Conn,
    next_id: u64,
    pub control_address: String,
    pub device_id: String,
    pub listen: Vec<String>,
}

impl Profile {
    pub fn start(bin: &Path, home: &Path, profile: &str) -> Profile {
        cli(bin, home, profile, &["init", "--name", profile]);
        let (quic, tcp) = (free_port(), free_port());
        let listen = json!([
            format!("quic://127.0.0.1:{quic}"),
            format!("tcp://127.0.0.1:{tcp}")
        ]);
        cli(
            bin,
            home,
            profile,
            &["config", "set", "listen.addresses", &listen.to_string()],
        );
        let mut child = Command::new(bin)
            .arg("--home")
            .arg(home)
            .args(["--profile", profile, "--json", "daemon"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        thread::spawn(move || {
            // Keep draining so the daemon never blocks on a full pipe.
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str::<Value>(&line) {
                    if event["type"] == "daemon.started" {
                        let _ = tx.send(event["data"].clone());
                    }
                }
            }
        });
        let started = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("daemon.started within 20 s");
        let control_address = started["controlAddress"].as_str().unwrap().to_owned();
        let conn = SystemConnector.connect(&control_address).unwrap();
        Profile {
            child,
            conn,
            next_id: 1,
            control_address,
            device_id: started["deviceId"].as_str().unwrap().to_owned(),
            listen: started["listenAddresses"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        writeln!(self.conn.writer, "{request}").unwrap();
        self.conn.writer.flush().unwrap();
        loop {
            let mut line = String::new();
            assert!(
                self.conn.reader.read_line(&mut line).unwrap() > 0,
                "daemon closed"
            );
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == id {
                return match message.get("error") {
                    Some(e) => Err(e.clone()),
                    None => Ok(message["result"].clone()),
                };
            }
        }
    }

    pub fn shutdown(&mut self) {
        let _ = self.call("v1.daemon.shutdown", json!({}));
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.shutdown();
        thread::sleep(Duration::from_millis(300));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Trusts each profile on the other by device id and loopback address.
pub fn trust_by_id(a: &mut Profile, b: &mut Profile) {
    let (a_id, a_listen) = (a.device_id.clone(), a.listen.clone());
    let (b_id, b_listen) = (b.device_id.clone(), b.listen.clone());
    a.call(
        "v1.peers.add",
        json!({"deviceId": b_id, "addresses": b_listen}),
    )
    .unwrap();
    b.call(
        "v1.peers.add",
        json!({"deviceId": a_id, "addresses": a_listen}),
    )
    .unwrap();
}

/// Trusts each profile on the other through an invite URI.
pub fn trust_by_invite(a: &mut Profile, b: &mut Profile) {
    let invite = a.call("v1.pair.start", json!({"mode": "invite"})).unwrap();
    let uri = invite.as_str().map(str::to_owned).or_else(|| {
        invite["uri"]
            .as_str()
            .or_else(|| invite["code"].as_str())
            .map(str::to_owned)
    });
    b.call(
        "v1.pair.accept",
        json!({"code": uri.expect("an invite URI")}),
    )
    .unwrap();
}

/// Offers `path` as `share` to `friend`.
pub fn share(owner: &mut Profile, name: &str, path: &Path, friend: &str) {
    let shares = json!([{"name": name, "path": path, "allow": [friend]}]);
    owner
        .call("v1.config.set", json!({"path": "shares", "value": shares}))
        .unwrap();
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
