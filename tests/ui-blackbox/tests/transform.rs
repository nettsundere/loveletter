//! Blackbox UI test: Glyph > Transform… scales a glyph's drawing across and
//! up, about the left edge of its ink or its middle, with both sidebearings
//! kept, the way that `glyph transform` does. Cancel changes nothing. The
//! sheet refuses empty scales, text that is not a number, and a factor out
//! of range, before anything changes. After Apply, the last-change line says
//! what the CLI's `transformed` reply says for a twin font, and the glyph
//! measures as the twin's does.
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
fn the_transform_sheet_scales_a_glyph_as_glyph_transform_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(&dir.path().join("app"));
    let twin = new_font(&dir.path().join("twin"));
    let entries = |ds: &Path| cli_ok(Some(ds), &["history"])["entries"].clone();
    let before = entries(&ds);

    // What the CLI does on the twin: a tenth narrower, about the middle.
    let done = cli_ok(
        Some(&twin),
        &[
            "glyph",
            "transform",
            "a",
            "--scale-x",
            "0.9",
            "--about",
            "centre",
        ],
    );
    let moved: loveletter_font::glyph_transform::Transformed =
        serde_json::from_value(done["transformed"].clone()).unwrap();
    assert!(moved.advance < moved.advance_before, "{done}");
    let line = ids::transformed_line("a", &moved);
    let measured = cli_ok(Some(&twin), &["glyph", "measure", "a"]);

    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    // Cancel changes nothing.
    steps.extend(open(ids::MENU_GLYPH_TRANSFORM));
    steps.push(Step::ExpectPresent(ids::TRANSFORM_SHEET));
    steps.push(Step::Press(ids::TRANSFORM_CANCEL));
    steps.push(Step::ExpectGone(ids::TRANSFORM_SHEET));
    // The sheet refuses what the command would refuse, in place.
    steps.extend(open(ids::MENU_GLYPH_TRANSFORM));
    steps.push(Step::Press(ids::TRANSFORM_APPLY));
    steps.push(Step::ExpectValue(
        ids::TRANSFORM_ERROR,
        "Write a scale across, a scale up, or both.".into(),
    ));
    steps.push(Step::Set(ids::TRANSFORM_SCALE_X, "narrow".into()));
    steps.push(Step::Press(ids::TRANSFORM_APPLY));
    steps.push(Step::ExpectValue(
        ids::TRANSFORM_ERROR,
        "Write each scale as a number, such as 0.9.".into(),
    ));
    steps.push(Step::Set(ids::TRANSFORM_SCALE_X, "20".into()));
    steps.push(Step::Press(ids::TRANSFORM_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::TRANSFORM_ERROR,
        "between 0.1 and 10".into(),
    ));
    // A tenth narrower, about the middle of the ink.
    steps.push(Step::Set(ids::TRANSFORM_SCALE_X, "0.9".into()));
    steps.push(Step::Set(
        ids::TRANSFORM_ABOUT,
        ids::transform_about_centre().into(),
    ));
    steps.push(Step::Press(ids::TRANSFORM_APPLY));
    steps.push(Step::ExpectGone(ids::TRANSFORM_SHEET));
    steps.push(Step::AwaitValue(ids::LAST_CHANGE_LABEL, line));
    steps.push(Step::ExpectCli(
        &["glyph", "measure", "a"],
        "/advance",
        measured["advance"].clone(),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "measure", "a"],
        "/left_sidebearing",
        measured["left_sidebearing"].clone(),
    ));
    let scenario = Scenario {
        name: "transform",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // One undo step, named as the CLI names it; undo puts the glyph back.
    let after = entries(&ds);
    assert_eq!(
        after.as_array().unwrap().len(),
        before.as_array().unwrap().len() + 1
    );
    assert_eq!(after[0]["summary"], entries(&twin)[0]["summary"]);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let undone = cli_ok(Some(&ds), &["glyph", "measure", "a"]);
    assert_eq!(undone["advance"], moved.advance_before);
}
