//! The command client: handshake, `SET_ACTIVITY` with nonce matching, PING/PONG and CLOSE.
//! Generic over the stream so tests drive it with `tokio::io::duplex` and a fake Discord.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::frame::{self, Frame, Opcode};
use crate::error::DiscordError;
use crate::presence::Activity;
use crate::presence::HostParams;
use crate::Result;

/// How long Discord has to answer the handshake with `READY`.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long Discord has to answer one command.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// A connected, handshaken Discord IPC session for one application id.
pub struct IpcClient<S> {
    stream: S,
    buf: Vec<u8>,
    /// Encoded frames (PONGs) not yet written; flushed before any read or write.
    outbox: Vec<u8>,
    application_id: String,
}

impl<S: AsyncRead + AsyncWrite + Unpin> IpcClient<S> {
    /// Sends the handshake `{v: 1, client_id}` and waits for the `READY` dispatch.
    pub async fn handshake(stream: S, application_id: &str) -> Result<Self> {
        if !HostParams::is_application_id(application_id) {
            return Err(DiscordError::handshake(
                "the Discord application id must be 17 to 20 digits",
            ));
        }
        let mut client = IpcClient {
            stream,
            buf: Vec::new(),
            outbox: Vec::new(),
            application_id: application_id.to_owned(),
        };
        let hello = json!({ "v": 1, "client_id": application_id });
        tokio::time::timeout(HANDSHAKE_TIMEOUT, client.await_ready(&hello))
            .await
            .map_err(|_| {
                DiscordError::handshake(
                    "Discord did not answer the handshake in time; the application id may be invalid or missing the Discord Social SDK / Rich Presence capability in the Discord Developer Portal",
                )
            })??;
        Ok(client)
    }

    async fn await_ready(&mut self, hello: &Value) -> Result<()> {
        self.write(Opcode::Handshake, hello).await?;
        loop {
            let frame = self.next_frame().await?;
            if frame.opcode != Opcode::Frame {
                continue;
            }
            let p = &frame.payload;
            match (p["cmd"].as_str(), p["evt"].as_str()) {
                (Some("DISPATCH"), Some("READY")) => return Ok(()),
                (_, Some("ERROR")) => {
                    return Err(DiscordError::handshake(error_text(p)));
                }
                _ => {}
            }
        }
    }

    /// The application id this session was opened with.
    pub fn application_id(&self) -> &str {
        &self.application_id
    }

    /// Sets (or with `None` clears) the activity of process `pid`; returns Discord's reply.
    pub async fn set_activity(&mut self, pid: u32, activity: Option<&Activity>) -> Result<Value> {
        let nonce = uuid::Uuid::new_v4().to_string();
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": pid, "activity": activity },
            "nonce": nonce,
        });
        tokio::time::timeout(COMMAND_TIMEOUT, self.command(&command, &nonce))
            .await
            .map_err(|_| DiscordError::io("Discord did not answer SET_ACTIVITY in time"))?
    }

    /// Clears the activity of process `pid` (`activity: null`).
    pub async fn clear_activity(&mut self, pid: u32) -> Result<()> {
        self.set_activity(pid, None).await.map(|_| ())
    }

    async fn command(&mut self, command: &Value, nonce: &str) -> Result<Value> {
        self.write(Opcode::Frame, command).await?;
        loop {
            let frame = self.next_frame().await?;
            if frame.opcode != Opcode::Frame || frame.payload["nonce"].as_str() != Some(nonce) {
                continue;
            }
            if frame.payload["evt"].as_str() == Some("ERROR") {
                return Err(DiscordError::rejected(error_text(&frame.payload)));
            }
            return Ok(frame.payload);
        }
    }

    /// The next frame that is not a PING. A PING is answered by queueing a PONG, which is
    /// written before the next read or write. A CLOSE frame or the end of the stream is
    /// `discord.closed`. Cancel-safe: dropping the future loses no data: partial frames stay
    /// in the read buffer, and a queued PONG stays queued until a later call writes it (each
    /// write only drops the bytes the stream accepted).
    pub async fn next_frame(&mut self) -> Result<Frame> {
        loop {
            self.flush_outbox().await?;
            if let Some(frame) = frame::try_decode(&mut self.buf)? {
                match frame.opcode {
                    Opcode::Ping => {
                        let pong = frame::encode(Opcode::Pong, &frame.payload)?;
                        self.outbox.extend_from_slice(&pong);
                        continue;
                    }
                    Opcode::Close => return Err(close_error(&frame.payload)),
                    _ => return Ok(frame),
                }
            }
            let mut chunk = [0u8; 4096];
            let n = self.stream.read(&mut chunk).await?;
            if n == 0 {
                return Err(frame::eof());
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// Writes queued frames; bytes leave the queue only once the stream accepted them.
    async fn flush_outbox(&mut self) -> Result<()> {
        if self.outbox.is_empty() {
            return Ok(());
        }
        while !self.outbox.is_empty() {
            let n = self.stream.write(&self.outbox).await?;
            if n == 0 {
                return Err(frame::eof());
            }
            self.outbox.drain(..n);
        }
        self.stream.flush().await?;
        Ok(())
    }

    async fn write(&mut self, opcode: Opcode, payload: &Value) -> Result<()> {
        self.flush_outbox().await?;
        frame::write_frame(&mut self.stream, opcode, payload).await
    }

    /// Sends a CLOSE frame and shuts the stream down; errors are ignored.
    pub async fn close(mut self) {
        let _ = self.write(Opcode::Close, &json!({})).await;
        let _ = self.stream.shutdown().await;
    }

    /// The underlying stream.
    pub fn into_inner(self) -> S {
        self.stream
    }
}

/// `data.message` of an ERROR event (with `data.code` when present).
fn error_text(payload: &Value) -> String {
    let data = &payload["data"];
    let message = data["message"].as_str().unwrap_or("unknown error");
    match data["code"].as_i64() {
        Some(code) => format!("Discord error {code}: {message}"),
        None => format!("Discord error: {message}"),
    }
}

/// `discord.closed` with Discord's close code and message.
fn close_error(payload: &Value) -> DiscordError {
    let message = payload["message"].as_str().unwrap_or("no reason given");
    match payload["code"].as_i64() {
        Some(code) => {
            DiscordError::closed(format!("Discord closed the connection ({code}): {message}"))
        }
        None => DiscordError::closed(format!("Discord closed the connection: {message}")),
    }
}
