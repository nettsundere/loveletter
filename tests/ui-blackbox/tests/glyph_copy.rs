//! Blackbox UI test: Glyph > Copy From Font… borrows a glyph from another
//! font, as `glyph copy --from` does. It takes the whole glyph (strokes,
//! shapes, anchors, parts and marks), and brings along the parts that this
//! font lacks. The sheet refuses what cannot be borrowed, and the copy is one
//! undo step.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path, family: &str, upm: &str) -> PathBuf {
    new_font_from(dir, family, "latin-basic", upm)
}

fn new_font_from(dir: &Path, family: &str, template: &str, upm: &str) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            family,
            "--template",
            template,
            "--upm",
            upm,
        ],
    );
    dir.join(format!("{family}.designspace"))
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn a_glyph_copied_from_another_font_is_what_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "Demo", "1000");
    let other = tempfile::tempdir().unwrap();
    let big = new_font(other.path(), "Big", "2000");
    cli_ok(Some(&big), &["glyph", "new", "blank"]);
    let from = big.display().to_string();

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_GLYPH_COPY));
    steps.push(Step::ExpectPresent(ids::COPY_CHOOSE));
    steps.push(Step::Press(ids::COPY_CANCEL));
    steps.extend(open(ids::MENU_GLYPH_COPY));
    steps.push(Step::Set(ids::COPY_GLYPH, "b".into()));
    steps.push(Step::Press(ids::COPY_APPLY));
    steps.push(Step::ExpectValue(
        ids::COPY_ERROR,
        "Choose the font to copy from.".into(),
    ));
    steps.push(Step::Set(ids::COPY_FROM, from.clone()));
    steps.push(Step::Set(ids::COPY_GLYPH, "blank".into()));
    steps.push(Step::Press(ids::COPY_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::COPY_ERROR,
        "no strokes to borrow".into(),
    ));
    steps.push(Step::Set(ids::COPY_GLYPH, "b".into()));
    steps.push(Step::Set(ids::COPY_AS, "b.alt".into()));
    steps.push(Step::Press(ids::COPY_APPLY));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::copied_line("b.alt", &from),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "b.alt"],
        "/glyph/status",
        Value::from("derived"),
    ));
    let scenario = Scenario {
        name: "glyph_copy",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Borrowed at half size, it sits back on the lines of this font, like its own b.
    let ours =
        cli_ok(Some(&ds), &["glyph", "show", "b"])["glyph"]["strokes"][0]["skeleton"].clone();
    let borrowed =
        cli_ok(Some(&ds), &["glyph", "show", "b.alt"])["glyph"]["strokes"][0]["skeleton"].clone();
    let numbers = |v: &Value| -> Vec<f64> {
        v.as_str()
            .unwrap()
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap())
            .collect()
    };
    assert_eq!(numbers(&ours), numbers(&borrowed), "{ours} vs {borrowed}");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert!(
        loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", "b.alt"]).is_err(),
        "undo removes the copy"
    );
}

#[test]
fn a_glyph_built_from_parts_comes_whole_as_the_cli_reports() {
    // The É of the other font at twice the size, with a shape and anchors of
    // its own beside its E and its acute.
    let other = tempfile::tempdir().unwrap();
    let big = new_font(other.path(), "Big", "2000");
    cli_ok(
        Some(&big),
        &[
            "glyph",
            "add-shape",
            "Eacute",
            "--shape",
            r#"{"kind":"circle","cx":540,"cy":1800,"r":60}"#,
        ],
    );
    cli_ok(
        Some(&big),
        &[
            "glyph",
            "set-anchors",
            "Eacute",
            "--anchors",
            r#"[{"name":"top","x":540,"y":1900}]"#,
        ],
    );
    let from = big.display().to_string();
    // This font has neither the E nor the acute.
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font_from(dir.path(), "Demo", "none", "1000");
    let show = &["glyph", "show", "Eacute"];

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_GLYPH_COPY));
    steps.push(Step::Set(ids::COPY_FROM, from.clone()));
    steps.push(Step::Set(ids::COPY_GLYPH, "Eacute".into()));
    steps.push(Step::Press(ids::COPY_APPLY));
    // The status row names what came along, so that no glyph appears unannounced.
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::copied_with_parts_line("Eacute", &from, &["E".into(), "acutecomb".into()]),
    ));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/0/base",
        json!("E"),
    ));
    steps.push(Step::ExpectCli(
        show,
        "/glyph/components/1/base",
        json!("acutecomb"),
    ));
    steps.push(Step::ExpectCli(show, "/glyph/shapes/0/r", json!(30.0)));
    steps.push(Step::ExpectCli(show, "/glyph/anchors/0/x", json!(270.0)));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "acutecomb"],
        "/glyph/anchors/0/name",
        json!("_top"),
    ));
    // What the app shows of the copy is what the CLI reports: its part in the
    // Parts sheet, and its anchor in the Anchors sheet.
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "Eacute".into()));
    steps.extend(open(ids::MENU_GLYPH_PARTS));
    steps.push(Step::ExpectValue(
        ids::PARTS_LIST,
        ids::part_item("E", 0.0, 0.0, loveletter_font::parts::PartDrawn::Outline),
    ));
    steps.push(Step::Press(ids::PARTS_DONE));
    steps.extend(open(ids::MENU_GLYPH_ANCHORS));
    steps.push(Step::ExpectValueContains(
        ids::ANCHORS_FIELD,
        "\"top\"".into(),
    ));
    steps.push(Step::Press(ids::ANCHORS_CANCEL));
    let scenario = Scenario {
        name: "glyph_copy_whole",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // One undo step takes back the copy and what came with it.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    for name in ["Eacute", "E", "acutecomb"] {
        assert!(
            loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "show", name]).is_err(),
            "undo removes {name}"
        );
    }
}
