//! Blackbox UI test: Glyph > Sidebearings… sets the white space beside the
//! ink, the way that `glyph set-sidebearings` does. An empty side keeps its
//! value. If both sides are empty, the sheet refuses before anything changes.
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

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_sidebearings_sheet_sets_what_the_cli_measures() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let sides = |ds: &Path| {
        let m = cli_ok(Some(ds), &["glyph", "measure", "a"]);
        (
            m["left_sidebearing"].as_f64().unwrap(),
            m["right_sidebearing"].as_f64().unwrap(),
        )
    };
    // Whatever the template gives `a`, the right side stays as it is.
    let before = sides(&ds);
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    steps.extend(open(ids::MENU_GLYPH_SIDEBEARINGS));
    steps.push(Step::ExpectPresent(ids::SIDEBEARINGS_SHEET));
    steps.push(Step::Press(ids::SIDEBEARINGS_CANCEL));
    steps.extend(open(ids::MENU_GLYPH_SIDEBEARINGS));
    steps.push(Step::Press(ids::SIDEBEARINGS_APPLY));
    steps.push(Step::ExpectValue(
        ids::SIDEBEARINGS_ERROR,
        "Write the left side, the right side, or both.".into(),
    ));
    steps.push(Step::Set(ids::SIDEBEARINGS_LEFT, "40".into()));
    steps.push(Step::Press(ids::SIDEBEARINGS_APPLY));
    steps.push(Step::Cli(&["glyph", "measure", "a"]));
    let scenario = Scenario {
        name: "sidebearings",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(sides(&ds), (40.0, before.1), "left set, right kept");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(sides(&ds), before);
}

/// A change to a letter's spacing names, on the last-change line, the
/// relatives that it left behind, as `glyph set-sidebearings` names them
/// in its reply (`relatives_left_behind`): dotlessi, drawn with i's stem,
/// keeps its sides when i is loosened.
#[test]
fn the_sidebearings_sheet_names_the_relatives_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let left = cli_ok(Some(&ds), &["glyph", "measure", "i"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    let wider = format!("{}", left + 16.0);
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "i".into()));
    steps.extend(open(ids::MENU_GLYPH_SIDEBEARINGS));
    steps.push(Step::ExpectPresent(ids::SIDEBEARINGS_SHEET));
    steps.push(Step::Set(ids::SIDEBEARINGS_LEFT, wider.clone()));
    steps.push(Step::Press(ids::SIDEBEARINGS_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        "dotlessi on the left by 16".into(),
    ));
    let scenario = Scenario {
        name: "sidebearings_relatives",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI names the same relative for the same change, on a copy of the
    // font as it was.
    let copy = tempfile::tempdir().unwrap();
    let again = new_font(copy.path());
    cli_ok(Some(&again), &["glyph", "derive", "--all"]);
    let reply = cli_ok(
        Some(&again),
        &["glyph", "set-sidebearings", "i", "--left", &wider],
    );
    assert!(
        reply["relatives_left_behind"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["glyph"] == "dotlessi" && r["side"] == "left"),
        "{reply}"
    );
}
