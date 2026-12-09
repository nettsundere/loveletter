//! Blackbox UI test: the pen panel's Pen share sets the share of the style's
//! pen that a glyph is drawn with, as `glyph set-pen-scale` does, in
//! percent. The field shows the share that the glyph has, the Follow font
//! style box names it, and an empty field draws the glyph with the whole
//! pen again.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_pen_share_is_set_and_cleared_as_the_cli_sets_it() {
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
    let scenario = Scenario {
        name: "pen_share",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The whole pen: the field is empty.
            Step::ExpectValue(ids::EDITOR_PEN_SHARE, String::new()),
            Step::Set(ids::EDITOR_PEN_SHARE, "90".into()),
            Step::Press(ids::EDITOR_PEN_SHARE_SET),
            Step::ExpectCli(&["glyph", "show", "l"], "/glyph/pen_scale", json!(0.9)),
            Step::ExpectValue(ids::EDITOR_PEN_SHARE, "90".into()),
            // Empty draws it with the whole pen again.
            Step::Set(ids::EDITOR_PEN_SHARE, String::new()),
            Step::Press(ids::EDITOR_PEN_SHARE_SET),
            Step::ExpectCli(&["glyph", "show", "l"], "/glyph/pen_scale", Value::Null),
            Step::ExpectValue(ids::EDITOR_PEN_SHARE, String::new()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
