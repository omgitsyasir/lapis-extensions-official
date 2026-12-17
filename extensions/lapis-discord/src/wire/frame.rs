//! Framing: one JSON object per line in both directions. Incoming lines are capped, outgoing
//! lines go through one writer task so they never interleave. (Adapted from
//! `lapis-remote-store`; `shared/` has no crate yet.)

use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::{mpsc, oneshot};

use crate::service::LogFn;

/// Longest incoming line kept (a longer one is drained and skipped).
pub(crate) const MAX_IN_LINE: usize = 8 * 1024 * 1024;
/// Longest outgoing line the engine accepts.
pub(crate) const MAX_OUT_LINE: usize = 8 * 1024 * 1024;

/// One line read from the input.
pub(crate) enum Line {
    Text(Vec<u8>),
    TooLong,
}

/// Reads one `\n`-terminated line (the terminator and a `\r` before it removed); `None` at
/// the end of the input. Bytes past `max` are drained, never kept.
pub(crate) async fn read_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max: usize,
) -> std::io::Result<Option<Line>> {
    let mut buf = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let available = reader.fill_buf().await?;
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
        return Ok(None);
    }
    if too_long {
        return Ok(Some(Line::TooLong));
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    Ok(Some(Line::Text(buf)))
}

/// A member that is present, `null` included (`None` only when absent).
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

/// An incoming message: a request, a notification, or a response to our own request.
#[derive(Deserialize)]
pub(crate) struct Incoming {
    #[serde(default)]
    pub id: Option<Value>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub params: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    pub result: Option<Value>,
    #[serde(default)]
    pub error: Option<Value>,
}

enum Out {
    Line(String),
    Close(oneshot::Sender<()>),
}

/// The sending side of the writer task; cheap to clone.
#[derive(Clone)]
pub(crate) struct Outbox {
    tx: mpsc::UnboundedSender<Out>,
    log: LogFn,
}

impl Outbox {
    /// Starts the writer task over `output`.
    pub(crate) fn start<W>(output: W, log: LogFn) -> Self
    where
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
        tokio::spawn(async move {
            let mut output = output;
            while let Some(out) = rx.recv().await {
                match out {
                    Out::Line(mut line) => {
                        line.push('\n');
                        if output.write_all(line.as_bytes()).await.is_err()
                            || output.flush().await.is_err()
                        {
                            break;
                        }
                    }
                    Out::Close(done) => {
                        let _ = output.flush().await;
                        let _ = output.shutdown().await;
                        let _ = done.send(());
                        return;
                    }
                }
            }
        });
        Self { tx, log }
    }

    fn send_value(&self, what: &str, value: &Value) {
        let text = value.to_string();
        if text.len() > MAX_OUT_LINE {
            (self.log)(&format!(
                "dropped a {what} of {} bytes (over the line limit)",
                text.len()
            ));
            return;
        }
        let _ = self.tx.send(Out::Line(text));
    }

    pub(crate) fn respond_ok(&self, id: &Value, result: Value) {
        let msg = json!({"jsonrpc": "2.0", "id": id, "result": result});
        self.send_value("response", &msg);
    }

    /// An error without `data` (`-32601`).
    pub(crate) fn respond_err(&self, id: &Value, code: i64, message: &str) {
        let msg = json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}});
        self.send_value("response", &msg);
    }

    pub(crate) fn notify(&self, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.send_value("notification", &msg);
    }

    /// A request of ours to the engine, with our own string id.
    pub(crate) fn request(&self, id: &str, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send_value("request", &msg);
    }

    /// Flushes everything queued so far and stops the writer.
    pub(crate) async fn close(&self) {
        let (done, wait) = oneshot::channel();
        if self.tx.send(Out::Close(done)).is_ok() {
            let _ = wait.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lines_crlf_eof_and_over_long() {
        let input: &[u8] = b"{\"a\":1}\r\n\nxxxxxxxxxx\n{\"b\":2}";
        let mut reader = tokio::io::BufReader::with_capacity(4, input);
        let mut got = Vec::new();
        while let Some(line) = read_line(&mut reader, 8).await.unwrap() {
            got.push(match line {
                Line::Text(t) => String::from_utf8(t).unwrap(),
                Line::TooLong => "<too long>".to_owned(),
            });
        }
        assert_eq!(got, ["{\"a\":1}", "", "<too long>", "{\"b\":2}"]);
    }

    #[test]
    fn a_null_result_is_present() {
        let msg: Incoming = serde_json::from_str(r#"{"id":"d1","result":null}"#).unwrap();
        assert_eq!(msg.result, Some(Value::Null));
        let msg: Incoming = serde_json::from_str(r#"{"id":"d1","error":{}}"#).unwrap();
        assert_eq!(msg.result, None);
    }
}
