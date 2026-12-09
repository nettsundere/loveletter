//! Blackbox UI test: the main window's controls never cover one another.
//! The test shows every control at the top of the window: a family of two
//! styles, with edits kept in the open style so that the scope caption shows
//! its text. Each control that a person can see then lies inside the window
//! and apart from the rest. The preview's text field is as wide as it should
//! be. The test checks this at the size that the window opens at, and again
//! after it drags the window as small as it goes. At that size it ticks
//! Vertical: the preview moves into a pane at the window's right edge, at
//! the width that the settings file keeps from an earlier drag. The window
//! widens to hold both the rows and the pane, and nothing covers anything.
//! Unticked, the preview is the strip above the glyphs again.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Place, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The width that the settings file keeps for the vertical preview pane.
const KEPT_WIDTH: f64 = 160.0;

/// Check where every control stands, and that each stands apart from the rest.
fn laid_out() -> [Step; 2] {
    [
        Step::ExpectLaidOut(ids::WINDOW_MAIN, ids::MAIN_WINDOW_CONTROLS),
        Step::ExpectWidthAtLeast(ids::PREVIEW_TEXT, ids::PREVIEW_TEXT_MIN_WIDTH),
    ]
}

#[test]
fn main_window_controls_never_overlap_at_any_size() {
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
    // A second style, so the style switcher and the edit scope are shown:
    // a family of one hides them.
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);

    let mut steps = vec![
        Step::ExpectPresent(ids::WINDOW_MAIN),
        Step::ExpectEnabled(ids::STYLE_ONLY, true),
        // Keep edits in the open style, so that the scope caption shows its text.
        Step::Press(ids::STYLE_ONLY),
        Step::ExpectValueContains(ids::EDIT_SCOPE, "Regular".into()),
        // Every control of both rows is there to be measured.
        Step::ExpectPresent(ids::STYLE_POPUP),
        Step::ExpectPresent(ids::EDITOR_GLYPH_FIELD),
        Step::ExpectPresent(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::PREVIEW_FEATURES),
        Step::ExpectPresent(ids::PREVIEW_VERTICAL),
        Step::ExpectPresent(ids::PREVIEW_MASTER),
    ];
    // At the size the window opens at.
    steps.extend(laid_out());
    // Dragged far smaller than it can go: it stops at its smallest size,
    // where everything still fits.
    steps.push(Step::Resize(ids::WINDOW_MAIN, 200.0, 200.0));
    steps.extend(laid_out());
    // A column takes a pane at the right edge, as wide as the person left
    // it, and the window widens to hold both the rows and the pane.
    let strip = Step::ExpectPlace(
        ids::WINDOW_MAIN,
        ids::PREVIEW_VIEW,
        Place::StripAbove(ids::GLYPH_LIST),
    );
    steps.push(strip.clone());
    steps.push(Step::Press(ids::PREVIEW_VERTICAL));
    steps.push(Step::ExpectPlace(
        ids::WINDOW_MAIN,
        ids::PREVIEW_VIEW,
        Place::RightPane,
    ));
    steps.push(Step::ExpectWidthAtLeast(ids::PREVIEW_PANE, KEPT_WIDTH));
    steps.extend(laid_out());
    // Unticked, the line is the strip above the glyphs again.
    steps.push(Step::Press(ids::PREVIEW_VERTICAL));
    steps.push(strip);
    steps.extend(laid_out());
    // Turn the scope back off, so that the font is left as it was found.
    steps.push(Step::Press(ids::STYLE_ONLY));
    steps.push(Step::ExpectValue(ids::EDIT_SCOPE, String::new()));

    // The settings that an earlier drag of the pane left behind.
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("settings.json"),
        format!(r#"{{"language":"en","preview_pane_width":{KEPT_WIDTH}}}"#),
    )
    .unwrap();
    let scenario = Scenario {
        name: "main_window_layout",
        font: Some(ds),
        steps,
        env: vec![(
            loveletter_font::recent::CONFIG_DIR_ENV,
            config.path().to_string_lossy().into_owned(),
        )],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
