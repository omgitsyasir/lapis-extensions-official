//! PKCE vectors, authorization URLs and the token exchange with a fake HTTP client.
//! The provider endpoints below are only compared as strings; nothing is requested.

use std::sync::Mutex;

use lapis_remote_store::oauth::pkce::{
    challenge_s256, generate, is_valid_verifier, verifier_from_bytes,
};
use lapis_remote_store::oauth::token::{
    exchange_code, parse_token_response, HttpPost, HttpResponse, ReqwestPost, TokenSet,
};
use lapis_remote_store::oauth::{
    authorization_request, build_authorization_url, save_tokens, ClientSource, Provider,
    ResolvedClient,
};
use lapis_remote_store::{ErrorCode, MemorySecretStore, Result};

#[test]
fn pkce_rfc7636_appendix_b() {
    let bytes = [
        116, 24, 223, 180, 151, 153, 224, 37, 79, 250, 96, 125, 216, 173, 187, 186, 22, 212, 37,
        77, 105, 214, 191, 240, 91, 88, 5, 88, 83, 132, 141, 121,
    ];
    let verifier = verifier_from_bytes(&bytes);
    assert_eq!(verifier, "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
    assert_eq!(
        challenge_s256(&verifier),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let (a, b) = (generate().unwrap(), generate().unwrap());
    assert!(is_valid_verifier(&a.verifier) && is_valid_verifier(&b.verifier));
    assert_ne!(a.verifier, b.verifier);
    assert_eq!(a.challenge, challenge_s256(&a.verifier));
    assert!(!format!("{a:?}").contains(&a.verifier));
    assert!(!is_valid_verifier("short"));
}

fn pairs(provider: Provider) -> (url::Url, Vec<(String, String)>) {
    let redirect = "http://127.0.0.1:5000/callback";
    let url = build_authorization_url(provider, "cid", redirect, None, "S", "CH").unwrap();
    let pairs = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    (url, pairs)
}

fn expect(extra_scope: Option<&str>, tail: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut want = vec![
        ("response_type", "code"),
        ("client_id", "cid"),
        ("redirect_uri", "http://127.0.0.1:5000/callback"),
    ];
    if let Some(scope) = extra_scope {
        want.push(("scope", scope));
    }
    want.extend([
        ("state", "S"),
        ("code_challenge", "CH"),
        ("code_challenge_method", "S256"),
    ]);
    want.extend_from_slice(tail);
    want.into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

#[test]
fn authorization_urls() {
    let (url, got) = pairs(Provider::Google);
    assert_eq!(url.host_str(), Some("accounts.google.com"));
    assert_eq!(url.path(), "/o/oauth2/v2/auth");
    let scope = Some("https://www.googleapis.com/auth/drive.file");
    assert_eq!(
        got,
        expect(scope, &[("access_type", "offline"), ("prompt", "consent")])
    );
    assert!(url
        .as_str()
        .contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A5000%2Fcallback"));

    let (url, got) = pairs(Provider::Microsoft);
    assert_eq!(url.host_str(), Some("login.microsoftonline.com"));
    assert_eq!(url.path(), "/common/oauth2/v2.0/authorize");
    assert_eq!(got, expect(Some("Files.ReadWrite offline_access"), &[]));

    let (url, got) = pairs(Provider::Dropbox);
    assert_eq!(url.host_str(), Some("www.dropbox.com"));
    assert_eq!(url.path(), "/oauth2/authorize");
    assert_eq!(got, expect(None, &[("token_access_type", "offline")]));

    let err = build_authorization_url(Provider::Google, "", "x", None, "S", "C").unwrap_err();
    assert_eq!(err.code, ErrorCode::Config);
    let req = authorization_request(
        Provider::Google,
        "cid",
        "http://127.0.0.1:1/callback",
        Some("custom"),
    )
    .unwrap();
    assert!(req
        .url
        .query_pairs()
        .any(|(k, v)| k == "scope" && v == "custom"));
    assert!(req
        .url
        .query_pairs()
        .any(|(k, v)| k == "state" && v == req.state.as_str()));
    assert!(!format!("{req:?}").contains(&req.verifier));
}

#[test]
fn token_responses() {
    let google = br#"{"access_token":"at","expires_in":3599,"refresh_token":"rt","scope":"https://www.googleapis.com/auth/drive.file","token_type":"Bearer"}"#;
    let t = parse_token_response(200, google).unwrap();
    assert_eq!((t.refresh_token.as_str(), t.expires_in), ("rt", Some(3599)));
    let microsoft = br#"{"token_type":"Bearer","scope":"Files.ReadWrite","expires_in":3600,"access_token":"at","refresh_token":"rt2"}"#;
    assert_eq!(
        parse_token_response(200, microsoft)
            .unwrap()
            .scope
            .as_deref(),
        Some("Files.ReadWrite")
    );
    let dropbox = br#"{"access_token":"at","token_type":"bearer","expires_in":14400,"refresh_token":"rt3","account_id":"x","uid":"1"}"#;
    assert_eq!(
        parse_token_response(200, dropbox).unwrap().refresh_token,
        "rt3"
    );

    let err = parse_token_response(
        400,
        br#"{"error":"invalid_grant","error_description":"Bad code"}"#,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Oauth);
    assert!(err.message.contains("invalid_grant") && err.message.contains("Bad code"));
    let err = parse_token_response(200, br#"{"access_token":"at"}"#).unwrap_err();
    assert!(err.code == ErrorCode::Oauth && err.message.contains("no refresh token"));
    let err = parse_token_response(502, b"<html>bad gateway</html>").unwrap_err();
    assert!(err.code == ErrorCode::Oauth && err.message.contains("502"));
    let err = parse_token_response(500, b"{}").unwrap_err();
    assert_eq!(err.message, "HTTP 500");

    let text = format!("{t:?}");
    assert!(!text.contains("\"rt\"") && !text.contains("\"at\"") && text.contains("redacted"));
}

type Form = Vec<(String, String)>;

#[derive(Default)]
struct FakePost {
    seen: Mutex<Vec<(String, Form)>>,
}

impl HttpPost for FakePost {
    async fn post_form(&self, url: &str, form: &[(String, String)]) -> Result<HttpResponse> {
        self.seen
            .lock()
            .unwrap()
            .push((url.to_owned(), form.to_vec()));
        Ok(HttpResponse {
            status: 200,
            body: br#"{"access_token":"at","refresh_token":"rt"}"#.to_vec(),
        })
    }
}

#[tokio::test]
async fn exchange_posts_the_expected_form() {
    for (provider, secret) in [(Provider::Google, Some("cs")), (Provider::Microsoft, None)] {
        let http = FakePost::default();
        let t = exchange_code(
            &http,
            provider,
            "cid",
            secret,
            "the-code",
            "the-verifier",
            "http://localhost:9/callback",
        )
        .await
        .unwrap();
        assert_eq!(t.refresh_token, "rt");
        let seen = http.seen.lock().unwrap();
        let (url, form) = &seen[0];
        assert_eq!(url, provider.token_endpoint());
        let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("grant_type"), Some("authorization_code"));
        assert_eq!(get("code"), Some("the-code"));
        assert_eq!(get("redirect_uri"), Some("http://localhost:9/callback"));
        assert_eq!(get("client_id"), Some("cid"));
        assert_eq!(get("code_verifier"), Some("the-verifier"));
        assert_eq!(get("client_secret"), secret);
    }
}

#[test]
fn tokens_are_saved_under_the_remote() {
    let secrets = MemorySecretStore::default();
    let tokens = TokenSet {
        refresh_token: "rt".into(),
        access_token: None,
        expires_in: None,
        scope: None,
    };
    let client = ResolvedClient {
        provider: Provider::Google,
        client_id: "cid".into(),
        client_secret: Some("cs".into()),
        source: ClientSource::Host,
    };
    save_tokens(&secrets, "remote-1", &tokens, &client).unwrap();
    assert!(secrets.contains("remote-1/refresh-token"));
    assert!(secrets.contains("remote-1/oauth-client-id"));
    assert!(!secrets.contains("remote-1/client-secret"));
    assert_eq!(secrets.len(), 2);
}

#[test]
fn reqwest_client_builds_without_network() {
    assert!(ReqwestPost::new().is_ok());
}

#[test]
fn providers_for_backends() {
    use lapis_remote_store::BackendConfig;
    let g = BackendConfig::Gdrive {
        root: None,
        client_id: None,
    };
    assert_eq!(Provider::for_backend(&g), Some(Provider::Google));
    assert_eq!(Provider::for_backend(&BackendConfig::Memory), None);
    assert_eq!(Provider::Dropbox.default_port(), Some(53682));
    assert_eq!(Provider::Google.default_port(), None);
}
