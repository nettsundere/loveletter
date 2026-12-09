//! Blackbox UI test: a glyph drawn by hand in the editor keeps using the
//! font's pen. Moving a point makes the drawing the designer's, but does not
//! store a fixed copy of the pen on the glyph. So when an agent gives the
//! font a heavier pen, the open editor shows the glyph drawn with it. The
//! CLI reports the same: the glyph has no pen of its own, and the font's
//! width draws it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Scenario, Step, place, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn a_glyph_moved_in_the_editor_follows_a_later_font_pen() {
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
    // The foot of `l`'s stem, from the CLI rather than the template.
    let foot = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap()[1].clone();

    let scenario = Scenario {
        name: "pen_follows",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Nudge the foot of the stem: now the drawing is the designer's.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, true, 1)
                ),
            ),
            Step::Key("shift+right"),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 1)),
                place(foot.x + 10.0, foot.y),
            ),
            Step::ExpectCli(
                &["glyph", "show", "l"],
                "/glyph/status",
                Value::from("designed"),
            ),
            // ...and its pen is still the font's.
            Step::ExpectCli(&["glyph", "show", "l"], "/glyph/pen", Value::Null),
            // An agent makes the font heavier, and the open glyph changes with it.
            Step::Cli(&[
                "font",
                "set-style",
                "--pen",
                r#"{"shape":"ellipse","width":120,"contrast":0.1}"#,
            ]),
            Step::ExpectValue(ids::EDITOR_PEN_WIDTH, "120".into()),
            Step::ExpectCli(
                &["glyph", "show", "l"],
                "/glyph/effective_pen/width",
                Value::from(120.0),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reports what the editor showed last.
    let shown = loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", "l"]).unwrap();
    assert!(shown["glyph"]["pen"].is_null(), "{shown}");
    assert_eq!(shown["glyph"]["effective_pen"]["width"], 120.0, "{shown}");
}
