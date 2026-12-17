//! P4: the extension config reader (`daemon.controlAddress`).

use lapis_p2p_friends::config::{
    address_from, address_ok, daemon_address, MAX_ADDRESS_BYTES, MAX_CONFIG_BYTES,
};

#[test]
fn config_reads_a_pipe_address_on_windows() {
    let ok = r#"{"daemon":{"controlAddress":"\\\\.\\pipe\\lapis-p2p-1"}}"#;
    assert_eq!(address_from(ok, true).unwrap(), "\\\\.\\pipe\\lapis-p2p-1");
    for bad in [
        r#"{"daemon":{"controlAddress":"\\\\.\\pipe\\"}}"#,
        r#"{"daemon":{"controlAddress":"/run/lapis.sock"}}"#,
        r#"{"daemon":{"controlAddress":7}}"#,
    ] {
        assert!(address_from(bad, true).is_err(), "{bad}");
    }
}

#[test]
fn config_reads_a_socket_path_on_unix() {
    let ok = r#"{"daemon":{"controlAddress":"/run/user/1000/lapis-p2p.sock"}}"#;
    assert_eq!(
        address_from(ok, false).unwrap(),
        "/run/user/1000/lapis-p2p.sock"
    );
    let relative = r#"{"daemon":{"controlAddress":"lapis.sock"}}"#;
    assert!(address_from(relative, false).is_err());
    let pipe = r#"{"daemon":{"controlAddress":"\\\\.\\pipe\\x"}}"#;
    assert!(address_from(pipe, false).is_err());
}

#[test]
fn config_without_the_member_names_the_launcher() {
    for text in ["{}", r#"{"daemon":{}}"#] {
        assert!(address_from(text, false).unwrap_err().contains("launcher"));
    }
    assert!(daemon_address(None).unwrap_err().contains("not set"));
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("extension-config.json");
    assert!(daemon_address(Some(&missing))
        .unwrap_err()
        .contains("launcher"));
}

#[test]
fn config_file_over_64_kib_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("extension-config.json");
    std::fs::write(&path, "x".repeat(MAX_CONFIG_BYTES as usize + 1)).unwrap();
    assert!(daemon_address(Some(&path)).unwrap_err().contains("64 KiB"));
}

#[test]
fn config_that_is_not_json_is_refused() {
    assert!(address_from("nope", false)
        .unwrap_err()
        .contains("not valid JSON"));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("extension-config.json");
    std::fs::write(&path, "[1,").unwrap();
    assert!(daemon_address(Some(&path)).is_err());
    let good = if cfg!(windows) {
        r#"{"daemon":{"controlAddress":"\\\\.\\pipe\\lapis-p2p-1"}}"#
    } else {
        r#"{"daemon":{"controlAddress":"/run/lapis.sock"}}"#
    };
    std::fs::write(&path, good).unwrap();
    assert!(daemon_address(Some(&path)).is_ok());
}

#[test]
fn config_address_over_1024_bytes_or_with_nul_is_refused() {
    let long = format!("/{}", "a".repeat(MAX_ADDRESS_BYTES));
    assert!(!address_ok(&long, false));
    let exact = format!("/{}", "a".repeat(MAX_ADDRESS_BYTES - 1));
    assert!(address_ok(&exact, false));
    assert!(!address_ok("/run/a\0b", false));
    let pipe = format!("\\\\.\\pipe\\{}", "a".repeat(MAX_ADDRESS_BYTES));
    assert!(!address_ok(&pipe, true));
}
