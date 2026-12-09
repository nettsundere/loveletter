//! CLI blackbox tests: a style can draw a glyph its own way, `glyph show`
//! says so, and `glyph match-family` takes the style back to the family's
//! drawing as one undo step of that style.
//!
//! This test sits below the UI layer because the apps show the override as a
//! marker on the cell, while the CLI reports it as a field with the style's
//! name, and the usage error has no UI counterpart.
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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn fails(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(!success && v["ok"] == false, "{args:?}: {v}");
    v["error"].clone()
}

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", "latin-basic"], &[])
}

fn shown_in_bold(font: &Path, name: &str) -> Value {
    ok(font, &["--in-style", "Bold", "glyph", "show", name])
}

#[test]
fn match_family_takes_a_styles_own_drawing_back_to_the_familys_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(
        &ds,
        &[
            "font",
            "add-style",
            "Bold",
            "--location",
            "Weight=700",
            "--weight",
            "bold",
        ],
    );
    let family = ok(&ds, &["glyph", "show", "o"])["glyph"].clone();
    let bold = shown_in_bold(&ds, "o");
    assert_eq!(bold["style"], "Bold", "{bold}");
    assert_eq!(bold["overridden"], false, "a fresh style follows: {bold}");

    // An edit kept in Bold alone gives Bold a drawing of its own.
    ok(
        &ds,
        &[
            "--in-style",
            "Bold",
            "--only",
            "glyph",
            "add-stroke",
            "o",
            "--id",
            "tick",
            "--role",
            "hairline",
            "--skeleton",
            "M 100 0 L 140 60",
        ],
    );
    let own = shown_in_bold(&ds, "o");
    assert_eq!(own["overridden"], true, "{own}");
    assert_eq!(
        own["glyph"]["strokes"].as_array().unwrap().len(),
        family["strokes"].as_array().unwrap().len() + 1,
        "{own}"
    );
    assert_eq!(
        ok(&ds, &["glyph", "show", "o"])["glyph"]["strokes"],
        family["strokes"],
        "the family's drawing stays"
    );
    let styles = ok(&ds, &["font", "styles"]);
    let bold_row = styles["styles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "Bold")
        .unwrap_or_else(|| panic!("{styles}"));
    assert!(
        bold_row["overridden"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "o"),
        "the style's own drawings are listed: {bold_row}"
    );

    // Matching the family takes the drawing back, in Bold alone.
    ok(&ds, &["--in-style", "Bold", "glyph", "match-family", "o"]);
    let back = shown_in_bold(&ds, "o");
    assert_eq!(back["overridden"], false, "{back}");
    assert_eq!(back["glyph"]["strokes"], family["strokes"], "{back}");

    // One undo step in Bold brings the own drawing back.
    let latest = ok(&ds, &["--in-style", "Bold", "history"])["entries"][0]["id"].to_string();
    ok(&ds, &["--in-style", "Bold", "undo", "--id", &latest]);
    let again = shown_in_bold(&ds, "o");
    assert_eq!(again["overridden"], true, "{again}");
    assert_eq!(
        again["glyph"]["strokes"].as_array().unwrap().len(),
        family["strokes"].as_array().unwrap().len() + 1,
        "{again}"
    );
}

#[test]
fn match_family_asked_of_the_first_style_says_which_style_to_name() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(
        &ds,
        &[
            "font",
            "add-style",
            "Bold",
            "--location",
            "Weight=700",
            "--weight",
            "bold",
        ],
    );
    let err = fails(&ds, &["glyph", "match-family", "o"]);
    assert_eq!(err["code"], "usage", "{err}");
    let hint = err["hint"].as_str().unwrap();
    assert!(hint.contains("--in-style"), "{err}");
    assert!(hint.contains("font styles"), "{err}");
}
