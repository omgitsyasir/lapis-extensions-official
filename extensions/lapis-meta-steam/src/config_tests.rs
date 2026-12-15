use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use super::source::{key_member, Member};
use super::*;

const FAKE: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210";
const SECRET_TEXT: &str = "very-distinctive-file-content";

/// A folder of its own, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lapis-config-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Sources with `secrets`, an engine file holding `engine`, and a legacy file holding
/// `legacy`; `None` leaves each out.
fn resolved(
    secrets: Option<Value>,
    engine: Option<Value>,
    legacy: Option<Value>,
) -> (Settings, Vec<String>) {
    let dir = Dir::new();
    let engine_config = engine.map(|e| dir.write("engine.json", e.to_string()));
    if let Some(legacy) = legacy {
        dir.write(LEGACY_FILE, legacy.to_string());
    }
    resolve(&Sources {
        secrets: secrets.map(|s| s.to_string().into()),
        engine_config,
        data_dir: dir.0.clone(),
    })
}

fn settings(key: Option<&str>, save_hints: bool) -> Settings {
    Settings {
        key: key.and_then(ApiKey::parse),
        save_hints,
    }
}

/// No warning, nor the settings' `Debug`, holds a fake key or file content.
fn assert_no_leak(settings: &Settings, warnings: &[String]) {
    let shown = format!("{settings:?} {warnings:?}");
    for secret in [FAKE, OTHER, SECRET_TEXT] {
        assert!(!shown.contains(secret), "{shown}");
    }
}

#[test]
fn a_key_is_32_hex_digits_and_stays_hidden() {
    let key = ApiKey::parse(FAKE).unwrap();
    assert_eq!(key.reveal(), FAKE);
    assert!(!format!("{key:?}").contains(FAKE));
    assert!(ApiKey::parse(&FAKE[1..]).is_none());
    assert!(ApiKey::parse(&"g".repeat(32)).is_none());
}

#[test]
fn padding_is_trimmed_and_an_empty_key_is_absent() {
    let padded = key_member(Some(&format!("  {FAKE}\r\n ").into()));
    assert_eq!(padded, Member::Usable(ApiKey::parse(FAKE).unwrap()));
    for absent in [Value::from(""), Value::from("  "), Value::Null] {
        assert_eq!(key_member(Some(&absent)), Member::Absent, "{absent}");
    }
    assert_eq!(key_member(None), Member::Absent);
    for unusable in [Value::from(1), Value::from("abc")] {
        assert!(matches!(key_member(Some(&unusable)), Member::Unusable(_)));
    }
}

#[test]
fn each_source_alone() {
    let secrets = json!({"/webApiKey": FAKE});
    assert_eq!(
        resolved(Some(secrets), None, None),
        (settings(Some(FAKE), true), vec![])
    );
    let engine = json!({"saveHints": false});
    assert_eq!(
        resolved(None, Some(engine), None),
        (settings(None, false), vec![])
    );
    let legacy = json!({"webApiKey": FAKE, "saveHints": false});
    assert_eq!(
        resolved(None, None, Some(legacy)),
        (settings(Some(FAKE), false), vec![])
    );
    assert_eq!(resolved(None, None, None), (Settings::default(), vec![]));
    let missing = std::env::temp_dir().join("lapis-config-no-such-folder");
    let sources = Sources {
        data_dir: missing,
        ..Sources::default()
    };
    assert_eq!(resolve(&sources), (Settings::default(), vec![]));
}

#[test]
fn the_engine_beats_the_legacy_file() {
    let (got, warnings) = resolved(
        Some(json!({"/webApiKey": FAKE, "/other": "x", "webApiKey": OTHER})),
        Some(json!({"saveHints": true, "webApiKey": OTHER})),
        Some(json!({"webApiKey": OTHER, "saveHints": false})),
    );
    assert_eq!((got, warnings), (settings(Some(FAKE), true), vec![]));
    // A bare name is not a pointer, and the engine file never holds the key.
    let (got, warnings) = resolved(
        Some(json!({"webApiKey": FAKE})),
        Some(json!({"webApiKey": FAKE})),
        None,
    );
    assert_eq!((got, warnings), (Settings::default(), vec![]));
}

#[test]
fn an_unusable_value_falls_through() {
    for bad in [json!("not hex"), json!(7), json!(FAKE.replace('0', "g"))] {
        let (got, warnings) = resolved(
            Some(json!({"/webApiKey": bad})),
            None,
            Some(json!({"webApiKey": OTHER})),
        );
        assert_eq!(got, settings(Some(OTHER), true), "{bad}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains(SECRETS_ENV), "{warnings:?}");
    }
    let (got, warnings) = resolved(
        Some(json!({"/webApiKey": " "})),
        None,
        Some(json!({"webApiKey": OTHER})),
    );
    assert_eq!((got, warnings), (settings(Some(OTHER), true), vec![]));

    let engine = Some(json!({"saveHints": "no"}));
    let (got, warnings) = resolved(None, engine.clone(), Some(json!({"saveHints": false})));
    assert_eq!(got, settings(None, false));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let (got, warnings) = resolved(None, engine, Some(json!({"saveHints": 0})));
    assert_eq!(got, Settings::default());
    assert_eq!(warnings.len(), 2, "{warnings:?}");
}

#[test]
fn true_is_the_last_word_on_save_hints() {
    let engine = Some(json!({"other": 1}));
    let (got, _) = resolved(None, engine.clone(), Some(json!({"saveHints": false})));
    assert!(!got.save_hints, "a legacy false keeps working");
    let (got, _) = resolved(None, engine, Some(json!({"saveHints": null})));
    assert!(got.save_hints);
    assert!(Settings::default().save_hints);
}

#[test]
fn malformed_secrets_are_warned_about() {
    let not_json = format!("{{\"/webApiKey\": \"{FAKE}\"");
    let huge = format!("{{\"/x\": \"{}\"}}", "a".repeat(source::MAX_BYTES));
    let cases: Vec<OsString> = vec![
        not_json.into(),
        format!("[\"{FAKE}\"]").into(),
        huge.into(),
        not_utf8(),
    ];
    for secrets in cases {
        let dir = Dir::new();
        dir.write(LEGACY_FILE, json!({"webApiKey": OTHER}).to_string());
        let sources = Sources {
            secrets: Some(secrets),
            engine_config: None,
            data_dir: dir.0.clone(),
        };
        let (got, warnings) = resolve(&sources);
        assert_eq!(got, settings(Some(OTHER), true));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with(SECRETS_ENV), "{warnings:?}");
        assert_no_leak(&got, &warnings);
    }
}

#[cfg(unix)]
fn not_utf8() -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(vec![b'{', 0xff, b'}'])
}

#[cfg(windows)]
fn not_utf8() -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(&[u16::from(b'{'), 0xD800, u16::from(b'}')])
}

#[test]
fn a_bad_engine_file_is_warned_about() {
    let dir = Dir::new();
    dir.write(LEGACY_FILE, json!({"saveHints": false}).to_string());
    let big = format!(
        "{{\"x\": \"{SECRET_TEXT}{}\"}}",
        " ".repeat(source::MAX_BYTES)
    );
    let paths = [
        PathBuf::new(),
        dir.0.join("missing.json"),
        dir.0.clone(),
        dir.write("text.json", SECRET_TEXT),
        dir.write("array.json", format!("[\"{SECRET_TEXT}\"]")),
        dir.write("big.json", big),
    ];
    for path in paths {
        let sources = Sources {
            secrets: None,
            engine_config: Some(path.clone()),
            data_dir: dir.0.clone(),
        };
        let (got, warnings) = resolve(&sources);
        assert_eq!(got, settings(None, false), "{}", path.display());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with(ENGINE_FILE), "{warnings:?}");
        assert_no_leak(&got, &warnings);
    }
}

#[test]
fn a_byte_order_mark_is_accepted() {
    let dir = Dir::new();
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend(json!({"saveHints": false}).to_string().bytes());
    let engine = dir.write("engine.json", &bytes);
    dir.write(
        LEGACY_FILE,
        [
            &bytes[..3],
            json!({"webApiKey": FAKE}).to_string().as_bytes(),
        ]
        .concat(),
    );
    let sources = Sources {
        secrets: None,
        engine_config: Some(engine),
        data_dir: dir.0.clone(),
    };
    assert_eq!(resolve(&sources), (settings(Some(FAKE), false), vec![]));
}

#[test]
fn a_bad_legacy_file_is_warned_about_and_nothing_leaks() {
    let dir = Dir::new();
    dir.write(LEGACY_FILE, format!("{SECRET_TEXT} {FAKE}"));
    let sources = Sources {
        secrets: Some(json!({"/webApiKey": OTHER}).to_string().into()),
        engine_config: None,
        data_dir: dir.0.clone(),
    };
    let (got, warnings) = resolve(&sources);
    assert_eq!(got, settings(Some(OTHER), true));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with(LEGACY_FILE), "{warnings:?}");
    assert_no_leak(&got, &warnings);

    let (got, warnings) = resolved(
        Some(json!({"/webApiKey": format!("{FAKE}0")})),
        Some(json!({"saveHints": SECRET_TEXT})),
        Some(json!({"webApiKey": format!("x{OTHER}"), "saveHints": [FAKE]})),
    );
    assert_eq!(got, Settings::default());
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert_no_leak(&got, &warnings);
}
