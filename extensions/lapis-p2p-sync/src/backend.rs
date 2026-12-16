//! The seam between the wire and the device group: the wire decodes every request into a
//! typed [`Request`] and serializes whatever [`Outgoing`] comes back. The conformance tests
//! script a [`Backend`]; the binary uses [`P2pBackend`](crate::P2pBackend).

use std::path::PathBuf;

use serde_json::Value;

use crate::error::RpcError;

/// A decoded request. Host-param members, `kind`, `engineVersion` and other unknown members
/// are not kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Initialize {
        device_id: Option<String>,
        remote_ids: Vec<String>,
    },
    Configure {
        remote_id: String,
    },
    Forget {
        remote_id: String,
    },
    Test {
        remote_id: String,
    },
    Status {
        remote_id: String,
    },
    /// `ops` is the JSON array text exactly as received; `count` its length.
    PushOps {
        remote_id: String,
        batch_id: String,
        ops: String,
        count: usize,
    },
    PullOps {
        remote_id: String,
        cursor: Option<String>,
        limit: usize,
    },
    HasBlobs {
        remote_id: String,
        hashes: Vec<String>,
    },
    PutBlob {
        remote_id: String,
        hash: String,
        size_bytes: u64,
        path: PathBuf,
    },
    GetBlob {
        remote_id: String,
        hash: String,
        path: PathBuf,
    },
    /// `x.members`.
    Members {
        remote_id: Option<String>,
    },
}

/// A result: a JSON value, or JSON text sent unchanged (op text is never re-encoded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Value(Value),
    Raw(String),
}

impl From<Value> for Reply {
    fn from(v: Value) -> Self {
        Reply::Value(v)
    }
}

/// What the backend wants sent. Requests are named by the wire's token, not the JSON id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outgoing {
    Response(u64, Result<Reply, RpcError>),
    RemoteChanged(String),
    /// The status object (without `remoteId`).
    StatusChanged(String, Value),
    /// `(request, bytesDone, bytesTotal)`.
    Progress(u64, u64, Option<u64>),
    Log(String),
}

/// The device group as the wire sees it. Calls run one at a time on the wire's thread.
pub trait Backend {
    /// Handles one request. No `Response` for `request` in the result means it is parked
    /// and answered later from [`tick`](Backend::tick). `Initialize` is answered by the wire.
    fn call(&mut self, request: u64, req: Request) -> Vec<Outgoing>;
    /// The engine gave up `request`; its answer must never be sent.
    fn cancel(&mut self, request: u64);
    /// Background work: parked answers and notifications.
    fn tick(&mut self) -> Vec<Outgoing>;
    fn shutdown(&mut self);
}
