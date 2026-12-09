//! Blackbox UI test: the Glyph menu's Reordering sheet writes the same
//! descriptor that `glyph set-reordering` writes. The sheet opens filled with
//! the glyph's current descriptor, and the CLI reads back exactly what the
//! sheet applied. This file holds one scenario only, because two apps running
//! at once would answer each other's driver.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path, template: &str) -> std::path::PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            template,
        ],
    );
    dir.join("Demo.designspace")
}

#[test]
fn the_reordering_sheet_sets_a_form() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "devanagari-basic");
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "ka.half"])["glyph"]["reordering"],
        serde_json::json!({ "half_form": "half" })
    );

    let scenario = Scenario {
        name: "reordering",
        font: Some(ds.clone()),
        steps: vec![
            // A reduced form: the sheet opens on the glyph's current
            // position, and the test picks a new position from the popup.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "ka.half".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_REORDERING),
            Step::ExpectPresent(ids::REORDERING_SHEET),
            Step::ExpectValue(ids::REORDERING_HALF_FORM, "half".into()),
            Step::Set(ids::REORDERING_HALF_FORM, "below".into()),
            // The popup reports the pick before Apply reads it.
            Step::ExpectValue(ids::REORDERING_HALF_FORM, "below".into()),
            Step::Press(ids::REORDERING_APPLY),
            Step::Cli(&["glyph", "show", "ka.half"]),
            // A conjunct: type its consonants.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "ta".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_REORDERING),
            Step::ExpectPresent(ids::REORDERING_SHEET),
            Step::ExpectValue(ids::REORDERING_HALF_FORM, ids::HALF_FORM_NONE.into()),
            Step::Set(ids::REORDERING_CONJUNCT_OF, "ka, ta".into()),
            Step::Press(ids::REORDERING_APPLY),
            Step::Cli(&["glyph", "show", "ta"]),
            // Cancel writes nothing: the conjunct typed and cancelled is not
            // kept, as the CLI's reading below shows.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_REORDERING),
            Step::ExpectPresent(ids::REORDERING_SHEET),
            Step::Set(ids::REORDERING_CONJUNCT_OF, "ka".into()),
            Step::Press(ids::REORDERING_CANCEL),
            Step::ExpectGone(ids::REORDERING_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads back exactly the descriptors that the sheet applied.
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "ka.half"])["glyph"]["reordering"],
        serde_json::json!({ "half_form": "below" })
    );
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "ta"])["glyph"]["reordering"],
        serde_json::json!({ "conjunct_of": ["ka", "ta"] })
    );
}
