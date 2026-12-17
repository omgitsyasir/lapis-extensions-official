//! `%...%` spans that are not keys stay literal; a token with empty text is unresolved.

use std::collections::BTreeMap;

use lapis_discord::presence::steam::{status_text, substitute_keys};
use lapis_discord::presence::UnresolvedToken;
use lapis_discord::{Localization, RunState, Settings};

fn rp(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn sub(text: &str, pairs: &[(&str, &str)]) -> Option<String> {
    substitute_keys(text, &rp(pairs))
}

#[test]
fn percent_span_that_is_not_a_key_is_literal() {
    assert_eq!(sub("50% of 100%", &[]).as_deref(), Some("50% of 100%"));
    assert_eq!(sub("100%% sure", &[]).as_deref(), Some("100% sure"));
    assert_eq!(sub("50% done", &[]).as_deref(), Some("50% done"));
    assert_eq!(sub("a%b", &[]).as_deref(), Some("a%b"));
    assert_eq!(sub("%", &[]).as_deref(), Some("%"));
}

#[test]
fn valid_key_span_still_substitutes() {
    let v = [("score", "7"), ("Map_2", "Dust")];
    assert_eq!(sub("%score% pts", &v).as_deref(), Some("7 pts"));
    assert_eq!(sub("%SCORE%/%map_2%", &v).as_deref(), Some("7/Dust"));
    assert_eq!(sub("%missing% pts", &v), None, "a valid missing key");
}

#[test]
fn closing_percent_may_open_the_next_span() {
    assert_eq!(
        sub("%a b%c%", &[("c", "C")]).as_deref(),
        Some("%a bC"),
        "the first % is literal, then %c% is a key"
    );
    assert_eq!(sub("%a b%c%", &[]), None, "%c% is a valid missing key");
    assert_eq!(
        sub("50% of %score%", &[("score", "9")]).as_deref(),
        Some("50% of 9")
    );
}

#[test]
fn non_ascii_text_around_percent_signs_is_kept() {
    let v = [("score", "7")];
    assert_eq!(
        sub("50% été %score% 100%", &v).as_deref(),
        Some("50% été 7 100%")
    );
    assert_eq!(
        sub("%été% 終%", &v).as_deref(),
        Some("%été% 終%"),
        "not a key"
    );
}

fn loc() -> Localization {
    Localization::new(
        [("#Blank", "   "), ("#Ok", "Fine")],
        Vec::<(&str, &str)>::new(),
    )
}

fn status(mode: UnresolvedToken, pairs: &[(&str, &str)]) -> Option<String> {
    let settings = Settings {
        unresolved_token: mode,
        fallback_text: "Playing".to_owned(),
        ..Settings::default()
    };
    let run = RunState {
        rich_presence: rp(pairs),
        ..RunState::default()
    };
    status_text(&settings, &run, &loc())
}

#[test]
fn empty_token_text_is_unresolved_hide() {
    assert_eq!(
        status(UnresolvedToken::Hide, &[("steam_display", "#Blank")]),
        None
    );
}

#[test]
fn empty_token_text_is_unresolved_fallback() {
    assert_eq!(
        status(UnresolvedToken::Fallback, &[("steam_display", "#Blank")]).as_deref(),
        Some("Playing")
    );
}

#[test]
fn empty_token_text_is_unresolved_raw() {
    assert_eq!(
        status(UnresolvedToken::Raw, &[("steam_display", "#Blank")]).as_deref(),
        Some("#Blank")
    );
}

#[test]
fn empty_plain_status_key_is_no_status_and_non_empty_token_unchanged() {
    assert_eq!(
        status(UnresolvedToken::Fallback, &[("status", "  ")]),
        None,
        "the plain status key path is unchanged"
    );
    assert_eq!(
        status(UnresolvedToken::Fallback, &[("steam_display", "#Ok")]).as_deref(),
        Some("Fine")
    );
}
