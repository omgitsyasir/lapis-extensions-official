//! Framing: a blocking reader thread turns stdin into [`Line`]s (64 MiB cap, `\r\n`
//! accepted); outgoing lines are capped at 8 MiB by the wire.

use std::io::BufRead;
use std::sync::mpsc::{self, Receiver};

use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::Value;

/// Longest incoming line kept (a longer one is drained and skipped).
pub const MAX_IN_LINE: usize = 64 * 1024 * 1024;
/// Longest outgoing line the engine accepts.
pub const MAX_OUT_LINE: usize = 8 * 1024 * 1024;

/// One input line, without its terminator.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Text(Vec<u8>),
    TooLong,
    Eof,
}

/// An incoming message; `params` is kept as raw JSON text.
#[derive(Deserialize)]
pub(crate) struct Incoming {
    #[serde(default)]
    pub id: Option<Value>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub params: Option<Box<RawValue>>,
}

/// Reads one line of at most `max` bytes; `Eof` at the end of the input or on a read error.
pub fn read_line<R: BufRead>(reader: &mut R, max: usize) -> Line {
    let mut buf = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let available = match reader.fill_buf() {
            Ok(a) => a,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if available.is_empty() {
            break;
        }
        any = true;
        let (take, done) = match available.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (available.len(), false),
        };
        if !too_long {
            if buf.len() + take > max + 2 {
                too_long = true;
                buf = Vec::new();
            } else {
                buf.extend_from_slice(&available[..take]);
            }
        }
        reader.consume(take);
        if done {
            break;
        }
    }
    if !any {
        return Line::Eof;
    }
    if too_long {
        return Line::TooLong;
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    Line::Text(buf)
}

/// Starts a thread reading `input` line by line until its end.
pub fn spawn_reader<R: BufRead + Send + 'static>(mut input: R) -> Receiver<Line> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || loop {
        let line = read_line(&mut input, MAX_IN_LINE);
        let eof = line == Line::Eof;
        if tx.send(line).is_err() || eof {
            return;
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_crlf_eof_and_over_long() {
        let input: &[u8] = b"{\"a\":1}\r\n\nxxxxxxxxxx\n{\"b\":2}";
        let mut reader = std::io::BufReader::with_capacity(4, input);
        let mut got = Vec::new();
        loop {
            match read_line(&mut reader, 8) {
                Line::Text(t) => got.push(String::from_utf8(t).unwrap()),
                Line::TooLong => got.push("<too long>".to_owned()),
                Line::Eof => break,
            }
        }
        assert_eq!(got, ["{\"a\":1}", "", "<too long>", "{\"b\":2}"]);
    }

    #[test]
    fn the_reader_thread_ends_with_eof() {
        let rx = spawn_reader(std::io::Cursor::new(b"x\n".to_vec()));
        assert_eq!(rx.recv().unwrap(), Line::Text(b"x".to_vec()));
        assert_eq!(rx.recv().unwrap(), Line::Eof);
    }
}
