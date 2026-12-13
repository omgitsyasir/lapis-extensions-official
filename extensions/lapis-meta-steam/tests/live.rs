//! A smoke test against the real endpoints: `cargo test -- --ignored`. It needs the
//! internet. A key in `LAPIS_STEAM_WEB_API_KEY` is put in the data folder for the run, though
//! it is only used if the keyless achievements call fails.

mod support;

use lapis_meta_steam::http::SystemClock;
use lapis_meta_steam::http_ureq::UreqTransport;
use lapis_meta_steam::serve;
use serde_json::Value;
use support::{params, request, result, DataDir};

#[test]
#[ignore = "needs the internet"]
fn terraria_from_steam() {
    let dir = match std::env::var("LAPIS_STEAM_WEB_API_KEY") {
        Ok(key) => DataDir::with_key("live", &key),
        Err(_) => DataDir::new("live"),
    };
    let line = request(params("steam:105600", "en", &dir.0));
    let mut written = Vec::new();
    let transport = UreqTransport::new();
    serve(line.as_bytes(), &mut written, &SystemClock, &transport).unwrap();
    let description = result(serde_json::from_slice(&written).unwrap());

    let metadata = &description["metadata"];
    for member in ["description", "shortDescription", "releasedOn", "storeUrl"] {
        assert!(metadata[member].is_string(), "{member}");
    }
    for member in ["developers", "genres", "platforms", "ratings", "languages"] {
        assert!(!metadata[member].as_array().unwrap().is_empty(), "{member}");
    }
    let artwork = description["artwork"].as_array().unwrap();
    for kind in ["Poster", "Hero", "Logo", "Header", "Icon", "Screenshot"] {
        assert!(artwork.iter().any(|i| i["kind"] == kind), "{kind}");
    }
    assert!(!description["dlc"].as_array().unwrap().is_empty());
    let achievements = description["achievements"].as_array().unwrap();
    assert!(achievements.len() > 100);
    let complete = |a: &Value| a["icon"].is_object() && a["globalPercent"].is_number();
    assert!(achievements.iter().all(complete));
}
