//! Blackbox UI test: Font > Join Letters on a joined font with a form that
//! a person edited by hand.
//!
//! The app asks before it sets the letters apart, because before this
//! question the only way to draw that form again was Set Apart, then Join.
//! Cancel leaves the font as it was. Draw Again does what
//! `font join on --redraw` does: the join engine draws the form again, and
//! the hand-edit mark goes away with the edit. For a font with no
//! hand-edited form, the app does not ask.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn and its letters joined.
fn joined_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["font", "join", "on", "--force"]);
    ds
}

/// A fix by hand to a joined form, made the way an agent or the editor
/// makes one. The new strokes mark the form as the person's. Returns the
/// strokes as `glyph show` then reports them.
fn edit_form_by_hand(ds: &Path, form: &str) -> Value {
    cli_ok(
        Some(ds),
        &[
            "glyph",
            "set-skeleton",
            form,
            "--strokes",
            r#"[{"id":"tail","role":"stem","skeleton":"M 60 0 L 300 420"}]"#,
        ],
    );
    cli_ok(Some(ds), &["glyph", "show", form])["glyph"]["strokes"].clone()
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn join_letters_asks_about_a_form_edited_by_hand_and_draw_again_is_redraw() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let drawn = cli_ok(Some(&ds), &["glyph", "show", "s.join_out"])["glyph"]["strokes"].clone();
    let by_hand = edit_form_by_hand(&ds, "s.join_out");
    assert_ne!(by_hand, drawn);
    // A copy of the font, made the same way and drawn again by the CLI. It
    // shows what Draw Again must write and report.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = joined_font(twin_dir.path());
    edit_form_by_hand(&twin, "s.join_out");
    let redrawn = cli_ok(Some(&twin), &["font", "join", "on", "--redraw"]);
    assert_eq!(redrawn["kept_by_hand"], json!([]), "{redrawn}");
    let letters = redrawn["letters"].as_array().unwrap().len();
    // The letters that the CLI left apart on the copy, and why (for example
    // a capital whose join a reader would misread, if there is one). The app
    // must report the same for its own run.
    let apart: Vec<(String, String)> = redrawn["skipped"]
        .as_array()
        .map(|s| {
            s.iter()
                .map(|s| {
                    (
                        s["glyph"].as_str().unwrap().to_owned(),
                        s["reason"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let twin_form = cli_ok(Some(&twin), &["glyph", "show", "s.join_out"])["glyph"].clone();
    assert_eq!(twin_form["join_form_by_hand"], Value::Null, "{twin_form}");

    // The app scores and reviews a font that it has just opened. The status
    // line settles on the score, as the CLI words it, when that work is over.
    let score = cli_ok(Some(&ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();
    let steps = vec![
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        // The first press waits for the app to be idle. On a loaded machine
        // the app answered the menu more than a minute after the press while
        // it was still at that work, and the step that waits a minute for
        // the alert failed (twice in four runs of the whole suite).
        Step::AwaitValue(ids::SCORE_LABEL, score),
        // Join Letters asks first. Cancel leaves the form as the person drew
        // it, and leaves the letters joined.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectPresent(ids::JOIN_HAND_ALERT),
        Step::Press(ids::JOIN_HAND_CANCEL),
        Step::ExpectGone(ids::JOIN_HAND_ALERT),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(
            &["glyph", "show", "s.join_out"],
            "/glyph/strokes",
            by_hand.clone(),
        ),
        // When asked again, Draw Again draws every form again, including the
        // person's.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectPresent(ids::JOIN_HAND_ALERT),
        Step::Press(ids::JOIN_HAND_DRAW_AGAIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::joined_apart_line(true, letters, &apart, 0),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(
            &["glyph", "show", "s.join_out"],
            "/glyph/strokes",
            twin_form["strokes"].clone(),
        ),
        Step::ExpectCli(
            &["glyph", "show", "s.join_out"],
            "/glyph/join_form_by_hand",
            Value::Null,
        ),
        // With no form edited by hand, Join Letters sets the letters apart
        // without asking, as before.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::joined_line(false, letters)),
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
    ];
    let scenario = Scenario {
        name: "join_hand_forms",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The app wrote what `font join on --redraw` writes: the engine's form,
    // drawn as it was before the edit. Undo brings the hand form back,
    // because the redraw was one change.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert_eq!(
        summaries.first(),
        Some(&"stop joining letters"),
        "{history}"
    );
    assert_eq!(summaries.get(1), Some(&"join letters"), "{history}");
    assert_eq!(twin_form["strokes"], drawn, "drawn as the engine drew it");
}
