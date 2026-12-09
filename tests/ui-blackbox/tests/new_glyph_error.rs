//! Blackbox UI test: the New Glyph sheet refuses a glyph with no name. It
//! says so in the sheet, adds nothing, and Cancel closes it, as `glyph new`
//! refuses a missing name. The CLI then sees the font unchanged.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn a_glyph_without_a_name_is_refused_in_the_sheet_and_nothing_is_added() {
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
        name: "new_glyph_error",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_NEW),
            Step::ExpectPresent(ids::NEW_GLYPH_SHEET),
            // Create with the name left empty: the sheet says what is
            // missing and stays open.
            Step::Set(ids::NEW_GLYPH_ADVANCE, "600".into()),
            Step::Press(ids::NEW_GLYPH_CREATE),
            Step::ExpectValueContains(ids::NEW_GLYPH_ERROR, "needs a name".into()),
            Step::ExpectPresent(ids::NEW_GLYPH_SHEET),
            Step::Press(ids::NEW_GLYPH_CANCEL),
            Step::ExpectGone(ids::NEW_GLYPH_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    assert_eq!(
        loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total,
        n,
        "no glyph was added"
    );
}
