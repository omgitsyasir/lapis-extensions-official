//! Host params: `applicationId`, `language` and `launcherVisible`.

use lapis_discord::HostParams;
use serde_json::json;

#[test]
fn language_and_launcher_visible_are_read() {
    let p = HostParams::from_value(&json!({
        "applicationId": "123456789012345678",
        "language": "de-DE",
        "launcherVisible": true,
        "unknown": 1
    }));
    assert_eq!(p.application_id(), Some("123456789012345678"));
    assert_eq!(p.language.as_deref(), Some("de-DE"));
    assert_eq!(p.language_or_default(), "de-DE");
    assert!(p.launcher_visible);
}

#[test]
fn bad_types_give_defaults_and_english() {
    for value in [
        json!({"language": 5, "launcherVisible": "true"}),
        json!({"language": "", "launcherVisible": 1}),
        json!({"language": "  ", "launcherVisible": null}),
        json!([]),
        json!(null),
    ] {
        let p = HostParams::from_value(&value);
        assert_eq!(p.language, None, "{value}");
        assert_eq!(p.language_or_default(), "en");
        assert!(!p.launcher_visible, "{value}");
        assert_eq!(p.application_id, None);
    }
}

#[test]
fn launcher_idle_is_no_longer_read() {
    for value in [
        json!({"launcherIdle": true}),
        json!({"launcherIdle": false, "launcherVisible": false}),
    ] {
        assert!(!HostParams::from_value(&value).launcher_visible, "{value}");
    }
    let p = HostParams::from_value(&json!({"launcherIdle": false, "launcherVisible": true}));
    assert!(p.launcher_visible);
}
