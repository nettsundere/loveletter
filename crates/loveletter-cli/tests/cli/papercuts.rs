//! CLI blackbox tests: three small papercuts from the plan's tool backlog.
//! Each test keeps its fix in place so that the papercut cannot come back.
//!
//! 1. `font build --out <file>` on a multi-style family builds each style and
//!    names it from the file name (`out.ttf` -> `out-Bold.ttf`). It never refuses.
//! 2. `glyph remove-part` takes every placement of the named part out of the
//!    glyph, not just the last.
//! 3. `glyph set-components --help` says `none` clears, and `none` really
//!    clears, so the help and the command agree.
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

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

/// A single-style Latin font, on which the papercuts appeared.
fn latin() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[],
    )
}

#[test]
fn a_file_out_builds_every_style_of_a_family_from_its_stem() {
    let (dir, ds) = latin();
    ok(&ds, &["font", "add-style", "Bold", "--weight", "keep"]);
    let stem = dir.path().join("family.ttf");
    let built = ok(&ds, &["font", "build", "--out", stem.to_str().unwrap()]);
    let paths: Vec<&str> = built["styles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["path"].as_str().unwrap())
        .collect();
    let regular = dir.path().join("family-Regular.ttf");
    let bold = dir.path().join("family-Bold.ttf");
    assert_eq!(
        paths,
        vec![regular.to_str().unwrap(), bold.to_str().unwrap()],
        "{built}"
    );
    assert!(regular.exists() && bold.exists(), "{paths:?}");
}

#[test]
fn remove_part_takes_every_placement_of_that_part() {
    let (_dir, ds) = latin();
    ok(&ds, &["glyph", "new", "o.double", "--advance", "1200"]);
    ok(&ds, &["glyph", "add-part", "o.double", "o"]);
    ok(
        &ds,
        &["glyph", "add-part", "o.double", "o", "--at", "600,0"],
    );
    assert_eq!(
        glyph(&ds, "o.double")["components"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    ok(&ds, &["glyph", "remove-part", "o.double", "o"]);
    assert_eq!(glyph(&ds, "o.double")["components"], serde_json::json!([]));
    // A second request names what is left to drop, with a next step.
    let again = fails(&ds, &["glyph", "remove-part", "o.double", "o"]);
    assert!(
        again["hint"].as_str().unwrap().contains("add-part"),
        "{again}"
    );
}

#[test]
fn set_components_help_matches_none_clearing() {
    // The help says that `none` clears, in the form a person types it.
    let out = loveletter()
        .args(["glyph", "set-components", "--help"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("none clears"), "{text}");

    // And `none` really clears, as `[]` does.
    let (_dir, ds) = latin();
    ok(&ds, &["glyph", "new", "o.double", "--advance", "1200"]);
    ok(&ds, &["glyph", "add-part", "o.double", "o"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-components",
            "o.double",
            "--components",
            "none",
        ],
    );
    assert_eq!(glyph(&ds, "o.double")["components"], serde_json::json!([]));
    ok(&ds, &["glyph", "add-part", "o.double", "o"]);
    ok(
        &ds,
        &["glyph", "set-components", "o.double", "--components", "[]"],
    );
    assert_eq!(glyph(&ds, "o.double")["components"], serde_json::json!([]));
}
