//! Save path hints from the steamcmd app info mirror, served from the fixtures.

mod support;

use std::fs;
use std::path::Path;

use lapis_domain::SavePathRule;
use serde_json::{json, Value};
use support::{
    answer, assert_engine_rules, celeste, describe, describe_in, fixture, fixture_json, list, ok,
    result, terraria, DataDir, FixtureTransport, STEAMCMD,
};

/// How many requests went to the mirror.
fn asked(transport: &FixtureTransport) -> usize {
    let urls = transport.urls();
    urls.iter().filter(|url| url.starts_with(STEAMCMD)).count()
}

#[test]
fn synthetic_ufs_becomes_the_expected_save_paths() {
    let transport = terraria();
    transport.appinfo(105600, vec![ok(fixture("steamcmd/synthetic_ufs.json"))]);
    let dir = DataDir::new("hints-synthetic").staged();
    let description = describe_in(&transport, 105600, "en", &dir);

    let expected = fixture_json("steamcmd/expected_save_paths.json");
    let shown = serde_json::to_string_pretty(&description["savePaths"]).unwrap();
    assert_eq!(description["savePaths"], expected, "differs from:\n{shown}");
    let rules: Vec<SavePathRule> = serde_json::from_value(expected).unwrap();
    assert!(rules.iter().all(SavePathRule::include_is_valid));
    assert!(rules.iter().all(|rule| !rule.os.is_empty()));
    assert_engine_rules(&description, &dir.staging());
    let read: lapis_extensions::Description = serde_json::from_value(description).unwrap();
    assert_eq!(read.save_paths.len(), 10);
}

#[test]
fn save_hints_false_sends_none_and_asks_nothing() {
    let configs = [
        json!({"saveHints": false}),
        json!({"saveHints": false, "webApiKey": "bad"}),
    ];
    for (n, config) in configs.into_iter().enumerate() {
        let transport = celeste();
        let dir = DataDir::with_config(&format!("hints-off-{n}"), config.clone());
        let description = describe_in(&transport, 504230, "en", &dir);
        assert!(description.get("savePaths").is_none(), "{config}");
        assert!(description.get("metadata").is_some(), "{config}");
        // One app info request for the library logo path; no hints are built from its rules.
        assert_eq!(asked(&transport), 1, "{config}");
    }
}

#[test]
fn a_failing_source_only_leaves_the_hints_out() {
    let failures = [
        answer(500, ""),
        answer(429, ""),
        answer(404, ""),
        ok("not json"),
        ok(json!({"status": "failed", "data": {}}).to_string()),
        ok(json!({"status": "success", "data": "x"}).to_string()),
        ok(json!({"status": "success", "data": {"504230": {"ufs": "weird"}}}).to_string()),
    ];
    for (n, failure) in failures.into_iter().enumerate() {
        let transport = celeste();
        // A retry would get the good answer.
        let good = ok(fixture("504230/steamcmd.json"));
        transport.appinfo(504230, vec![failure, good]);
        let dir = DataDir::new(&format!("hints-failing-{n}"));
        let description = describe_in(&transport, 504230, "en", &dir);
        assert!(description.get("savePaths").is_none(), "case {n}");
        assert!(description.get("metadata").is_some(), "case {n}");
        assert!(!list(&description, "achievements").is_empty(), "case {n}");
        assert_eq!(asked(&transport), 1, "case {n}");
    }
}

#[test]
fn failures_are_not_cached() {
    let dir = DataDir::new("hints-not-cached");
    let transport = celeste();
    transport.appinfo(504230, vec![answer(500, "")]);
    let first = describe_in(&transport, 504230, "en", &dir);
    assert!(first.get("savePaths").is_none());

    let transport = celeste();
    let second = describe_in(&transport, 504230, "en", &dir);
    assert_eq!(list(&second, "savePaths").len(), 2);
    assert_eq!(asked(&transport), 1);
}

#[test]
fn app_info_is_cached_trimmed() {
    let dir = DataDir::new("hints-cached");
    let transport = celeste();
    let first = describe_in(&transport, 504230, "en", &dir);
    assert_eq!(asked(&transport), 1);

    let transport = celeste();
    let second = describe_in(&transport, 504230, "en", &dir);
    assert_eq!(asked(&transport), 0);
    assert_eq!(first["savePaths"], second["savePaths"]);

    let files: Vec<_> = fs::read_dir(dir.0.join("cache"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(files.len(), 1);
    let kept = fs::read_to_string(files[0].path()).unwrap();
    assert!(kept.contains("ufs") && kept.contains("savefiles"), "{kept}");
    assert!(
        !kept.contains("depots") && !kept.contains("common"),
        "{kept}"
    );
}

#[test]
fn no_data_folder_no_cache() {
    let transport = celeste();
    let description = result(describe(&transport, 504230, "en"));
    assert_eq!(list(&description, "savePaths").len(), 2);
    let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-data-dir");
    assert!(!missing.exists());
}

#[test]
fn an_app_the_mirror_does_not_know_has_no_hints() {
    let answers: [Value; 2] = [
        json!({"status": "success", "data": {}}),
        json!({"status": "success", "data": {"504230": {"common": {"name": "Celeste"}}}}),
    ];
    for (n, body) in answers.into_iter().enumerate() {
        let transport = celeste();
        transport.appinfo(504230, vec![ok(body.to_string())]);
        let dir = DataDir::new(&format!("hints-unknown-{n}"));
        let description = describe_in(&transport, 504230, "en", &dir);
        assert!(description.get("savePaths").is_none(), "{body}");
        assert_eq!(asked(&transport), 1);
    }
}
