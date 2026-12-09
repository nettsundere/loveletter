//! Blackbox UI test: Undo names the change that it takes back, and follows the
//! history when a change by an agent arrives. It takes back exactly that
//! change, never an older one that it did not show. The refusal when a change
//! lands between naming and pressing cannot be timed from outside. The CLI
//! e2e test `undo_takes_back_only_the_change_it_names` covers it, through the
//! same session code that the menu calls.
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

/// The caption of the menu item can be read on macOS. On GTK, by the convention
/// of this project, the accessible name is the id of the control.
fn undo_reads(caption: &str) -> Step {
    Step::OnlyOn(
        Platform::MacOs,
        Box::new(Step::ExpectValue(ids::MENU_UNDO, caption.into())),
    )
}

#[test]
fn undo_names_the_change_and_takes_back_only_that_one() {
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

    let scenario = Scenario {
        name: "undo_names",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n, n, 0, 0)),
            Step::Cli(&["glyph", "new", "snowman", "--advance", "700"]),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 1, n + 1, 0, 0)),
            undo_reads(&ids::undo_caption(Some("add glyph snowman"))),
            // A change by another agent arrives, and the menu now names it.
            Step::Cli(&[
                "--actor",
                "designer",
                "glyph",
                "new",
                "comet",
                "--advance",
                "600",
            ]),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 2, n + 2, 0, 0)),
            undo_reads(&ids::undo_caption(Some("add glyph comet"))),
            // Undo takes back the change that it names, and only that one.
            open_menu_on_linux(),
            Step::Press(ids::MENU_UNDO),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 1, n + 1, 0, 0)),
            undo_reads(&ids::undo_caption(Some("add glyph snowman"))),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees the same: the comet is undone, and the snowman is still there.
    let history = cli_ok(Some(&ds), &["history"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries[0]["summary"], "add glyph comet", "{history}");
    assert_eq!(entries[0]["applied"], false);
    assert_eq!(entries[1]["summary"], "add glyph snowman");
    assert_eq!(entries[1]["applied"], true);
    assert!(cli_ok(Some(&ds), &["glyph", "show", "snowman"])["glyph"].is_object());
}
