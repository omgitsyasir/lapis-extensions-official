//! Flattens the received tree into the staging folder (DESIGN section 7, step 9).

use std::fs;
use std::io;
use std::path::Path;

use crate::actions::Action;
use crate::error::AcquireError;

/// The folder the daemon receives into, inside the staging folder.
pub const RECEIVE_DIR: &str = ".lapis-p2p";

fn disk(path: &Path, error: &io::Error) -> AcquireError {
    AcquireError::disk(format!("{}: {error}", path.display()))
}

fn remove_any(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_name(name: &std::ffi::OsStr, wanted: &str) -> bool {
    name.to_str()
        .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
}

fn flatten(staging: &Path) -> Result<(), AcquireError> {
    let receive = staging.join(RECEIVE_DIR);
    if !exists(&receive) {
        // Already moved by an earlier finalize.
        return Ok(());
    }
    let mut folders = Vec::new();
    for entry in fs::read_dir(&receive).map_err(|e| disk(&receive, &e))? {
        folders.push(entry.map_err(|e| disk(&receive, &e))?);
    }
    match folders.len() {
        0 => return fs::remove_dir(&receive).map_err(|e| disk(&receive, &e)),
        1 => {}
        n => {
            return Err(AcquireError::transfer_failed(format!(
                "expected one folder in {RECEIVE_DIR}, found {n}"
            )))
        }
    }
    let folder = folders[0].path();
    let metadata = fs::symlink_metadata(&folder).map_err(|e| disk(&folder, &e))?;
    if !metadata.is_dir() {
        return Err(AcquireError::transfer_failed(
            "the received item is not a folder",
        ));
    }
    let mut children = Vec::new();
    for entry in fs::read_dir(&folder).map_err(|e| disk(&folder, &e))? {
        children.push(entry.map_err(|e| disk(&folder, &e))?);
    }
    if children
        .iter()
        .any(|c| is_name(&c.file_name(), ".lapis-vanilla"))
    {
        return Err(AcquireError::overlay_present(
            "your friend has an overlay applied to this game; ask them to remove it and offer again",
        ));
    }
    for child in &children {
        let name = child.file_name();
        if is_name(&name, ".lancommander") || is_name(&name, "lapis_tree.json") {
            remove_any(&child.path()).map_err(|e| disk(&child.path(), &e))?;
        } else if is_name(&name, RECEIVE_DIR) {
            return Err(AcquireError::transfer_failed(
                "the received tree contains a reserved folder name",
            ));
        }
    }
    for child in children {
        let name = child.file_name();
        let from = child.path();
        if is_name(&name, ".lancommander") || is_name(&name, "lapis_tree.json") {
            continue;
        }
        let to = staging.join(&name);
        if exists(&to) {
            remove_any(&to).map_err(|e| disk(&to, &e))?;
        }
        fs::rename(&from, &to).map_err(|e| disk(&from, &e))?;
    }
    fs::remove_dir(&folder).map_err(|e| disk(&folder, &e))?;
    fs::remove_dir(&receive).map_err(|e| disk(&receive, &e))
}

fn check_executable(staging: &Path, action: &Action) -> Result<(), AcquireError> {
    let bad = |why: &str| {
        AcquireError::bad_offer(format!(
            "action {} executable {}: {why}",
            action.name, action.executable
        ))
    };
    let mut path = staging.to_path_buf();
    let segments: Vec<&str> = action.executable.split('/').collect();
    for (i, segment) in segments.iter().enumerate() {
        path.push(segment);
        let metadata =
            fs::symlink_metadata(&path).map_err(|_| bad("is not in the received files"))?;
        if metadata.file_type().is_symlink() {
            return Err(bad("goes through a link"));
        }
        let last = i + 1 == segments.len();
        if last && !metadata.is_file() {
            return Err(bad("is not a regular file"));
        }
        if !last && !metadata.is_dir() {
            return Err(bad("is not in the received files"));
        }
    }
    Ok(())
}

/// Moves the received tree into `staging` and checks the delivered actions against it.
pub fn finalize(staging: &Path, actions: &[Action]) -> Result<(), AcquireError> {
    flatten(staging)?;
    actions
        .iter()
        .try_for_each(|action| check_executable(staging, action))
}
