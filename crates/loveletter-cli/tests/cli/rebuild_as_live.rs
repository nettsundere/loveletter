//! CLI blackbox test: a font that was just made by its commands rebuilds to
//! itself. A rebuild replays the recorded changes onto a fresh template, so
//! on a font that nobody touched in between it has nothing to change. It
//! used to follow a change of one op (`font set-style`) later than the live
//! command does, and a joined Cyrillic hand then came out with 104 glyphs
//! drawn otherwise: the leaving forms of the letters that are built on
//! other letters (Ё, Й, Ѓ).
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

#[test]
fn a_joined_hand_just_made_rebuilds_to_itself_after_a_style_change() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Cy", "--template", "cyrillic-cursive"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Cy.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "join", "on", "--no-legibility"]);
    ok(
        &font,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":66,"contrast":0.15}"#,
        ],
    );
    let rebuilt = ok(
        &font,
        &["font", "rebuild", "--onto", "cyrillic-cursive", "--dry-run"],
    );
    assert_eq!(
        rebuilt["glyphs"],
        serde_json::json!([]),
        "the rebuild would change glyphs of a font that nobody touched"
    );
    assert_eq!(rebuilt["skipped"], serde_json::json!([]), "{rebuilt}");
}
