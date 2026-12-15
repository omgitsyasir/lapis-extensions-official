//! Typed wrappers for the transfer calls of the device-group library.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::api::{decode, decode_list};
use super::rpc::{Daemon, RpcError};
use super::types::TransferStatus;

/// One single-file pull out of a share.
#[derive(Debug, Clone)]
pub struct PullFile<'a> {
    pub peer: &'a str,
    /// `<share>/<relative path>`, for example `lapis-sync/heads/00000000000000000001.json`.
    pub share_ref: &'a str,
    /// Where the file lands (as `<directory>/<basename>`).
    pub directory: &'a Path,
    /// Lets the daemon add other peers holding the same file as sources.
    pub auto_sources: bool,
}

fn invalid(message: String) -> RpcError {
    RpcError::Rpc {
        code: -32602,
        message,
    }
}

fn is_label(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=63).contains(&b.len())
        && b.iter()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// `true` for `<label>/<segment>[/<segment>...]` without `..`, `.`, `\`, `:` or an empty
/// segment.
pub fn valid_share_ref(share_ref: &str) -> bool {
    let Some((share, path)) = share_ref.split_once('/') else {
        return false;
    };
    is_label(share)
        && !path.contains(['\\', ':'])
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn path_text(path: &Path) -> Result<&str, RpcError> {
    match path.to_str() {
        Some(text) if path.is_absolute() => Ok(text),
        _ => Err(invalid(format!(
            "not an absolute UTF-8 path: {}",
            path.display()
        ))),
    }
}

/// `v1.transfer.send {peer, path}`: pushes one file to a peer.
pub fn transfer_send(
    d: &dyn Daemon,
    peer: &str,
    abs_path: &Path,
) -> Result<TransferStatus, RpcError> {
    let method = "v1.transfer.send";
    let params = json!({ "peer": peer, "path": path_text(abs_path)? });
    decode(method, d.call(method, params)?)
}

/// `v1.transfer.pull {peer, share, directory, autoSources?}` for one file.
pub fn transfer_pull_file(d: &dyn Daemon, pull: &PullFile<'_>) -> Result<TransferStatus, RpcError> {
    let method = "v1.transfer.pull";
    if !valid_share_ref(pull.share_ref) {
        return Err(invalid(format!("invalid share path {:?}", pull.share_ref)));
    }
    let mut params = Map::new();
    params.insert("peer".to_owned(), json!(pull.peer));
    params.insert("share".to_owned(), json!(pull.share_ref));
    params.insert("directory".to_owned(), json!(path_text(pull.directory)?));
    if pull.auto_sources {
        params.insert("autoSources".to_owned(), json!(true));
    }
    decode(method, d.call(method, Value::Object(params))?)
}

/// `v1.transfer.cancel {id}`.
pub fn transfer_cancel(d: &dyn Daemon, id: &str) -> Result<(), RpcError> {
    d.call("v1.transfer.cancel", json!({ "id": id })).map(drop)
}

/// `v1.transfer.list {}`: a bare array or `{"transfers": [...]}`.
pub fn transfer_list(d: &dyn Daemon) -> Result<Vec<TransferStatus>, RpcError> {
    let method = "v1.transfer.list";
    decode_list(method, d.call(method, json!({}))?, "transfers")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::api::tests::Recorder;

    fn abs(p: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(p)
    }

    #[test]
    fn share_refs() {
        assert!(valid_share_ref("lapis-sync/heads/1.json"));
        assert!(valid_share_ref("lapis-sync/blobs/ab/abcd"));
        for bad in [
            "lapis-sync",
            "lapis-sync/",
            "lapis-sync//x",
            "lapis-sync/../x",
            "lapis-sync/./x",
            "lapis-sync/a\\b",
            "lapis-sync/c:x",
            "Lapis/x",
            "-x/y",
        ] {
            assert!(!valid_share_ref(bad), "{bad}");
        }
    }

    #[test]
    fn pull_params_and_auto_sources() {
        let r = Recorder::new(json!({"id":"t1","state":"requested"}));
        let dir = abs("in");
        let mut pull = PullFile {
            peer: "DEV-A",
            share_ref: "lapis-sync/heads/1.json",
            directory: &dir,
            auto_sources: false,
        };
        assert_eq!(transfer_pull_file(&r, &pull).unwrap().id, "t1");
        let text = dir.to_str().unwrap();
        assert_eq!(
            r.last(),
            (
                "v1.transfer.pull".into(),
                json!({"peer":"DEV-A","share":"lapis-sync/heads/1.json","directory":text})
            )
        );
        pull.auto_sources = true;
        transfer_pull_file(&r, &pull).unwrap();
        assert_eq!(r.last().1["autoSources"], json!(true));
        pull.share_ref = "lapis-sync/../x";
        assert!(transfer_pull_file(&r, &pull).is_err());
        let relative = std::path::PathBuf::from("rel");
        pull.share_ref = "lapis-sync/x";
        pull.directory = &relative;
        assert!(transfer_pull_file(&r, &pull).is_err());
    }

    #[test]
    fn send_cancel_and_list() {
        let r = Recorder::new(json!({"id":"t2","state":"offered"}));
        let file = abs("h.json");
        transfer_send(&r, "DEV-A", &file).unwrap();
        assert_eq!(
            r.last(),
            (
                "v1.transfer.send".into(),
                json!({"peer":"DEV-A","path":file.to_str().unwrap()})
            )
        );
        transfer_cancel(&r, "t2").unwrap();
        assert_eq!(r.last(), ("v1.transfer.cancel".into(), json!({"id":"t2"})));

        let r = Recorder::new(json!([{"id":"a"},{"id":"b"}]));
        assert_eq!(transfer_list(&r).unwrap().len(), 2);
        assert_eq!(r.last(), ("v1.transfer.list".into(), json!({})));
        let r = Recorder::new(json!({"transfers":[{"id":"a"}]}));
        assert_eq!(transfer_list(&r).unwrap()[0].id, "a");
    }
}
