//! Blackbox UI test: Font > Marks… defines a mark the way `font mark set`
//! does. Glyph > Marks in Glyph… places the mark, moves it and removes it, the
//! way `glyph place-mark` and `glyph remove-mark` do. When an agent changes
//! the mark from the CLI, the sheet shows that change next. Every step is
//! checked against what the CLI reports for the same font.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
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
fn marks_are_defined_placed_and_followed_as_the_cli_does_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();

    // Define a drop from the Marks sheet.
    steps.extend(open(ids::MENU_FONT_MARKS));
    steps.push(Step::Set(ids::MARKS_NAME, "".into()));
    steps.push(Step::Press(ids::MARKS_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::MARKS_ERROR,
        "Name the mark".into(),
    ));
    steps.push(Step::Set(ids::MARKS_NAME, "drop".into()));
    steps.push(Step::Set(
        ids::MARKS_KIND,
        ids::mark_kind_caption("drop").into(),
    ));
    steps.push(Step::Set(ids::MARKS_PARAMS[0], "45".into()));
    steps.push(Step::Press(ids::MARKS_APPLY));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::mark_set_line("drop", &[]),
    ));
    steps.push(Step::ExpectCli(
        &["font", "mark", "list"],
        "/marks/0/shapes/0/r",
        json!(45.0),
    ));

    // Place it in i, then move it.
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "i".into()));
    steps.extend(open(ids::MENU_GLYPH_MARKS));
    steps.push(Step::Set(ids::PLACEMENTS_X, "250".into()));
    steps.push(Step::Set(ids::PLACEMENTS_Y, "640".into()));
    steps.push(Step::Press(ids::PLACEMENTS_PLACE));
    steps.push(Step::ExpectValue(
        ids::PLACEMENTS_LIST,
        ids::placement_item("drop", 250.0, 640.0, 1.0, 0.0),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "i"],
        "/glyph/components/0/base",
        json!("_mark.drop"),
    ));
    steps.push(Step::Set(ids::PLACEMENTS_X, "260".into()));
    steps.push(Step::Press(ids::PLACEMENTS_MOVE));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "i"],
        "/glyph/components/0/transform/4",
        json!(260.0),
    ));
    steps.push(Step::ExpectValue(
        ids::LAST_CHANGE_LABEL,
        ids::placement_line(ids::PlacementAction::Moved, "drop", "i"),
    ));
    steps.push(Step::Press(ids::PLACEMENTS_DONE));

    // An agent resizes the mark; the sheet shows the agent's value and the
    // glyph in which the mark is placed.
    steps.push(Step::Cli(&[
        "font",
        "mark",
        "set",
        "drop",
        "--shape",
        r#"{"kind":"drop","r":60}"#,
    ]));
    steps.extend(open(ids::MENU_FONT_MARKS));
    steps.push(Step::ExpectValue(ids::MARKS_PARAMS[0], "60".into()));
    steps.push(Step::ExpectValueContains(ids::MARKS_USED, "i".into()));
    steps.push(Step::Set(ids::MARKS_PARAMS[0], "50".into()));
    steps.push(Step::Press(ids::MARKS_APPLY));
    steps.push(Step::ExpectCli(
        &["font", "mark", "list"],
        "/marks/0/shapes/0/r",
        json!(50.0),
    ));
    // The agent undoes the person's change by naming it.
    steps.push(Step::CliUndoLatest);
    steps.push(Step::ExpectCli(
        &["font", "mark", "list"],
        "/marks/0/shapes/0/r",
        json!(60.0),
    ));

    // Remove it from i again.
    steps.extend(open(ids::MENU_GLYPH_MARKS));
    steps.push(Step::Press(ids::PLACEMENTS_REMOVE));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "i"],
        "/glyph/components",
        json!([]),
    ));
    steps.push(Step::ExpectEnabled(ids::PLACEMENTS_REMOVE, false));
    steps.push(Step::Press(ids::PLACEMENTS_DONE));

    run(&Scenario {
        name: "marks",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports the state that the app left.
    let list = cli_ok(Some(&ds), &["font", "mark", "list"]);
    assert_eq!(list["marks"][0]["placed_in"], json!([]));
}
