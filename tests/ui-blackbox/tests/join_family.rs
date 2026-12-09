//! Blackbox UI test: Font > Join Letters in a family. Pressed in one style,
//! it joins every style, each from its own letters, as `font join on` does,
//! and Undo takes the join out of every style that it reached.
//!
//! These scenarios stood in `join_letters` until 2026-11-13. The seven
//! scenarios of that file took turns for about 1,000 s in a loaded
//! container, past the 900 s that a file may run, and the run ended the
//! file twice. A file of its own runs beside the others.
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

/// Join Letters in a family joins every style. Edit > Undo takes the join
/// back out of every style that it reached, as `undo` does. Each style is
/// restored from its own record: Bold is not joined again but put back as
/// it was. The last-change line names the styles that the undo stepped,
/// as `undo` lists them in its reply. Redo joins them again. What the app
/// shows of each style equals what the CLI reads.
#[test]
fn undoing_a_family_join_takes_it_out_of_every_style() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(
        Some(&ds),
        &["font", "add-style", "Bold", "--weight", "keep"],
    );
    let bold = &["--in-style", "Bold", "font", "info"];
    let steps = vec![
        Step::ExpectCli(bold, "/joined", json!(false)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(bold, "/joined", json!(true)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        // The last-change line also names the styles that the undo stepped,
        // as `undo` lists them in `styles`.
        Step::ExpectLastChangeFromHistory,
        Step::ExpectValueContains(
            ids::LAST_CHANGE_LABEL,
            ids::stepped_in_styles_line(true, &["Bold".to_owned()], &[]),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
        Step::ExpectCli(bold, "/joined", json!(false)),
        Step::ExpectCli(
            &["--in-style", "Bold", "history", "--limit", "1"],
            "/entries/0/applied",
            json!(false),
        ),
        open_menu_on_linux(),
        Step::Press(ids::MENU_REDO),
        Step::ExpectLastChangeFromHistory,
        Step::ExpectValueContains(
            ids::LAST_CHANGE_LABEL,
            ids::stepped_in_styles_line(false, &["Bold".to_owned()], &[]),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(bold, "/joined", json!(true)),
    ];
    let scenario = Scenario {
        name: "join_letters_family_undo",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}

/// A family of Regular and Bold, in which Bold has its own drawing of o
/// (a diamond, set in Bold only).
fn new_family(dir: &Path) -> PathBuf {
    let ds = new_font(dir);
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);
    cli_ok(
        Some(&ds),
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "set-skeleton",
            "o",
            "--strokes",
            r#"[{"id":"bowl","role":"bowl","skeleton":"M 100 250 L 300 460 L 520 250 L 300 40 Z"}]"#,
        ],
    );
    ds
}

/// The skeleton of a glyph's first stroke in a style.
fn first_stroke(ds: &Path, style: &str, glyph: &str) -> Value {
    cli_ok(Some(ds), &["--in-style", style, "glyph", "show", glyph])["glyph"]["strokes"][0]
        ["skeleton"]
        .clone()
}

#[test]
fn join_letters_in_one_style_joins_the_family_each_from_its_own_letters() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_family(dir.path());
    // The twin family, joined from Bold by the CLI: what the menu must
    // write in each style.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_family(twin_dir.path());
    let joined = cli_ok(
        Some(&twin),
        &["--in-style", "Bold", "font", "join", "on", "--force"],
    );
    let regular_form = first_stroke(&twin, "Regular", "o.join_out");
    let bold_form = first_stroke(&twin, "Bold", "o.join_out");
    // Each style's o form is drawn from its own o, never from Bold's.
    assert_ne!(regular_form, bold_form);

    let steps = vec![
        Step::Set(ids::STYLE_POPUP, "Bold".into()),
        Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()),
        // Join Letters in Bold joins the family, and the line reports it.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, joined_line_of(&joined)),
        Step::ExpectValueContains(
            ids::LAST_CHANGE_LABEL,
            ids::carried_line(&["Regular".to_owned()], &[]),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(
            &["glyph", "show", "o.join_out"],
            "/glyph/strokes/0/skeleton",
            regular_form.clone(),
        ),
        Step::ExpectCli(
            &["--in-style", "Bold", "glyph", "show", "o.join_out"],
            "/glyph/strokes/0/skeleton",
            bold_form.clone(),
        ),
        // With the scope set to this style only, Bold stops joining and
        // Regular still joins.
        Step::Press(ids::STYLE_ONLY),
        Step::ExpectValue(ids::EDIT_SCOPE, ids::edit_scope_line("Bold")),
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValueContains(ids::LAST_CHANGE_LABEL, ids::only_line("Bold")),
        Step::ExpectCli(
            &["--in-style", "Bold", "font", "info"],
            "/joined",
            json!(false),
        ),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        // Back to all styles, so the scope does not outlive the run.
        Step::Press(ids::STYLE_ONLY),
        Step::ExpectValue(ids::EDIT_SCOPE, String::new()),
    ];
    let scenario = Scenario {
        name: "join_letters_family",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the app left is what the CLI reports: Regular joined with its
    // own forms, as the twin's, and Bold no longer joined.
    assert_eq!(first_stroke(&ds, "Regular", "o.join_out"), regular_form);
    assert_eq!(cli_ok(Some(&ds), &["font", "info"])["joined"], json!(true));
    assert_eq!(
        cli_ok(Some(&ds), &["--in-style", "Bold", "font", "info"])["joined"],
        json!(false)
    );
}
