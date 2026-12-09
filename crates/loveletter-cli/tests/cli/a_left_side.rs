//! CLI blackbox test: the left side of the bowl of `a` keeps the weight of the
//! stem in every weight. A bowl grows thinner in a heavier face where it faces
//! its stem, or the letter clots. The rule for that covered the whole bowl of
//! `a`, so in a Bold its left side, which faces nothing, was 0.86 of the stem
//! and the letter looked light on the left. The rule now holds only for the
//! two stretches of the bowl beside the stem.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The left and right edge of each contour of a glyph's outline.
fn contours(font: &Path, style: &str, glyph: &str) -> Vec<(f64, f64)> {
    let shown = ok(
        font,
        &[
            "glyph",
            "show",
            glyph,
            "--in-style",
            style,
            "--fields",
            "outline",
        ],
    );
    shown["glyph"]["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let xs: Vec<f64> = c["path"]
                .as_str()
                .unwrap()
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
                .filter_map(|t| t.parse().ok())
                .step_by(2)
                .collect();
            (
                xs.iter().copied().fold(f64::MAX, f64::min),
                xs.iter().copied().fold(f64::MIN, f64::max),
            )
        })
        .collect()
}

/// How thick the left side of the bowl is: from the outline's left edge to
/// the left edge of the counter.
fn left_side(font: &Path, style: &str, glyph: &str) -> f64 {
    let c = contours(font, style, glyph);
    assert_eq!(c.len(), 2, "{glyph} has an outline and one counter: {c:?}");
    let (outer, counter) = if c[0].0 < c[1].0 {
        (c[0], c[1])
    } else {
        (c[1], c[0])
    };
    counter.0 - outer.0
}

/// The width of the stem of `l`, a plain stem.
fn stem(font: &Path, style: &str) -> f64 {
    let c = contours(font, style, "l");
    c[0].1 - c[0].0
}

#[test]
fn the_left_side_of_a_is_as_heavy_as_a_stem_in_a_bold() {
    for (template, letter) in [("latin-basic", "a"), ("cyrillic-basic", "a-cy")] {
        let dir = tempfile::tempdir().unwrap();
        let out = loveletter()
            .args(["font", "new"])
            .arg(dir.path())
            .args(["--family", "Side", "--template", "latin-basic"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let font = dir.path().join("Side.designspace");
        if template != "latin-basic" {
            ok(&font, &["font", "add-template", template]);
        }
        ok(&font, &["glyph", "derive", "--all"]);
        let regular = left_side(&font, "Regular", letter);
        ok(&font, &["font", "add-style", "Bold", "--weight", "bold"]);
        // The Regular did not move when the Bold was made.
        assert_eq!(left_side(&font, "Regular", letter), regular, "{letter}");
        for style in ["Regular", "Bold"] {
            let side = left_side(&font, style, letter);
            // A heavier style may draw a crowded letter with a fraction of
            // its pen. The left side is as heavy as that pen draws a stem.
            let shown = ok(&font, &["glyph", "show", letter, "--in-style", style]);
            let own = shown["glyph"]["pen_scale"].as_f64().unwrap_or(1.0);
            let stem = stem(&font, style) * own;
            assert!(
                (side / stem - 1.0).abs() < 0.04,
                "{letter} in {style}: the left side is {side:.1} and its stem {stem:.1}"
            );
        }
    }
}
