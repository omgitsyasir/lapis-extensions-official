//! [`Backend`] over [`GroupRemote`].

use lapis_p2p::group::{GetOutcome, GroupRemote, RemoteEvent};
use serde_json::json;

use crate::backend::{Backend, Outgoing, Reply, Request};
use crate::error::{from_failure, RpcError};
use crate::wire::status::{members_result, status_json};
use crate::wire::sync::page_json;

/// The most op JSON one `pullOps` page carries (the line limit is 8 MiB).
pub const MAX_PAGE_BYTES: usize = 6 * 1024 * 1024;

pub struct P2pBackend {
    remote: GroupRemote,
}

impl P2pBackend {
    pub fn new(remote: GroupRemote) -> Self {
        Self { remote }
    }
}

fn empty() -> Reply {
    Reply::Value(json!({}))
}

fn answer(request: u64, result: Result<Reply, RpcError>) -> Vec<Outgoing> {
    vec![Outgoing::Response(request, result)]
}

/// Answers each parked `getBlob` that `forget` dropped: the instance is gone.
fn gone(requests: Vec<u64>) -> Vec<Outgoing> {
    requests
        .into_iter()
        .map(|r| Outgoing::Response(r, Err(RpcError::unknown_instance())))
        .collect()
}

fn got_blob(request: u64, size: u64) -> Vec<Outgoing> {
    vec![
        Outgoing::Progress(request, size, Some(size)),
        Outgoing::Response(request, Ok(json!({ "sizeBytes": size }).into())),
    ]
}

impl Backend for P2pBackend {
    fn call(&mut self, request: u64, req: Request) -> Vec<Outgoing> {
        let r = &mut self.remote;
        let fail = |e| from_failure(&e);
        match req {
            Request::Initialize {
                device_id,
                remote_ids,
            } => {
                // The wire writes these after its own initialize result.
                gone(r.initialize(device_id.as_deref(), &remote_ids))
            }
            Request::Configure { remote_id } => {
                r.configure(&remote_id);
                answer(request, Ok(empty()))
            }
            Request::Forget { remote_id } => {
                let mut out = gone(r.forget(&remote_id));
                out.push(Outgoing::Response(request, Ok(empty())));
                out
            }
            Request::Test { remote_id } => {
                let result = r.test(&remote_id).map(|(ok, message)| {
                    let mut v = json!({ "ok": ok });
                    if let Some(m) = message {
                        v["message"] = json!(m);
                    }
                    Reply::Value(v)
                });
                answer(request, result.map_err(fail))
            }
            Request::Status { remote_id } => {
                let result = r.status(&remote_id).map(|v| status_json(&v).into());
                answer(request, result.map_err(fail))
            }
            Request::Members { remote_id } => {
                let result = r
                    .members(remote_id.as_deref())
                    .map(|m| members_result(&m).into());
                answer(request, result.map_err(fail))
            }
            Request::PushOps {
                remote_id,
                batch_id,
                ops,
                count,
            } => {
                let result = r
                    .push(&remote_id, &batch_id, &ops, count)
                    .map(|n| json!({ "accepted": n }).into());
                answer(request, result.map_err(fail))
            }
            Request::PullOps {
                remote_id,
                cursor,
                limit,
            } => {
                let result = r
                    .pull_page(&remote_id, cursor.as_deref(), limit, MAX_PAGE_BYTES)
                    .map(|p| Reply::Raw(page_json(&p.batches, &p.cursor, p.more)));
                answer(request, result.map_err(fail))
            }
            Request::HasBlobs { remote_id, hashes } => {
                let result = r
                    .has(&remote_id, &hashes)
                    .map(|present| json!({ "present": present }).into());
                answer(request, result.map_err(fail))
            }
            Request::PutBlob {
                remote_id,
                hash,
                size_bytes,
                path,
            } => {
                let mut out = vec![Outgoing::Progress(request, 0, Some(size_bytes))];
                match r.put(&remote_id, &hash, size_bytes, &path) {
                    Ok(_) => {
                        out.push(Outgoing::Progress(request, size_bytes, Some(size_bytes)));
                        out.push(Outgoing::Response(request, Ok(empty())));
                    }
                    Err(e) => out.push(Outgoing::Response(request, Err(fail(e)))),
                }
                out
            }
            Request::GetBlob {
                remote_id,
                hash,
                path,
            } => match r.get(request, &remote_id, &hash, &path) {
                GetOutcome::Done(size) => got_blob(request, size),
                GetOutcome::Parked => Vec::new(),
                GetOutcome::Failed(e) => answer(request, Err(fail(e))),
            },
        }
    }

    fn cancel(&mut self, request: u64) {
        self.remote.cancel(request);
    }

    fn tick(&mut self) -> Vec<Outgoing> {
        let mut out = Vec::new();
        for event in self.remote.tick() {
            match event {
                RemoteEvent::BlobDone {
                    request,
                    result: Ok(size),
                } => out.extend(got_blob(request, size)),
                RemoteEvent::BlobDone {
                    request,
                    result: Err(e),
                } => out.push(Outgoing::Response(request, Err(from_failure(&e)))),
                RemoteEvent::RemoteChanged(id) => out.push(Outgoing::RemoteChanged(id)),
                RemoteEvent::StatusChanged(id, view) => {
                    out.push(Outgoing::StatusChanged(id, status_json(&view)));
                }
                RemoteEvent::Log(line) => out.push(Outgoing::Log(line)),
            }
        }
        out
    }

    fn shutdown(&mut self) {
        self.remote.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gone_answers_each_dropped_request_unknown_instance() {
        let unknown = || Err(RpcError::unknown_instance());
        assert_eq!(
            gone(vec![3, 9]),
            [
                Outgoing::Response(3, unknown()),
                Outgoing::Response(9, unknown())
            ]
        );
        assert!(gone(Vec::new()).is_empty());
    }
}
