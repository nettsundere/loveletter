//! Blackbox UI test: the editor takes one box off a picture as the glyph's
//! tracing background.
//!
//! This is the other half of the boxes feature. It does not import a page
//! into the alphabet. Instead, the person points at one letter on a picture
//! for the glyph that is being edited. The test uses the app the way a
//! person does: the editor's button, the picture, the box, then Use Box for
//! Glyph. The CLI's own report of the glyph confirms the result.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn a_box_on_a_picture_becomes_the_glyphs_tracing_background() {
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
    let sheet = dir.path().join("sheet.png");
    cli_ok(
        Some(&ds),
        &[
            "render",
            "text",
            "o",
            "--out",
            sheet.to_str().unwrap(),
            "--height",
            "200",
        ],
    );
    // One box over the letter, written the way that the window writes it.
    let boxes_file = sheet.with_extension("boxes.json");
    std::fs::write(
        &boxes_file,
        serde_json::json!({
            "image": sheet.display().to_string(),
            "boxes": [ { "ch": "o", "x": 40, "y": 30, "w": 70, "h": 130 } ],
        })
        .to_string(),
    )
    .unwrap();

    let scenario = Scenario {
        name: "trace_from_picture",
        font: Some(ds.clone()),
        steps: vec![
            // Open the editor on the letter that the picture shows.
            Step::Set(ids::EDITOR_GLYPH_FIELD, "o".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::Press(ids::EDITOR_TRACE_PICTURE),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            // The window is set to the glyph that the editor is showing.
            Step::ExpectValue(
                ids::BOXES_STATUS,
                "Box the letter for `o` on the picture, then Use Box for Glyph.".into(),
            ),
            Step::Set(ids::BOXES_PICTURE, sheet.display().to_string()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(
                ids::BOXES_CANVAS,
                ids::canvas_value(&sheet.display().to_string(), 1),
            ),
            // Press the box, then give it to the glyph.
            Step::Press(Box::leak(ids::box_id(0).into_boxed_str())),
            Step::Press(ids::BOXES_USE),
            // The command runs in the background, and the window shows that it
            // is working. Then the window reports what the command did. The
            // message proves that the command ran and named this glyph.
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, "`o` now traces from that box.".into()),
            // The CLI reads the glyph that the editor just gave a background.
            Step::Cli(&["glyph", "show", "o"]),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let glyph = cli_ok(Some(&ds), &["glyph", "show", "o"]);
    let background = glyph["glyph"]["background"].as_str().unwrap_or_default();
    assert!(
        !background.is_empty() && Path::new(background).is_file(),
        "the glyph traces from a crop of the picture: {glyph}"
    );
}
