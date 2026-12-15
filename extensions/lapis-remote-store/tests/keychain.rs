//! The real OS keychain. Ignored: run by hand with
//! `cargo test -p lapis-remote-store --test keychain -- --ignored`.

use lapis_remote_store::secrets::REFRESH_TOKEN;
use lapis_remote_store::{KeychainSecretStore, SecretStore};

#[test]
#[ignore = "touches the real OS keychain"]
fn keychain_round_trip() {
    let store = KeychainSecretStore;
    let remote = format!("lapis-test-{}", std::process::id());
    let result = (|| {
        store.set(&remote, REFRESH_TOKEN, "dummy-value")?;
        let got = store.get(&remote, REFRESH_TOKEN)?;
        store.delete(&remote, REFRESH_TOKEN)?;
        let gone = store.get(&remote, REFRESH_TOKEN)?;
        Ok::<_, lapis_remote_store::StoreError>((got, gone))
    })();
    let _ = store.delete(&remote, REFRESH_TOKEN);
    let (got, gone) = result.unwrap();
    assert_eq!(got.as_deref(), Some("dummy-value"));
    assert_eq!(gone, None);
}
