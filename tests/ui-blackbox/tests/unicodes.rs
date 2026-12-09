//! Blackbox UI test: Glyph > Unicode… sets the code points the way
//! `glyph set-unicodes` does, and shows the current ones first. It refuses a
//! typo and names it, instead of dropping it. A dropped entry once could
//! clear a glyph's code points without any message.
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
fn the_unicode_sheet_sets_code_points_and_refuses_a_typo() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    steps.extend(open(ids::MENU_GLYPH_UNICODES));
    steps.push(Step::ExpectValue(ids::UNICODES_FIELD, "U+0061".into()));
    steps.push(Step::Press(ids::UNICODES_CANCEL));
    steps.extend(open(ids::MENU_GLYPH_UNICODES));
    steps.push(Step::Set(ids::UNICODES_FIELD, "U+0061, abc".into()));
    steps.push(Step::Press(ids::UNICODES_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::UNICODES_ERROR,
        "`abc` is not a single character".into(),
    ));
    steps.push(Step::Set(ids::UNICODES_FIELD, "U+0061, U+0251".into()));
    steps.push(Step::Press(ids::UNICODES_APPLY));
    steps.push(Step::Cli(&["glyph", "show", "a"]));
    steps.extend(open(ids::MENU_GLYPH_UNICODES));
    steps.push(Step::ExpectValue(
        ids::UNICODES_FIELD,
        "U+0061, U+0251".into(),
    ));
    steps.push(Step::Press(ids::UNICODES_CANCEL));
    let scenario = Scenario {
        name: "unicodes",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let unicodes =
        |ds: &Path| cli_ok(Some(ds), &["glyph", "show", "a"])["glyph"]["unicodes"].clone();
    assert_eq!(unicodes(&ds), json!(["a", "\u{0251}"]));
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(unicodes(&ds), json!(["a"]));
}
