//! Blackbox UI test: the glyph editor's controls never cover one another.
//! With a glyph open in the editor, each control that a person can see lies
//! inside the window and apart from the rest. The test checks this at the
//! size that the window opens at, and again after dragging the window as
//! small as it goes.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// Check where every control sits, and that no two controls overlap.
fn laid_out() -> [Step; 1] {
    [Step::ExpectLaidOut(
        ids::EDITOR_WINDOW,
        ids::EDITOR_CONTROLS,
    )]
}

#[test]
fn editor_controls_never_overlap_at_any_size() {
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

    let mut steps = vec![
        // Open a glyph in the editor the way a person does: name it in the
        // main window's field and press Open.
        Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
        Step::Press(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
    ];
    // At the size the window opens at.
    steps.extend(laid_out());
    // Drag the window far smaller than it can go. It stops at its smallest
    // size, where everything still fits.
    steps.push(Step::Resize(ids::EDITOR_WINDOW, 200.0, 200.0));
    steps.extend(laid_out());

    let scenario = Scenario {
        name: "editor_layout",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
