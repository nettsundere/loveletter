//! CLI e2e: loveletter reads a baked glyph's marks off its shapes. `glyph show`
//! names each mark that is drawn apart from the base (the dots of `Ё`, the dot
//! of `!`, the upper dot of `:`), with the anchor that it sits at. `glyph
//! set-anchors` with that anchor somewhere else moves the mark there. It also
//! moves the frozen strokes that drew the mark, so `glyph unbake` draws it
//! where it was moved to. Bake and unbake with no move give the glyph back as
//! it was. The blackbox UI layer drives the same op through the Anchors sheet;
//! the record of strokes behind unbake is only visible here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The highest and lowest y of an SVG path's numbers, read in pairs.
fn span(path: &str) -> (f64, f64) {
    let nums: Vec<f64> = path
        .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == 'e'))
        .filter_map(|t| t.parse().ok())
        .collect();
    nums.chunks(2)
        .filter(|p| p.len() == 2)
        .map(|p| p[1])
        .fold((f64::MIN, f64::MAX), |(hi, lo), y| (hi.max(y), lo.min(y)))
}

fn contour_top(glyph: &Value, i: usize) -> f64 {
    span(glyph["outline"][i]["path"].as_str().unwrap()).0
}

fn stroke<'a>(glyph: &'a Value, id: &str) -> &'a Value {
    glyph["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap()
}

#[test]
fn a_baked_letters_mark_moves_by_its_anchor_and_unbakes_where_it_was_moved() {
    let (_dir, ds) = font("cyrillic-basic");
    // The template builds `Ё` from `Е` and the dieresis. The test draws the
    // letter whole, with two dots of its own, as a person who traced it would.
    ok(
        &ds,
        &["glyph", "set-components", "Io-cy", "--components", "[]"],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "Io-cy",
            "--strokes",
            &json!([
                { "id": "stem", "role": "stem", "skeleton": "M 101 700 L 101 0" },
                { "id": "top", "role": "arm", "skeleton": "M 101 660 L 491 660" },
                { "id": "mid", "role": "crossbar", "skeleton": "M 101 350 L 431 350" },
                { "id": "bottom", "role": "arm", "skeleton": "M 101 40 L 491 40" },
                { "id": "dot", "role": "stem", "skeleton": "M 211 755 L 211 756" },
                { "id": "dot2", "role": "stem", "skeleton": "M 381 755 L 381 756" },
            ])
            .to_string(),
        ],
    );
    let before = ok(&ds, &["glyph", "show", "Io-cy"]);
    ok(&ds, &["glyph", "bake", "Io-cy"]);
    let baked = ok(&ds, &["glyph", "show", "Io-cy"]);
    let marks = baked["baked_marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1, "{marks:?}");
    let top = &marks[0];
    assert_eq!(top["anchor"]["name"], "top");
    let dots: Vec<usize> = top["contours"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_u64().unwrap() as usize)
        .collect();
    assert_eq!(dots.len(), 2, "both dots are the one mark: {top}");
    // The marks are read off the shapes, not stored: the glyph's own anchors
    // are as they were.
    assert_eq!(baked["glyph"]["anchors"], before["glyph"]["anchors"]);
    let (x, y) = (
        top["anchor"]["x"].as_f64().unwrap(),
        top["anchor"]["y"].as_f64().unwrap(),
    );
    let bowl = (0..baked["glyph"]["outline"].as_array().unwrap().len())
        .find(|i| !dots.contains(i))
        .unwrap();

    // Moving the anchor moves the dots, and only the dots.
    let moved = ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "Io-cy",
            "--anchors",
            &json!([{ "name": "top", "x": x, "y": y + 40.0 }]).to_string(),
        ],
    );
    let m = &moved["moved_marks"][0];
    assert_eq!(m["dy"], 40.0, "{moved}");
    assert_eq!(m["dx"], 0.0, "{moved}");
    let mut strokes: Vec<&str> = m["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    strokes.sort_unstable();
    assert_eq!(strokes, ["dot", "dot2"], "{moved}");
    let after = ok(&ds, &["glyph", "show", "Io-cy"]);
    for &d in &dots {
        let rise = contour_top(&after["glyph"], d) - contour_top(&baked["glyph"], d);
        assert!((rise - 40.0).abs() < 0.01, "dot {d} rose {rise}");
    }
    assert_eq!(
        after["glyph"]["outline"][bowl],
        baked["glyph"]["outline"][bowl]
    );
    assert_eq!(after["baked_marks"][0]["anchor"]["y"], y + 40.0);
    assert_eq!(after["glyph"]["anchors"], before["glyph"]["anchors"]);

    // One undo step puts the dots back.
    let id = ok(&ds, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    let undone = ok(&ds, &["glyph", "show", "Io-cy"]);
    assert_eq!(undone["glyph"]["outline"], baked["glyph"]["outline"]);
    ok(&ds, &["redo", "--id", &id]);

    // After unbake, the strokes draw the dots where they were moved to. After
    // a second bake, the mark's anchor is where it was set.
    ok(&ds, &["glyph", "unbake", "Io-cy"]);
    let unbaked = ok(&ds, &["glyph", "show", "Io-cy"]);
    for id in ["dot", "dot2"] {
        let (hi, _) = span(stroke(&unbaked["glyph"], id)["skeleton"].as_str().unwrap());
        let (was, _) = span(stroke(&before["glyph"], id)["skeleton"].as_str().unwrap());
        assert!((hi - was - 40.0).abs() < 0.01, "{id}: {was} → {hi}");
    }
    assert_eq!(
        stroke(&unbaked["glyph"], "stem"),
        stroke(&before["glyph"], "stem")
    );
    ok(&ds, &["glyph", "bake", "Io-cy"]);
    let again = ok(&ds, &["glyph", "show", "Io-cy"]);
    assert_eq!(again["baked_marks"][0]["anchor"]["x"], x);
    assert_eq!(again["baked_marks"][0]["anchor"]["y"], y + 40.0);
}

#[test]
fn bake_and_unbake_give_the_glyph_back_and_punctuation_has_its_dots() {
    let (_dir, ds) = font("latin-basic");
    let before = ok(&ds, &["glyph", "show", "colon"]);
    ok(&ds, &["glyph", "bake", "colon"]);
    let baked = ok(&ds, &["glyph", "show", "colon"]);
    // The colon's base is the dot on the line; its upper dot is its mark.
    let marks = baked["baked_marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0]["anchor"]["name"], "top");
    ok(&ds, &["glyph", "unbake", "colon"]);
    let mut unbaked = ok(&ds, &["glyph", "show", "colon"]);
    // Baking is the person's decision, so the glyph stays designed;
    // nothing else changes.
    assert_eq!(unbaked["glyph"]["status"], "designed");
    unbaked["glyph"]["status"] = before["glyph"]["status"].clone();
    assert_eq!(unbaked, before, "bake then unbake changes nothing else");
    assert!(unbaked.get("baked_marks").is_none());

    // The dot of `!` hangs under its stem: a mark of the foot.
    ok(&ds, &["glyph", "bake", "exclam"]);
    let exclam = ok(&ds, &["glyph", "show", "exclam"]);
    assert_eq!(exclam["baked_marks"][0]["anchor"]["name"], "bottom");

    // A baked glyph keeps any other anchor as given, but not the mark's anchor.
    let x = marks[0]["anchor"]["x"].as_f64().unwrap();
    let y = marks[0]["anchor"]["y"].as_f64().unwrap();
    ok(&ds, &["glyph", "bake", "colon"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-anchors",
            "colon",
            "--anchors",
            &json!([
                { "name": "top", "x": x, "y": y },
                { "name": "probe", "x": 1.0, "y": 2.0 }
            ])
            .to_string(),
        ],
    );
    let shown = ok(&ds, &["glyph", "show", "colon"]);
    assert_eq!(
        shown["glyph"]["anchors"],
        json!([{ "name": "probe", "x": 1.0, "y": 2.0 }])
    );
    assert_eq!(shown["glyph"]["outline"], baked["glyph"]["outline"]);
}
