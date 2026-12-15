//! The generic NDJSON line transport of the in-process fake daemons: one handler closure is
//! called per request line with the connection's writer.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use lapis_p2p::daemon::{Conn, Connector};
use serde_json::Value;

pub type Writer = Arc<Mutex<Box<dyn Write + Send>>>;
pub type Handler = Arc<dyn Fn(&Value, &Writer) + Send + Sync>;

/// Writes one JSON line.
pub fn send(writer: &Writer, value: &Value) {
    let mut w = writer.lock().unwrap_or_else(|e| e.into_inner());
    let _ = writeln!(w, "{value}");
    let _ = w.flush();
}

fn serve_conn(handler: Handler, mut reader: Box<dyn BufRead + Send>, writer: Writer) {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if let Ok(request) = serde_json::from_str::<Value>(&line) {
            handler(&request, &writer);
        }
    }
}

/// Connects to a fake daemon whatever address it is given.
pub struct TestConnector {
    pub port: u16,
}

impl Connector for TestConnector {
    fn connect(&self, _address: &str) -> std::io::Result<Conn> {
        let stream = TcpStream::connect(("127.0.0.1", self.port))?;
        let writer = stream.try_clone()?;
        Ok(Conn {
            reader: Box::new(BufReader::new(stream)),
            writer: Box::new(writer),
        })
    }
}

/// Starts a loopback server; returns its port.
pub fn serve_tcp(handler: Handler) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let writer: Writer = Arc::new(Mutex::new(Box::new(stream.try_clone().unwrap())));
            let handler = handler.clone();
            thread::spawn(move || serve_conn(handler, Box::new(BufReader::new(stream)), writer));
        }
    });
    port
}

/// Starts a Unix-socket server at `path`.
#[cfg(unix)]
pub fn serve_unix(handler: Handler, path: &std::path::Path) {
    let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let writer: Writer = Arc::new(Mutex::new(Box::new(stream.try_clone().unwrap())));
            let handler = handler.clone();
            thread::spawn(move || serve_conn(handler, Box::new(BufReader::new(stream)), writer));
        }
    });
}
