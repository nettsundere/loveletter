//! Blackbox UI test: the pointed pen in the pen panel. A person picks
//! "Pointed (pressure)", and the Hairline and Shade sliders take the place
//! of Contrast and Angle. Applying gives the glyph the same pointed pen that
//! `glyph set-pen` would. Then an agent gives the font a pointed pen, and
//! the sliders show it, so applying again keeps the agent's numbers.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

#[test]
fn the_pointed_pen_sets_hairline_and_shade_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    loveletter_ui_blackbox::cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    )
    .unwrap();
    let ds = dir.path().join("Demo.designspace");

    let scenario = Scenario {
        name: "pen_pointed",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "o".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // A person picks the pointed pen: its own sliders appear.
            Step::Set(ids::EDITOR_PEN_SHAPE, "Pointed (pressure)".into()),
            Step::ExpectPresent(ids::EDITOR_PEN_HAIRLINE),
            Step::ExpectPresent(ids::EDITOR_PEN_SHADE),
            Step::Set(ids::EDITOR_PEN_HAIRLINE, "0.3".into()),
            Step::Set(ids::EDITOR_PEN_SHADE, "0.75".into()),
            Step::Press(ids::EDITOR_PEN_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/shape",
                Value::from("pointed"),
            ),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/hairline",
                Value::from(0.3),
            ),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/shade",
                Value::from(0.75),
            ),
            // Back to the font's pen; an agent makes it a pointed one.
            Step::Press(ids::EDITOR_FOLLOW_STYLE),
            Step::ExpectCli(&["glyph", "show", "o"], "/glyph/pen", Value::Null),
            Step::Cli(&[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"pointed","width":90,"hairline":0.2,"shade":0.4}"#,
            ]),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "90".into()),
            Step::ExpectPresent(ids::EDITOR_PEN_HAIRLINE),
            // The sliders now hold the agent's numbers: applying keeps them.
            Step::Press(ids::EDITOR_PEN_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/hairline",
                Value::from(0.2),
            ),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/shade",
                Value::from(0.4),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the editor applied last is what the CLI reports.
    let shown = loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", "o"]).unwrap();
    assert_eq!(shown["glyph"]["pen"]["shape"], "pointed", "{shown}");
    assert_eq!(shown["glyph"]["pen"]["hairline"], 0.2, "{shown}");
}
