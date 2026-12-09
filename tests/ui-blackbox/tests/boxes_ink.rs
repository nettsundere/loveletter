//! Blackbox UI test: the picture window proposes boxes from the ink, lets a
//! person name and join them, and imports the letters that the boxes name.
//!
//! The reader fails on old type, so Propose Boxes takes the ink's own shapes
//! (`font scan --annotate`) and names them from the letters field in reading
//! order. Two boxes that are one letter are joined with Merge. The test
//! drives the window the way a person does: type the picture and its
//! letters, Propose, press two boxes, Merge, Import. The font ends up
//! holding the letters that the boxes named, and the CLI agrees.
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
fn the_picture_window_proposes_from_the_ink_names_joins_and_imports() {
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
    // Three shapes on the sheet, in reading order: n, o, p.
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
    let picture = sheet.display().to_string();

    let scenario = Scenario {
        name: "boxes_ink",
        font: Some(ds.clone()),
        steps: vec![
            // On Linux the menu is a popover that has to be open before its
            // items are in the accessibility tree; on macOS the menu bar is
            // always there.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_IMPORT_LETTERS),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            Step::Set(ids::BOXES_PICTURE, picture.clone()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 0)),
            // The letters name the ink's shapes in reading order. Whatever the
            // reader makes of the sheet (it read one letter of three on this
            // one), the window shows the ink's three boxes, and the status
            // line reports that.
            Step::Set(ids::BOXES_LETTERS, "nop".into()),
            Step::Press(ids::BOXES_ANNOTATE),
            // The reading takes as long as the recogniser takes (over SSH
            // from a VM, sometimes long). The window shows that it is working,
            // and the step waits on that, not on a clock.
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 3)),
            Step::ExpectValueContains(
                ids::BOXES_STATUS,
                "3 shapes from the ink, named in reading order".into(),
            ),
            Step::ExpectValueContains(id(ids::box_id(0)), "n@".into()),
            Step::ExpectValueContains(id(ids::box_id(2)), "p@".into()),
            // Press one box, then the other, then Merge. One box replaces the
            // two and keeps the first one's letter, and `p` moves up to second.
            Step::Press(id(ids::box_id(0))),
            Step::Press(id(ids::box_id(1))),
            Step::Press(ids::BOXES_MERGE),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 2)),
            Step::ExpectValueContains(id(ids::box_id(0)), "n@".into()),
            Step::ExpectValueContains(id(ids::box_id(1)), "p@".into()),
            Step::Press(ids::BOXES_IMPORT),
            // The window imports on a background thread and shows that it is
            // working. Once the import is over, the status line reports that
            // the font is written. Only then may the CLI read it.
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, "Imported 2 letters.".into()),
            Step::Cli(&["glyph", "show", "p"]),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The boxes file is what the window wrote: two boxes, `n` and `p`, the
    // first as wide as the two it was made of.
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(sheet.with_extension("boxes.json")).unwrap())
            .unwrap();
    let boxes = written["boxes"].as_array().unwrap();
    assert_eq!(boxes.len(), 2, "{written}");
    assert_eq!(boxes[0]["ch"], "n", "{written}");
    assert_eq!(boxes[1]["ch"], "p", "{written}");
    assert!(
        boxes[0]["w"].as_f64().unwrap() > boxes[1]["w"].as_f64().unwrap() * 1.5,
        "the joined box spans both letters: {written}"
    );

    // Both letters are in the font, traced from their boxes; `p` has ink.
    for letter in ["n", "p"] {
        let glyph = cli_ok(Some(&ds), &["glyph", "show", letter]);
        assert_eq!(glyph["glyph"]["baked"], true, "{letter}: {glyph}");
        let measure = cli_ok(Some(&ds), &["glyph", "measure", letter]);
        assert!(
            measure["bbox"][3].as_f64().unwrap() > 50.0,
            "{letter} has ink: {measure}"
        );
    }
}
