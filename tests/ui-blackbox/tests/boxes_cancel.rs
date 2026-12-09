//! Blackbox UI test: Cancel in the picture window ends the command that it
//! started, and the boxes and the font are as they were.
//!
//! A reading goes to the platform's recogniser and can take any amount of
//! time. So the window shows that the reading is running and offers Cancel.
//! Here the command line that the window runs is a stand-in
//! (`LOVELETTER_CLI`) that never answers, like a reader that hangs. The
//! window shows its progress, Propose stays grey meanwhile, and only Cancel
//! ends it. The test cancels Import the same way, and the CLI's history
//! shows that the font is as it was.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn cancel_ends_the_picture_windows_command_and_leaves_the_font_as_it_was() {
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
            "A",
            "--out",
            sheet.to_str().unwrap(),
            "--height",
            "200",
        ],
    );
    // One box, named, beside the picture: enough for Import to start.
    std::fs::write(
        sheet.with_extension("boxes.json"),
        serde_json::json!({
            "image": sheet.display().to_string(),
            "boxes": [ { "ch": "A", "x": 10, "y": 10, "w": 60, "h": 120 } ],
        })
        .to_string(),
    )
    .unwrap();
    // The stand-in for the command line: it never answers.
    let stand_in = loveletter_ui_blackbox::helper_program(
        "never-answers",
        env!("CARGO_BIN_EXE_never-answers"),
    );
    let cursor_before = cli_ok(Some(&ds), &["history"])["cursor"].clone();
    let picture = sheet.display().to_string();

    let scenario = Scenario {
        name: "boxes_cancel",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_IMPORT_LETTERS),
            Step::ExpectPresent(ids::BOXES_WINDOW),
            Step::Set(ids::BOXES_PICTURE, picture.clone()),
            Step::Press(ids::BOXES_OPEN),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 1)),
            // The reading never answers. The window shows it running, with
            // Propose grey, until Cancel ends it. The boxes are as they were.
            Step::Press(ids::BOXES_ANNOTATE),
            Step::ExpectPresent(ids::BOXES_PROGRESS),
            Step::ExpectEnabled(ids::BOXES_ANNOTATE, false),
            Step::Press(ids::BOXES_CANCEL),
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, ids::reading_cancelled_line()),
            Step::ExpectEnabled(ids::BOXES_ANNOTATE, true),
            Step::ExpectValue(ids::BOXES_CANVAS, ids::canvas_value(&picture, 1)),
            // Cancel Import the same way. The font is as it was, and the
            // CLI's history shows that, because every change moves the history.
            Step::Press(ids::BOXES_IMPORT),
            Step::ExpectPresent(ids::BOXES_PROGRESS),
            Step::ExpectEnabled(ids::BOXES_IMPORT, false),
            Step::Press(ids::BOXES_CANCEL),
            Step::AwaitWork(ids::BOXES_PROGRESS),
            Step::ExpectValue(ids::BOXES_STATUS, ids::font_as_it_was_line()),
            Step::ExpectEnabled(ids::BOXES_IMPORT, true),
            Step::ExpectCli(&["history"], "/cursor", cursor_before.clone()),
        ],
        env: vec![("LOVELETTER_CLI", stand_in.display().to_string())],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The font that the CLI reads is the font that the window left unchanged.
    let history = cli_ok(Some(&ds), &["history"]);
    assert_eq!(history["cursor"], cursor_before, "{history}");
}
