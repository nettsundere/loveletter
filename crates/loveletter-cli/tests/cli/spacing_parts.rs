//! CLI e2e: `font space` leaves parts where their letters put them. A part
//! is, for example, a tail that several letters share. It has no code
//! point, the layout never sets it on its own, and other glyphs place it.
//! So it has no room of its own, and spacing it would move it inside every
//! letter that places it. The apps' Space Font runs the same function, so a
//! blackbox UI test would only repeat this one.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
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
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["ok"], true, "{args:?}: {v}");
    v["result"].clone()
}

fn latin_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

fn glyph(ds: &Path, name: &str) -> Value {
    ok(ds, &["glyph", "show", name])["glyph"].clone()
}

#[test]
fn font_space_leaves_a_part_where_its_letters_put_it() {
    let (_dir, ds) = latin_font();
    ok(&ds, &["glyph", "new", "_tail"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "_tail",
            "--strokes",
            r#"[{"id":"tail","skeleton":"M 40 0 L 40 -150"}]"#,
        ],
    );
    ok(&ds, &["glyph", "add-part", "n", "_tail", "--at", "400,0"]);
    let part = glyph(&ds, "_tail");
    let placed = tail_from_stem(&glyph(&ds, "n"));

    let spaced = ok(&ds, &["font", "space"])["spaced"].clone();
    let names: Vec<&str> = spaced
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["glyph"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"n"), "the letter is spaced: {names:?}");
    assert!(!names.contains(&"_tail"), "the part is not: {names:?}");

    let after = glyph(&ds, "_tail");
    assert_eq!(after["advance"], part["advance"]);
    assert_eq!(after["outline"], part["outline"], "the part did not move");
    assert_eq!(
        tail_from_stem(&glyph(&ds, "n")),
        placed,
        "the tail keeps its place on the letter"
    );
}

/// How far to the right of the letter's first stroke its part is placed.
fn tail_from_stem(n: &Value) -> f64 {
    let dx = n["components"][0]["transform"][4].as_f64().unwrap();
    let skeleton = n["strokes"][0]["skeleton"].as_str().unwrap();
    let x: f64 = skeleton
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .find_map(|t| t.parse().ok())
        .unwrap();
    dx - x
}
