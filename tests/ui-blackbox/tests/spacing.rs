//! Blackbox UI test: the Spacing & Kerning window sets a glyph's
//! sidebearings and one pair's kern, reads a pair back, and clears it. These
//! are the same `glyph set-sidebearings`, `kern set` and `kern delete` that
//! the CLI has. (Font > Space All Glyphs has a scenario of its own,
//! `space_all_glyphs`.)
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

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_spacing_window_spaces_and_kerns_what_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The window shows the sidebearings that the CLI measures, whatever the
    // template gives `a`.
    let measured = cli_ok(Some(&ds), &["glyph", "measure", "a"]);
    let side = |key: &str| measured[key].as_f64().unwrap();
    let (before_left, before_right) = (side("left_sidebearing"), side("right_sidebearing"));
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(ids::SPACING_GLYPH, "a".into()));
    steps.push(Step::ExpectValue(
        ids::SPACING_LEFT,
        before_left.to_string(),
    ));
    steps.push(Step::ExpectValue(
        ids::SPACING_RIGHT,
        before_right.to_string(),
    ));
    steps.push(Step::Set(ids::SPACING_LEFT, "30".into()));
    steps.push(Step::Press(ids::SPACING_SET_SIDEBEARINGS));
    steps.push(Step::Cli(&["glyph", "measure", "a"]));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::ExpectValue(ids::SPACING_LEFT, "30".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_LEFT, "a".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "v".into()));
    steps.push(Step::Set(ids::SPACING_KERN, "x".into()));
    steps.push(Step::Press(ids::SPACING_SET_KERN));
    steps.push(Step::ExpectValue(
        ids::SPACING_ERROR,
        "Kern must be a number.".into(),
    ));
    steps.push(Step::Set(ids::SPACING_KERN, "-25".into()));
    steps.push(Step::Press(ids::SPACING_SET_KERN));
    steps.push(Step::Cli(&["kern", "get", "a", "v"]));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::Set(ids::SPACING_PAIR_LEFT, "a".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "v".into()));
    steps.push(Step::Press(ids::SPACING_LOAD_KERN));
    steps.push(Step::ExpectValue(ids::SPACING_KERN, "-25".into()));
    steps.push(Step::Press(ids::SPACING_CLEAR_KERN));
    steps.push(Step::Cli(&["kern", "get", "a", "v"]));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    let scenario = Scenario {
        name: "spacing",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let left = |ds: &Path| cli_ok(Some(ds), &["glyph", "measure", "a"])["left_sidebearing"].clone();
    let kern = |ds: &Path| cli_ok(Some(ds), &["kern", "get", "a", "v"])["value"].clone();
    // Three changes make three undo steps, which are undone newest first.
    assert_eq!((left(&ds), kern(&ds)), (json!(30.0), Value::Null));
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(kern(&ds), -25.0);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert!(kern(&ds).is_null());
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(left(&ds), before_left);
}

/// Clear on a pair that the measure kerned does what `kern delete` does.
/// The pair stays at 0 by hand. The voice fit reads it as a vote, and
/// `kern auto` keeps it.
#[test]
fn clearing_a_pair_the_measure_kerned_keeps_it_at_zero_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["kern", "auto", "--pairs", "AV"]);
    let kerned = cli_ok(Some(&ds), &["kern", "get", "A", "V"]);
    assert!(kerned["effective"].as_f64().unwrap() < 0.0, "{kerned}");

    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "A".into()));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::Set(ids::SPACING_PAIR_LEFT, "A".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "V".into()));
    steps.push(Step::Press(ids::SPACING_CLEAR_KERN));
    steps.push(Step::Cli(&["kern", "get", "A", "V"]));
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::Set(ids::SPACING_PAIR_LEFT, "A".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "V".into()));
    steps.push(Step::Press(ids::SPACING_LOAD_KERN));
    steps.push(Step::ExpectValue(ids::SPACING_KERN, "0".into()));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    let scenario = Scenario {
        name: "spacing_vote",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The window did the same as `kern delete` does.
    let pair = cli_ok(Some(&ds), &["kern", "get", "A", "V"]);
    assert_eq!(pair["value"], 0.0, "{pair}");
    assert_eq!(pair["by_hand"], true, "{pair}");
    let auto = cli_ok(Some(&ds), &["kern", "auto", "--pairs", "AV"]);
    assert_eq!(auto["kerned"].as_array().unwrap().len(), 0, "{auto}");
    // One undo restores the measured kern.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        cli_ok(Some(&ds), &["kern", "get", "A", "V"])["effective"],
        kerned["effective"]
    );
}
