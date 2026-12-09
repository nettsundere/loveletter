//! Blackbox UI test: Font > Add Code Ligatures adds the coding ligatures as
//! `font add-code-ligatures` does, and the grid shows them. In the font that
//! the CLI reads back, the ligatures keep the monospace grid.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn monospace_font(dir: &Path) -> PathBuf {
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
            "--monospace",
            "600",
        ],
    );
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    ds
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn add_code_ligatures_keeps_the_grid_and_matches_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let ds = monospace_font(dir.path());
    // What the action will add, read from a copy that the CLI changes in a dry run.
    let planned = cli_ok(Some(&ds), &["font", "add-code-ligatures", "--dry-run"]);
    let added = planned["added"].as_array().unwrap().len();

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_ADD_CODE_LIGATURES));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::code_ligatures_line(added, 0, &[]),
    ));
    // The grid holds them, the arrow among them, wherever its rows fall. The
    // test finds them by scrolling, not by where the reveal left the grid.
    steps.push(Step::ExpectInGrid(leak(ids::glyph_cell(
        "hyphen_greater.code",
    ))));
    steps.push(Step::ExpectInGrid(leak(ids::glyph_cell("ligature_spacer"))));
    // The CLI reads the same font: a code ligature that is one cell wide.
    steps.push(Step::ExpectCli(
        &["glyph", "show", "hyphen_greater.code"],
        "/glyph/ligature_kind",
        json!("code"),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "hyphen_greater.code"],
        "/glyph/advance",
        json!(600.0),
    ));
    steps.push(Step::ExpectCli(&["check"], "/problems", json!([])));
    let scenario = Scenario {
        name: "code_ligatures",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // One undo step takes them all away again.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let gone = loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", "hyphen_greater.code"]);
    assert!(gone.is_err(), "undone: {gone:?}");
}
