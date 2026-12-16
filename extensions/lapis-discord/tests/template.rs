//! Line templates.

use std::collections::BTreeMap;

use lapis_discord::presence::template::{format_playtime, format_session, render, tidy, Vars};
use lapis_discord::presence::Achievements;

fn vars() -> Vars {
    Vars {
        title: Some("Celeste".to_owned()),
        status: Some("Chapter 3".to_owned()),
        fields: BTreeMap::from([("deaths".to_owned(), "412".to_owned())]),
        achievements: Some(Achievements {
            unlocked: 12,
            total: 40,
        }),
        playtime_seconds: Some(34 * 3600 + 59),
        session_seconds: Some(3600 + 5 * 60 + 30),
        platform: Some("Steam".to_owned()),
        device: Some("Deck".to_owned()),
    }
}

#[test]
fn every_variable() {
    let v = vars();
    assert_eq!(render("{title}", &v), "Celeste");
    assert_eq!(render("{status}", &v), "Chapter 3");
    assert_eq!(render("Deaths: {field:deaths}", &v), "Deaths: 412");
    assert_eq!(render("{achievements}", &v), "12/40");
    assert_eq!(render("{playtime}", &v), "34 h");
    assert_eq!(render("{session}", &v), "1 h 05 min");
    assert_eq!(render("{platform} on {device}", &v), "Steam on Deck");
}

#[test]
fn durations() {
    assert_eq!(format_playtime(45 * 60 + 10), "45 min");
    assert_eq!(format_playtime(3600), "1 h");
    assert_eq!(format_session(5 * 60), "5 min");
    assert_eq!(format_session(2 * 3600), "2 h 00 min");
}

#[test]
fn escapes_and_unknown_variables() {
    let v = vars();
    assert_eq!(render("{{title}}", &v), "{title}");
    assert_eq!(render("a }} b {{", &v), "a } b {");
    assert_eq!(render("{nope} {title}", &v), "{nope} Celeste");
    assert_eq!(render("open {title", &v), "open {title");
}

#[test]
fn empty_values_collapse() {
    let v = Vars {
        title: Some("Celeste".to_owned()),
        ..Vars::default()
    };
    assert_eq!(render("{title} · {status}", &v), "Celeste");
    assert_eq!(render("{status} - {title}", &v), "Celeste");
    assert_eq!(render("{title}  |  {field:x} | {device}", &v), "Celeste");
    assert_eq!(
        render("{title} · {status} · {title}", &v),
        "Celeste · Celeste"
    );
    assert_eq!(render("{status}", &v), "");
    assert_eq!(tidy("  a   b  "), "a b");
}
