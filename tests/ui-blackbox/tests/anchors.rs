//! Blackbox UI test: Glyph > Anchors… sets the attachment points as
//! `glyph set-anchors` does, from the same JSON. It reports an error when
//! the JSON cannot be parsed.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    dir.join("Demo.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_anchors_sheet_sets_what_glyph_set_anchors_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "a".into()));
    steps.extend(open(ids::MENU_GLYPH_ANCHORS));
    steps.push(Step::ExpectValue(ids::ANCHORS_FIELD, "[]".into()));
    steps.push(Step::Press(ids::ANCHORS_CANCEL));
    steps.extend(open(ids::MENU_GLYPH_ANCHORS));
    steps.push(Step::Set(ids::ANCHORS_FIELD, "{not json".into()));
    steps.push(Step::Press(ids::ANCHORS_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::ANCHORS_ERROR,
        "not valid JSON".into(),
    ));
    steps.push(Step::Set(
        ids::ANCHORS_FIELD,
        r#"[{"name":"top","x":250,"y":700}]"#.into(),
    ));
    steps.push(Step::Press(ids::ANCHORS_APPLY));
    steps.push(Step::Cli(&["glyph", "show", "a"]));
    steps.extend(open(ids::MENU_GLYPH_ANCHORS));
    steps.push(Step::ExpectValueContains(
        ids::ANCHORS_FIELD,
        "\"top\"".into(),
    ));
    steps.push(Step::Press(ids::ANCHORS_CANCEL));
    let scenario = Scenario {
        name: "anchors",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let anchors = |ds: &Path| cli_ok(Some(ds), &["glyph", "show", "a"])["glyph"]["anchors"].clone();
    assert_eq!(
        anchors(&ds),
        json!([{"name": "top", "x": 250.0, "y": 700.0}])
    );
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(anchors(&ds), json!([]));
}

/// The mark of a baked glyph is found from its shapes. The sheet shows the
/// anchor that the mark sits at (for the dot of a baked `i`, `top`). Moving
/// that anchor moves the dot, as `glyph set-anchors` does. What the CLI
/// reports afterwards is what the sheet set.
#[test]
fn the_anchors_sheet_moves_the_mark_of_a_baked_glyph() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["glyph", "bake", "i"]);
    let shown = cli_ok(Some(&ds), &["glyph", "show", "i"]);
    let top = shown["baked_marks"][0]["anchor"].clone();
    assert_eq!(top["name"], "top", "{shown}");
    let read_off = serde_json::to_string(&json!([top])).unwrap();
    let (x, y) = (top["x"].as_f64().unwrap(), top["y"].as_f64().unwrap());
    let moved = json!([{ "name": "top", "x": x, "y": y + 30.0 }]).to_string();
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "i".into()));
    steps.extend(open(ids::MENU_GLYPH_ANCHORS));
    steps.push(Step::ExpectValue(ids::ANCHORS_FIELD, read_off));
    steps.push(Step::Set(ids::ANCHORS_FIELD, moved));
    steps.push(Step::Press(ids::ANCHORS_APPLY));
    steps.push(Step::Cli(&["glyph", "show", "i"]));
    let scenario = Scenario {
        name: "anchors_baked",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let after = cli_ok(Some(&ds), &["glyph", "show", "i"]);
    assert_eq!(after["baked_marks"][0]["anchor"]["y"], y + 30.0, "{after}");
    assert_eq!(after["glyph"]["anchors"], json!([]), "read off, not stored");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let undone = cli_ok(Some(&ds), &["glyph", "show", "i"]);
    assert_eq!(undone["glyph"]["outline"], shown["glyph"]["outline"]);
}
