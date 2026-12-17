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
fn fixture_version_is_three() {
    assert_eq!(fixture()["version"], 3);
}

/// A string as the page shows it: a JSON string in code ticks, so spaces are visible.
fn quoted(text: &str) -> String {
    format!("`{}`", serde_json::to_string(text).unwrap())
}

/// The page row for one case: name, rule, rich presence, unresolved mode and other inputs,
/// expected.
fn doc_row(case: &Value) -> String {
    let rich: Vec<String> = case["richPresence"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| format!("`{k}`: {}", quoted(v.as_str().unwrap())))
        .collect();
    let mut others = Vec::new();
    for (key, label) in [
        ("steamFields", "steamFields"),
        ("format", "format"),
        ("fallbackText", "fallbackText"),
    ] {
        if let Some(v) = case.get(key).and_then(Value::as_str) {
            others.push(format!("{label} {}", quoted(v)));
        }
    }
    let mode = case["unresolved"].as_str().unwrap();
    let mode = if others.is_empty() {
        mode.to_owned()
    } else {
        format!("{mode} ({})", others.join("; "))
    };
    let expected = case["expected"].as_str().map_or("none".to_owned(), quoted);
    format!(
        "| `{}` | {} | {} | {mode} | {expected} |",
        name(case),
        case["rule"],
        rich.join(", ")
    )
}

#[test]
fn doc_case_rows_equal_the_fixture_cases() {
    let doc = std::fs::read_to_string(DOC).expect("presence-text.md exists");
    assert!(doc.contains("fixtures/discord/token-cases.json"));
    let (_, table) = doc.split_once("## The cases").expect("the cases section");
    // Every row of the table, with or without code ticks: all but the heading and its rule.
    let section = table.split("\n## ").next().unwrap_or(table);
    let rows: Vec<&str> = section
        .lines()
        .filter(|l| l.starts_with('|'))
        .skip(2)
        .collect();
    let root = fixture();
    let want: Vec<String> = cases(&root).iter().map(doc_row).collect();
    for row in &want {
        assert!(
            rows.contains(&row.as_str()),
            "presence-text.md lacks:\n{row}"
        );
    }
    let extra: Vec<&&str> = rows
        .iter()
        .filter(|r| !want.contains(&(**r).to_owned()))
        .collect();
    assert!(extra.is_empty(), "rows not in the fixture: {extra:?}");
    assert_eq!(rows.len(), want.len(), "duplicate or missing rows");
}
