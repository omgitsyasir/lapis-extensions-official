//! No open share of another name may cover the sync folder, or lie inside it: the daemon
//! would serve the sync data through it. Such a share is `group.config` and is not changed.

use std::path::{Path, MAIN_SEPARATOR};

use super::*;

/// An open share `games` at `path` next to a closed `lapis-sync`.
fn with_other(w: &World, path: &str, allow: Value, all_trusted: Value) -> Vec<Value> {
    let shares = json!([
        {"name": "games", "path": path, "allow": allow, "allowAllTrusted": all_trusted},
        {"name": "lapis-sync", "path": root(w).to_str().unwrap(), "allow": []},
    ]);
    set_shares(w, shares.clone());
    shares.as_array().unwrap().clone()
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// Opening, and a store already running, both refuse the share `path` and leave it alone.
fn refused(w: &mut World, path: &str, allow: Value, all_trusted: Value) {
    set_shares(w, json!([]));
    let t = tamper(w);
    let mut store = open_tampered(w, &t).unwrap();
    let shares = with_other(w, path, allow, all_trusted);
    let files = w.share_snapshot(0);
    let sends = w.mesh.calls_of(A, "v1.transfer.send").len();

    let error = store.push_ops("b2", b"new").expect_err(path);
    assert_eq!(error.code, GroupErrorCode::Config, "{path}");
    assert!(error.message.contains("\"games\""), "{}", error.message);
    let blob = w.data(0).join("blob.bin");
    std::fs::write(&blob, b"blob").unwrap();
    let error = store.put_blob(&blake3_hex(b"blob"), &blob).expect_err(path);
    assert_eq!(error.code, GroupErrorCode::Config, "{path}");
    assert_eq!(store.pass().expect_err(path).code, GroupErrorCode::Config);
    assert_eq!(store.status().code.as_deref(), Some("group.config"));
    assert_eq!(w.share_snapshot(0), files, "new files in the share: {path}");
    assert_eq!(w.mesh.calls_of(A, "v1.transfer.send").len(), sends);

    drop(store);
    let error = open_tampered(w, &t).err().expect(path);
    assert_eq!(error.code, GroupErrorCode::Config, "{path}");
    assert_eq!(self::shares(w), shares, "a share was changed: {path}");
}

/// The store opens, publishes and passes with the share `path` in the config.
fn accepted(w: &mut World, batch: &str, path: &str, allow: Value, all_trusted: Value) {
    let shares = with_other(w, path, allow, all_trusted);
    let t = tamper(w);
    let mut store = open_tampered(w, &t).expect(path);
    store.push_ops(batch, b"new").expect(path);
    store.pass().expect(path);
    assert_eq!(self::shares(w), shares, "a share was changed: {path}");
}

#[test]
fn an_open_share_on_the_sync_folder_is_group_config() {
    let mut w = world();
    let path = text(&root(&w));
    refused(&mut w, &path, json!([C]), json!(false));
}

#[test]
fn an_open_share_on_a_parent_of_the_sync_folder_is_group_config() {
    let mut w = world();
    let (parent, data) = (text(root(&w).parent().unwrap()), text(&w.data(0)));
    refused(&mut w, &parent, json!([]), json!(true));
    refused(&mut w, &data, json!([B]), json!(false));
}

#[test]
fn an_open_share_inside_the_sync_folder_is_group_config() {
    let mut w = world();
    let (ops, file) = (text(&root(&w).join("ops")), root(&w).join(OP));
    refused(&mut w, &ops, json!([C]), json!(false));
    refused(&mut w, &text(&file), json!([]), json!(true));
    let later = text(&root(&w).join("not").join("yet"));
    refused(&mut w, &later, json!([C]), json!(false));
}

#[test]
fn an_access_value_of_an_unexpected_type_counts_as_open() {
    let mut w = world();
    let path = text(&root(&w));
    refused(&mut w, &path, json!(C), json!(false));
    refused(&mut w, &path, json!([]), json!("yes"));
}

#[test]
fn another_spelling_of_the_sync_folder_is_group_config() {
    let mut w = world();
    let (dir, share) = (text(root(&w).parent().unwrap()), text(&root(&w)));
    let s = MAIN_SEPARATOR;
    let mut spellings = vec![
        format!("{share}{s}"),
        format!("{dir}{s}tmp{s}..{s}share"),
        format!("{dir}{s}.{s}share"),
        format!("{share}{s}not-there{s}.."),
        format!("{dir}{s}not-there{s}..{s}share{s}later"),
    ];
    if cfg!(windows) {
        spellings.push(share.to_uppercase());
        spellings.push(share.replace('\\', "/"));
        spellings.push(format!(r"\\?\{share}"));
        spellings.push(format!(r"{}\NOT-YET", share.to_uppercase()));
    }
    for path in spellings {
        refused(&mut w, &path, json!([C]), json!(false));
    }
}

/// A directory link: a junction on Windows, which needs no privilege.
fn link(to: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([at, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

#[test]
fn a_link_to_a_parent_of_the_sync_folder_is_group_config() {
    let mut w = world();
    let elsewhere = TempDir::new().unwrap();
    let at = elsewhere.path().join("link");
    link(root(&w).parent().unwrap(), &at);
    refused(&mut w, &text(&at), json!([C]), json!(false));
    let through = text(&at.join("share"));
    refused(&mut w, &through, json!([C]), json!(false));
}

#[test]
fn a_closed_share_over_the_sync_folder_is_accepted() {
    let mut w = world();
    let (share, data) = (text(&root(&w)), text(&w.data(0)));
    let ops = text(&root(&w).join("ops"));
    accepted(&mut w, "c1", &share, json!([]), json!(false));
    accepted(&mut w, "c2", &data, json!([]), Value::Null);
    accepted(&mut w, "c3", &ops, Value::Null, json!(false));
}

#[test]
fn an_open_share_elsewhere_is_accepted() {
    let mut w = world();
    let dir = root(&w).parent().unwrap().to_owned();
    let other = TempDir::new().unwrap();
    // Names that only begin alike are other folders.
    let paths = [
        text(other.path()),
        text(&dir.join("tmp")),
        text(&dir.join("share-old")),
        text(&dir.join("shar")),
        format!("{}{MAIN_SEPARATOR}..{MAIN_SEPARATOR}tmp", text(&root(&w))),
    ];
    for (i, path) in paths.iter().enumerate() {
        accepted(&mut w, &format!("u{i}"), path, json!([C]), json!(true));
    }
}
