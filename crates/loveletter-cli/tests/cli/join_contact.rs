//! CLI blackbox test: some letters start with a lead-in from the low side.
//! When such a letter is entered from the high side (after o, v, w, b), it
//! loses the lead-in in that form. Nothing joins into the lead-in there, and
//! it would hang below the join.
//!
//! The test sits below the UI layer because the editor shows the letter, not
//! the forms that `font join on` makes of it.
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

fn ok(font: Option<&Path>, args: &[&str]) -> Value {
    let mut cmd = loveletter();
    if let Some(font) = font {
        cmd.arg("--font").arg(font);
    }
    let out = cmd.args(args).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn joined_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-cursive"],
        &[],
    )
}

#[test]
fn a_letter_entered_high_drops_its_low_lead_in() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    ok(Some(&ds), &["font", "join", "on", "--no-legibility"]);
    // n is drawn to be entered low, by a lead-in from the baseline.
    let n = ok(Some(&ds), &["glyph", "show", "n"])["glyph"].clone();
    let starts_low = |g: &Value| {
        g["strokes"].as_array().unwrap().iter().any(|s| {
            let path = s["skeleton"].as_str().unwrap().replace(',', " ");
            let nums: Vec<f64> = path
                .split_whitespace()
                .filter_map(|t| t.parse().ok())
                .collect();
            nums.len() >= 2 && nums[0] < 30.0 && nums[1] < 60.0
        })
    };
    assert!(
        starts_low(&n),
        "n starts with a lead-in from the baseline: {n}"
    );
    let high = ok(Some(&ds), &["glyph", "show", "n.join_in_high"])["glyph"].clone();
    assert!(
        !starts_low(&high),
        "entered from the high side, n keeps no lead-in from the baseline: {high}"
    );
}
