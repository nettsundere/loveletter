//! Blackbox UI test: the person chooses a placed mark on the editor canvas
//! (a pressable element named by its order). The arrow keys move the mark,
//! = scales it and [ turns it. Each key makes the same op as a changed
//! placement, in one undo step. The CLI then reads the new place, scale and
//! turn.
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
fn a_placed_mark_is_chosen_on_the_canvas_and_nudged_as_one_undo_step() {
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
    cli_ok(
        Some(&ds),
        &[
            "font",
            "mark",
            "set",
            "dot",
            "--shape",
            r#"{"kind":"circle","cx":0,"cy":0,"r":20}"#,
        ],
    );
    cli_ok(
        Some(&ds),
        &["glyph", "place-mark", "n", "dot", "--at", "100,600"],
    );
    let x = "/glyph/components/0/transform/4";
    let y = "/glyph/components/0/transform/5";
    let scale = "/glyph/components/0/transform/0";

    let scenario = Scenario {
        name: "marks_canvas",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "n".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // The test chooses the mark by pressing its element, as a screen
            // reader would.
            Step::Press(leak(ids::editor_mark(0))),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                ids::placement_item("dot", 100.0, 600.0, 1.0, 0.0),
            ),
            // Shift+Right moves it 10 units and Down moves it 1: two changes.
            Step::Key("shift+right"),
            Step::ExpectCli(&["glyph", "show", "n"], x, Value::from(110.0)),
            Step::Key("down"),
            Step::ExpectCli(&["glyph", "show", "n"], y, Value::from(599.0)),
            // One undo takes back the last move only.
            Step::CliUndoLatest,
            Step::ExpectCli(&["glyph", "show", "n"], y, Value::from(600.0)),
            Step::ExpectCli(&["glyph", "show", "n"], x, Value::from(110.0)),
            // = scales the chosen mark by 5 %, and [ turns it 5 degrees
            // counter-clockwise. Each key acts about the mark's own origin and
            // makes one change.
            Step::Press(leak(ids::editor_mark(0))),
            Step::Key("="),
            Step::ExpectCli(&["glyph", "show", "n"], scale, Value::from(1.05)),
            Step::Key("["),
            // The test waits for the turn to land in the font first (×1.05
            // turned 5°: 1.05 × cos 5°), as it waits for every key above
            // through the CLI. When the test read the status at once, the key
            // was lost in the VM.
            Step::ExpectCli(
                &["glyph", "show", "n"],
                scale,
                Value::from(1.05 * 5f64.to_radians().cos()),
            ),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                ids::placement_item("dot", 110.0, 600.0, 1.05, 5.0),
            ),
            Step::ExpectCli(&["glyph", "show", "n"], x, Value::from(110.0)),
            // One undo takes back the turn only: the scale stays.
            Step::CliUndoLatest,
            Step::ExpectCli(&["glyph", "show", "n"], scale, Value::from(1.05)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
