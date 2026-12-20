//! Offline tests for the steaminfo port. `fetch` is intentionally never exercised here;
//! all parsing/filtering is driven from embedded JSON fixtures.

use std::collections::HashMap;

use super::{parse, should_download_depot, DepotMeta, BROWSER_USER_AGENT};

const SAMPLE_JSON: &str = r#"{
    "status": "success",
    "data": {
        "440": {
            "common": { "name": " Team Fortress 2 " },
            "config": {
                "launch": {
                    "10": {
                        "executable": "tf_win64.exe",
                        "arguments": "+map tf_classic",
                        "workingdir": "./",
                        "type": "game",
                        "description": "Launch Team Fortress 2",
                        "config": { "oslist": "windows, macos", "osarch": 64 }
                    },
                    "1": {
                        "executable": "tf.bat",
                        "type": "bg",
                        "description": "Background download"
                    },
                    "0": {
                        "executable": "tf.x86",
                        "config": { "oslist": "linux, macop", "osarch": "32" }
                    }
                }
            },
            "depots": {
                "branches": {
                    "public": { "buildid": "12345" },
                    "beta": { "buildid": 67890 }
                },
                "100": {
                    "config": {
                        "oslist": "windows, macos",
                        "osarch": "64",
                        "language": "english"
                    },
                    "dlcappid": "441",
                    "sharedinstall": "1",
                    "maxsize": "98765",
                    "manifests": {
                        "public": "111222333444",
                        "beta": { "gid": 555666777 }
                    }
                },
                "101": {
                    "config": { "oslist": "linux", "osarch": 64, "language": "" },
                    "dlcappid": 0,
                    "sharedinstall": false,
                    "maxsize": 123456789,
                    "manifests": {
                        "public": { "gid": "999888777" },
                        "legacy": ""
                    }
                },
                "not-a-depot": { "config": { "oslist": "windows" } },
                "installconfig": { "oslist": "windows" }
            }
        }
    }
}"#;

#[test]
fn user_agent_is_browser_like() {
    assert!(BROWSER_USER_AGENT.starts_with("Mozilla/5.0"));
}

#[test]
fn parses_public_branch_buildid_and_depots() {
    let info = parse(SAMPLE_JSON.as_bytes(), 440, "public").expect("parse should succeed");
    assert_eq!(info.app_id, 440);
    assert_eq!(info.name, "Team Fortress 2");
    assert_eq!(info.build_id, "12345");
    assert_eq!(info.depots.len(), 2);

    let depot = info.depots.get(&100).expect("depot 100");
    assert_eq!(depot.depot_id, 100);
    assert_eq!(
        depot.os_list,
        vec!["windows".to_string(), "macos".to_string()]
    );
    assert_eq!(depot.os_arch, "64");
    assert_eq!(depot.language, "english");
    assert_eq!(depot.dlc_app_id, 441);
    assert!(depot.shared_install);
    assert_eq!(depot.max_size, 98765);
    let mut manifests = HashMap::new();
    manifests.insert("public".to_string(), "111222333444".to_string());
    manifests.insert("beta".to_string(), "555666777".to_string());
    assert_eq!(depot.latest_manifests, manifests);

    let depot = info.depots.get(&101).expect("depot 101");
    assert_eq!(depot.os_list, vec!["linux".to_string()]);
    assert_eq!(depot.os_arch, "64");
    assert_eq!(depot.language, "");
    assert_eq!(depot.dlc_app_id, 0);
    assert!(!depot.shared_install);
    assert_eq!(depot.max_size, 123456789);
    let mut manifests = HashMap::new();
    manifests.insert("public".to_string(), "999888777".to_string());
    assert_eq!(depot.latest_manifests, manifests);
}

#[test]
fn launch_entries_sorted_numerically() {
    let info = parse(SAMPLE_JSON.as_bytes(), 440, "public").expect("parse should succeed");
    let executables: Vec<&str> = info
        .launches
        .iter()
        .map(|entry| entry.executable.as_str())
        .collect();
    assert_eq!(executables, vec!["tf.x86", "tf.bat", "tf_win64.exe"]);

    let first = &info.launches[0];
    assert_eq!(first.kind, "");
    assert_eq!(first.description, "");
    assert_eq!(
        first.os_list,
        vec!["linux".to_string(), "macop".to_string()]
    );
    assert_eq!(first.os_arch, "32");

    let middle = &info.launches[1];
    assert_eq!(middle.kind, "bg");
    assert_eq!(middle.description, "Background download");
    assert!(middle.os_list.is_empty());

    let last = &info.launches[2];
    assert_eq!(last.kind, "game");
    assert_eq!(last.arguments, "+map tf_classic");
    assert_eq!(last.working_dir, "./");
    assert_eq!(last.os_arch, "64");
    assert_eq!(last.description, "Launch Team Fortress 2");
}

#[test]
fn buildid_flex_types_and_branch_selection() {
    let beta = parse(SAMPLE_JSON.as_bytes(), 440, "beta").expect("parse should succeed");
    assert_eq!(beta.build_id, "67890");

    let blank = parse(SAMPLE_JSON.as_bytes(), 440, "   ").expect("parse should succeed");
    assert_eq!(blank.build_id, "12345");

    let missing = parse(SAMPLE_JSON.as_bytes(), 440, "gamma").expect("parse should succeed");
    assert_eq!(missing.build_id, "");
}

#[test]
fn flexible_scalar_fields() {
    let raw = br#"{"data":{"1":{"depots":{"5":{
        "config":{"oslist":123,"osarch":64,"language":"english"},
        "dlcappid":"9","maxsize":7,"sharedinstall":"TRUE",
        "manifests":{"public":77}
    }}}}}"#;
    let info = parse(raw, 1, "public").expect("parse should succeed");
    let depot = info.depots.get(&5).expect("depot 5");
    assert_eq!(depot.os_list, vec!["123".to_string()]);
    assert_eq!(depot.os_arch, "64");
    assert_eq!(depot.dlc_app_id, 9);
    assert_eq!(depot.max_size, 7);
    assert!(depot.shared_install);
    let mut manifests = HashMap::new();
    manifests.insert("public".to_string(), "77".to_string());
    assert_eq!(depot.latest_manifests, manifests);
}

#[test]
fn rejects_bad_status_and_missing_data() {
    let err = parse(br#"{"status":"error","data":{"440":{}}}"#, 440, "public")
        .expect_err("non-success status should fail");
    assert!(err.contains("status"));

    let ok = parse(
        br#"{"status":"SUCCESS","data":{"440":{"common":{"name":"X"}}}}"#,
        440,
        "",
    )
    .expect("SUCCESS should be accepted case-insensitively");
    assert_eq!(ok.name, "X");
    assert!(ok.depots.is_empty());
    assert!(ok.launches.is_empty());

    parse(br#"{"status":"","data":{"440":{}}}"#, 440, "public")
        .expect("empty status counts as unset");

    assert!(parse(br#"{"data":{}}"#, 440, "public").is_err());
    assert!(parse(br#"{"status":"success"}"#, 440, "public").is_err());
    assert!(
        parse(
            br#"{"status":"success","data":{"440":null}}"#,
            440,
            "public"
        )
        .is_err(),
        "null app node counts as missing"
    );
    assert!(
        parse(
            br#"{"status":"success","data":{"441":{"common":{"name":"Other"}}}}"#,
            440,
            "public"
        )
        .is_err(),
        "other app ids do not match"
    );

    assert!(parse(b"not json", 440, "public").is_err());
    assert!(parse(br#"{"status":5,"data":{}}"#, 440, "public").is_err());
}

fn base_meta() -> DepotMeta {
    DepotMeta {
        os_list: vec!["windows".to_string(), "macos".to_string()],
        os_arch: "64".to_string(),
        language: "english".to_string(),
        ..DepotMeta::default()
    }
}

#[test]
fn depot_filter_rules() {
    // No metadata at all means "download".
    assert!(should_download_depot(
        None, "windows", "64", "english", false, false
    ));

    let shared = DepotMeta {
        shared_install: true,
        ..base_meta()
    };
    assert!(!should_download_depot(
        Some(&shared),
        "windows",
        "64",
        "english",
        false,
        false
    ));

    let dlc = DepotMeta {
        dlc_app_id: 441,
        ..base_meta()
    };
    assert!(!should_download_depot(
        Some(&dlc),
        "windows",
        "64",
        "english",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&dlc),
        "windows",
        "64",
        "english",
        false,
        true
    ));

    let meta = base_meta();
    assert!(should_download_depot(
        Some(&meta),
        "WINDOWS",
        "64",
        "english",
        false,
        false
    ));
    assert!(!should_download_depot(
        Some(&meta),
        "linux",
        "64",
        "english",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "all",
        "64",
        "english",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "",
        "64",
        "english",
        false,
        false
    ));

    let empty_os = DepotMeta {
        os_list: Vec::new(),
        ..base_meta()
    };
    assert!(should_download_depot(
        Some(&empty_os),
        "linux",
        "64",
        "english",
        false,
        false
    ));

    assert!(!should_download_depot(
        Some(&meta),
        "windows",
        "32",
        "english",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "windows",
        "ALL",
        "english",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "windows",
        "",
        "english",
        false,
        false
    ));

    let empty_arch = DepotMeta {
        os_arch: String::new(),
        ..base_meta()
    };
    assert!(should_download_depot(
        Some(&empty_arch),
        "windows",
        "32",
        "english",
        false,
        false
    ));

    // Language: a blank target falls back to "english".
    assert!(should_download_depot(
        Some(&meta),
        "windows",
        "64",
        "",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "windows",
        "64",
        "ENGLISH",
        false,
        false
    ));
    assert!(!should_download_depot(
        Some(&meta),
        "windows",
        "64",
        "french",
        false,
        false
    ));
    assert!(should_download_depot(
        Some(&meta),
        "windows",
        "64",
        "french",
        true,
        false
    ));

    let no_lang = DepotMeta {
        language: String::new(),
        ..base_meta()
    };
    assert!(should_download_depot(
        Some(&no_lang),
        "windows",
        "64",
        "french",
        false,
        false
    ));
}
