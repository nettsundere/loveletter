//! Blackbox UI test: right-clicking a glyph cell opens a menu that copies the
//! character or the glyph name to the clipboard, the way a person copies a
//! rare character out of the grid after finding it by eye.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// `period` has a name (`period`) that differs from its character (`.`), so
/// the test can tell the two menu items apart by what each puts on the clipboard.
#[test]
fn right_click_copies_the_character_and_the_glyph_name() {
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
            "none",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "new",
            "period",
            "--unicode",
            ".",
            "--advance",
            "250",
        ],
    );

    let cell = leak(ids::glyph_cell("period"));
    let scenario = Scenario {
        name: "copy_character",
        font: Some(ds),
        steps: vec![
            Step::ExpectInGrid(cell),
            Step::RightClick(cell),
            Step::Press(ids::COPY_CHARACTER),
            Step::ExpectClipboard(".".into()),
            Step::RightClick(cell),
            Step::Press(ids::COPY_GLYPH_NAME),
            Step::ExpectClipboard("period".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
