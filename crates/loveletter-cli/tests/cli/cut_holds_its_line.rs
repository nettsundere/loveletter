//! CLI blackbox test: a flat end stays on its side of the line that the
//! drawing names, and a flat end that a rule gives is no more than the shape
//! of the end.
//!
//! A flat cut that would run within 30 degrees of its stroke leaves a spike,
//! so loveletter cuts such an end square across the stroke. A stroke that
//! hangs under a headline starts on a level line and may leave it at a
//! smaller angle than that. Cut square alone, its corner stood half a pen
//! above the line. Such an end is now cut square and by its line.
//!
//! The same file holds the fit to the lines for a Han dot that starts on the
//! ascender line. The test of a Latin stem that ends on a line is
//! `fit_leaves_line_ends`.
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

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(family: &str, template: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", family, "--template", template])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join(format!("{family}.designspace"));
    (dir, font)
}

/// The ink box of a glyph: left, bottom, right, top.
fn ink_box(font: &Path, glyph: &str) -> [f64; 4] {
    let measured = ok(font, &["glyph", "measure", glyph]);
    [0, 1, 2, 3].map(|i| measured["bbox"][i].as_f64().unwrap())
}

#[test]
fn a_stroke_that_leaves_its_level_cut_at_a_small_angle_stays_under_the_line() {
    let (_dir, font) = new_font("Cut", "latin-basic");
    ok(&font, &["glyph", "new", "hang", "--unicode", "U+E000"]);
    // A bowl that hangs from the line at 656.25 and leaves it 29 degrees
    // below level, as the bowl of a Bengali ka leaves its headline.
    let (line, start) = (656.25, 330.0);
    let strokes = r#"[{"id":"bowl","role":"bowl","skeleton":"M330,656.25 C450,590.625 470,371.875 360,251.5625","start":{"kind":"flat","angle_deg":0},"end":{"kind":"round"}}]"#;
    for pen in [
        r#"{"shape":"ellipse","width":78,"contrast":0.1,"angle_deg":0,"join":"round"}"#,
        r#"{"shape":"ellipse","width":108,"contrast":0.3,"angle_deg":0,"join":"round"}"#,
        r#"{"shape":"round","width":90,"contrast":0,"angle_deg":0,"join":"round"}"#,
        r#"{"shape":"rect","width":90,"contrast":0.4,"angle_deg":20,"join":"round"}"#,
    ] {
        ok(&font, &["font", "set-style", "--pen", pen]);
        ok(
            &font,
            &["glyph", "set-skeleton", "hang", "--strokes", strokes],
        );
        let width = serde_json::from_str::<Value>(pen).unwrap()["width"]
            .as_f64()
            .unwrap();
        let [left, _, _, top] = ink_box(&font, "hang");
        // `glyph measure` gives a tenth of a unit.
        assert!(
            (top - line).abs() <= 0.1,
            "with the pen {pen} the ink ends at {top}, and the line is at {line}"
        );
        // The square cut ends the stroke at its start. A cut by the line
        // alone ran on along the line for most of a pen width.
        assert!(
            left >= start - width / 2.0,
            "with the pen {pen} the ink starts at {left}, more than half a pen before the stroke's start at {start}"
        );
    }
}

#[test]
fn an_upright_cut_from_a_rule_halves_no_breve() {
    let (_dir, font) = new_font("Cut", "latin-basic");
    // The pen and the serif rule of `steep_cut`. The rule cuts every curved
    // end upright, and the breve's ends rise 8 degrees from upright.
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":108,"contrast":0.58,"angle_deg":12,"join":"miter"}"#,
            "--rules",
            r#"{"terminal_default":{"kind":"butt"},"stem_scale":1.0,"hairline_ratio":1.0,"overshoot":10.0,"join_thinning":0.15,"serifs":{"foot":{"kind":"wedge_serif","reach":0.8,"depth":0.3}}}"#,
        ],
    );
    ok(&font, &["glyph", "derive", "brevecomb"]);
    // The breve's skeleton runs from -90 to 90 and tops out at 140.
    let [left, _, right, top] = ink_box(&font, "brevecomb");
    assert!(
        top <= 140.0 + 108.0 / 2.0,
        "the breve's ink ends at {top}, more than half a pen above its skeleton: a horn"
    );
    // The upright line through each end runs down the middle of its arm. An
    // end held behind that line lost the outer half of the arm, and the
    // breve was 180 units wide.
    let quarter = 108.0 / 4.0;
    assert!(
        left <= -90.0 - quarter && right >= 90.0 + quarter,
        "the breve's ink spans {left}..{right}: an arm lost its outer half"
    );
}

#[test]
fn a_han_dot_on_the_ascender_line_is_drawn_back_inside_the_lines() {
    let (_dir, font) = new_font("Fit", "latin-basic");
    let info = ok(&font, &["font", "info"]);
    let ascender = info["metrics"]["ascender"].as_f64().unwrap();
    let overshoot = info["style"]["rules"]["overshoot"].as_f64().unwrap_or(10.0);
    ok(&font, &["glyph", "new", "dot", "--unicode", "U+4E36"]);
    // A dot that starts on the ascender line and runs down from it upright,
    // over a level stroke. A Han kind ends its strokes itself: the dot is
    // not cut level on the line, and its pen reaches past the line.
    let strokes = format!(
        r#"[{{"id":"dian1","role":"dian","skeleton":"M490,{ascender} L490,{}"}},{{"id":"heng1","role":"heng","skeleton":"M285,720 L715,720"}}]"#,
        ascender - 45.0
    );
    ok(
        &font,
        &["glyph", "set-skeleton", "dot", "--strokes", &strokes],
    );
    let [_, _, _, top] = ink_box(&font, "dot");
    // The fit lets ink pass a line by the overshoot and one unit.
    assert!(
        top <= ascender + overshoot + 1.5,
        "the dot's ink ends at {top}, and the ascender is {ascender}"
    );
    let problems = ok(&font, &["check"])["problems"].to_string();
    assert!(
        !problems.contains("outline_above_ascender"),
        "check reports ink above the ascender: {problems}"
    );
}
