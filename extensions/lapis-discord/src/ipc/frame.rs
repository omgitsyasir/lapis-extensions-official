//! Discord IPC framing: a little-endian `u32` opcode, a little-endian `u32` length, then that
//! many bytes of UTF-8 JSON.

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::DiscordError;
use crate::Result;

/// Largest payload accepted or sent; a bigger length is rejected before allocating.
pub const MAX_FRAME: usize = 64 * 1024;

/// Bytes of the opcode and length header.
pub const HEADER_LEN: usize = 8;

/// The opcode of a frame. Any other value is a protocol error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    Handshake = 0,
    Frame = 1,
    Close = 2,
    Ping = 3,
    Pong = 4,
}

impl Opcode {
    pub fn from_u32(value: u32) -> Option<Opcode> {
        match value {
            0 => Some(Opcode::Handshake),
            1 => Some(Opcode::Frame),
            2 => Some(Opcode::Close),
            3 => Some(Opcode::Ping),
            4 => Some(Opcode::Pong),
            _ => None,
        }
    }
}

/// One decoded frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub opcode: Opcode,
    pub payload: Value,
}

/// The header and payload bytes of a frame.
pub fn encode(opcode: Opcode, payload: &Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(payload)
        .map_err(|e| DiscordError::protocol(format!("cannot encode a frame: {e}")))?;
    if body.len() > MAX_FRAME {
        return Err(DiscordError::protocol(format!(
            "frame of {} bytes is over the {MAX_FRAME} byte limit",
            body.len()
        )));
    }
    let mut out = Vec::with_capacity(HEADER_LEN + body.len());
    out.extend_from_slice(&(opcode as u32).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// The opcode and payload length of a header, both checked.
fn parse_header(header: &[u8]) -> Result<(Opcode, usize)> {
    let mut op = [0u8; 4];
    let mut len = [0u8; 4];
    op.copy_from_slice(&header[..4]);
    len.copy_from_slice(&header[4..HEADER_LEN]);
    let raw_op = u32::from_le_bytes(op);
    let opcode = Opcode::from_u32(raw_op)
        .ok_or_else(|| DiscordError::protocol(format!("unknown opcode {raw_op}")))?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(DiscordError::protocol(format!(
            "frame of {len} bytes is over the {MAX_FRAME} byte limit"
        )));
    }
    Ok((opcode, len))
}

fn parse_body(opcode: Opcode, body: &[u8]) -> Result<Frame> {
    let payload = serde_json::from_slice(body)
        .map_err(|e| DiscordError::protocol(format!("bad frame JSON: {e}")))?;
    Ok(Frame { opcode, payload })
}

/// Takes one whole frame from the front of `buf`, if it holds one. Header errors are
/// reported as soon as the header is complete, before the body arrives.
pub fn try_decode(buf: &mut Vec<u8>) -> Result<Option<Frame>> {
    if buf.len() < HEADER_LEN {
        return Ok(None);
    }
    let (opcode, len) = parse_header(&buf[..HEADER_LEN])?;
    if buf.len() < HEADER_LEN + len {
        return Ok(None);
    }
    let frame = parse_body(opcode, &buf[HEADER_LEN..HEADER_LEN + len]);
    buf.drain(..HEADER_LEN + len);
    frame.map(Some)
}

/// The error for a stream that ended.
pub fn eof() -> DiscordError {
    DiscordError::closed("Discord closed the connection")
}

/// Reads one frame. Not cancel-safe; [`crate::IpcClient`] uses a buffered reader instead.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Frame> {
    let mut header = [0u8; HEADER_LEN];
    reader.read_exact(&mut header).await.map_err(map_eof)?;
    let (opcode, len) = parse_header(&header)?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await.map_err(map_eof)?;
    parse_body(opcode, &body)
}

/// Writes and flushes one frame.
pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    opcode: Opcode,
    payload: &Value,
) -> Result<()> {
    let bytes = encode(opcode, payload)?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

fn map_eof(err: std::io::Error) -> DiscordError {
    if err.kind() == std::io::ErrorKind::UnexpectedEof {
        eof()
    } else {
        err.into()
    }
}
