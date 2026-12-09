//! Blackbox UI test: the Shaping sheet in the Glyph menu writes the same
//! descriptor that `glyph set-shaping` writes. The sheet opens with the
//! glyph's current values, and the CLI reads back exactly what the sheet
//! applied. The file holds one scenario only: two apps running at once would
//! each answer the other's driver.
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
fn the_shaping_sheet_sets_a_joining_form() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "arabic-basic");
    // The template fills the form in advance. Clear it, so that the sheet
    // starts empty and the CLI sees only the checkbox that the test pressed.
    cli_ok(Some(&ds), &["glyph", "set-shaping", "beh.init", "--none"]);
    assert!(
        cli_ok(Some(&ds), &["glyph", "show", "beh.init"])["glyph"]["shaping"].is_null(),
        "cleared"
    );

    let scenario = Scenario {
        name: "shaping",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "beh.init".into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_SHAPING),
            Step::ExpectPresent(ids::SHAPING_SHEET),
            Step::Press(ids::SHAPING_JOIN_LEFT),
            Step::Press(ids::SHAPING_APPLY),
            Step::Cli(&["glyph", "show", "beh.init"]),
            // Cancel writes nothing: the right join ticked and cancelled is
            // not kept, as the CLI's reading below shows.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_GLYPH_SHAPING),
            Step::ExpectPresent(ids::SHAPING_SHEET),
            Step::Press(ids::SHAPING_JOIN_RIGHT),
            Step::Press(ids::SHAPING_CANCEL),
            Step::ExpectGone(ids::SHAPING_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads back exactly the descriptor that the sheet applied.
    assert_eq!(
        cli_ok(Some(&ds), &["glyph", "show", "beh.init"])["glyph"]["shaping"],
        serde_json::json!({ "join_left": true, "join_right": false })
    );
}
