//! CLI blackbox test: the source layout places a joined neighbour at the
//! anchor gap (`exit.x − entry.x`). The built font's `curs` feature puts the
//! neighbour in the same place.
//!
//! Layout and shaping must agree on a join. But when a letter's exit ink stops
//! short of its advance, its `exit` anchor sits on the ink, short of the
//! advance. A layout that measured by the advance would then open a join that
//! the built font closes. So both sides read the anchors: the neighbour lands
//! at the anchor gap, and the preview agrees with the built font.
//!
//! This test sits below the UI layer because a shaper (HarfBuzz, through
//! `shape`) computes the built font's positions, and the accessibility tree
//! does not show them.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// A fresh joined font: latin-cursive, whose letters already carry `entry`
/// and `exit` anchors at the low and high join heights.
fn joined_font(dir: &Path) -> PathBuf {
    let ds = crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-cursive"],
        &[],
    );
    ok(Some(&ds), &["font", "join", "on", "--no-legibility"]);
    ds
}

/// A glyph's `entry` or `exit` anchor, as `(x, y)`.
fn anchor(glyph: &Value, name: &str) -> Option<(f64, f64)> {
    glyph["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .map(|a| (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap()))
}

#[test]
fn a_neighbour_joins_at_the_exit_anchor_when_the_exit_is_short_of_the_advance() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());

    // `e` joins `c` at the low height. `e.join_out` carries the exit anchor
    // and `c.join_in_low` carries the entry anchor, both at one height, so the
    // two meet.
    let e = ok(Some(&ds), &["glyph", "show", "e.join_out"])["glyph"].clone();
    let advance = e["advance"].as_f64().unwrap();
    let exit = anchor(&e, "exit").expect("e.join_out leaves");
    // The exit ink stops short of the advance, so the `exit` anchor sits on
    // the ink, here well short of the advance. A taper with a flat cut leaves
    // the anchor there before the pen's end is rounded.
    let short = advance - 120.0;
    assert!(short < advance, "the exit must sit short of the advance");
    let anchors = serde_json::json!([{ "name": "exit", "x": short, "y": exit.1 }]);
    let anchors = anchors.to_string();
    ok(
        Some(&ds),
        &["glyph", "set-anchors", "e.join_out", "--anchors", &anchors],
    );
    let e = ok(Some(&ds), &["glyph", "show", "e.join_out"])["glyph"].clone();
    let exit = anchor(&e, "exit").expect("the exit is still there");
    assert!(exit.0 < advance, "exit {exit:?} is not short of {advance}");

    let c = ok(Some(&ds), &["glyph", "show", "c.join_in_low"])["glyph"].clone();
    let entry = anchor(&c, "entry").expect("c.join_in_low is entered");

    // The layout places the neighbour at the anchor gap, not at the advance,
    // which would open the join. It rounds the gap to whole units, as the
    // built font does when it writes its `i16` anchors.
    let laid = ok(Some(&ds), &["layout", "ec"]);
    let laid_glyphs = laid["glyphs"].as_array().unwrap();
    assert_eq!(laid_glyphs[1]["glyph"].as_str().unwrap(), "c.join_in_low");
    let gap = exit.0.round() - entry.0.round();
    let laid_x = laid_glyphs[1]["x"].as_f64().unwrap();
    assert!(
        (laid_x - gap).abs() < 1e-6,
        "layout puts the neighbour at {laid_x}, the anchor gap is {gap}"
    );
    assert!(
        (laid_x - advance).abs() > 1.0,
        "layout must not place the neighbour at the advance {advance}"
    );

    // The built font's `curs` feature gives the same place: HarfBuzz puts the
    // neighbour where the layout does.
    let shaped = ok(Some(&ds), &["shape", "ec"]);
    let shaped_glyphs = shaped["glyphs"].as_array().unwrap();
    assert_eq!(shaped_glyphs[1]["glyph"].as_str().unwrap(), "c.join_in_low");
    let mut pen = 0.0f64;
    let mut shaped_x = 0.0f64;
    for (i, g) in shaped_glyphs.iter().enumerate() {
        if i == 1 {
            shaped_x = pen + g["x_offset"].as_f64().unwrap();
        }
        pen += g["x_advance"].as_f64().unwrap();
    }
    assert!(
        (shaped_x - laid_x).abs() <= 0.5,
        "the built font puts the neighbour at {shaped_x}, the layout at {laid_x}"
    );

    // The line's width agrees too: the join shortens the line the same way
    // in both.
    assert_eq!(
        shaped["width"].as_f64().unwrap(),
        laid["width"].as_f64().unwrap(),
        "shape and layout agree on the line width"
    );
}
