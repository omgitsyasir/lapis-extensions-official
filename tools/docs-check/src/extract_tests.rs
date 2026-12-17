use std::fs;

use super::*;

#[test]
fn methods_on_one_line() {
    let wire = "const X: u64 = 1;\nconst METHODS: &[&str] = &[\"describe\", \"search\"];\n";
    assert_eq!(methods(wire).unwrap(), ["describe", "search"]);
}

#[test]
fn methods_across_lines_with_visibility() {
    let wire = "pub(crate) const METHODS: &[&str] = &[\n    \"a\",\n    // \"commented\",\n    \"b\",\n];\nconst OTHER: &str = \"c\";\n";
    assert_eq!(methods(wire).unwrap(), ["a", "b"]);
    let public = "pub const METHODS: &[&str] = &[\"acquire\"];";
    assert_eq!(methods(public).unwrap(), ["acquire"]);
}

#[test]
fn missing_or_empty_methods_is_an_error() {
    assert!(methods("fn parse() { [\"describe\"].contains(&m) }").is_err());
    assert!(methods("const METHODS: &[&str] = &[];").is_err());
    assert!(methods("// const METHODS: &[&str] = &[\"x\"];").is_err());
}

#[test]
fn comments_and_test_code_are_ignored() {
    let source = "let a = \"v1.status\";\n// let b = \"v1.hidden\";\n#[cfg(test)]\nmod tests { \"v1.test\" }\n";
    assert_eq!(string_literals(&code_of(source)), ["v1.status"]);
}

#[test]
fn literals_handle_escapes_raw_strings_and_char_quotes() {
    let code = "f(\"a\\\"b\", r#\"raw \"x\"\"#, '\"', r#type, \"c\\\\\")";
    assert_eq!(string_literals(code), ["a\"b", "c\\"]);
}

#[test]
fn notify_calls_not_the_definition() {
    let wire = "fn notify(&mut self, method: &str, params: Value) {}\n\
                self.notify(\"progress\", params)\nself.notify(\"log\", json!({}))\n";
    assert_eq!(notifications_out(wire), ["progress", "log"]);
}

#[test]
fn rpc_codes_are_the_json_rpc_range() {
    let source = "pub const RPC_CODE: i64 = -32000;\nconst PARSE_ERROR: i64 = -32700;\n\
                  const MAX_LIMIT: i64 = 50;\npub(crate) const X: i64 = -32601;\nconst Y: u64 = 1;\n";
    assert_eq!(rpc_codes(source), ["-32000", "-32700", "-32601"]);
}

#[test]
fn error_code_pattern() {
    for good in ["p2p.cancelled-by-peer", "steam.not-found", "p2p.disk"] {
        assert!(is_error_code(good), "{good}");
    }
    for bad in [
        "the transfer was cancelled",
        "{code}: {message}",
        "x",
        "a.b c",
        ".x",
        "A.b",
        "p2p.-x",
    ] {
        assert!(!is_error_code(bad), "{bad}");
    }
}

#[test]
fn daemon_rpc_pattern() {
    assert!(is_daemon_rpc("v1.status"));
    assert!(is_daemon_rpc("v1.events.subscribe"));
    assert!(!is_daemon_rpc("v1."));
    assert!(!is_daemon_rpc("v2.status"));
    assert!(!is_daemon_rpc("v1.Status"));
    assert!(!is_daemon_rpc("v1.transfer list"));
}

#[test]
fn env_var_calls() {
    let source = "let a = std::env::var(\"ONE\").ok();\nlet b = env::var_os(\"TWO\");\n\
                  let c = my_var(\"NOT\");\n";
    assert_eq!(env_vars(source), ["ONE", "TWO"]);
}

#[test]
fn manifest_strips_exe() {
    let json = r#"{"kind":"Acquisition","provides":["acquisition:p2p"],
        "permissions":["network"],"entryPoints":["bin/a.exe","bin/b.exe"]}"#;
    let found = manifest(json).unwrap();
    assert_eq!(
        found,
        [
            ("kind", "Acquisition".to_owned()),
            ("capability", "acquisition:p2p".to_owned()),
            ("permission", "network".to_owned()),
            ("entry-point", "bin/a".to_owned()),
            ("entry-point", "bin/b".to_owned()),
        ]
    );
    assert!(manifest("{").is_err());
}

#[test]
fn config_schema_properties() {
    let schema = r#"{"type":"object","properties":{"webApiKey":{"type":"string"}}}"#;
    assert_eq!(config_keys(schema).unwrap(), ["webApiKey"]);
    assert!(config_keys("{}").unwrap().is_empty());
}

#[test]
fn manifest_config_schema_properties() {
    let json = r#"{"kind":"MetadataProvider","configSchema":{"type":"object",
        "properties":{"webApiKey":{"type":"string","format":"secret"},"saveHints":{}}}}"#;
    let found = manifest(json).unwrap();
    assert_eq!(found[0], ("kind", "MetadataProvider".to_owned()));
    let mut keys: Vec<_> = found[1..].to_vec();
    keys.sort();
    assert_eq!(
        keys,
        [
            ("config", "saveHints".to_owned()),
            ("config", "webApiKey".to_owned()),
        ]
    );
}

#[test]
fn notifications_in_from_the_const() {
    let wire = "pub(crate) const NOTIFICATIONS_IN: &[&str] = &[\"$/cancel\", \"shutdown\"];\n\
                const NOTIFICATIONS_INX: &[&str] = &[\"no\"];\n";
    assert_eq!(notifications_in(wire), ["$/cancel", "shutdown"]);
    assert!(notifications_in("const METHODS: &[&str] = &[\"a\"];").is_empty());
}

#[test]
fn manifest_instance_schema_properties() {
    let json = r#"{"kind":"Remote","remote":{"protocol":1,"instanceSchema":{"type":"object",
        "properties":{"bucket":{"type":"string"},"password":{"type":"string","format":"secret"}}}}}"#;
    let mut found = manifest(json).unwrap();
    found.sort();
    assert_eq!(
        found,
        [
            ("instance-config", "bucket".to_owned()),
            ("instance-config", "password".to_owned()),
            ("kind", "Remote".to_owned()),
        ]
    );
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_whole_extension_tree() {
    let root = std::env::temp_dir().join(format!("docs-check-{}-extract", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let ext = root.join("extensions/fake");
    write(&ext.join("Cargo.toml"), "[package]\nname = \"fake\"\n");
    write(
        &ext.join("src/wire.rs"),
        "const METHODS: &[&str] = &[\"acquire\"];\nconst CODE: i64 = -32000;\n\
         fn f() { self.notify(\"progress\", p); }\n",
    );
    write(
        &ext.join("src/main.rs"),
        "fn main() { if m == \"cancel\" {} let d = std::env::var(\"FAKE_DIR\"); }\n",
    );
    write(
        &ext.join("src/error.rs"),
        "pub const RPC_CODE: i64 = -32000;\nfn e() { make(\"fake.broken\", \"it broke\") }\n",
    );
    write(&ext.join("src/rpc.rs"), "fn c() { call(\"v1.status\") }\n");
    write(
        &ext.join("src/rpc_tests.rs"),
        "fn c() { call(\"v1.test\") }\n",
    );
    let manifest = r#"{"kind":"Acquisition","provides":["acquisition:fake"],"permissions":["network"],"entryPoints":["bin/fake"]}"#;
    write(&ext.join("lapis-extension.linux.json"), manifest);
    write(
        &ext.join("lapis-extension.windows.json"),
        &manifest.replace("bin/fake", "bin/fake.exe"),
    );

    let found = extension(&root, "fake");
    fs::remove_dir_all(&root).unwrap();
    let found: Vec<(&str, String, String)> = found
        .unwrap()
        .into_iter()
        .map(|s| (s.category, s.token, s.source))
        .collect();
    let wire = "extensions/fake/src/wire.rs";
    let linux = "extensions/fake/lapis-extension.linux.json";
    let expected = [
        ("method", "acquire", wire),
        ("notification-in", "cancel", "extensions/fake/src/main.rs"),
        ("notification-out", "progress", wire),
        ("rpc-code", "-32000", wire),
        ("error-code", "fake.broken", "extensions/fake/src/error.rs"),
        ("env", "FAKE_DIR", "extensions/fake/src/main.rs"),
        ("daemon-rpc", "v1.status", "extensions/fake/src/rpc.rs"),
        ("kind", "Acquisition", linux),
        ("capability", "acquisition:fake", linux),
        ("permission", "network", linux),
        ("entry-point", "bin/fake", linux),
    ];
    let expected: Vec<(&str, String, String)> = expected
        .into_iter()
        .map(|(c, t, s)| (c, t.to_owned(), s.to_owned()))
        .collect();
    assert_eq!(found, expected);
}

#[test]
fn an_extension_without_wire_rs_is_an_error() {
    let root = std::env::temp_dir().join(format!("docs-check-{}-nowire", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    write(&root.join("extensions/fake/Cargo.toml"), "");
    write(
        &root.join("extensions/fake/lapis-extension.linux.json"),
        "{}",
    );
    let result = extension(&root, "fake");
    fs::remove_dir_all(&root).unwrap();
    assert!(result.unwrap_err().contains("wire.rs"));
}

#[test]
fn a_library_crate_without_wire_rs_or_manifest() {
    let root = std::env::temp_dir().join(format!("docs-check-{}-library", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let ext = root.join("extensions/fake");
    write(&ext.join("Cargo.toml"), "");
    write(
        &ext.join("src/error.rs"),
        "fn c() -> &'static str { \"lib.broken\" }\n",
    );
    let found = extension(&root, "fake");
    fs::remove_dir_all(&root).unwrap();
    let found: Vec<(&str, String, String)> = found
        .unwrap()
        .into_iter()
        .map(|s| (s.category, s.token, s.source))
        .collect();
    let expected = vec![(
        "error-code",
        "lib.broken".to_owned(),
        "extensions/fake/src/error.rs".to_owned(),
    )];
    assert_eq!(found, expected);
}

#[test]
fn a_nested_error_rs_contributes_error_codes() {
    let root = std::env::temp_dir().join(format!("docs-check-{}-nested", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let ext = root.join("extensions/fake");
    write(&ext.join("Cargo.toml"), "");
    write(
        &ext.join("src/group/error.rs"),
        "fn c() -> &'static str { \"grp.bad\" }\nfn m() -> &'static str { \"not a code\" }\n",
    );
    write(
        &ext.join("src/group/other.rs"),
        "fn c() { \"grp.ignored\" }\n",
    );
    let found = extension(&root, "fake");
    fs::remove_dir_all(&root).unwrap();
    let found: Vec<(&str, String, String)> = found
        .unwrap()
        .into_iter()
        .map(|s| (s.category, s.token, s.source))
        .collect();
    let expected = vec![(
        "error-code",
        "grp.bad".to_owned(),
        "extensions/fake/src/group/error.rs".to_owned(),
    )];
    assert_eq!(found, expected);
}

#[test]
fn manifest_game_settings_schema_properties() {
    let json = r#"{"kind":"Service","configSchema":{"properties":{"line1":{}}},
        "gameSettingsSchema":{"type":"object","properties":{"applicationId":{},"line1":{}}}}"#;
    let mut found = manifest(json).unwrap();
    found.sort();
    let want = [
        ("config", "line1"),
        ("game-setting", "applicationId"),
        ("game-setting", "line1"),
        ("kind", "Service"),
    ];
    assert_eq!(found, want.map(|(c, t)| (c, t.to_owned())));
}

#[test]
fn manifest_service_events() {
    let json = r#"{"kind":"Service","permissions":["library"],
        "service":{"start":"open","events":["runStarted","gameChanged",7]}}"#;
    let found = manifest(json).unwrap();
    let want = [
        ("kind", "Service"),
        ("permission", "library"),
        ("service-event", "runStarted"),
        ("service-event", "gameChanged"),
    ];
    assert_eq!(found, want.map(|(c, t)| (c, t.to_owned())));
    assert!(!manifest(r#"{"service":{}}"#)
        .unwrap()
        .iter()
        .any(|(c, _)| *c == "service-event"));
}

#[test]
fn game_settings_schema_file_keys() {
    let root = std::env::temp_dir().join(format!("docs-check-{}-game", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let ext = root.join("extensions/fake");
    write(
        &ext.join("src/wire.rs"),
        "const METHODS: &[&str] = &[\"status\"];\n",
    );
    write(
        &ext.join("config.schema.json"),
        r#"{"properties":{"line1":{}}}"#,
    );
    let game = r#"{"properties":{"applicationId":{},"line1":{}}}"#;
    write(&ext.join("game-settings.schema.json"), game);
    let found = extension(&root, "fake");
    fs::remove_dir_all(&root).unwrap();
    let found: Vec<(&str, String, String)> = found
        .unwrap()
        .into_iter()
        .filter(|s| s.category != "method")
        .map(|s| (s.category, s.token, s.source))
        .collect();
    let (config, settings) = (
        "extensions/fake/config.schema.json",
        "extensions/fake/game-settings.schema.json",
    );
    let want = [
        ("config", "line1", config),
        ("game-setting", "applicationId", settings),
        ("game-setting", "line1", settings),
    ];
    let want: Vec<(&str, String, String)> = want
        .into_iter()
        .map(|(c, t, s)| (c, t.to_owned(), s.to_owned()))
        .collect();
    assert_eq!(found, want);
}
