//! Blackbox UI test for Font > Kerning Voice…. The sheet:
//! - shows the numbers that `kern voice show` reports;
//! - sets them the way `kern voice set` does;
//! - refuses a number out of range;
//! - clears them with Reset, like `kern voice reset`.
//!
//! A voice fitted from the font's pairs kerned by hand is shown with its
//! fitted numbers. Opening the sheet does not set that voice: Set becomes
//! available only once a number differs from what is shown.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path, family: &str) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            family,
            "--template",
            "latin-basic",
        ],
    );
    dir.join(format!("{family}.designspace"))
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_kerning_voice_set_in_the_sheet_is_what_the_cli_shows() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo");

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_VOICE));
    steps.push(Step::ExpectValue(ids::VOICE_CAPITALS, "1".into()));
    steps.push(Step::ExpectValue(
        ids::VOICE_SOURCE,
        ids::voice_line(loveletter_font::VoiceSource::Plain),
    ));
    steps.push(Step::Set(ids::VOICE_CAPITALS, "9".into()));
    // Set becomes available once a number differs from what is shown. A
    // person waits for that before pressing it.
    steps.push(Step::ExpectEnabled(ids::VOICE_APPLY, true));
    steps.push(Step::Press(ids::VOICE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::VOICE_ERROR,
        "between 0 and 4".into(),
    ));
    steps.push(Step::Set(ids::VOICE_CAPITALS, "1.3".into()));
    steps.push(Step::Set(ids::VOICE_LOWERCASE, "0.5".into()));
    steps.push(Step::ExpectEnabled(ids::VOICE_APPLY, true));
    steps.push(Step::Press(ids::VOICE_APPLY));
    steps.push(Step::ExpectCli(
        &["kern", "voice", "show"],
        "/capitals",
        Value::from(1.3),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "voice", "show"],
        "/lowercase",
        Value::from(0.5),
    ));
    steps.extend(open(ids::MENU_KERN_VOICE));
    steps.push(Step::ExpectValue(ids::VOICE_CAPITALS, "1.3".into()));
    steps.push(Step::ExpectValue(
        ids::VOICE_SOURCE,
        ids::voice_line(loveletter_font::VoiceSource::Set),
    ));
    steps.push(Step::Press(ids::VOICE_RESET));
    steps.push(Step::ExpectCli(
        &["kern", "voice", "show"],
        "/capitals",
        Value::from(1.0),
    ));
    let scenario = Scenario {
        name: "kern_voice",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Set and Reset each made one undo step.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        cli_ok(Some(&ds), &["kern", "voice", "show"])["capitals"],
        1.3
    );
}

/// One pair kerned by hand is enough to fit a voice. The sheet shows the
/// fitted numbers, as `kern voice show` prints them. It offers Set only for a
/// number that differs, so opening the sheet never sets the fitted voice on
/// the font.
#[test]
fn a_fitted_voice_is_shown_as_the_cli_prints_it_and_looking_does_not_set_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["kern", "set", "T", "o", "-150"]);
    let voice = cli_ok(Some(&ds), &["kern", "voice", "show"]);
    assert_eq!(voice["source"], "fitted", "{voice}");
    let pairs = usize::try_from(voice["pairs"].as_u64().unwrap()).unwrap();
    let text = voice["text"].as_f64();
    let fitted = voice["capital_lower"].as_f64().unwrap();
    assert_ne!(fitted, 1.0, "the hand pair taught nothing: {voice}");

    let show: &[&str] = &["kern", "voice", "show"];
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_VOICE));
    steps.push(Step::ExpectValueFromCli(
        ids::VOICE_CAPITAL_LOWER,
        show,
        "/capital_lower",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::VOICE_CAPITALS,
        show,
        "/capitals",
    ));
    steps.push(Step::ExpectValue(
        ids::VOICE_SOURCE,
        ids::voice_line(loveletter_font::VoiceSource::Fitted { pairs, text }),
    ));
    // Nothing differs from what is shown, so there is nothing to set.
    steps.push(Step::ExpectEnabled(ids::VOICE_APPLY, false));
    steps.push(Step::Set(ids::VOICE_LOWERCASE, "0.5".into()));
    steps.push(Step::ExpectEnabled(ids::VOICE_APPLY, true));
    steps.push(Step::Set(ids::VOICE_LOWERCASE, "1".into()));
    steps.push(Step::ExpectEnabled(ids::VOICE_APPLY, false));
    steps.push(Step::Press(ids::VOICE_CANCEL));
    let scenario = Scenario {
        name: "kern_voice_fitted",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The voice is still fitted, not set.
    assert_eq!(cli_ok(Some(&ds), show), voice);
}

/// A pair that an agent kerned by hand waits for the person. The sheet names
/// the pair and the agent next to the voice. The voice has not learned from
/// the pair: it is still the measure's own voice, as `kern voice show`
/// reports. Teach the Voice makes the pair the person's, as `kern marks
/// --teach` does. The voice then learns from it exactly as from the person's
/// own correction, and nothing is left waiting.
#[test]
fn an_agents_hand_pair_waits_until_teach_the_voice_makes_it_yours() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(
        Some(&ds),
        &["--actor", "claude", "kern", "set", "T", "o", "-150"],
    );
    assert_eq!(
        cli_ok(Some(&ds), &["kern", "voice", "show"])["source"],
        "plain"
    );
    // The same correction, made by the person. The voice must learn the same
    // once the agent's pair is taught.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path(), "Demo");
    cli_ok(Some(&twin), &["glyph", "derive", "--all"]);
    cli_ok(Some(&twin), &["kern", "set", "T", "o", "-150"]);
    let taught = cli_ok(Some(&twin), &["kern", "voice", "show"]);
    let pairs = usize::try_from(taught["pairs"].as_u64().unwrap()).unwrap();
    let text = taught["text"].as_f64();

    let show: &[&str] = &["kern", "voice", "show"];
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_VOICE));
    steps.push(Step::ExpectValue(
        ids::VOICE_SOURCE,
        ids::voice_line(loveletter_font::VoiceSource::Plain),
    ));
    steps.push(Step::ExpectValueContains(ids::VOICE_MARKS, "claude".into()));
    steps.push(Step::ExpectValueContains(
        ids::VOICE_MARKS,
        "T\u{b7}o".into(),
    ));
    steps.push(Step::ExpectEnabled(ids::VOICE_TEACH, true));
    steps.push(Step::Press(ids::VOICE_TEACH));
    steps.push(Step::ExpectCli(
        &["kern", "marks"],
        "/kept_apart",
        Value::from(0),
    ));
    steps.push(Step::ExpectCli(show, "/source", Value::from("fitted")));
    steps.push(Step::ExpectCli(
        show,
        "/capital_lower",
        taught["capital_lower"].clone(),
    ));
    // The sheet shows what the CLI shows: the taught voice, its source, and
    // nothing left waiting.
    steps.push(Step::ExpectValueFromCli(
        ids::VOICE_CAPITAL_LOWER,
        show,
        "/capital_lower",
    ));
    steps.push(Step::ExpectValue(
        ids::VOICE_SOURCE,
        ids::voice_line(loveletter_font::VoiceSource::Fitted { pairs, text }),
    ));
    steps.push(Step::ExpectEnabled(ids::VOICE_TEACH, false));
    steps.push(Step::Press(ids::VOICE_CANCEL));
    let scenario = Scenario {
        name: "kern_voice_teach",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Teach the Voice made one undo step.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(cli_ok(Some(&ds), &["kern", "marks"])["kept_apart"], 1);
}
