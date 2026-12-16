//! Steam rich presence: tokens, keys, unresolved modes, field filter and party.

use std::collections::BTreeMap;

use lapis_discord::presence::steam::{fields, party, resolve_token, status_text, MAX_DEPTH};
use lapis_discord::presence::{RunParty, SteamFields, UnresolvedToken};
use lapis_discord::{Localization, RunState, Settings};

fn rp(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn loc() -> Localization {
    Localization::new(
        [
            ("#Status_Ranked", "Ranked: %score% points"),
            ("#Status_Main", "{#Status_%GameMode%} on %map%"),
            ("#Status_Lobby", "In the lobby"),
            ("#Loop_A", "{#Loop_B}"),
            ("#Loop_B", "{#Loop_A}"),
            ("#Missing_Nested", "{#Nope}"),
        ],
        [
            ("#Status_Lobby", "English lobby"),
            ("#Only_English", "From English"),
        ],
    )
}

fn run_with(pairs: &[(&str, &str)]) -> RunState {
    RunState {
        rich_presence: rp(pairs),
        ..RunState::default()
    }
}

#[test]
fn tokens_keys_and_nested_segments() {
    let values = rp(&[("gamemode", "Ranked"), ("Score", "1200"), ("map", "Dust")]);
    let l = loc();
    assert_eq!(
        resolve_token("#status_ranked", &values, &l).as_deref(),
        Some("Ranked: 1200 points")
    );
    assert_eq!(
        resolve_token("#Status_Main", &values, &l).as_deref(),
        Some("Ranked: 1200 points on Dust")
    );
    assert_eq!(
        resolve_token("#Status_Lobby", &values, &l).as_deref(),
        Some("In the lobby")
    );
    assert_eq!(
        resolve_token("#ONLY_ENGLISH", &values, &l).as_deref(),
        Some("From English")
    );
}

#[test]
fn unresolved_cases() {
    let l = loc();
    let values = rp(&[("gamemode", "Casual"), ("map", "Dust")]);
    assert_eq!(resolve_token("#Nope", &values, &l), None, "missing token");
    assert_eq!(
        resolve_token("#Status_Ranked", &values, &l),
        None,
        "missing key"
    );
    assert_eq!(
        resolve_token("#Status_Main", &values, &l),
        None,
        "missing nested token"
    );
    assert_eq!(resolve_token("#Loop_A", &values, &l), None, "cycle");
    assert_eq!(resolve_token("#Missing_Nested", &values, &l), None);

    // A chain one deeper than the cap is unresolved; at the cap it resolves.
    let chain = |n: usize| {
        let mut entries: Vec<(String, String)> = (0..n)
            .map(|i| (format!("t{i}"), format!("{{#t{}}}", i + 1)))
            .collect();
        entries.push((format!("t{n}"), "end".to_owned()));
        Localization::new(entries, Vec::<(String, String)>::new())
    };
    assert_eq!(
        resolve_token("#t0", &values, &chain(MAX_DEPTH - 1)).as_deref(),
        Some("end")
    );
    assert_eq!(resolve_token("#t0", &values, &chain(MAX_DEPTH)), None);
}

#[test]
fn status_text_and_unresolved_modes() {
    let l = loc();
    let s = Settings::default();
    let lobby = run_with(&[("steam_display", "#Status_Lobby"), ("status", "ignored")]);
    assert_eq!(status_text(&s, &lobby, &l).as_deref(), Some("In the lobby"));
    let plain = run_with(&[("status", "Exploring")]);
    assert_eq!(status_text(&s, &plain, &l).as_deref(), Some("Exploring"));
    assert_eq!(status_text(&s, &run_with(&[]), &l), None);

    let bad = run_with(&[("steam_display", "#Nope")]);
    let mut s = Settings::default();
    assert_eq!(status_text(&s, &bad, &l).as_deref(), Some("In game"));
    s.unresolved_token = UnresolvedToken::Hide;
    assert_eq!(status_text(&s, &bad, &l), None);
    s.unresolved_token = UnresolvedToken::Raw;
    assert_eq!(status_text(&s, &bad, &l).as_deref(), Some("#Nope"));
    s.steam_fields = SteamFields::None;
    assert_eq!(status_text(&s, &plain, &l), None);
}

#[test]
fn field_filter_modes() {
    let l = loc();
    let r = run_with(&[
        ("steam_display", "#Status_Lobby"),
        ("score", "10"),
        ("steam_player_group", "abc"),
        ("map", "Dust"),
    ]);
    let mut s = Settings::default();
    assert!(fields(&s, &r, &l).is_empty(), "statusOnly");
    s.steam_fields = SteamFields::None;
    assert!(fields(&s, &r, &l).is_empty());
    s.steam_fields = SteamFields::Keys(
        ["score", "steam_player_group", "steam_display", "absent"]
            .map(String::from)
            .to_vec(),
    );
    let got = fields(&s, &r, &l);
    assert_eq!(
        got,
        rp(&[("score", "10"), ("steam_display", "In the lobby")])
    );
}

#[test]
fn party_rules() {
    let with = |party: Option<RunParty>, pairs: &[(&str, &str)]| RunState {
        party,
        rich_presence: rp(pairs),
        ..RunState::default()
    };
    let p = |size, max| Some(RunParty { size, max });
    assert_eq!(party(&with(p(Some(2), Some(4)), &[])), Some((2, 4)));
    assert_eq!(party(&with(p(Some(5), Some(4)), &[])), None);
    assert_eq!(party(&with(p(Some(0), Some(4)), &[])), None);
    assert_eq!(
        party(&with(p(None, Some(4)), &[("steam_player_group_size", "3")])),
        Some((3, 4))
    );
    assert_eq!(
        party(&with(p(None, None), &[("steam_player_group_size", "3")])),
        None
    );
    assert_eq!(
        party(&with(None, &[("steam_player_group_size", "3")])),
        None
    );
    assert_eq!(party(&with(p(Some(2), None), &[])), None);
}
