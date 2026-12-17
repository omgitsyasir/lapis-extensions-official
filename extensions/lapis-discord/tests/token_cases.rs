//! `fixtures/discord/token-cases.json`: the Steam `#token` cases, replayed the way the service
//! builds the text (`getPresenceText` result -> `presence_text::parse` -> `localization_from`
//! -> `status_text`), plus guards that the fixture covers rules 1-5 of
//! `docs/reference/lapis-discord/presence-text.md` and that the page lists every case.

use std::collections::{BTreeMap, BTreeSet};

use lapis_discord::contract::presence_text::parse;
use lapis_discord::presence::steam::status_text;
use lapis_discord::presence::{SteamFields, UnresolvedToken};
use lapis_discord::service::mapping::localization_from;
use lapis_discord::{RunState, Settings};
use serde_json::Value;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/discord/token-cases.json"
);
const DOC: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/reference/lapis-discord/presence-text.md"
);

fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string(FIXTURE).unwrap()).unwrap()
}

fn cases(root: &Value) -> &Vec<Value> {
    root["cases"].as_array().expect("cases is an array")
}

fn name(case: &Value) -> &str {
    case["name"].as_str().expect("case name")
}

/// What the service shows for one case.
fn replay(tables: &Value, case: &Value) -> Option<String> {
    let mut result = tables.clone();
    if let Some(format) = case.get("format") {
        result["format"] = format.clone();
    }
    let dto = parse(&result).unwrap_or_else(|_| panic!("{}: tables parse", name(case)));
    let loc = localization_from(dto.as_ref()).unwrap_or_default();

    let unresolved_token = match case["unresolved"].as_str() {
        Some("hide") => UnresolvedToken::Hide,
        Some("fallback") => UnresolvedToken::Fallback,
        Some("raw") => UnresolvedToken::Raw,
        other => panic!("{}: unresolved {other:?}", name(case)),
    };
    let steam_fields = match case.get("steamFields").and_then(Value::as_str) {
        None | Some("statusOnly") => SteamFields::StatusOnly,
        Some("none") => SteamFields::None,
        other => panic!("{}: steamFields {other:?}", name(case)),
    };
    let mut settings = Settings {
        unresolved_token,
        steam_fields,
        ..Settings::default()
    };
    if let Some(text) = case.get("fallbackText").and_then(Value::as_str) {
        settings.fallback_text = text.to_owned();
    }
    let rich_presence: BTreeMap<String, String> = case["richPresence"]
        .as_object()
        .unwrap_or_else(|| panic!("{}: richPresence is an object", name(case)))
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().expect("string value").to_owned()))
        .collect();
    let run = RunState {
        rich_presence,
        ..RunState::default()
    };
    status_text(&settings, &run, &loc)
}

#[test]
fn every_token_case_resolves_as_expected() {
    let root = fixture();
    let mut wrong = Vec::new();
    for case in cases(&root) {
        let expected = case["expected"].as_str().map(str::to_owned);
        let got = replay(&root["tables"], case);
        if got != expected {
            wrong.push(format!(
                "{}: expected {expected:?}, got {got:?}",
                name(case)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn fixture_covers_rules_one_to_five() {
    let root = fixture();
    let all = cases(&root);
    assert!(all.len() >= 20, "{} cases", all.len());
    let mut rules = BTreeSet::new();
    let mut modes = BTreeSet::new();
    let mut names = BTreeSet::new();
    for case in all {
        let rule = case["rule"]
            .as_u64()
            .unwrap_or_else(|| panic!("{}: rule", name(case)));
        assert!((1..=5).contains(&rule), "{}: rule {rule}", name(case));
        rules.insert(rule);
        modes.insert(case["unresolved"].as_str().unwrap().to_owned());
        assert!(
            names.insert(name(case).to_owned()),
            "duplicate case {}",
            name(case)
        );
        assert!(case["expected"].is_null() || case["expected"].is_string());
    }
    assert_eq!(rules, BTreeSet::from([1, 2, 3, 4, 5]));
    assert_eq!(
        modes.len(),
        3,
        "hide, fallback and raw are all exercised: {modes:?}"
    );
}

#[test]
fn doc_page_lists_every_case_and_the_fixture() {
    let doc = std::fs::read_to_string(DOC).expect("presence-text.md exists");
    assert!(doc.contains("fixtures/discord/token-cases.json"));
    let root = fixture();
    for case in cases(&root) {
        let row = format!("| `{}` |", name(case));
        assert!(doc.contains(&row), "presence-text.md lacks the row {row}");
    }
}
