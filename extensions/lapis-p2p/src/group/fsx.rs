//! File helpers. `place_new` / `link_new` are the only way a file enters the share: a new
//! name is linked to a fully written temp file, so a share file is never opened for writing
//! and never rewritten (the daemon re-opens shared files by path while serving them).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{GroupError, Result};

/// What `place_new` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    Created,
    /// The destination already held the same bytes.
    Existing,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh name `<pid>-<counter>-<nanos>.tmp` in `tmp_dir`.
pub fn unique_tmp(tmp_dir: &Path) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    tmp_dir.join(format!("{}-{n}-{nanos}.tmp", std::process::id()))
}

fn create_tmp(tmp_dir: &Path) -> Result<(PathBuf, File)> {
    fs::create_dir_all(tmp_dir)?;
    let path = unique_tmp(tmp_dir);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    Ok((path, file))
}

/// Writes `bytes` to a new synced temp file.
pub fn write_tmp(tmp_dir: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let (path, mut file) = create_tmp(tmp_dir)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if let Err(e) = written {
        let _ = fs::remove_file(&path);
        return Err(e.into());
    }
    Ok(path)
}

fn copy_hashing(input: &mut File, out: &mut File, cap: u64) -> Result<(String, u64)> {
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > cap {
            return Err(GroupError::too_large(format!("more than {cap} bytes")));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    out.sync_all()?;
    Ok((hasher.finalize().to_hex().to_string(), size))
}

/// Copies `src` into a new synced temp file, hashing it; more than `cap` bytes is
/// `group.too-large`. Returns the temp path, BLAKE3 hex and size.
pub fn copy_to_tmp(tmp_dir: &Path, src: &Path, cap: u64) -> Result<(PathBuf, String, u64)> {
    let mut input = File::open(src)?;
    let (path, mut out) = create_tmp(tmp_dir)?;
    let copied = copy_hashing(&mut input, &mut out, cap);
    match copied {
        Ok((hash, size)) => Ok((path, hash, size)),
        Err(e) => {
            drop(out);
            let _ = fs::remove_file(&path);
            Err(e)
        }
    }
}

fn link_unsupported(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::Unsupported {
        return true;
    }
    let raw = e.raw_os_error();
    if cfg!(windows) {
        // ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED
        matches!(raw, Some(1 | 50))
    } else {
        // EPERM (Linux FAT), EOPNOTSUPP (Linux, macOS)
        matches!(raw, Some(1 | 95 | 45))
    }
}

fn existing(src: &Path, dest: &Path) -> Result<Placed> {
    let _ = fs::remove_file(src);
    Err(GroupError::integrity(format!(
        "{} already exists with other content",
        dest.display()
    )))
}

/// Gives the finished file `src` the new name `dest` without ever replacing a file, then
/// removes `src`. An existing `dest` with equal bytes is `Existing`; with other bytes it is
/// `group.integrity`.
pub fn link_new(src: &Path, dest: &Path) -> Result<Placed> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let linked = match fs::hard_link(src, dest) {
        Ok(()) => Ok(()),
        Err(e) if link_unsupported(&e) => {
            if dest.exists() {
                Err(io::Error::from(io::ErrorKind::AlreadyExists))
            } else {
                return fs::rename(src, dest)
                    .map(|()| Placed::Created)
                    .map_err(Into::into);
            }
        }
        Err(e) => Err(e),
    };
    match linked {
        Ok(()) => {
            let _ = fs::remove_file(src);
            Ok(Placed::Created)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if same_contents(src, dest)? {
                let _ = fs::remove_file(src);
                Ok(Placed::Existing)
            } else {
                existing(src, dest)
            }
        }
        Err(e) => {
            let _ = fs::remove_file(src);
            Err(e.into())
        }
    }
}

/// Writes `bytes` as the new file `dest` (see [`link_new`]).
pub fn place_new(tmp_dir: &Path, dest: &Path, bytes: &[u8]) -> Result<Placed> {
    let tmp = write_tmp(tmp_dir, bytes)?;
    link_new(&tmp, dest)
}

/// Replaces a local state file (never a share file) atomically.
pub fn replace_atomic(tmp_dir: &Path, dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = write_tmp(tmp_dir, bytes)?;
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Reads at most `cap` bytes; a longer file is `group.too-large`.
pub fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(cap + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > cap {
        return Err(GroupError::too_large(format!(
            "{} is larger than {cap} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

/// BLAKE3 hex and size of a file of at most `cap` bytes.
pub fn blake3_file(path: &Path, cap: u64) -> Result<(String, u64)> {
    let mut file = File::open(path)?.take(cap + 1);
    let mut hasher = blake3::Hasher::new();
    let size = io::copy(&mut file, &mut hasher)?;
    if size > cap {
        return Err(GroupError::too_large(format!(
            "{} is larger than {cap} bytes",
            path.display()
        )));
    }
    Ok((hasher.finalize().to_hex().to_string(), size))
}

/// BLAKE3 hex of bytes.
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn same_contents(a: &Path, b: &Path) -> Result<bool> {
    let (ma, mb) = (fs::metadata(a)?, fs::metadata(b)?);
    if ma.len() != mb.len() {
        return Ok(false);
    }
    Ok(blake3_file(a, u64::MAX - 1)?.0 == blake3_file(b, u64::MAX - 1)?.0)
}

/// File names in `dir` (empty when it does not exist).
pub fn names(dir: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for entry in entries {
        if let Some(name) = entry?.file_name().to_str() {
            out.push(name.to_owned());
        }
    }
    out.sort();
    Ok(out)
}

/// Removes a file; a missing one is fine.
pub fn remove_quiet(path: &Path) {
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let (tmp, share) = (root.path().join("tmp"), root.path().join("share"));
        (root, tmp, share)
    }

    #[test]
    fn place_new_never_clobbers() {
        let (_root, tmp, share) = dirs();
        let dest = share.join("a/b.json");
        assert_eq!(place_new(&tmp, &dest, b"one").unwrap(), Placed::Created);
        assert_eq!(place_new(&tmp, &dest, b"one").unwrap(), Placed::Existing);
        let err = place_new(&tmp, &dest, b"two").unwrap_err();
        assert_eq!(err.code, super::super::GroupErrorCode::Integrity);
        assert_eq!(fs::read(&dest).unwrap(), b"one");
        assert!(names(&tmp).unwrap().is_empty(), "tmp left behind");
    }

    #[test]
    fn replace_and_caps() {
        let (_root, tmp, share) = dirs();
        let dest = share.join("state.json");
        replace_atomic(&tmp, &dest, b"1").unwrap();
        replace_atomic(&tmp, &dest, b"22").unwrap();
        assert_eq!(read_capped(&dest, 2).unwrap(), b"22");
        assert_eq!(
            read_capped(&dest, 1).unwrap_err().code,
            super::super::GroupErrorCode::TooLarge
        );
        assert_eq!(blake3_file(&dest, 2).unwrap(), (blake3_hex(b"22"), 2));
        assert!(blake3_file(&dest, 1).is_err());
        let (path, hash, size) = copy_to_tmp(&tmp, &dest, 2).unwrap();
        assert_eq!((hash, size), (blake3_hex(b"22"), 2));
        fs::remove_file(path).unwrap();
        assert!(copy_to_tmp(&tmp, &dest, 1).is_err());
        assert!(names(&tmp).unwrap().is_empty());
        assert!(names(&share.join("missing")).unwrap().is_empty());
    }
}
