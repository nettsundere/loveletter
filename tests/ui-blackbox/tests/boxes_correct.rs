//! Blackbox UI test: the picture window corrects a box's place and letter
//! before tracing, and the boxes file it writes is the one the CLI reads.
//!
//! The reader misplaces letters on handwriting, and in this window a person
//! corrects them. Here the CLI proposes boxes around the ink. In the window,
//! the test removes two of them, which are specks. It moves the last box two
//! pixels left by typing its place, and names it by typing its letter. These
//! are the same edits that `boxes remove` and `boxes set --box --ch` make.
//! The CLI then lists what the window saved, and the import traces the
//! corrected box.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn id(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

#[test]
fn the_picture_window_moves_and_names_a_box_as_the_cli_does() {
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
            "no p",
            "--out",
            sheet.to_str().unwrap(),
            "--height",
            "200",
        ],
    );
    // The boxes around the ink, without letters, are saved beside the
    // picture, where the window reads them.
    let boxes = sheet.with_extension("boxes.json");
    cli_ok(
        Some(&ds),
        &[
            "font",
            "scan",
            "--file",
            sheet.to_str().unwrap(),
            "--annotate",
            boxes.to_str().unwrap(),
        ],
    );
    let listed = cli_ok(Some(&ds), &["boxes", "list", boxes.to_str().unwrap()]);
    assert_eq!(listed["count"], 3, "{listed}");
    let first = &listed["boxes"][0];
    let (x, y, w, h) = (
        first["x"].as_f64().unwrap(),
        first["y"].as_f64().unwrap(),
        first["w"].as_f64().unwrap(),
        first["h"].as_f64().unwrap(),
    );
    let moved = ids::box_place(x - 2.0, y, w, h);
    let picture = sheet.display().to_string();
    let list: &'static [&'static str] =
        Box::leak(vec!["boxes", "list", id(boxes.display().to_string())].into_boxed_slice());

    let scenario = Scenario {
        name: "boxes_correct",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_IMPORT_LETTERS),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            Step::Set(ids::BOXES_PICTURE, picture.clone()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 3)),
            // Remove two boxes, as `boxes remove` does.
            Step::Press(id(ids::box_id(2))),
            Step::Press(ids::BOXES_DELETE),
            Step::Press(id(ids::box_id(1))),
            Step::Press(ids::BOXES_DELETE),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 1)),
            // The window shows the place of the last box pressed. Typing a
            // place moves the box, and typing a letter names it.
            Step::Press(id(ids::box_id(0))),
            Step::ExpectValue(ids::BOXES_PLACE, ids::box_place(x, y, w, h)),
            Step::Set(ids::BOXES_PLACE, moved.clone()),
            Step::Set(ids::BOXES_LETTER, "n".into()),
            Step::Press(ids::BOXES_SAVE),
            Step::ExpectValueContains(id(ids::box_id(0)), format!("n@{moved}")),
            // The CLI reads the file the window saved: the box moved.
            Step::ExpectCli(list, "/boxes/0/x", serde_json::json!(x - 2.0)),
            Step::ExpectCli(list, "/boxes/0/ch", serde_json::json!("n")),
            Step::Press(ids::BOXES_IMPORT),
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, "Imported 1 letters.".into()),
            Step::Cli(&["glyph", "show", "n"]),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let glyph = cli_ok(Some(&ds), &["glyph", "show", "n"]);
    assert_eq!(glyph["glyph"]["baked"], true, "{glyph}");
}
