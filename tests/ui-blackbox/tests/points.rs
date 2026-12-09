//! Blackbox UI test: the editor adds points to a stroke and deletes them,
//! and the CLI reads exactly the skeleton that the buttons left.
//!
//! Add Point splits the segment that ends at the selected point, and selects
//! the new point, so the arrow keys move it at once. Delete Point removes the
//! point and joins its neighbours with a line. Zooming adds a suffix to the
//! canvas value, and Zoom to Fit returns the value to how it was on opening.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, place, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The points of a stroke as the CLI names them: `x,y` for each handle.
fn stroke_points(ds: &Path, glyph: &str, stroke: &str) -> Vec<String> {
    loveletter_ui_blackbox::stroke_handles(ds, glyph, stroke)
        .unwrap()
        .iter()
        .map(loveletter_font::Handle::value)
        .collect()
}

#[test]
fn points_are_added_and_deleted_from_the_editor() {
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
    // `l` is one stem, a line of two points straight down. Its places come
    // from the CLI, so a template that moves the stem moves them too.
    let stem = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap();
    assert_eq!(stem.len(), 2, "{stem:?}");
    assert_eq!(stem[0].x, stem[1].x, "{stem:?}");
    let (x, top, foot) = (stem[1].x, stem[0].y, stem[1].y);
    let middle = (top + foot) / 2.0;
    let start = vec![place(x, top), place(x, foot)];
    let mut shown = cli_ok(Some(&ds), &["glyph", "show", "l"])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);

    let scenario = Scenario {
        name: "points",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("l", &sha)),
            // Zoom in, and the canvas value shows the zoom. Zoom to Fit
            // restores the value exactly.
            Step::Key("primary+="),
            Step::ExpectValue(
                ids::EDITOR_VIEW,
                format!(
                    "{}{}",
                    ids::editor_value("l", &sha),
                    ids::editor_zoom_suffix(1.25)
                ),
            ),
            Step::Press(ids::EDITOR_ZOOM_FIT),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("l", &sha)),
            // With nothing selected, Add Point explains what to do first.
            Step::Press(ids::EDITOR_ADD_POINT),
            Step::ExpectValueContains(ids::EDITOR_STATUS, "Press a point first".into()),
            // Select the foot. Add Point splits the stem halfway and selects
            // the new point, which takes the foot's index.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, true, 1)
                ),
            ),
            Step::Press(ids::EDITOR_ADD_POINT),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(x, middle)),
            Step::ExpectValue(leak(ids::handle_id("stem", 2)), place(x, foot)),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, true, 1)
                ),
            ),
            // The arrow keys move the new point at once.
            Step::Key("shift+right"),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(x + 10.0, middle)),
            Step::Cli(&["glyph", "show", "l"]),
            // Delete the point, and the stem is a line of two points again.
            Step::Press(ids::EDITOR_DELETE_POINT),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(x, foot)),
            Step::ExpectValueContains(ids::EDITOR_STATUS, "Deleted handle-stem-1".into()),
            // Below the minimum number of points, the refusal gives the count.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::Press(ids::EDITOR_DELETE_POINT),
            Step::ExpectValueContains(ids::EDITOR_STATUS, "this one has 2".into()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The CLI reads what the buttons left: two points, and a history of one
    // add, one move and one delete, each its own undo step.
    assert_eq!(stroke_points(&ds, "l", "stem"), start);
    let history = cli_ok(Some(&ds), &["history", "--limit", "10"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["summary"].as_str().unwrap())
        .collect();
    assert_eq!(
        summaries,
        vec![
            "edit strokes of l",
            "edit strokes of l",
            "edit strokes of l"
        ]
    );
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(
        stroke_points(&ds, "l", "stem"),
        [place(x, top), place(x + 10.0, middle), place(x, foot)]
    );
}
