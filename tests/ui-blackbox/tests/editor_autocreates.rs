//! Blackbox UI test: opening the editor on a name that is not in the font
//! yet creates the glyph first, so a person can draw a new letter without
//! reaching for the CLI.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn opening_the_editor_on_a_missing_glyph_creates_it() {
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
        name: "editor_autocreates",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "qux".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The grid now counts the new glyph, so there is one more
            // placeholder.
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n + 1, n + 1, 0, 0)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads the glyph that the editor just created.
    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["counts"]["total"],
        n + 1
    );
    let list = cli_ok(Some(&ds), &["glyph", "list"])["glyphs"].clone();
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"qux"), "qux should exist: {names:?}");
}
