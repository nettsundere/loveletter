//! Blackbox UI test: before the letters join, the Join Letters sheet shows
//! how ready they are, as `font join readiness` does, and Convert to
//! Cursive is `font join convert`.
//!
//! This scenario stood in `join_letters` until 2026-11-13 (see
//! `join_family` for why it moved).
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn, so that its letters have strokes to join.
/// It is built once per CLI build and then copied. Many join scenarios start
/// from this same font, some twice, and drawing every glyph takes seconds.
fn new_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[&["glyph", "derive", "--all"]])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The last-change line that Join Letters shows for the reply of
/// `font join on`. The line gives how many letters join, the capitals
/// that were kept apart because a word was misread, and the number of
/// forms kept as drawn by hand. The CLI and the app read the same words,
/// and the second one reuses the readings of the first.
fn joined_line_of(joined: &Value) -> String {
    let letters = joined["letters"].as_array().unwrap().len();
    let misread: Vec<&str> = joined["capitals"]["words"]
        .as_array()
        .map(|words| {
            words
                .iter()
                .filter(|w| w["verdict"] == "misread_joined")
                .filter_map(|w| w["capital"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let apart: Vec<(String, String)> = joined["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| misread.contains(&s["glyph"].as_str().unwrap_or_default()))
        .map(|s| {
            (
                s["glyph"].as_str().unwrap().to_owned(),
                s["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let kept_by_hand = joined["kept_by_hand"].as_array().map_or(0, Vec::len);
    ids::joined_apart_line(true, letters, &apart, kept_by_hand)
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

/// Before the letters join, the sheet scores the font as
/// `font join readiness` does. The stroke ends of a print hand do not
/// connect, and the sheet lists which ones and why. Convert to Cursive is
/// `font join convert`: one undo step, and the score rises as the CLI's
/// does. Join then joins the converted letters as `font join on` does. It
/// names any capital that was kept apart because a word was misread.
#[test]
fn join_letters_scores_readiness_and_converts_first() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let before = cli_ok(Some(&ds), &["font", "join", "readiness"]);
    // The same font, converted and joined by the CLI: what the sheet must
    // show and what the app must write.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let converted = cli_ok(Some(&twin), &["font", "join", "convert"]);
    let after = converted["after"].clone();
    let joined = cli_ok(Some(&twin), &["font", "join", "on"]);
    let shaped = cli_ok(Some(&twin), &["shape", "minimum"])["glyphs"].clone();

    let score = |r: &Value| {
        ids::readiness_line(
            r["ends_ready"].as_u64().unwrap() as usize,
            r["ends"].as_u64().unwrap() as usize,
            r["score"].as_f64().unwrap(),
        )
    };
    let letters = |r: &Value| {
        let ends: Vec<(String, String)> = r["not_ready"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                (
                    n["letter"].as_str().unwrap().to_owned(),
                    n["reason"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        ids::not_ready_lines(&ends, 8)
    };
    let steps = vec![
        // Cancel leaves the letters as they are and the font unjoined.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectPresent(ids::JOIN_READINESS_SHEET),
        Step::Press(ids::JOIN_READINESS_CANCEL),
        Step::ExpectGone(ids::JOIN_READINESS_SHEET),
        Step::ExpectCli(
            &["font", "join", "readiness"],
            "/score",
            before["score"].clone(),
        ),
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectValue(ids::JOIN_READINESS_SCORE, score(&before)),
        Step::ExpectValue(
            ids::JOIN_READINESS_PREDICTION,
            ids::readiness_prediction_line(before["prediction"]["quality"].as_str().unwrap()),
        ),
        Step::ExpectValue(ids::JOIN_READINESS_LETTERS, letters(&before)),
        // Convert: the letters are redrawn, and the sheet scores them again.
        Step::Press(ids::JOIN_READINESS_CONVERT),
        Step::ExpectValue(ids::JOIN_READINESS_SCORE, score(&after)),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::converted_line(
                converted["redrawn"].as_array().unwrap().len(),
                before["score"].as_f64().unwrap(),
                after["score"].as_f64().unwrap(),
            ),
        ),
        Step::ExpectCli(
            &["font", "join", "readiness"],
            "/score",
            after["score"].clone(),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
        // Join: the converted letters join as the CLI joined them.
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, joined_line_of(&joined)),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(&["shape", "minimum"], "/glyphs", shaped),
    ];
    let scenario = Scenario {
        name: "join_readiness",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Convert and join were one change each, as the CLI's are.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert_eq!(summaries.first(), Some(&"join letters"), "{history}");
    assert!(
        summaries.contains(&"redraw the letters from the cursive skeletons"),
        "{history}"
    );
}
