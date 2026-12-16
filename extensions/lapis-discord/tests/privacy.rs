//! The privacy level in effect.
// Tests change one setting at a time from the defaults.
#![allow(clippy::field_reassign_with_default)]

mod support;

use lapis_discord::presence::{effective_privacy, Rule, RuleMatch};
use lapis_discord::{Privacy, Settings};
use support::{facts, run};

fn rule(matcher: RuleMatch, privacy: Privacy) -> Rule {
    Rule { matcher, privacy }
}

#[test]
fn defaults_show_everything() {
    assert_eq!(
        effective_privacy(&Settings::default(), &facts(), &run()),
        Privacy::Full
    );
}

#[test]
fn each_off_trigger() {
    let (f, r) = (facts(), run());
    let off =
        |s: &Settings, r: &lapis_discord::RunState| effective_privacy(s, &f, r) == Privacy::Off;

    let mut s = Settings::default();
    s.enabled = false;
    assert!(off(&s, &r));

    let mut private = r.clone();
    private.attributes.play_privately = true;
    assert!(off(&Settings::default(), &private));

    let mut hud = r.clone();
    hud.attributes.hud_hidden = true;
    assert!(off(&Settings::default(), &hud));

    let mut unfocused = r.clone();
    unfocused.focused = Some(false);
    assert!(!off(&Settings::default(), &unfocused));
    let mut s = Settings::default();
    s.hide_when_unfocused = true;
    assert!(off(&s, &unfocused));
    assert!(!off(&s, &r));

    let mut idle = r.clone();
    idle.idle_seconds = 9 * 60;
    let mut s = Settings::default();
    s.hide_after_idle_minutes = Some(10);
    assert!(!off(&s, &idle));
    idle.idle_seconds = 10 * 60;
    assert!(off(&s, &idle));
}

#[test]
fn nsfw_hides_only_when_the_switch_is_on() {
    let mut f = facts();
    f.tags.push("  Adult ".to_owned());
    let r = run();
    assert_eq!(
        effective_privacy(&Settings::default(), &f, &r),
        Privacy::Full
    );
    let mut s = Settings::default();
    s.hide_nsfw = true;
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Off);
    f.tags = vec!["NSFW".to_owned()];
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Off);
    f.tags = vec!["nsfw-ish".to_owned()];
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Full);
}

#[test]
fn the_most_private_matching_rule_wins() {
    let (f, r) = (facts(), run());
    let mut s = Settings::default();
    s.rules = vec![
        rule(RuleMatch::Tag("metroidvania".to_owned()), Privacy::GameOnly),
        rule(
            RuleMatch::Collection("Favorites".to_owned()),
            Privacy::Generic,
        ),
        rule(RuleMatch::Tag("Shooter".to_owned()), Privacy::Off),
    ];
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Generic);

    s.rules = vec![rule(
        RuleMatch::Collection("favorites".to_owned()),
        Privacy::Off,
    )];
    assert_eq!(
        effective_privacy(&s, &f, &r),
        Privacy::Full,
        "collections match exactly"
    );

    s.rules = vec![rule(
        RuleMatch::Tag("METROIDVANIA".to_owned()),
        Privacy::GameOnly,
    )];
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::GameOnly);

    s.privacy = Privacy::Generic;
    assert_eq!(
        effective_privacy(&s, &f, &r),
        Privacy::Generic,
        "a rule never shows more"
    );
}

#[test]
fn tags_match_with_unicode_lowercase() {
    let mut f = facts();
    f.tags = vec!["ÉPOUVANTE".to_owned()];
    let mut s = Settings::default();
    s.rules = vec![rule(
        RuleMatch::Tag("épouvante".to_owned()),
        Privacy::Generic,
    )];
    assert_eq!(effective_privacy(&s, &f, &run()), Privacy::Generic);
}

#[test]
fn unknown_focus_never_hides() {
    let f = facts();
    assert_eq!(lapis_discord::RunState::default().focused, None);
    let mut s = Settings::default();
    s.hide_when_unfocused = true;
    let mut r = run();
    r.focused = None;
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Full);
    r.focused = Some(true);
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Full);
    r.focused = Some(false);
    assert_eq!(effective_privacy(&s, &f, &r), Privacy::Off);
}
