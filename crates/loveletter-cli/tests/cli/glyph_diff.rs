//! CLI e2e: `glyph diff` names what moved in a glyph since an earlier
//! change, as numbers.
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
fn glyph_diff_names_the_points_that_moved_since_the_last_change() {
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    // Nothing moved since the last change: the diff says so.
    let still = ok(&ds, &["glyph", "diff", "o"]);
    assert_eq!(
        still["strokes"]["changed"],
        Value::Array(Vec::new()),
        "{still}"
    );
    assert!(
        still["summary"].as_str().unwrap().contains("as it was"),
        "{still}"
    );

    // A wider left sidebearing slides every point of the skeleton right by
    // the same amount.
    let before = ok(&ds, &["glyph", "measure", "o"])["left_sidebearing"]
        .as_f64()
        .unwrap();
    let wanted = before + 40.0;
    ok(
        &ds,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &wanted.to_string(),
        ],
    );
    let diff = ok(&ds, &["glyph", "diff", "o"]);
    assert_eq!(diff["steps_back"], 1, "{diff}");
    assert_eq!(diff["added"], false);
    let changed = diff["strokes"]["changed"].as_array().unwrap();
    assert!(!changed.is_empty(), "{diff}");
    for stroke in changed {
        assert_eq!(stroke["redrawn"], false, "{stroke}");
        for point in stroke["points"].as_array().unwrap() {
            let (from, to) = (&point["from"], &point["to"]);
            let dx = to[0].as_f64().unwrap() - from[0].as_f64().unwrap();
            assert!((dx - 40.0).abs() < 0.6, "{point}");
            assert!(
                (point["by"].as_f64().unwrap() - 40.0).abs() < 0.6,
                "{point}"
            );
        }
    }
    assert!(diff["advance"].is_object(), "{diff}");
    assert!(
        diff["summary"].as_str().unwrap().contains("points"),
        "{diff}"
    );
    // The furthest place of the drawing from where it stood lies 40 units
    // away, sideways, as every point moved.
    let gap = &diff["farthest"];
    assert!(
        (gap["distance"].as_f64().unwrap() - 40.0).abs() < 1.0,
        "{gap}"
    );
    // The place is on one outline's left or right edge, which stand 40
    // units apart.
    let x = gap["at"].as_array().unwrap()[0].as_f64().unwrap();
    assert!(
        (x - before).abs() < 1.0 || (x - (before + 40.0)).abs() < 1.0,
        "{gap}"
    );
    assert!(
        gap["on"]
            .as_str()
            .is_some_and(|on| on == "before" || on == "after"),
        "{gap}"
    );

    // Two changes back is the font before the derive: the glyph was a
    // placeholder then, and the diff still answers.
    let two = ok(&ds, &["glyph", "diff", "o", "--steps", "2"]);
    assert_eq!(two["steps_back"], 2, "{two}");

    // A glyph added since is named as added.
    ok(&ds, &["glyph", "new", "zz", "--advance", "500"]);
    let added = ok(&ds, &["glyph", "diff", "zz"]);
    assert_eq!(added["added"], true, "{added}");
    assert!(added["farthest"].is_null(), "{added}");
}
