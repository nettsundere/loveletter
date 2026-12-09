//! CLI blackbox test: a glyph drawn from exact shapes keeps every kind of
//! shape (circle, ellipse, arc, drop, flame), and a change to its spacing
//! slides the shapes with the glyph.
//!
//! This test sits below the UI layer because the editor shows a shape only
//! as its outline; its kind and its numbers are read back through the CLI.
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

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "none"], &[])
}

const SHAPES: [&str; 5] = [
    r#"{"kind":"circle","cx":200,"cy":250,"r":80}"#,
    r#"{"kind":"ellipse","cx":420,"cy":250,"rx":90,"ry":60,"angle_deg":20}"#,
    r#"{"kind":"arc","cx":310,"cy":520,"r":120,"width":40,"start_deg":0,"end_deg":180}"#,
    r#"{"kind":"drop","cx":200,"cy":640,"r":40,"apex":2.2}"#,
    r#"{"kind":"flame","cx":450,"cy":640,"r":40,"height":3.0,"lean":0.35}"#,
];

fn shapes(font: &Path) -> Vec<Value> {
    ok(font, &["glyph", "show", "o"])["glyph"]["shapes"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn every_kind_of_shape_is_kept_and_slides_with_the_glyphs_spacing() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(
        &ds,
        &["glyph", "new", "o", "--unicode", "o", "--advance", "700"],
    );
    for shape in SHAPES {
        ok(&ds, &["glyph", "add-shape", "o", "--shape", shape]);
    }
    let before = shapes(&ds);
    let kinds: Vec<&str> = before.iter().map(|s| s["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["circle", "ellipse", "arc", "drop", "flame"]);
    let glyph = ok(&ds, &["glyph", "show", "o"])["glyph"].clone();
    assert!(
        !glyph["outline"].as_array().unwrap().is_empty(),
        "the shapes are drawn: {glyph}"
    );
    let left_before = ok(&ds, &["glyph", "measure", "o"])["left_sidebearing"]
        .as_f64()
        .unwrap();

    // A wider left sidebearing slides the whole drawing right, shapes too.
    let moved = ok(&ds, &["glyph", "set-sidebearings", "o", "--left", "200"]);
    let after = shapes(&ds);
    let dx = after[0]["cx"].as_f64().unwrap() - before[0]["cx"].as_f64().unwrap();
    assert!(
        (dx - (200.0 - left_before)).abs() < 1.5,
        "the circle slid by the change in sidebearing ({left_before} to 200): {dx} ({moved})"
    );
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(a["kind"], b["kind"]);
        let slid = a["cx"].as_f64().unwrap() - b["cx"].as_f64().unwrap();
        assert!(
            (slid - dx).abs() < 0.01,
            "{} slid {slid}, not {dx}",
            a["kind"]
        );
        assert_eq!(a["cy"], b["cy"], "nothing moves up or down: {a}");
        for key in [
            "r",
            "rx",
            "ry",
            "width",
            "start_deg",
            "end_deg",
            "apex",
            "height",
            "lean",
        ] {
            assert_eq!(a[key], b[key], "{key} of {}", a["kind"]);
        }
    }

    // Undo slides them back.
    let latest = ok(&ds, &["history"])["entries"][0]["id"].to_string();
    ok(&ds, &["undo", "--id", &latest]);
    assert_eq!(shapes(&ds), before);
}
