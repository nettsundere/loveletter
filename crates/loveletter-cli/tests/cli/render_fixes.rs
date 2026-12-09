//! CLI blackbox tests for the two fixes in the render path:
//! - A mark shown alone (with no base glyph) gets space of its own from a
//!   carrier, instead of stacking with other marks into one blob.
//! - `render text --against` shapes its lines with the same contextual
//!   ligatures and language as a plain render.
//!
//! Below the UI layer because the accessibility tree does not show the
//! glyph positions or the choices that the shaper made.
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

fn run(font: &Path, args: &[&str]) -> (i32, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.code().unwrap_or(-1), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (code, v) = run(font, args);
    assert!(code == 0 && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn font_from(template: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Demo", "--template", template])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    (dir, ds)
}

fn build(font: &Path, dir: &Path) -> PathBuf {
    let out = dir.join("built.ttf");
    ok(font, &["font", "build", "--out", out.to_str().unwrap()]);
    out
}

/// Which columns of a picture hold ink, dark (true) or light. A template
/// placeholder is drawn grey, so anything darker than the paper counts.
fn ink_columns(png: &Path) -> Vec<bool> {
    let pixmap = tiny_skia::Pixmap::load_png(png).unwrap();
    (0..pixmap.width())
        .map(|x| (0..pixmap.height()).any(|y| pixmap.pixel(x, y).unwrap().red() < 220))
        .collect()
}

/// How many separate stretches of ink a picture holds, left to right.
fn ink_stretches(png: &Path) -> usize {
    let columns = ink_columns(png);
    columns
        .iter()
        .zip(columns.iter().skip(1))
        .filter(|(a, b)| !**a && **b)
        .count()
        + usize::from(columns.first() == Some(&true))
}

/// Three combining acutes with no base. The acute is a mark with zero advance,
/// and a row of them used to collapse onto one spot.
#[test]
fn a_row_of_marks_with_no_base_renders_side_by_side() {
    let (dir, ds) = font_from("latin-basic");
    let row = "\u{0301}\u{0301}\u{0301}";
    // The font has no dotted circle. Each mark gets space as wide as its own
    // ink, with a gap on either side, so the three sit side by side.
    let laid = ok(&ds, &["layout", row]);
    let glyphs = laid["glyphs"].as_array().unwrap();
    assert_eq!(glyphs.len(), 3, "{laid}");
    let room = glyphs[0]["advance"].as_f64().unwrap();
    assert!(room > 100.0 && room < 500.0, "room of its ink: {laid}");
    let xs: Vec<f64> = glyphs.iter().map(|g| g["x"].as_f64().unwrap()).collect();
    assert!((xs[1] - xs[0] - room).abs() < 1e-6, "{laid}");
    assert!((xs[2] - xs[1] - room).abs() < 1e-6, "{laid}");
    assert!(
        (laid["width"].as_f64().unwrap() - 3.0 * room).abs() < 1e-6,
        "{laid}"
    );
    // The render lifts the mark to where it would sit over a letter, not on
    // the baseline.
    assert!(glyphs[0]["y"].as_f64().unwrap() > 300.0, "{laid}");

    // The picture holds three separate accents, not one blob.
    let out = dir.path().join("marks.png");
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            row,
            "--out",
            out.to_str().unwrap(),
            "--size",
            "60",
        ],
    );
    assert_eq!(r["line_width"], laid["width"], "{r}");
    assert_eq!(r["layout_sha"], laid["layout_sha"], "{r}");
    assert_eq!(ink_stretches(&out), 3, "{r}");

    // A mark on a letter is unchanged: it takes no space and has no carrier.
    let on_letter = ok(&ds, &["layout", "e\u{0301}"]);
    let glyphs = on_letter["glyphs"].as_array().unwrap();
    assert_eq!(glyphs.len(), 2, "{on_letter}");
    assert_eq!(glyphs[1]["advance"], 0.0, "{on_letter}");
    assert_eq!(on_letter["width"], glyphs[0]["advance"], "{on_letter}");
}

/// When the font has a dotted circle, each lone mark sits on a circle of its
/// own. This is how a text renderer shows a mark with no letter.
#[test]
fn a_lone_mark_stands_on_the_fonts_dotted_circle() {
    let (dir, ds) = font_from("latin-basic");
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "uni25CC",
            "--unicode",
            "U+25CC",
            "--advance",
            "600",
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "uni25CC",
            "--strokes",
            r#"[{"id":"ring","role":"bowl","skeleton":"M 300 100 C 410 100 500 190 500 300 C 500 410 410 500 300 500 C 190 500 100 410 100 300 C 100 190 190 100 300 100 Z"}]"#,
        ],
    );
    let laid = ok(&ds, &["layout", "\u{0301}\u{0301}"]);
    let glyphs = laid["glyphs"].as_array().unwrap();
    let names: Vec<&str> = glyphs
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["uni25CC", "acutecomb", "uni25CC", "acutecomb"],
        "{laid}"
    );
    assert_eq!(laid["width"], 1200.0, "{laid}");
    // Each accent sits over its circle, above its ink, and takes no space.
    for (circle, mark) in [(&glyphs[0], &glyphs[1]), (&glyphs[2], &glyphs[3])] {
        let cx = circle["x"].as_f64().unwrap();
        let mx = mark["x"].as_f64().unwrap();
        assert!(mx > cx && mx < cx + 600.0, "{laid}");
        assert!(mark["y"].as_f64().unwrap() >= 450.0, "{laid}");
        assert_eq!(mark["advance"], 0.0, "{laid}");
    }
    let out = dir.path().join("circles.png");
    ok(
        &ds,
        &[
            "render",
            "text",
            "\u{0301}\u{0301}",
            "--out",
            out.to_str().unwrap(),
            "--size",
            "60",
        ],
    );
    assert_eq!(ink_stretches(&out), 2);
}

/// `render text --against` sets the same contextual ligature in this font
/// and in the built font read back as the reference.
#[test]
fn against_sets_a_contextual_ligature_in_both_lines() {
    let (dir, ds) = font_from("latin-basic");
    // A whole-word ligature: the word `gas` alone becomes one glyph, but
    // never inside a longer word.
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "gas",
            "--ligature-of",
            "g,a,s",
            "--whole-word",
        ],
    );
    let built = build(&ds, dir.path());

    // `shape` proves that the built font applies the ligature.
    let shaped = ok(&ds, &["shape", "gas"]);
    assert_eq!(shaped["glyphs"][0]["glyph"], "gas", "{shaped}");

    // `--against` reads the built file back as the reference and sets it
    // with the same ligature. So both lines are the same single glyph, at
    // the same width.
    let out = dir.path().join("against.png");
    let out = out.to_str().unwrap();
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "gas",
            "--against",
            built.to_str().unwrap(),
            "--out",
            out,
        ],
    );
    assert_eq!(r["against"]["glyphs"], serde_json::json!(["gas"]), "{r}");
    assert_eq!(r["against"]["line_width"], r["line_width"], "{r}");
    // A plain render lays out the same line as the proof's own line.
    let plain = ok(&ds, &["render", "text", "gas", "--out", out]);
    assert_eq!(plain["layout_sha"], r["layout_sha"], "{plain} {r}");

    // Inside a longer word, neither the built font nor the proof's reference
    // line applies the ligature.
    let shaped = ok(&ds, &["shape", "gaseta"]);
    let names: Vec<&str> = shaped["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["g", "a", "s", "e", "t", "a"], "{shaped}");
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "gaseta",
            "--against",
            built.to_str().unwrap(),
            "--out",
            out,
        ],
    );
    let names: Vec<&str> = r["against"]["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g.as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["g", "a", "s", "e", "t", "a"], "{r}");
}

/// `--against` honours `--language` the way a plain render does, so a
/// language that turns a contextual ligature off turns it off in the proof.
#[test]
fn against_applies_the_language_as_a_plain_render_does() {
    let (dir, ds) = font_from("latin-basic");
    // In Turkish, `i` has its own form, and that form is not part of the
    // `f_i` ligature.
    ok(&ds, &["font", "features", "add", "locl"]);
    let built = build(&ds, dir.path());

    let laid = ok(&ds, &["layout", "fi", "--language", "TRK"]);
    let names: Vec<&str> = laid["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["f", "i.loclTRK"], "{laid}");

    // `--against --language TRK` shapes its own line the same way, not as
    // the plain `f_i` ligature.
    let out = dir.path().join("trk.png");
    let out = out.to_str().unwrap();
    let r = ok(
        &ds,
        &[
            "render",
            "text",
            "fi",
            "--against",
            built.to_str().unwrap(),
            "--language",
            "TRK",
            "--out",
            out,
        ],
    );
    assert_eq!(r["layout_sha"], laid["layout_sha"], "{r}");
}
