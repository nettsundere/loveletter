//! CLI blackbox test: a letter built on a letter that is itself built on
//! another is drawn after both. The Cyrillic ѐ is a grave on е, and е is the
//! Latin e. A style change used to draw the glyphs built on changed glyphs
//! in the order in which it met them: ѐ first, through its grave, seated on
//! the е of the old pen. Its mark then stood a unit off, and setting the
//! same pen a second time moved it.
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
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// Where the glyph's mark sits, as its component's place.
fn mark_place(font: &Path, glyph: &str) -> (f64, f64) {
    let shown = ok(font, &["glyph", "show", glyph]);
    let mark = shown["glyph"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["base"] == "gravecomb")
        .unwrap_or_else(|| panic!("{glyph} carries no grave: {shown}"))
        .clone();
    (
        mark["transform"][4].as_f64().unwrap(),
        mark["transform"][5].as_f64().unwrap(),
    )
}

#[test]
fn a_mark_on_a_letter_built_on_a_letter_sits_as_on_that_letter() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Two", "--template", "latin-cursive"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Two.designspace");
    ok(&font, &["font", "add-template", "cyrillic-cursive"]);
    ok(&font, &["glyph", "derive", "--all"]);
    let pen = r#"{"shape":"ellipse","width":66,"contrast":0.15}"#;
    ok(&font, &["font", "set-style", "--pen", pen]);
    // е is the Latin e, so the grave of ѐ sits where the grave of è sits.
    let latin = mark_place(&font, "egrave");
    let once = mark_place(&font, "iegrave-cy");
    assert_eq!(once, latin, "ѐ against è after one change of the pen");
    // The same pen again leaves it there.
    ok(&font, &["font", "set-style", "--pen", pen]);
    assert_eq!(mark_place(&font, "iegrave-cy"), once, "the same pen again");
}
