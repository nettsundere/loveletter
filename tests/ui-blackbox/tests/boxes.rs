//! Blackbox UI test: the picture window imports the letters that its boxes
//! name.
//!
//! The test drives the window the way a person does: type the picture, press
//! Open, press Import. The font then holds what the boxes file says. The text
//! recogniser plays no part in what is asserted. The boxes name each shape,
//! so the letters that land are the letters named, whatever the recogniser
//! read.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_picture_window_imports_the_letters_its_boxes_name() {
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

    // The ink shows where the shapes are, without the recogniser, because the
    // recogniser plays no part in what is asserted. The letters are then
    // written by hand, which is the correction that the window exists for.
    let proposed = dir.path().join("proposed.json");
    let reply = cli_ok(
        Some(&ds),
        &[
            "font",
            "scan",
            "--file",
            sheet.to_str().unwrap(),
            "--annotate",
            proposed.to_str().unwrap(),
        ],
    );
    assert!(
        reply["boxes"].as_u64().unwrap_or(0) >= 2,
        "the ink should hold two shapes: {reply}"
    );
    let read: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&proposed).unwrap()).unwrap();
    let mut boxes = read["boxes"].as_array().unwrap().clone();
    boxes.truncate(2);
    for (index, letter) in ["A", "V"].iter().enumerate() {
        boxes[index]["ch"] = serde_json::Value::String((*letter).to_string());
    }
    let boxes_file = sheet.with_extension("boxes.json");
    std::fs::write(
        &boxes_file,
        serde_json::json!({
            "image": sheet.display().to_string(),
            "boxes": boxes,
        })
        .to_string(),
    )
    .unwrap();

    // The window opens that picture, and the boxes beside it, and then imports.
    let canvas = ids::canvas_value(&sheet.display().to_string(), 2);
    let scenario = Scenario {
        name: "boxes",
        font: Some(ds.clone()),
        steps: vec![
            // On Linux the menu is a popover that has to be open before its
            // items are in the accessibility tree. On macOS the menu bar is
            // always there.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_IMPORT_LETTERS),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            Step::Set(ids::BOXES_PICTURE, sheet.display().to_string()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(ids::BOXES_CANVAS, canvas),
            Step::Press(ids::BOXES_IMPORT),
            // The window imports on a background thread and shows that it is
            // working. Once the import is over, the status reports that the
            // font is written, and only then is it safe for the CLI to read it.
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, "Imported 2 letters.".into()),
            // The font that the CLI reports is the font that the window imported into.
            Step::Cli(&["glyph", "show", "A"]),
            Step::Cli(&["glyph", "show", "V"]),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Both letters are in the font, traced from their boxes.
    for letter in ["A", "V"] {
        let glyph = cli_ok(Some(&ds), &["glyph", "show", letter]);
        assert_eq!(glyph["glyph"]["baked"], true, "{letter}: {glyph}");
        let measure = cli_ok(Some(&ds), &["glyph", "measure", letter]);
        assert!(
            measure["bbox"][3].as_f64().unwrap() > 50.0,
            "{letter} has ink: {measure}"
        );
    }
}
