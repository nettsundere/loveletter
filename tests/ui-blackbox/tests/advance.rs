//! Blackbox UI test: Glyph > Advance… sets the advance of the glyph named in
//! the field, as `glyph set-advance` does. It shows the current advance
//! first, and refuses a width that is not a number.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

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
    dir.join("Demo.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_advance_sheet_sets_what_glyph_set_advance_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let advance = |ds: &Path| cli_ok(Some(ds), &["glyph", "show", "a"])["glyph"]["advance"].clone();
    // The sheet opens with the advance that the CLI reports, whatever
    // advance the template gives `a`.
    let before = advance(&ds);
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    steps.extend(open(ids::MENU_GLYPH_ADVANCE));
    steps.push(Step::ExpectValue(
        ids::ADVANCE_WIDTH,
        before.as_f64().unwrap().to_string(),
    ));
    steps.push(Step::Press(ids::ADVANCE_CANCEL));
    steps.extend(open(ids::MENU_GLYPH_ADVANCE));
    steps.push(Step::Set(ids::ADVANCE_WIDTH, "wide".into()));
    steps.push(Step::Press(ids::ADVANCE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::ADVANCE_ERROR,
        "as a number".into(),
    ));
    steps.push(Step::Set(ids::ADVANCE_WIDTH, "620".into()));
    steps.push(Step::Press(ids::ADVANCE_APPLY));
    steps.push(Step::Cli(&["glyph", "show", "a"]));
    steps.extend(open(ids::MENU_GLYPH_ADVANCE));
    steps.push(Step::ExpectValue(ids::ADVANCE_WIDTH, "620".into()));
    steps.push(Step::Press(ids::ADVANCE_CANCEL));
    let scenario = Scenario {
        name: "advance",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(advance(&ds), 620.0);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(advance(&ds), before);
}
