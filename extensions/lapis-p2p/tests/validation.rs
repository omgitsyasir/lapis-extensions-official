//! Card, driverState and action validation, cross-checked against lapis-core.

use lapis_p2p::actions::validate_actions;
use lapis_p2p::card::{offer_file_share, parse_card, valid_canonical_id, Card, OFFER_FILE_MAX};
use lapis_p2p::paths::check_relative;
use lapis_p2p::share::game_share;
use lapis_p2p::state::{self, Problem};
use regex::Regex;
use serde_json::{json, Value};

const HASH: &str = "tree:blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const ZIP: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn game_card() -> Value {
    json!({"lapisOffer":1,"kind":"game","share":game_share(HASH).unwrap(),"treeHash":HASH,
        "canonicalId":"steam:70","title":"Half-Life","sizeBytes":10,"fileCount":2,
        "actions":[{"name":"Play","executable":"game.exe","isPrimary":true,"env":{"A":"b"},
        "runtime":"x","branch":"b","requiresDlc":[1]}],
        "version":{"buildId":"1","branch":null,"label":7}})
}

fn file_name(card: &Value) -> String {
    format!("lapis-offer-{}.json", card["share"].as_str().unwrap())
}

fn parse(card: &Value) -> Result<Card, String> {
    parse_card(card.to_string().as_bytes(), &file_name(card), "windows")
}

fn mutated(key: &str, value: Value) -> Value {
    let mut card = game_card();
    card[key] = value;
    card
}

#[test]
fn a_good_card_parses_and_drops_members() {
    let Card::Game(card) = parse(&game_card()).unwrap() else {
        panic!("not a game");
    };
    let out = serde_json::to_value(&card.actions).unwrap();
    assert_eq!(
        out,
        json!([{"name":"Play","executable":"game.exe","isPrimary":true}])
    );
    // A wrong-typed version member drops the whole version, it does not fail the card.
    assert_eq!(card.version, None);
}

#[test]
fn card_violations_are_refused() {
    let cases = [
        mutated("lapisOffer", json!(2)),
        mutated("share", json!("t-0000000000000000000000000000000000000000")),
        mutated("treeHash", json!("tree:blake3:abc")),
        mutated("treeHash", json!(format!("tree:blake3:{}", "0".repeat(64)))),
        mutated("canonicalId", json!("steam:abc")),
        mutated("canonicalId", json!("nocolon")),
        mutated("title", json!("")),
        mutated("title", json!("x".repeat(257))),
        mutated("title", json!("a\u{7}b")),
        mutated("sizeBytes", json!(0)),
        mutated("fileCount", json!(0)),
        mutated("kind", json!("other")),
    ];
    for card in cases {
        // The file name follows the card's own share so only the content is at fault.
        let name = format!("lapis-offer-{}.json", game_share(HASH).unwrap());
        assert!(
            parse_card(card.to_string().as_bytes(), &name, "windows").is_err(),
            "{card}"
        );
    }
}

#[test]
fn file_name_and_size_are_checked() {
    let card = game_card();
    assert!(parse_card(
        card.to_string().as_bytes(),
        "lapis-offer-t-0.json",
        "windows"
    )
    .is_err());
    let mut big = card.to_string().into_bytes();
    big.resize(OFFER_FILE_MAX + 1, b' ');
    assert!(parse_card(&big, &file_name(&card), "windows").is_err());
}

#[test]
fn action_tables() {
    let ok = |a: Value| validate_actions(&[a]);
    let play = |exe: &str| json!({"name":"Play","executable":exe});
    for exe in [
        "..",
        "a/../b",
        "/bin/sh",
        "\\\\host\\share\\x.exe",
        "C:\\x.exe",
        "C:x.exe",
        "a\\b.exe",
        "a\u{1}b.exe",
    ] {
        assert!(ok(play(exe)).is_err(), "{exe:?}");
    }
    assert!(ok(play(&"a".repeat(513))).is_err());
    assert!(ok(json!({"name":"x".repeat(129),"executable":"a"})).is_err());
    assert!(ok(json!({"name":"x","executable":"a","workingDir":"../x"})).is_err());
    assert!(ok(json!({"name":"x","executable":"a","arguments":vec!["a"; 17]})).is_err());
    assert!(ok(json!({"name":"x","executable":"a","arguments":["a".repeat(513)]})).is_err());
    assert!(ok(json!({"name":"x","executable":"a","os":["beos"]})).is_err());
    let many = vec![play("a"); 17];
    assert!(validate_actions(&many).is_err());
    assert_eq!(validate_actions(&many[..16]).unwrap().len(), 16);
    // An empty or "." workingDir counts as absent.
    for dir in [json!(""), json!("."), Value::Null] {
        let actions = ok(json!({"name":"x","executable":"a","workingDir":dir})).unwrap();
        assert_eq!(actions[0].working_dir, None);
    }
}

#[test]
fn accepted_paths_are_also_accepted_by_lapis_fs() {
    let all = [
        "game.exe",
        "bin/x64/game.exe",
        "a b/c.dat",
        "x.tar.gz",
        "..a/b",
        "nul2.txt",
    ];
    for path in all {
        if check_relative(path).is_ok() {
            assert!(lapis_fs::safe_relative_path(path).is_ok(), "{path}");
        }
    }
    for path in ["..", "a//b", "C:x", "/a", "a/", "con", "a."] {
        assert!(check_relative(path).is_err(), "{path}");
    }
}

#[test]
fn canonical_ids_agree_with_lapis_domain() {
    let ids = [
        "steam:70",
        "steam:abc",
        "gog:12",
        "gog:",
        "local:some-slug",
        "Local:Key",
        "local:has space",
        "nocolon",
        ":key",
        "bad_ns:key",
        "lapis-tree-v1:",
        &format!("lapis-tree-v1:{}", "a".repeat(64)),
        &format!("lapis-tree-v1:{}", "g".repeat(64)),
        &format!("local:{}", "x".repeat(160)),
        "local:tab\there",
    ];
    for id in ids {
        assert_eq!(
            valid_canonical_id(id),
            lapis_domain::CanonicalId::parse(id).is_ok(),
            "{id:?}"
        );
    }
}

#[test]
fn extension_cards() {
    let share = lapis_p2p::share::extension_share("lapis-meta-steam", "0.1.0", ZIP);
    let card = json!({"lapisOffer":1,"kind":"extension","share":share,"id":"lapis-meta-steam",
        "version":"0.1.0","platform":"windows","sizeBytes":5,"blake3":ZIP});
    let name = format!("lapis-offer-{share}.json");
    assert!(parse_card(card.to_string().as_bytes(), &name, "windows").is_ok());
    assert!(parse_card(card.to_string().as_bytes(), &name, "linux").is_err());
    let mut bad = card.clone();
    bad["blake3"] = json!("ABC");
    assert!(parse_card(bad.to_string().as_bytes(), &name, "windows").is_err());
}

#[test]
fn offer_file_names_match_the_documented_pattern() {
    let re = Regex::new(r"^lapis-offer-(t-[0-9a-f]{40}|x-[a-z0-9-]{1,61})\.json$").unwrap();
    let cases = [
        format!("lapis-offer-t-{}.json", "a".repeat(40)),
        format!("lapis-offer-t-{}.json", "a".repeat(39)),
        format!("lapis-offer-t-{}.json", "A".repeat(40)),
        format!("lapis-offer-x-{}.json", "a".repeat(61)),
        format!("lapis-offer-x-{}.json", "a".repeat(62)),
        "lapis-offer-x-.json".to_owned(),
        "lapis-offer-x-a_b.json".to_owned(),
        "lapis-offer-t-.json".to_owned(),
        "lapis-offer-y-a.json".to_owned(),
        "lapis-offer-x-a.JSON".to_owned(),
    ];
    for name in cases {
        assert_eq!(
            offer_file_share(&name).is_some(),
            re.is_match(&name),
            "{name}"
        );
    }
}

fn state_json(mutate: impl FnOnce(&mut Value)) -> String {
    let mut v = json!({"v":1,"peer":"ABC-DEF","share":game_share(HASH).unwrap(),"treeHash":HASH,
        "content":{"actions":[{"name":"Play","executable":"game.exe"}],"version":{}},
        "transferId":null,"phase":"pull"});
    mutate(&mut v);
    v.to_string()
}

#[test]
fn driver_state_validation() {
    assert!(state::parse(Some(&state_json(|_| {}))).is_ok());
    let missing = [
        None,
        Some("nope".to_owned()),
        Some(state_json(|v| v["v"] = json!(2))),
        Some(state_json(|v| v["peer"] = json!(""))),
        Some(state_json(|v| v["peer"] = json!("a b"))),
        Some(state_json(|v| v["peer"] = json!("a".repeat(129)))),
        Some(state_json(|v| v["share"] = json!("t-1"))),
        Some(state_json(|v| v["transferId"] = json!(5))),
        Some(state_json(|v| v["phase"] = json!("later"))),
        Some("x".repeat(65537)),
    ];
    for text in missing {
        assert!(
            matches!(state::parse(text.as_deref()), Err(Problem::Missing(_))),
            "{text:?}"
        );
    }
    let bad = state_json(|v| v["content"]["actions"][0]["executable"] = json!("../x"));
    assert!(matches!(state::parse(Some(&bad)), Err(Problem::Bad(_))));
    let round = state::parse(Some(&state_json(|_| {}))).unwrap();
    assert_eq!(state::parse(Some(&round.to_json())).unwrap(), round);
}

#[test]
fn error_codes_match_the_protocol_pattern() {
    use lapis_p2p::error::AcquireError as E;
    let re = Regex::new("^[a-z0-9][a-z0-9._-]{0,63}$").unwrap();
    for e in [
        E::bad_request(""),
        E::no_offer(""),
        E::bad_offer(""),
        E::cancelled(),
        E::peer_offline(),
    ] {
        assert!(re.is_match(e.code));
    }
}
