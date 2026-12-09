//! CLI blackbox tests for how the outline follows a stroke whose width
//! changes along it. These tests sit below the UI layer, because the fault
//! shows only as a few units of an outline's edge, which only the outline's
//! points measure.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use kurbo::{BezPath, Point, Shape};
use serde_json::{Value, json};

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = Command::cargo_bin("loveletter")
        .expect("binary built by cargo test")
        .env("LOVELETTER_CONFIG_DIR", config_dir())
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", "latin-basic"], &[])
}

/// The bar's outline, drawn with this width profile along it.
fn bar(ds: &Path, keys: Value) -> Vec<BezPath> {
    let strokes = json!([{
        "id": "bar",
        "skeleton": "M 100 400 L 900 400",
        "width": {"kind": "keyframes", "keys": keys},
    }]);
    ok(
        ds,
        &[
            "glyph",
            "set-skeleton",
            "level",
            "--strokes",
            &strokes.to_string(),
        ],
    );
    ok(ds, &["glyph", "show", "level"])["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| BezPath::from_svg(c["path"].as_str().unwrap()).unwrap())
        .collect()
}

fn inked(outline: &[BezPath], at: Point) -> bool {
    outline.iter().any(|c| c.contains(at))
}

#[test]
fn a_stroke_that_narrows_and_widens_again_keeps_its_narrow_width() {
    let (_dir, ds) = font();
    ok(&ds, &["glyph", "new", "level"]);
    let whole = bar(&ds, json!([[0, 1], [1, 1]]));
    let thick = whole
        .iter()
        .map(Shape::bounding_box)
        .reduce(|a, b| a.union(b))
        .unwrap()
        .height();
    // Three quarters of the width along most of the bar, and the whole
    // width near its ends: the narrow stretch is one long, nearly level edge
    // beside the short steps of the ramps. Each edge of the outline lies
    // where the width puts it, within a unit, all along the stretch.
    let narrow = bar(
        &ds,
        json!([
            [0, 1],
            [0.05, 1],
            [0.15, 0.75],
            [0.6, 0.75],
            [0.7, 1],
            [1, 1]
        ]),
    );
    let half = 0.75 * thick / 2.0;
    for x in [250.0, 400.0, 550.0] {
        for side in [-1.0, 1.0] {
            let inside = Point::new(x, 400.0 + side * (half - 1.0));
            let outside = Point::new(x, 400.0 + side * (half + 1.0));
            assert!(inked(&narrow, inside), "ink at {inside:?}");
            assert!(!inked(&narrow, outside), "white at {outside:?}");
        }
    }
}
