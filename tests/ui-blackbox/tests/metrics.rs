//! Blackbox UI test for Font > Metrics…:
//!
//! - The sheet sets the vertical metrics the way `font set-metrics` does.
//! - A value that the sheet refuses stays in the sheet, with a plain reason.
//! - Cancel makes no change.
//! - Applying the sheet is one undo step.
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
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_metrics_sheet_sets_what_font_set_metrics_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The ascender that the template gives the font. The sheet leaves its
    // field empty, so the font must keep this value, whatever the template
    // sets it to.
    let ascender = cli_ok(Some(&ds), &["font", "info"])["metrics"]["ascender"].clone();
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_METRICS));
    steps.push(Step::ExpectPresent(ids::METRICS_SHEET));
    steps.push(Step::Press(ids::METRICS_CANCEL));
    steps.extend(open(ids::MENU_METRICS));
    steps.push(
        // The sheet refuses an x-height above the ascender and says why.
        Step::Set(ids::METRICS_X_HEIGHT, "900".into()),
    );
    steps.push(Step::Press(ids::METRICS_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::METRICS_ERROR,
        "Could not set the metrics".into(),
    ));
    steps.push(Step::Set(ids::METRICS_X_HEIGHT, "480".into()));
    steps.push(Step::Set(ids::METRICS_CAP_HEIGHT, "690".into()));
    steps.push(Step::Press(ids::METRICS_APPLY));
    // The last-change line names the change that the sheet made, as
    // `history` reports it.
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.push(Step::Cli(&["font", "info"]));
    let scenario = Scenario {
        name: "metrics",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Cancel changed nothing, and the refusal wrote nothing. The history has
    // one step, from the one Apply, and the CLI reads what the sheet set.
    let m = cli_ok(Some(&ds), &["font", "info"])["metrics"].clone();
    assert_eq!(m["x_height"], 480.0, "{m}");
    assert_eq!(m["cap_height"], 690.0, "{m}");
    assert_eq!(
        m["ascender"], ascender,
        "empty fields keep their value: {m}"
    );
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let m = cli_ok(Some(&ds), &["font", "info"])["metrics"].clone();
    assert_eq!(
        (m["x_height"].clone(), m["cap_height"].clone()),
        (json!(500.0), json!(700.0)),
        "{m}"
    );
}

/// The Metrics sheet with "Move glyphs to the new lines" ticked runs
/// `font set-metrics --remap`. It moves the lines and the glyphs in one step,
/// exactly as the CLI does.
#[test]
fn the_metrics_sheet_moves_the_glyphs_as_remap_does() {
    // Placeholders never move, so the test accepts the glyphs first, on both
    // fonts.
    let drawn = |dir: &Path| {
        loveletter_ui_blackbox::made_font(
            dir,
            "Demo",
            "latin-basic",
            &[&["glyph", "derive", "--all"]],
        )
        .unwrap_or_else(|e| panic!("{e:#}"))
    };
    let dir = tempfile::tempdir().unwrap();
    let ds = drawn(dir.path());
    // The CLI runs the same step on a twin first, so the test knows the moved
    // drawing.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = drawn(twin_dir.path());
    cli_ok(
        Some(&twin),
        &["font", "set-metrics", "--x-height", "540", "--remap"],
    );
    let before = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"]["strokes"].clone();
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_METRICS));
    steps.push(Step::ExpectPresent(ids::METRICS_SHEET));
    steps.push(Step::Set(ids::METRICS_X_HEIGHT, "540".into()));
    steps.push(Step::Press(ids::METRICS_REMAP));
    steps.push(Step::Press(ids::METRICS_APPLY));
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.push(Step::Cli(&["font", "info"]));
    let scenario = Scenario {
        name: "metrics_remap",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["metrics"]["x_height"],
        540.0
    );
    let moved = cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"]["strokes"].clone();
    let expected = cli_ok(Some(&twin), &["glyph", "show", "o"])["glyph"]["strokes"].clone();
    assert_eq!(moved, expected);
    assert_ne!(moved, before);
    // One undo: the lines and the glyphs together.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "o"])["glyph"]["strokes"],
        before
    );
}
