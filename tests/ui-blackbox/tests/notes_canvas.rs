//! Blackbox UI test: notes on the canvas and from the keyboard.
//!
//! - An open note that is pinned to a region is a pressable element, named
//!   by its id. Pressing it opens Notes.
//! - A region typed in Notes, without a pointer, is marked on the canvas
//!   and offered as the note's target.
//! - A note can be about one word of the preview.
//! - Each note matches what `loveletter note show` reads.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn a_pin_opens_its_note_a_typed_region_and_a_word_are_note_targets() {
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
    // An agent pins note #1 to a region of n.
    cli_ok(
        Some(&ds),
        &[
            "note",
            "add",
            "--glyph",
            "n",
            "--region",
            "10,10,100,100",
            "--text",
            "too wide",
        ],
    );

    let scenario = Scenario {
        name: "notes_canvas",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::PREVIEW_TEXT, "дом нефть".into()),
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The pin is an element of its own, and pressing it opens Notes.
            Step::ExpectPresent(leak(ids::editor_note_pin(1))),
            Step::Press(leak(ids::editor_note_pin(1))),
            Step::ExpectPresent(ids::NOTES_SHEET),
            // Enter a region by keyboard. The sheet marks it, offers it as
            // the target, and the test chooses it.
            Step::Set(ids::NOTES_REGION_X, "20".into()),
            Step::Set(ids::NOTES_REGION_Y, "30".into()),
            Step::Set(ids::NOTES_REGION_WIDTH, "50".into()),
            Step::Set(ids::NOTES_REGION_HEIGHT, "60".into()),
            Step::Press(ids::NOTES_MARK_REGION),
            Step::ExpectValue(
                ids::NOTES_TARGET,
                ids::note_target_region(20.0, 30.0, 50.0, 60.0, "n"),
            ),
            Step::Set(ids::NOTES_TEXT, "narrower here".into()),
            Step::Press(ids::NOTES_ADD),
            Step::ExpectCli(&["note", "show", "2"], "/note/target/kind", "region".into()),
            Step::ExpectCli(&["note", "show", "2"], "/note/target/x", Value::from(20.0)),
            Step::ExpectCli(
                &["note", "show", "2"],
                "/note/target/height",
                Value::from(60.0),
            ),
            // Choose one word of the preview from the list, not the whole line.
            Step::Set(ids::NOTES_TARGET, ids::note_target_word("нефть")),
            Step::Set(ids::NOTES_TEXT, "the ф is heavy".into()),
            Step::Press(ids::NOTES_ADD),
            Step::ExpectCli(
                &["note", "show", "3"],
                "/note/target/kind",
                "text_run".into(),
            ),
            Step::ExpectCli(&["note", "show", "3"], "/note/target/text", "нефть".into()),
            Step::Press(ids::NOTES_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
