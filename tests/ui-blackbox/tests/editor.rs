//! Blackbox UI test: the glyph editor. The test presses a handle to select it
//! and moves it with the keyboard. It curves a segment, so that the segment's
//! Bézier control points become handles too. A control point moves alone; an
//! on-curve point carries its control points unless alt is held. The test
//! applies the pen from its fields, sets the glyph to follow the style again,
//! and then bakes it. The CLI reports each of these as the op that it would
//! have made itself.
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

#[test]
fn the_editor_moves_points_and_sets_the_pen_as_the_cli_would() {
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
    let mut shown = cli_ok(Some(&ds), &["glyph", "show", "l"])["glyph"].clone();
    shown.as_object_mut().unwrap().remove("effective_pen");
    let glyph: loveletter_font::Glyph = serde_json::from_value(shown).unwrap();
    let sha = loveletter_render::outline_sha(&glyph);
    // `l` is one stem, a line of two points straight down. Its places come
    // from the CLI, so a template that moves the stem moves them too. The
    // foot moves 20 to the right; the curve then puts its two control points
    // at the thirds of the line, and the steps move them by 10.
    let stem = loveletter_ui_blackbox::stroke_handles(&ds, "l", "stem").unwrap();
    assert_eq!(stem.len(), 2, "{stem:?}");
    assert_eq!(stem[0].x, stem[1].x, "{stem:?}");
    let (x, top, foot) = (stem[1].x, stem[0].y, stem[1].y);
    let third = |n: f64| (x + 20.0 * n / 3.0, top + (foot - top) * n / 3.0);
    let ((first_x, first_y), (second_x, second_y)) = (third(1.0), third(2.0));
    let review_of_l = ids::review_value(
        &cli_ok(Some(&ds), &["glyph", "review", "l"])["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                ids::review_line(
                    f["severity"].as_str().unwrap(),
                    f["message"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>(),
    );
    assert!(review_of_l.contains("placeholder"), "{review_of_l}");
    let metrics = cli_ok(Some(&ds), &["font", "info"])["metrics"].clone();
    let x_height = metrics["x_height"].as_f64().unwrap();
    let cap_height = metrics["cap_height"].as_f64().unwrap();

    let scenario = Scenario {
        name: "editor",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValue(ids::EDITOR_VIEW, ids::editor_value("l", &sha)),
            // The editor shows what `glyph review` reports, in the same words.
            Step::ExpectValue(ids::EDITOR_REVIEW, review_of_l.clone()),
            // Every guide line shows its name and height, as `font info` reports them.
            Step::ExpectValue(
                leak(ids::editor_guide("x-height")),
                ids::guide_value("x-height", x_height),
            ),
            Step::ExpectValue(
                leak(ids::editor_guide("cap height")),
                ids::guide_value("cap height", cap_height),
            ),
            Step::ExpectValue(
                leak(ids::editor_guide("baseline")),
                ids::guide_value("baseline", 0.0),
            ),
            Step::ExpectValue(leak(ids::handle_id("stem", 0)), place(x, top)),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(x, foot)),
            // Select the foot and nudge it right by ten, twice.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, true, 1)
                ),
            ),
            Step::Key("shift+right"),
            Step::Key("shift+right"),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(x + 20.0, foot)),
            // Curve the stem: the segment ending at the selected foot becomes
            // a cubic whose two control points are handles of their own, at
            // the thirds of the line; the foot is now the fourth point.
            Step::Key("c"),
            Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(first_x, first_y)),
            Step::ExpectValue(leak(ids::handle_id("stem", 2)), place(second_x, second_y)),
            Step::ExpectValue(leak(ids::handle_id("stem", 3)), place(x + 20.0, foot)),
            // A control point moves alone.
            Step::Press(leak(ids::handle_id("stem", 1))),
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, false, 1)
                ),
            ),
            Step::Key("shift+right"),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 1)),
                place(first_x + 10.0, first_y),
            ),
            Step::ExpectValue(leak(ids::handle_id("stem", 2)), place(second_x, second_y)),
            // An on-curve point carries the control point beside it (the
            // smooth drag that every editor has)...
            Step::Press(leak(ids::handle_id("stem", 3))),
            // The press is delivered through the accessibility bus and the
            // key through the window system; waiting for the selection keeps
            // the key from arriving first.
            Step::ExpectValueContains(
                ids::EDITOR_STATUS,
                format!(
                    "Selected {} at",
                    ids::stroke_handle_name("Stem", 1, 1, true, 3)
                ),
            ),
            Step::Key("shift+left"),
            Step::ExpectValue(leak(ids::handle_id("stem", 3)), place(x + 10.0, foot)),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 2)),
                place(second_x - 10.0, second_y),
            ),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 1)),
                place(first_x + 10.0, first_y),
            ),
            // ...unless alt breaks the link for that move.
            Step::Key("alt+shift+right"),
            Step::ExpectValue(leak(ids::handle_id("stem", 3)), place(x + 20.0, foot)),
            Step::ExpectValue(
                leak(ids::handle_id("stem", 2)),
                place(second_x - 10.0, second_y),
            ),
            // A pen of its own, then back to the font's.
            Step::Set(ids::EDITOR_PEN_WIDTH, "120".into()),
            Step::Press(ids::EDITOR_PEN_APPLY),
            Step::ExpectValueContains(ids::STATUS_LABEL, "1 designed".into()),
            Step::Press(ids::EDITOR_FOLLOW_STYLE),
            // Following the style's pen again keeps the drawing as the
            // designer's. The status reports whose drawing it is, not whose pen.
            Step::ExpectCli(
                &["glyph", "show", "l"],
                "/glyph/pen",
                serde_json::Value::Null,
            ),
            Step::ExpectValueContains(ids::STATUS_LABEL, "1 designed".into()),
            // Bake: the outline becomes the source, and its points become the
            // handles.
            Step::Press(ids::EDITOR_BAKE),
            Step::ExpectPresent(leak(ids::handle_id("c0", 0))),
            // The editor shows what a glyph stands in for, as `glyph show` does.
            Step::ExpectValue(ids::EDITOR_LIGATURE, ids::ligature_line(&[])),
            Step::Set(ids::EDITOR_GLYPH_FIELD, "f_i".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectValue(
                ids::EDITOR_LIGATURE,
                ids::ligature_line(&["f".into(), "i".into()]),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let after = cli_ok(Some(&ds), &["glyph", "show", "l"])["glyph"].clone();
    // The CLI names the same points at the same places: the start, the two
    // controls (one moved alone, one carried by the foot), and the foot.
    let mut skeleton_only = after.clone();
    skeleton_only
        .as_object_mut()
        .unwrap()
        .remove("effective_pen");
    let mut after_glyph: loveletter_font::Glyph = serde_json::from_value(skeleton_only).unwrap();
    after_glyph.baked = false;
    let points: Vec<String> = loveletter_font::handles_of(&after_glyph)
        .unwrap()
        .iter()
        .map(loveletter_font::Handle::value)
        .collect();
    assert_eq!(
        points,
        vec![
            place(x, top),
            place(first_x + 10.0, first_y),
            place(second_x - 10.0, second_y),
            place(x + 20.0, foot),
        ],
        "{after}"
    );
    assert!(after["pen"].is_null(), "{after}");
    assert_eq!(after["baked"], true);
    let history = cli_ok(Some(&ds), &["history", "--limit", "10"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["summary"].as_str().unwrap())
        .collect();
    // Two nudges, the curve, then three more moves: six stroke edits.
    assert_eq!(
        summaries,
        vec![
            "bake l",
            "clear pen of l",
            "set pen of l",
            "edit strokes of l",
            "edit strokes of l",
            "edit strokes of l",
            "edit strokes of l",
            "edit strokes of l",
            "edit strokes of l"
        ]
    );
}
