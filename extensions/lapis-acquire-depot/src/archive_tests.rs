//! Offline tests for the local archive store: roundtrips, immutable manifests,
//! preferred-manifest selection, and freshness checks.

use std::collections::HashMap;
use std::path::Path;

use tempfile::TempDir;

use crate::archive::{is_fresh, Archive};
use crate::bundle::{Bundle, ManifestBlob};
use crate::steaminfo::{AppInfo, DepotMeta};

fn key(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn sample_bundle() -> Bundle {
    let mut keys = HashMap::new();
    keys.insert(441u32, key(0xA1));
    keys.insert(442u32, key(0xA2));
    let manifests = vec![
        ManifestBlob {
            depot_id: 441,
            manifest_id: "100".to_string(),
            file_name: "441_100.manifest".to_string(),
            data: b"manifest-441-100".to_vec(),
        },
        ManifestBlob {
            depot_id: 442,
            manifest_id: "200".to_string(),
            file_name: "442_200.manifest".to_string(),
            data: b"manifest-442-200".to_vec(),
        },
    ];
    Bundle {
        keys,
        app_tokens: HashMap::new(),
        manifests,
        source_name: "test-source".to_string(),
    }
}

fn app_info(entries: &[(u32, &str)]) -> AppInfo {
    app_info_on_branch(entries, "public")
}

fn app_info_on_branch(entries: &[(u32, &str)], branch: &str) -> AppInfo {
    let mut depots = HashMap::new();
    for (depot_id, manifest_id) in entries {
        let mut latest_manifests = HashMap::new();
        latest_manifests.insert(branch.to_string(), (*manifest_id).to_string());
        depots.insert(
            *depot_id,
            DepotMeta {
                latest_manifests,
                ..DepotMeta::default()
            },
        );
    }
    AppInfo {
        app_id: 440,
        name: "Test App".to_string(),
        depots,
        launches: Vec::new(),
        build_id: String::new(),
    }
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn save_then_load_roundtrip_merges_keys_and_blobs() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));
    let bundle = sample_bundle();
    archive
        .save_local(440, "Team Fortress 2", "", "", &bundle)
        .unwrap();

    // A lua file adds tokens and one extra depot key on top of depot.keys.
    let keys_dir = dir.path().join("apps").join("440").join("keys");
    std::fs::write(
        keys_dir.join("tokens.lua"),
        format!(
            "addtoken(440, \"lua-token\");\naddappid(443, 1, \"{}\")\n",
            "b".repeat(64)
        ),
    )
    .unwrap();

    let loaded = archive.load_local(440, &HashMap::new()).expect("bundle");
    assert_eq!(loaded.source_name, "local-archive");
    assert_eq!(
        loaded.app_tokens.get(&440).map(String::as_str),
        Some("lua-token")
    );
    assert_eq!(loaded.keys.get(&441), Some(&key(0xA1)));
    assert_eq!(loaded.keys.get(&442), Some(&key(0xA2)));
    assert_eq!(loaded.keys.get(&443), Some(&key(0xBB)));
    assert_eq!(loaded.manifests.len(), 2);
    assert_eq!(loaded.manifests[0].depot_id, 441);
    assert_eq!(loaded.manifests[0].manifest_id, "100");
    assert_eq!(loaded.manifests[0].file_name, "441_100.manifest");
    assert_eq!(loaded.manifests[0].data, b"manifest-441-100".to_vec());
    assert_eq!(loaded.manifests[1].depot_id, 442);
    assert_eq!(loaded.manifests[1].data, b"manifest-442-200".to_vec());

    // Layout files exist and depot.keys keeps the canonical hex format.
    assert!(dir.path().join("index.json").is_file());
    let app_dir = dir.path().join("apps").join("440");
    let depot_keys = std::fs::read_to_string(app_dir.join("keys").join("depot.keys")).unwrap();
    assert!(depot_keys.contains(&format!("441;{}", "A1".repeat(32))));
    assert!(app_dir.join("meta.json").is_file());
    assert!(app_dir.join("manifests").join("441_100.manifest").is_file());

    let meta = read_json(&app_dir.join("meta.json"));
    assert_eq!(meta["appId"], serde_json::json!(440));
    assert_eq!(meta["title"], serde_json::json!("Team Fortress 2"));
    assert_eq!(meta["branch"], serde_json::json!("public"));
    assert_eq!(meta["depots"]["441"], serde_json::json!("100"));
    assert_eq!(meta["depots"]["442"], serde_json::json!("200"));

    let index = read_json(&dir.path().join("index.json"));
    assert_eq!(index["apps"]["440"]["appId"], serde_json::json!(440));
    assert_eq!(
        index["apps"]["440"]["branches"],
        serde_json::json!(["public"])
    );
}

#[test]
fn save_local_never_overwrites_existing_manifests() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));

    let mut first = sample_bundle();
    first.manifests[0].data = b"original".to_vec();
    archive.save_local(440, "", "public", "", &first).unwrap();

    let mut second = sample_bundle();
    second.manifests[0].data = b"replacement".to_vec();
    archive.save_local(440, "", "public", "", &second).unwrap();

    let path = dir
        .path()
        .join("apps")
        .join("440")
        .join("manifests")
        .join("441_100.manifest");
    assert_eq!(std::fs::read(path).unwrap(), b"original".to_vec());
}

#[test]
fn load_local_prefers_configured_manifest_then_highest_id() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));
    let app_dir = dir.path().join("apps").join("440");
    std::fs::create_dir_all(app_dir.join("keys")).unwrap();
    let manifests_dir = app_dir.join("manifests");
    std::fs::create_dir_all(&manifests_dir).unwrap();
    std::fs::write(
        app_dir.join("keys").join("depot.keys"),
        format!("441;{}\n", "A".repeat(64)),
    )
    .unwrap();
    std::fs::write(manifests_dir.join("441_9.manifest"), b"nine").unwrap();
    std::fs::write(manifests_dir.join("441_100.manifest"), b"hundred").unwrap();
    std::fs::write(manifests_dir.join("442_5.manifest"), b"five").unwrap();
    std::fs::write(manifests_dir.join("443_1.manifest"), b"").unwrap();

    // The preferred manifest wins over the lexicographically greatest id.
    let mut preferred = HashMap::new();
    preferred.insert(441u32, "100".to_string());
    let loaded = archive.load_local(440, &preferred).expect("bundle");
    let manifest = loaded
        .manifests
        .iter()
        .find(|manifest| manifest.depot_id == 441)
        .expect("depot 441");
    assert_eq!(manifest.manifest_id, "100");
    assert_eq!(manifest.data, b"hundred".to_vec());

    // Without a preference, the lexicographically greatest manifest id wins;
    // empty manifest files are skipped and depots are emitted ascending.
    let loaded = archive.load_local(440, &HashMap::new()).expect("bundle");
    assert_eq!(loaded.manifests.len(), 2);
    assert_eq!(loaded.manifests[0].depot_id, 441);
    assert_eq!(loaded.manifests[0].manifest_id, "9");
    assert_eq!(loaded.manifests[0].data, b"nine".to_vec());
    assert_eq!(loaded.manifests[1].depot_id, 442);
    assert_eq!(loaded.manifests[1].manifest_id, "5");
}

#[test]
fn load_local_returns_none_without_keys_or_manifests() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));
    assert!(archive.load_local(440, &HashMap::new()).is_none());
    assert!(Archive::new(None)
        .load_local(440, &HashMap::new())
        .is_none());
    assert!(Archive::new(None)
        .save_local(440, "", "public", "", &sample_bundle())
        .is_err());

    // Manifests but no keys is still not loadable.
    let manifests_dir = dir.path().join("apps").join("440").join("manifests");
    std::fs::create_dir_all(&manifests_dir).unwrap();
    std::fs::write(manifests_dir.join("441_1.manifest"), b"data").unwrap();
    assert!(archive.load_local(440, &HashMap::new()).is_none());
}

#[test]
fn save_local_writes_build_record_and_preserves_index() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));

    // Seed an existing index with another app and an extra branch.
    std::fs::write(
        dir.path().join("index.json"),
        r#"{"updatedAt":"2020-01-01T00:00:00Z","apps":{"730":{"appId":730,"title":"CS","branches":["old"],"updatedAt":"2020-01-01T00:00:00Z"}}}"#,
    )
    .unwrap();

    archive
        .save_local(440, "TF2", "beta", "build-1", &sample_bundle())
        .unwrap();

    let record_path = dir
        .path()
        .join("apps")
        .join("440")
        .join("builds")
        .join("beta-build-1.json");
    assert!(record_path.is_file());
    let record = read_json(&record_path);
    assert_eq!(record["appId"], serde_json::json!(440));
    assert_eq!(record["title"], serde_json::json!("TF2"));
    assert_eq!(record["branch"], serde_json::json!("beta"));
    assert_eq!(record["buildId"], serde_json::json!("build-1"));
    assert_eq!(record["manifests"]["441"], serde_json::json!("100"));
    assert_eq!(record["manifests"]["442"], serde_json::json!("200"));

    let index = read_json(&dir.path().join("index.json"));
    assert_eq!(index["apps"]["730"]["title"], serde_json::json!("CS"));
    assert_eq!(index["apps"]["730"]["branches"], serde_json::json!(["old"]));
    assert_eq!(index["apps"]["440"]["title"], serde_json::json!("TF2"));
    assert_eq!(
        index["apps"]["440"]["branches"],
        serde_json::json!(["beta"])
    );
}

#[test]
fn save_local_preserves_unknown_meta_fields() {
    let dir = TempDir::new().unwrap();
    let archive = Archive::new(Some(dir.path().to_path_buf()));
    let app_dir = dir.path().join("apps").join("440");
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::write(
        app_dir.join("meta.json"),
        r#"{"appId":440,"title":"Old Title","branch":"public","updatedAt":"2020-01-01T00:00:00Z","depots":{"441":{"manifestId":"7"},"443":17},"s3Bucket":"my-bucket"}"#,
    )
    .unwrap();

    archive
        .save_local(440, "", "public", "", &sample_bundle())
        .unwrap();

    let meta = read_json(&app_dir.join("meta.json"));
    assert_eq!(meta["s3Bucket"], serde_json::json!("my-bucket"));
    assert_eq!(meta["title"], serde_json::json!("Old Title"));
    // Bundle manifests win over existing entries; object/number forms normalize.
    assert_eq!(meta["depots"]["441"], serde_json::json!("100"));
    assert_eq!(meta["depots"]["442"], serde_json::json!("200"));
    assert_eq!(meta["depots"]["443"], serde_json::json!("17"));
}

#[test]
fn is_fresh_requires_keys_manifests_and_app_info() {
    let bundle = sample_bundle();
    assert!(!is_fresh(&bundle, None, "public"));

    let empty = Bundle {
        keys: HashMap::new(),
        app_tokens: HashMap::new(),
        manifests: Vec::new(),
        source_name: String::new(),
    };
    let info = app_info(&[(441, "100"), (442, "200")]);
    assert!(!is_fresh(&empty, Some(&info), "public"));
}

#[test]
fn is_fresh_matches_latest_manifests() {
    let bundle = sample_bundle();

    // Matching latest manifests; a blank branch normalizes to "public".
    let info = app_info(&[(441, "100"), (442, "200")]);
    assert!(is_fresh(&bundle, Some(&info), ""));

    // A stale bundle manifest for a depot with a newer live manifest.
    let stale = app_info(&[(441, "101"), (442, "200")]);
    assert!(!is_fresh(&bundle, Some(&stale), "public"));

    // A key without a manifest for a depot with a live manifest is stale.
    let mut bundle_missing = sample_bundle();
    bundle_missing.keys.insert(444u32, key(0xA4));
    let info_with_444 = app_info(&[(441, "100"), (442, "200"), (444, "300")]);
    assert!(!is_fresh(&bundle_missing, Some(&info_with_444), "public"));

    // Depots without keys, or without a live manifest for the branch, are ignored.
    let info_extra = app_info(&[(441, "100"), (442, "200"), (446, "400")]);
    assert!(is_fresh(&bundle, Some(&info_extra), "public"));

    // A bundle manifest for a depot unknown to the app info is fine.
    let mut bundle_extra = sample_bundle();
    bundle_extra.manifests.push(ManifestBlob {
        depot_id: 445,
        manifest_id: "1".to_string(),
        file_name: "445_1.manifest".to_string(),
        data: vec![1],
    });
    assert!(is_fresh(&bundle_extra, Some(&info), "public"));

    // The same app info checked against another branch: stale there, fresh on
    // "public" because no live manifest is recorded for that branch.
    let beta_info = app_info_on_branch(&[(441, "999")], "beta");
    assert!(!is_fresh(&bundle, Some(&beta_info), "beta"));
    assert!(is_fresh(&bundle, Some(&beta_info), "public"));
}
