//! Unit tests of `config`.

use super::*;

#[test]
fn encryption_defaults_to_on() {
    let cfg: RemoteConfig =
        serde_json::from_str(r#"{"remoteId":"r","backend":{"type":"memory"}}"#).unwrap();
    assert_eq!(cfg.encryption, EncryptionMode::XChaCha20Poly1305Argon2id);
    let json = serde_json::to_value(&cfg).unwrap();
    assert_eq!(json["encryption"], "xchacha20poly1305-argon2id");
}

#[test]
fn every_variant_round_trips() {
    let all = [
        r#"{"type":"s3","bucket":"b","region":"auto","endpoint":"https://x.example","root":"/l","virtualHostStyle":true,"accessKeyId":"k"}"#,
        r#"{"type":"gdrive","root":null,"clientId":"c"}"#,
        r#"{"type":"gdrive","root":null}"#,
        r#"{"type":"onedrive","root":"/Apps/Lapis","clientId":"c"}"#,
        r#"{"type":"dropbox","root":null,"clientId":"c"}"#,
        r#"{"type":"webdav","endpoint":"https://dav.example","username":"u","root":null}"#,
        r#"{"type":"fs","root":"/mnt/nas"}"#,
        r#"{"type":"memory"}"#,
    ];
    for text in all {
        let cfg: BackendConfig = serde_json::from_str(text).unwrap();
        let back: serde_json::Value = serde_json::to_value(&cfg).unwrap();
        let want: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(back, want, "{text}");
    }
}

#[test]
fn problems_name_their_fields() {
    let fields = |json: &str| -> Vec<&'static str> {
        let cfg: BackendConfig = serde_json::from_str(json).unwrap();
        cfg.problems().into_iter().map(|(f, _)| f).collect()
    };
    assert_eq!(
        fields(r#"{"type":"s3","bucket":"","region":" ","accessKeyId":"","endpoint":"ftp://x"}"#),
        ["bucket", "region", "accessKeyId", "endpoint"]
    );
    assert_eq!(
        fields(r#"{"type":"webdav","endpoint":"http://dav.example","username":""}"#),
        ["username", "endpoint"]
    );
    assert_eq!(
        fields(r#"{"type":"webdav","endpoint":"","username":"u"}"#),
        ["endpoint"]
    );
    assert_eq!(
        fields(r#"{"type":"gdrive","clientId":"a b"}"#),
        ["clientId"]
    );
    assert_eq!(fields(r#"{"type":"fs","root":""}"#), ["root"]);
    assert_eq!(fields(r#"{"type":"dropbox","root":"/a/../b"}"#), ["root"]);
    assert!(
        fields(r#"{"type":"webdav","endpoint":"http://localhost:8080","username":"u"}"#).is_empty()
    );
    let cfg: BackendConfig = serde_json::from_str(r#"{"type":"fs","root":""}"#).unwrap();
    assert_eq!(cfg.validate().unwrap_err().message, "root is empty");
}

#[test]
fn ids() {
    assert!(validate_id("device", "a-B_9").is_ok());
    for bad in ["", "../x", "a b", &"x".repeat(65)] {
        assert!(validate_id("device", bad).is_err(), "{bad}");
    }
}
