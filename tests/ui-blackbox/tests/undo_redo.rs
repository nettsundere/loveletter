//! Blackbox UI test: Undo and Redo in the app move through the same history
//! that the CLI writes, from the menu and from the keyboard.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// GNOME keeps Undo and Redo in the primary menu; macOS has them in the menu bar.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn undo_and_redo_walk_the_history_the_cli_wrote() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;
    let template = ids::status_line(n, n, 0, 0);
    let one_more = ids::status_line(n + 1, n + 1, 0, 0);

    let scenario = Scenario {
        name: "undo_redo",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectValue(ids::STATUS_LABEL, template.clone()),
            Step::Cli(&["glyph", "new", "snowman", "--advance", "700"]),
            Step::ExpectValue(ids::STATUS_LABEL, one_more.clone()),
            open_menu_on_linux(),
            Step::Press(ids::MENU_UNDO),
            Step::ExpectValue(ids::STATUS_LABEL, template.clone()),
            open_menu_on_linux(),
            Step::Press(ids::MENU_REDO),
            Step::ExpectValue(ids::STATUS_LABEL, one_more),
            Step::Key("primary+z"),
            Step::ExpectValue(ids::STATUS_LABEL, template),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the same position in the history: one entry, undone.
    let history = cli_ok(Some(&ds), &["history", "--limit", "5"]);
    assert_eq!(history["cursor"], 0);
    assert_eq!(history["entries"].as_array().unwrap().len(), 1);
    assert_eq!(history["entries"][0]["summary"], "add glyph snowman");
    assert_eq!(cli_ok(Some(&ds), &["font", "info"])["counts"]["total"], n);
}

/// Two presses of Undo, one right after the other, take back two changes,
/// and two presses of Redo bring both back. On Windows an undo is made off
/// the window's thread; a press that comes while the step before it is on
/// its way waits for that step and is never lost (2026-12-01: the second
/// Undo was dropped, and Redo was still grey right after an Undo).
#[test]
fn undo_and_redo_pressed_one_right_after_the_other_each_take_a_step() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;
    let template = ids::status_line(n, n, 0, 0);
    let two_more = ids::status_line(n + 2, n + 2, 0, 0);

    let scenario = Scenario {
        name: "undo_redo_quickly",
        font: Some(ds.clone()),
        steps: vec![
            Step::Cli(&["glyph", "new", "snowman", "--advance", "700"]),
            Step::Cli(&["glyph", "new", "comet", "--advance", "600"]),
            Step::ExpectValue(ids::STATUS_LABEL, two_more.clone()),
            Step::Key("primary+z"),
            Step::Key("primary+z"),
            Step::ExpectCli(&["history"], "/cursor", serde_json::json!(0)),
            Step::ExpectValue(ids::STATUS_LABEL, template),
            open_menu_on_linux(),
            Step::Press(ids::MENU_REDO),
            open_menu_on_linux(),
            Step::Press(ids::MENU_REDO),
            Step::ExpectCli(&["history"], "/cursor", serde_json::json!(2)),
            Step::ExpectValue(ids::STATUS_LABEL, two_more),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
