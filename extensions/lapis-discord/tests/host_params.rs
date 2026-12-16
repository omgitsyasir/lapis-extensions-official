//! Host params: `applicationId`, `language` and `launcherIdle`.

use lapis_discord::HostParams;
use serde_json::json;

#[test]
fn language_and_launcher_idle_are_read() {
    let p = HostParams::from_value(&json!({
        "applicationId": "123456789012345678",
        "language": "de-DE",
        "launcherIdle": true,
        "unknown": 1
    }));
    assert_eq!(p.application_id(), Some("123456789012345678"));
    assert_eq!(p.language.as_deref(), Some("de-DE"));
    assert_eq!(p.language_or_default(), "de-DE");
    assert!(p.launcher_idle);
}

#[test]
fn bad_types_give_defaults_and_english() {
    for value in [
        json!({"language": 5, "launcherIdle": "true"}),
        json!({"language": "", "launcherIdle": 1}),
        json!({"language": "  ", "launcherIdle": null}),
        json!([]),
        json!(null),
    ] {
        let p = HostParams::from_value(&value);
        assert_eq!(p.language, None, "{value}");
        assert_eq!(p.language_or_default(), "en");
        assert!(!p.launcher_idle, "{value}");
        assert_eq!(p.application_id, None);
    }
}
