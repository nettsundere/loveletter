//! CLI blackbox tests for a monospace font at a heavy weight. loveletter
//! relieves the crowded m in its cell, and the built font declares itself
//! monospace in the tables that font pickers read. These tests sit below the
//! UI layer because the CLI reports the measures and the built file's tables;
//! the apps show the same drawing.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value;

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
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// A 600-unit monospace font drawn from the Latin template.
fn monospace_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Mono",
            "--style",
            "Regular",
            "--monospace",
            "600",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
fn a_bold_monospace_m_keeps_its_counters_open_with_a_thinner_middle_stem() {
    let (_dir, ds) = monospace_font();
    // The Regular m is not crowded, so it is drawn as it always was.
    let regular = ok(&ds, &["glyph", "measure", "m"]);
    assert!(regular.get("crowded_stems").is_none(), "{regular}");

    ok(&ds, &["font", "add-style", "Bold", "--weight", "bold"]);
    let n = ok(&ds, &["glyph", "measure", "n", "--in-style", "Bold"]);
    let m = ok(&ds, &["glyph", "measure", "m", "--in-style", "Bold"]);
    let n_counter = numbers(&n["counters"])[0];
    let n_stem = numbers(&n["vertical_stems"])[0];

    // The measure of m reports how loveletter relieved it.
    let relief = &m["crowded_stems"];
    assert!(relief["inner_share"].as_f64().unwrap() < 1.0, "{m}");

    // Its counters stay open, at least two fifths of the counter of n.
    // Shipped monospace Bolds keep them that open. The test measures the
    // outline and allows one unit of slack.
    for c in numbers(&m["counters"]) {
        assert!(
            c >= 0.4 * n_counter - 1.0,
            "m counter {c} vs n {n_counter}: {m}"
        );
    }
    // The outer stems are as heavy as the n's; the middle one is thinner.
    let stems = numbers(&m["vertical_stems"]);
    assert_eq!(stems.len(), 3, "{m}");
    let (left, middle, right) = (stems[0], stems[1], stems[2]);
    assert!(
        (left - n_stem).abs() < 2.0 && (right - n_stem).abs() < 2.0,
        "{m}"
    );
    assert!(middle < 0.9 * left, "middle {middle} vs outer {left}: {m}");
    // The cell still has white at its edges.
    assert!(m["left_sidebearing"].as_f64().unwrap() > 0.0, "{m}");
}

#[test]
fn a_built_monospace_font_is_listed_as_monospace() {
    let (dir, ds) = monospace_font();
    let out = dir.path().join("Mono.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(&out).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    assert_eq!(
        font.post().unwrap().is_fixed_pitch(),
        1,
        "post.isFixedPitch"
    );
    let panose = font.os2().unwrap().panose_10().to_vec();
    assert_eq!(panose[0], 2, "PANOSE family: Latin text");
    assert_eq!(panose[3], 9, "PANOSE proportion: monospaced");

    // When the font is proportional again, the flags are removed.
    ok(&ds, &["font", "set-monospace", "--off"]);
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let bytes = std::fs::read(&out).unwrap();
    let font = FontRef::new(&bytes).unwrap();
    assert_eq!(font.post().unwrap().is_fixed_pitch(), 0);
    assert_ne!(font.os2().unwrap().panose_10()[3], 9);
}
