//! Which live run is shown (pure state, no wire).

use std::collections::BTreeMap;

use lapis_discord::contract::events::ServiceEvent;
use lapis_discord::contract::game::GameDto;
use lapis_discord::service::state::State;
use lapis_discord::HostParams;

fn started(game: &str, run: &str, at: u64) -> ServiceEvent {
    ServiceEvent::RunStarted {
        game_id: game.into(),
        run_id: run.into(),
        pids: vec![1],
        started_at_ms: at,
        attributes: BTreeMap::new(),
    }
}

fn ended(game: &str, run: &str) -> ServiceEvent {
    ServiceEvent::RunEnded {
        game_id: game.into(),
        run_id: run.into(),
        ended_at_ms: Some(0),
        session_seconds: Some(0),
    }
}

fn known(state: &mut State, game: &str) {
    let dto = GameDto {
        game_id: game.into(),
        title: game.to_uppercase(),
        ..GameDto::default()
    };
    state.set_game(game, dto);
}

fn shown(state: &State) -> Option<&str> {
    state.select().map(|run| run.run_id.as_str())
}

fn state() -> State {
    State::new(serde_json::Map::new(), HostParams::default())
}

#[test]
fn latest_started_run_is_shown() {
    let mut s = state();
    let fx = s.apply(started("a", "ra", 100));
    assert_eq!(fx.fetch, ["a"]);
    s.apply(started("b", "rb", 300));
    s.apply(started("c", "rc", 200));
    for game in ["a", "b", "c"] {
        known(&mut s, game);
    }
    assert_eq!(shown(&s), Some("rb"));
}

#[test]
fn ties_go_to_the_later_arrival() {
    let mut s = state();
    s.apply(started("a", "ra", 100));
    s.apply(started("b", "rb", 100));
    known(&mut s, "b");
    known(&mut s, "a");
    assert_eq!(shown(&s), Some("rb"));
}

#[test]
fn a_run_without_facts_does_not_replace_the_shown_run() {
    let mut s = state();
    s.apply(started("a", "ra", 100));
    known(&mut s, "a");
    let fx = s.apply(started("b", "rb", 200));
    assert_eq!(fx.fetch, ["b"]);
    assert_eq!(shown(&s), Some("ra"));
    known(&mut s, "b");
    assert_eq!(shown(&s), Some("rb"));
    // A second run of a known game needs no fetch.
    assert!(s.apply(started("b", "rb2", 50)).fetch.is_empty());
}

#[test]
fn ending_the_shown_run_falls_back_to_the_next() {
    let mut s = state();
    s.apply(started("a", "ra", 100));
    s.apply(started("b", "rb", 200));
    known(&mut s, "a");
    known(&mut s, "b");
    s.apply(ended("b", "rb"));
    assert_eq!(shown(&s), Some("ra"));
    assert!(
        !s.games.contains_key("b"),
        "a game without a live run is dropped"
    );
    s.apply(ended("a", "ra"));
    assert_eq!(shown(&s), None);
    assert!(s.runs.is_empty());
}

#[test]
fn a_not_found_game_is_skipped() {
    let mut s = state();
    s.apply(started("a", "ra", 100));
    s.apply(started("b", "rb", 200));
    known(&mut s, "a");
    known(&mut s, "b");
    s.games.get_mut("b").unwrap().not_found = true;
    assert_eq!(shown(&s), Some("ra"));
    s.text_call_refused = true;
    assert_eq!(
        shown(&s),
        Some("ra"),
        "a refused getPresenceText alone hides nothing"
    );
    s.game_call_refused = true;
    assert_eq!(shown(&s), None, "a refused getGame shows nothing for runs");
}

#[test]
fn events_of_an_unknown_run_are_ignored() {
    let mut s = state();
    s.apply(started("a", "ra", 100));
    known(&mut s, "a");
    let before = s.clone();
    s.apply(ServiceEvent::RichPresence {
        game_id: "a".into(),
        run_id: "other".into(),
        platform: Some("steam".into()),
        status: Some("x".into()),
        fields: BTreeMap::new(),
    });
    s.apply(ServiceEvent::RunPidsChanged {
        game_id: "a".into(),
        run_id: "other".into(),
        pids: vec![9],
    });
    s.apply(ended("a", "other"));
    assert_eq!(s.runs, before.runs);
    assert!(s
        .apply(ServiceEvent::GameChanged {
            game_id: "zzz".into()
        })
        .fetch
        .is_empty());
}
