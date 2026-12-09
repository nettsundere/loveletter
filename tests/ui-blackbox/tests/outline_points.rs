//! Blackbox UI test: the outline point editor. The canvas shows the points of
//! the drawn outline beside the skeleton's handles, as named controls in one
//! group. The test selects an outline point through the accessibility tree,
//! nudges it with the arrow keys, drags another with the mouse, and undoes
//! and redoes the drag. It clears a correction with Delete, and reshapes the
//! stroke, which drops the correction that it holds and says so. The CLI
//! reads each step as the `glyph override` change that it would have made.
//!
//! The keyboard reaches every point: Tab goes from the skeleton's last handle
//! to the outline's first point, Shift-Tab back. No point is named by its
//! test identifier. A second scenario shows a stale correction's marker, the
//! row that the Check window gives it, View > Show Outline Points and
//! Glyph > Clear Outline Corrections.
//!
//! The GTK editor gets its outline points in the next step, so these
//! scenarios run on macOS only.
#![cfg(all(feature = "ui", target_os = "macos"))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_font::OverrideHandle;
use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The x of outline point `i` in a `--points` reply.
fn x_of(points: &Value, i: usize) -> f64 {
    points[i]["at"][0].as_f64().unwrap()
}

/// A place as the canvas names it in a control's value: `x,y`.
fn place(x: f64, y: f64) -> String {
    format!("{},{}", ids::trim_number(x), ids::trim_number(y))
}

const LIST: &[&str] = &["glyph", "override", "list", "l"];
const POINTS: &[&str] = &["glyph", "override", "list", "l", "--points"];

/// A new font, whose `l` is one stem drawn from 750 down to the baseline.
fn demo(dir: &Path) -> std::path::PathBuf {
    cli_ok(
        None,
        &["font", "new", dir.to_str().unwrap(), "--family", "Demo"],
    );
    dir.join("Demo.designspace")
}

/// Every control of `l`'s outline that the canvas shows, in the order that
/// Tab follows: each point, then the handle of the curve that leaves it,
/// then the handle of the curve that arrives at the next; the handle that
/// arrives at the first point closes the contour.
fn outline_controls(points: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut closing = None;
    for p in points.as_array().unwrap() {
        let (c, k) = (
            p["contour"].as_u64().unwrap() as usize,
            p["point"].as_u64().unwrap() as usize,
        );
        if k > 0 && p["handle_in"].is_array() {
            out.push(ids::outline_handle_id(c, k, OverrideHandle::In));
        }
        out.push(ids::outline_point_id(c, k));
        if p["handle_out"].is_array() {
            out.push(ids::outline_handle_id(c, k, OverrideHandle::Out));
        }
        if k == 0 && p["handle_in"].is_array() {
            closing = Some(ids::outline_handle_id(c, k, OverrideHandle::In));
        }
    }
    out.extend(closing);
    out
}

#[test]
fn outline_points_move_by_keyboard_and_mouse_as_glyph_override_would() {
    let dir = tempfile::tempdir().unwrap();
    let ds = demo(dir.path());
    let listed = cli_ok(Some(&ds), POINTS);
    let points = listed["points"].clone();
    // The stem's outline: its two sides, its flat foot and its round top.
    assert_eq!(points.as_array().unwrap().len(), 5, "{listed}");
    // The template's numbers come from the CLI, so a template that moves
    // the stem moves what the steps expect with it (item 347): the left
    // and right corners of the foot, and the stem's line midway.
    assert_eq!(points[2]["at"][1], json!(0.0), "{listed}");
    let (left, right) = (x_of(&points, 2), x_of(&points, 1));
    let stem = (left + right) / 2.0;
    assert_eq!(points[2]["anchor"], "stem@1:left", "{listed}");
    assert_eq!(points[1]["anchor"], "stem@1:right", "{listed}");
    let controls = outline_controls(&points);
    let foot_left = leak(ids::outline_point_id(0, 2));
    let foot_right = leak(ids::outline_point_id(0, 1));

    let mut steps = vec![
        Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
        Step::Press(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
        Step::ExpectValue(
            ids::EDITOR_OUTLINE_POINTS,
            ids::outline_points_value(5, 0, 0),
        ),
    ];
    // Each control stands where the CLI lists it, and a screen reader hears
    // words, never the identifier that this test finds it by.
    for (k, _) in points.as_array().unwrap().iter().enumerate() {
        steps.push(Step::ExpectValueFromCli(
            leak(ids::outline_point_id(0, k)),
            POINTS,
            leak(format!("/points/{k}/at")),
        ));
    }
    for id in &controls {
        steps.push(Step::ExpectNotHeard(leak(id.clone())));
    }
    for k in 0..2 {
        steps.push(Step::ExpectNotHeard(leak(ids::handle_id("stem", k))));
    }
    steps.extend([
        // The keyboard order: the skeleton's handles, then the outline's
        // points in the order in which the outline runs.
        Step::Press(leak(ids::handle_id("stem", 1))),
        Step::ExpectFocused(leak(ids::handle_id("stem", 1))),
        Step::Key("tab"),
        Step::ExpectFocused(leak(controls[0].clone())),
        Step::Key("tab"),
        Step::ExpectFocused(leak(controls[1].clone())),
        Step::Key("shift+tab"),
        Step::ExpectFocused(leak(controls[0].clone())),
        Step::Key("shift+tab"),
        Step::ExpectFocused(leak(ids::handle_id("stem", 1))),
        Step::Key("shift+tab"),
        Step::ExpectFocused(leak(ids::handle_id("stem", 0))),
        // Wrapping round, the last control of the outline comes before the
        // skeleton's first handle.
        Step::Key("shift+tab"),
        Step::ExpectFocused(leak(controls.last().unwrap().clone())),
        // Select the left corner of the foot through the accessibility tree
        // and nudge it right: 10, 10 and 1 units, each one change.
        Step::Press(foot_left),
        Step::ExpectFocused(foot_left),
        Step::ExpectValueContains(
            ids::EDITOR_STATUS,
            "Selected Outline point 3 of path 1".into(),
        ),
        Step::Key("shift+right"),
        Step::ExpectValue(foot_left, place(left + 10.0, 0.0)),
        Step::Key("shift+right"),
        Step::ExpectValue(foot_left, place(left + 20.0, 0.0)),
        Step::Key("right"),
        Step::ExpectValue(foot_left, place(left + 21.0, 0.0)),
        Step::ExpectCli(LIST, "/overrides/0/anchor", json!("stem@1:left")),
        Step::ExpectCli(LIST, "/overrides/0/by", json!([21.0, 0.0])),
        Step::ExpectValueFromCli(foot_left, POINTS, "/points/2/at"),
        Step::ExpectCli(
            &["history", "--limit", "3"],
            "/entries/2/summary",
            json!("override a point of l"),
        ),
        Step::ExpectCli(
            &["history", "--limit", "3"],
            "/entries/0/summary",
            json!("change override 1 of l"),
        ),
        Step::ExpectValue(
            ids::EDITOR_OUTLINE_POINTS,
            ids::outline_points_value(5, 1, 0),
        ),
        // The name says how far the correction moves the point.
        Step::ExpectNotHeard(foot_left),
        // Drag the right corner of the foot with the mouse: one change,
        // stored where the release left it.
        Step::Drag(foot_right, 30.0, 0.0),
        Step::ExpectCli(LIST, "/overrides/1/anchor", json!("stem@1:right")),
        Step::ExpectValueFromCli(foot_right, POINTS, "/points/1/at"),
        // Undo takes the drag back, and Redo gives it again.
        Step::Key("primary+z"),
        Step::ExpectCli(LIST, "/overrides/1", Value::Null),
        Step::ExpectValue(foot_right, place(right, 0.0)),
        Step::Key("primary+shift+z"),
        Step::ExpectCli(LIST, "/overrides/1/anchor", json!("stem@1:right")),
        Step::ExpectValueFromCli(foot_right, POINTS, "/points/1/at"),
        // Delete clears the correction of the selected point.
        Step::Press(foot_left),
        Step::Key("delete"),
        Step::ExpectCli(LIST, "/overrides/0/anchor", json!("stem@1:right")),
        Step::ExpectValue(foot_left, place(left, 0.0)),
        Step::ExpectValueContains(ids::EDITOR_STATUS, ids::corrections_cleared_line(&[1])),
        // Reshaping the stem drops the correction that it holds, and the
        // status line says so. Undo brings both back.
        Step::Press(leak(ids::handle_id("stem", 1))),
        Step::Key("shift+right"),
        Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(stem + 10.0, 0.0)),
        Step::ExpectCli(LIST, "/overrides", json!([])),
        Step::ExpectValueContains(ids::EDITOR_STATUS, ids::corrections_dropped_line(1)),
        Step::ExpectValue(
            ids::EDITOR_OUTLINE_POINTS,
            ids::outline_points_value(5, 0, 0),
        ),
        Step::Key("primary+z"),
        Step::ExpectValue(leak(ids::handle_id("stem", 1)), place(stem, 0.0)),
        Step::ExpectCli(LIST, "/overrides/0/anchor", json!("stem@1:right")),
        Step::ExpectValueFromCli(foot_right, POINTS, "/points/1/at"),
    ]);
    let scenario = Scenario {
        name: "outline_points",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The drag moved the right corner of the foot to the right, along the
    // baseline, as far as the pointer went.
    let left = cli_ok(Some(&ds), LIST);
    let by = left["overrides"][0]["by"].clone();
    assert!(by[0].as_f64().unwrap() > 5.0, "{left}");
    assert_eq!(by[1], json!(0.0), "{left}");
}

#[test]
fn a_stale_correction_shows_its_marker_and_the_menus_clear_and_hide_them() {
    let dir = tempfile::tempdir().unwrap();
    let ds = demo(dir.path());
    // An agent moves the left corner of `l`'s foot, then anchors the
    // correction two pens off the stroke, where no outline point lies.
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "override",
            "add",
            "l",
            "--at",
            "stem@1:left",
            "--by",
            "8,0",
        ],
    );
    let shown = cli_ok(Some(&ds), &["glyph", "show", "l", "--fields", "overrides"]);
    let mut far = shown["glyph"]["overrides"].clone();
    far[0]["at"]["across"] = json!(2.5);
    let ops = json!([{ "op": "set_overrides", "glyph": "l", "overrides": far }]).to_string();
    cli_ok(Some(&ds), &["batch", "--ops", &ops]);
    let listed = cli_ok(Some(&ds), LIST);
    let stale: loveletter_font::outline_overrides::OverrideState =
        serde_json::from_value(listed["overrides"][0].clone()).unwrap();
    assert!(stale.stale.is_some(), "{listed}");
    let marker = leak(ids::outline_correction_id(1));
    // The Check window lists the review's finding, with its fix.
    let review = cli_ok(Some(&ds), &["glyph", "review", "l"]);
    let finding = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "override_stale")
        .unwrap_or_else(|| panic!("no override_stale: {review}"))
        .clone();
    let row = ids::check_line(
        finding["severity"].as_str().unwrap(),
        "l",
        finding["message"].as_str().unwrap(),
        finding["fix"].as_str().unwrap(),
    );
    // The left corner of the foot, from the CLI rather than the template.
    let left = x_of(&cli_ok(Some(&ds), POINTS)["points"], 2);
    let add: &'static [&'static str] = Box::leak(Box::new([
        "glyph",
        "override",
        "add",
        "l",
        "--at",
        leak(place(left, 0.0)),
        "--by",
        "0,6",
    ]));

    let steps = vec![
        Step::Set(ids::EDITOR_GLYPH_FIELD, "l".into()),
        Step::Press(ids::EDITOR_OPEN),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
        Step::ExpectValue(
            ids::EDITOR_OUTLINE_POINTS,
            ids::outline_points_value(5, 1, 1),
        ),
        // The stale correction has a marker of its own, which says why it
        // moves nothing.
        Step::ExpectPresent(marker),
        Step::ExpectNotHeard(marker),
        Step::Press(marker),
        Step::ExpectFocused(marker),
        Step::ExpectValueContains(ids::EDITOR_STATUS, ids::stale_correction_name(&stale)),
        // The Check window lists it with the command that fixes it.
        Step::Press(ids::MENU_CHECK),
        Step::ExpectPresent(ids::CHECK_SHEET),
        Step::ExpectValueContains(ids::CHECK_TABLE, row),
        Step::Press(ids::CHECK_CLOSE),
        // Delete on the marker clears the correction.
        Step::Press(marker),
        Step::Key("delete"),
        Step::ExpectCli(LIST, "/overrides", json!([])),
        Step::ExpectGone(marker),
        Step::ExpectEnabled(ids::MENU_GLYPH_CLEAR_CORRECTIONS, false),
        // An agent corrects the foot while the editor is open; the canvas
        // follows, and Glyph > Clear Outline Corrections takes it away.
        Step::Cli(add),
        Step::ExpectValue(
            ids::EDITOR_OUTLINE_POINTS,
            ids::outline_points_value(5, 1, 0),
        ),
        Step::ExpectValue(leak(ids::outline_point_id(0, 2)), place(left, 6.0)),
        Step::ExpectEnabled(ids::MENU_GLYPH_CLEAR_CORRECTIONS, true),
        Step::Press(ids::MENU_GLYPH_CLEAR_CORRECTIONS),
        Step::ExpectCli(LIST, "/overrides", json!([])),
        Step::ExpectValue(leak(ids::outline_point_id(0, 2)), place(left, 0.0)),
        Step::ExpectEnabled(ids::MENU_GLYPH_CLEAR_CORRECTIONS, false),
        // View > Show Outline Points hides the points, and shows them again.
        Step::ExpectEnabled(ids::EDITOR_SHOW_OUTLINE_POINTS, true),
        Step::Press(ids::EDITOR_SHOW_OUTLINE_POINTS),
        Step::ExpectGone(ids::EDITOR_OUTLINE_POINTS),
        Step::Press(ids::EDITOR_SHOW_OUTLINE_POINTS),
        Step::ExpectPresent(ids::EDITOR_OUTLINE_POINTS),
    ];
    let scenario = Scenario {
        name: "outline_corrections",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    let history = cli_ok(Some(&ds), &["history", "--limit", "1"]);
    assert_eq!(
        history["entries"][0]["summary"], "clear the overrides of l",
        "{history}"
    );
}
