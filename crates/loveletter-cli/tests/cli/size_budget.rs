//! CLI blackbox tests: `font build` reports the size of the built file and
//! where its bytes went. Over the budget (500 KB unless `--budget` sets
//! another), it warns and names the feature that made the file too big,
//! with its numbers.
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

fn reply(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = reply(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

#[test]
fn a_build_says_its_size_and_where_the_bytes_went() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let out = dir.path().join("Demo.ttf");
    let built = ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let size = &built["size"];
    let on_disk = std::fs::metadata(&out).unwrap().len();
    assert_eq!(size["bytes"].as_u64(), Some(on_disk), "{size}");
    assert_eq!(size["budget"], 500_000, "the web default");
    assert_eq!(size["over_budget"], false);
    assert!(size["warning"].is_null() && size["cause"].is_null());
    assert!(
        size["woff_bytes"].as_u64().unwrap() < on_disk,
        "compressed is smaller"
    );
    let features = size["features"].as_array().unwrap();
    let total: u64 = features.iter().map(|f| f["bytes"].as_u64().unwrap()).sum();
    assert_eq!(total, on_disk, "every byte is accounted for: {features:?}");
    let letters = features.iter().find(|f| f["feature"] == "letters").unwrap();
    let glyphs: u64 = features.iter().filter_map(|f| f["glyphs"].as_u64()).sum();
    assert_eq!(
        glyphs,
        built["glyph_count"].as_u64().unwrap(),
        "every glyph is counted once"
    );
    assert!(letters["glyphs"].as_u64().unwrap() > 200, "{letters}");
    assert!(features.iter().any(|f| f["feature"] == "hinting"));
}

#[test]
fn a_joined_font_over_budget_names_its_join_forms() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    ok(&ds, &["font", "join", "on"]);
    let out = dir.path().join("Hand.ttf");
    let built = ok(
        &ds,
        &[
            "font",
            "build",
            "--out",
            out.to_str().unwrap(),
            "--budget",
            "200KB",
        ],
    );
    let size = &built["size"];
    assert_eq!(size["budget"], 200_000);
    assert_eq!(size["over_budget"], true, "{size}");
    assert_eq!(size["cause"], "join forms", "{size}");
    let warning = size["warning"].as_str().unwrap();
    assert!(
        warning.contains("join forms") && warning.contains("Hand.ttf"),
        "{warning}"
    );
    assert!(size["hint"].as_str().unwrap().contains("font join check"));
    let forms = size["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["feature"] == "join forms")
        .unwrap();
    assert!(forms["glyphs"].as_u64().unwrap() > 100, "{forms}");
    assert!(forms["share"].as_f64().unwrap() > 0.3, "{forms}");
    // The command writes the built font all the same: over the budget it
    // warns, but it does not refuse.
    assert!(out.exists());
    // Within a bigger budget, no warning.
    let roomy = ok(
        &ds,
        &[
            "font",
            "build",
            "--out",
            out.to_str().unwrap(),
            "--budget",
            "5MB",
        ],
    );
    assert_eq!(roomy["size"]["over_budget"], false);
}

#[test]
fn a_budget_that_is_not_a_size_is_refused_in_plain_words() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let out = dir.path().join("Demo.ttf");
    let v = reply(
        &ds,
        &[
            "font",
            "build",
            "--out",
            out.to_str().unwrap(),
            "--budget",
            "big",
        ],
    );
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "usage");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--budget 500KB"),
        "{v}"
    );
    assert!(!out.exists(), "nothing is built");
}
