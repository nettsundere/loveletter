//! Blackbox UI test: the pen panel's Speed slider. A person drags it and
//! applies the pen, and the glyph's own pen gets that speed, as
//! `glyph set-pen` would set it. When an agent gives the font a pen with a
//! speed, the slider shows that speed. So applying again keeps the agent's
//! number.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

#[test]
fn the_speed_slider_sets_the_pen_speed_the_cli_reports() {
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
        name: "pen_speed",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "o".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // A person drags Speed halfway and applies the pen.
            Step::Set(ids::EDITOR_PEN_SPEED, "0.5".into()),
            Step::Press(ids::EDITOR_PEN_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/speed",
                Value::from(0.5),
            ),
            // Go back to the font's pen. An agent gives it a speed of its own.
            Step::Press(ids::EDITOR_FOLLOW_STYLE),
            Step::ExpectCli(&["glyph", "show", "o"], "/glyph/pen", Value::Null),
            Step::Cli(&[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":90,"contrast":0.1,"speed":0.3}"#,
            ]),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/effective_pen/speed",
                Value::from(0.3),
            ),
            // The pen controls loaded the agent's pen, so applying keeps the
            // agent's speed. The pen width is a value that the tree can
            // read, and it shows that the window has caught up.
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "90".into()),
            Step::Press(ids::EDITOR_PEN_APPLY),
            Step::ExpectCli(
                &["glyph", "show", "o"],
                "/glyph/pen/speed",
                Value::from(0.3),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the editor applied last is what the CLI reports.
    let shown = loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", "o"]).unwrap();
    assert_eq!(shown["glyph"]["pen"]["speed"], 0.3, "{shown}");
}
