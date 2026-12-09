//! Blackbox UI test: the editor's "Cyrillic uses this pen" gives a whole
//! script the panel's pen, the way `font set-script-style` does. Turning it
//! off returns the script to the font style, as `font clear-script-style`
//! does. Latin never changes, and a glyph of no script cannot share a pen.
//! The CLI agrees with what the editor shows.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&std::path::Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn a_script_shares_the_panel_pen_and_hands_it_back() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["font", "add-template", "cyrillic-basic"]);
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);

    let scenario = Scenario {
        name: "script_style",
        font: Some(ds.clone()),
        steps: vec![
            // A glyph of no script has nothing to share its pen with.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "period".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectEnabled(ids::EDITOR_SCRIPT_STYLE, false),
            // Cyrillic takes a heavier pen from the panel.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "A-cy".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectEnabled(ids::EDITOR_SCRIPT_STYLE, true),
            Step::Set(ids::EDITOR_PEN_WIDTH, "130".into()),
            Step::Press(ids::EDITOR_SCRIPT_STYLE),
            Step::ExpectCli(
                &["font", "info"],
                "/script_styles/cyrillic/pen/width",
                Value::from(130.0),
            ),
            Step::ExpectCli(
                &["glyph", "show", "Ve-cy"],
                "/glyph/effective_pen/width",
                Value::from(130.0),
            ),
            // The glyph follows its script: no pen of its own.
            Step::ExpectCli(&["glyph", "show", "A-cy"], "/glyph/pen", Value::Null),
            // Latin keeps the font's pen, and the panel shows that.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "78".into()),
            // Another Cyrillic letter shows the shared pen.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "Ve-cy".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "130".into()),
            // Turned off, the script follows the font style again.
            Step::Press(ids::EDITOR_SCRIPT_STYLE),
            Step::ExpectCli(&["font", "info"], "/script_styles", serde_json::json!({})),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "78".into()),
            // An agent's undo brings the Cyrillic pen back, and the open
            // editor follows it.
            Step::CliUndoLatest,
            Step::ExpectCli(
                &["font", "info"],
                "/script_styles/cyrillic/pen/width",
                Value::from(130.0),
            ),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "130".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the editor showed last is what the CLI reports.
    let shown = cli_ok(Some(&ds), &["glyph", "show", "Ve-cy"]);
    assert_eq!(shown["glyph"]["effective_pen"]["width"], 130.0, "{shown}");
    let latin = cli_ok(Some(&ds), &["glyph", "show", "a"]);
    assert_eq!(latin["glyph"]["effective_pen"]["width"], 78.0, "{latin}");
}
