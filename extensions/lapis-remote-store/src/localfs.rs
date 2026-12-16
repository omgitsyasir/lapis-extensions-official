//! Blocking local-file helpers, run on tokio's blocking pool.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{Result, StoreError};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| StoreError::io("local file task failed"))?
}

/// Reads a whole file, refusing files over `max` bytes before reading them.
pub(crate) async fn read_capped(path: PathBuf, max: u64) -> Result<Vec<u8>> {
    blocking(move || {
        let meta =
            fs::metadata(&path).map_err(|e| StoreError::io(format!("{}: {e}", path.display())))?;
        if !meta.is_file() {
            return Err(StoreError::bad_request(format!(
                "{} is not a file",
                path.display()
            )));
        }
        if meta.len() > max {
            return Err(StoreError::too_large(format!(
                "file is {} bytes, the limit is {max}",
                meta.len()
            )));
        }
        fs::read(&path).map_err(|e| StoreError::io(format!("{}: {e}", path.display())))
    })
    .await
}

/// `.<name>.<16 random hex>.lrs-tmp` next to `dest`, unique per call.
fn temp_path(dest: &Path) -> Result<PathBuf> {
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StoreError::bad_request("destination has no file name"))?;
    let suffix: String = crate::crypto::random::<8>()?
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(dest.with_file_name(format!(".{name}.{suffix}.lrs-tmp")))
}

/// Writes `bytes` to a fresh temp file next to `dest`, syncs it, then renames it over
/// `dest`. The temp file is created with `create_new` (never an existing file or link) and
/// removed on any error. When `cancel` is set right before the rename, the temp file is
/// removed, `dest` is left untouched and `store.io` ("cancelled") is returned.
pub(crate) async fn write_atomic(
    dest: PathBuf,
    bytes: Vec<u8>,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<u64> {
    check_dest(&dest)?;
    blocking(move || {
        let tmp = temp_path(&dest)?;
        let io_err = |e: std::io::Error| StoreError::io(format!("{}: {e}", dest.display()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(io_err)?;
        let result = (|| -> std::io::Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            if cancel.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
                return Err(std::io::Error::other("cancelled"));
            }
            fs::rename(&tmp, &dest)
        })();
        match result {
            Ok(()) => Ok(bytes.len() as u64),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                if cancel.as_ref().is_some_and(|c| c.load(Ordering::SeqCst)) {
                    return Err(StoreError::io("cancelled"));
                }
                Err(io_err(e))
            }
        }
    })
    .await
}

/// `dest` must be absolute and its parent must exist.
pub(crate) fn check_dest(dest: &Path) -> Result<()> {
    if !dest.is_absolute() {
        return Err(StoreError::bad_request("destination path must be absolute"));
    }
    match dest.parent() {
        Some(parent) if parent.is_dir() => Ok(()),
        _ => Err(StoreError::bad_request("destination folder does not exist")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    #[tokio::test]
    async fn temp_names_are_unique_and_concurrent_writes_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("same.bin");
        let a = temp_path(&dest).unwrap();
        assert_ne!(a, temp_path(&dest).unwrap());
        let name = a.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(
            name.starts_with(".same.bin.") && name.ends_with(".lrs-tmp"),
            "{name}"
        );
        let (x, y) = tokio::join!(
            write_atomic(dest.clone(), vec![1; 4096], None),
            write_atomic(dest.clone(), vec![2; 4096], None)
        );
        // Both normally succeed; a platform may refuse one rename, never both.
        assert!(x.is_ok() || y.is_ok());
        for r in [x, y] {
            assert!(r.map_or_else(|e| e.code == ErrorCode::Io, |n| n == 4096));
        }
        let got = fs::read(&dest).unwrap();
        assert!(got == vec![1; 4096] || got == vec![2; 4096]);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn write_read_and_failed_write_leaves_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.bin");
        assert_eq!(
            write_atomic(dest.clone(), b"abc".to_vec(), None)
                .await
                .unwrap(),
            3
        );
        assert_eq!(read_capped(dest.clone(), 3).await.unwrap(), b"abc");
        assert_eq!(
            read_capped(dest.clone(), 2).await.unwrap_err().code,
            ErrorCode::TooLarge
        );
        // A directory in the way makes the rename fail.
        let blocked = dir.path().join("blocked");
        fs::create_dir(&blocked).unwrap();
        fs::write(blocked.join("x"), b"x").unwrap();
        let err = write_atomic(blocked.clone(), b"abc".to_vec(), None)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(names.iter().all(|n| !n.ends_with(".lrs-tmp")), "{names:?}");
        assert_eq!(
            write_atomic(PathBuf::from("rel.bin"), vec![], None)
                .await
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
    }

    #[tokio::test]
    async fn a_set_cancel_flag_leaves_no_dest_and_no_temp() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out.bin");
        let flag = Arc::new(AtomicBool::new(true));
        let err = write_atomic(dest.clone(), b"abc".to_vec(), Some(flag))
            .await
            .unwrap_err();
        assert_eq!(err, StoreError::io("cancelled"));
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
