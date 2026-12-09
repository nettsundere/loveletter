//! Blackbox UI test: Show Ink in the picture window shows the picture's ink
//! as the tracer reads it, as `boxes ink` writes it, in place of the
//! picture. The boxes and the picture's path stay as they are, and turning
//! the switch off shows the picture again.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn show_ink_shows_the_ink_that_boxes_ink_writes() {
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
            "AV",
            "--out",
            sheet.to_str().unwrap(),
            "--height",
            "200",
        ],
    );
    // One box beside the picture: Show Ink leaves it where it is.
    std::fs::write(
        sheet.with_extension("boxes.json"),
        serde_json::json!({
            "image": sheet.display().to_string(),
            "boxes": [ { "ch": "A", "x": 10, "y": 10, "w": 60, "h": 120 } ],
        })
        .to_string(),
    )
    .unwrap();
    // What `boxes ink` replies for the picture: the window's line says the
    // same size.
    let ink = dir.path().join("ink.png");
    let wrote = cli_ok(
        Some(&ds),
        &[
            "boxes",
            "ink",
            sheet.to_str().unwrap(),
            "--out",
            ink.to_str().unwrap(),
        ],
    );
    let line = ids::ink_shown_line(
        wrote["width"].as_u64().unwrap(),
        wrote["height"].as_u64().unwrap(),
    );
    let picture = sheet.display().to_string();

    let scenario = Scenario {
        name: "boxes_show_ink",
        font: Some(ds),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_IMPORT_LETTERS),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            Step::Set(ids::BOXES_PICTURE, picture.clone()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 1)),
            Step::Press(ids::BOXES_SHOW_INK),
            Step::AwaitValue(ids::BOXES_STATUS, line),
            Step::ExpectValue(
                ids::BOXES_CANVAS,
                ids::canvas_value_with_ink(&picture, 1, true),
            ),
            // Off again: the picture, with the same box.
            Step::Press(ids::BOXES_SHOW_INK),
            Step::AwaitValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 1)),
            Step::Press(ids::BOXES_CLOSE),
            Step::ExpectGone(ids::BOXES_WINDOW),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
