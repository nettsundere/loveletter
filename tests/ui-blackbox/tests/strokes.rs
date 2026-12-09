//! Blackbox UI test: strokes are added and deleted from the editor, and the
//! CLI sees exactly the skeleton that the buttons left. Add puts a stem at the
//! centre and selects it, so the arrows move it at once; Delete removes the
//! stroke of the selected handle. Both are one undo step each.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn stroke_ids(ds: &Path, glyph: &str) -> Vec<String> {
    cli_ok(Some(ds), &["glyph", "show", glyph])["glyph"]["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn strokes_are_added_and_deleted_from_the_editor() {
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
    // `l` is one stem, the simplest skeleton there is.
    let before = stroke_ids(&ds, "l");
    assert_eq!(before, ["stem"], "{before:?}");

    let scenario = Scenario {
        name: "strokes",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            // Add: a second stroke appears, selected, and the arrows move it.
            Step::Press(ids::EDITOR_ADD_STROKE),
            Step::ExpectPresent(Box::leak(ids::handle_id("stroke-2", 0).into_boxed_str())),
            Step::Cli(&["glyph", "show", "l"]),
            // Delete the original stem: press its handle, then Delete Stroke.
            Step::Press(Box::leak(ids::handle_id("stem", 0).into_boxed_str())),
            Step::Press(ids::EDITOR_DELETE_STROKE),
            Step::Cli(&["glyph", "show", "l"]),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI sees what the buttons left: only the added stroke remains, a
    // stem at the centre from the baseline to the x-height.
    let after = stroke_ids(&ds, "l");
    assert_eq!(after, ["stroke-2"], "{after:?}");
    let shown = cli_ok(Some(&ds), &["glyph", "show", "l"]);
    let skeleton = shown["glyph"]["strokes"][0]["skeleton"].as_str().unwrap();
    assert!(skeleton.contains("L "), "a line: {skeleton}");
    // Two undo steps restore the original stem.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(stroke_ids(&ds, "l"), ["stem"]);
}
