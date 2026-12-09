//! CLI blackbox test: `font space` spaces a joined font that leans steeply.
//! The rule reads a letter drawn to join beside its body, and the op moves
//! the body. In a slanted font the rule used to read the sides beside the
//! ink, joins and all, so a joined `l` at 22 degrees came out with a width
//! below zero and the whole run failed. An error about a width also names
//! its glyph.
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

fn run(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let v = run(font, args);
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

#[test]
fn a_steeply_slanted_joined_font_is_spaced() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Lean", "--template", "latin-cursive"])
        .args(["--proportions", "script"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Lean.designspace");
    ok(&font, &["font", "set-metrics", "--italic-angle", "-22"]);
    ok(&font, &["glyph", "derive", "--all"]);
    ok(&font, &["font", "space"]);
    // The letter keeps a width that holds its body.
    let l = ok(&font, &["glyph", "measure", "l"]);
    assert!(
        l["advance"].as_f64().unwrap() > 100.0,
        "l is {} wide",
        l["advance"]
    );
    // A second run finds every side where the rule puts it.
    let before = ok(&font, &["glyph", "measure", "l"])["advance"].clone();
    ok(&font, &["font", "space"]);
    assert_eq!(ok(&font, &["glyph", "measure", "l"])["advance"], before);
}

#[test]
fn sides_that_leave_no_width_name_the_glyph() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Narrow"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Narrow.designspace");
    ok(&font, &["glyph", "derive", "l"]);
    let v = run(
        &font,
        &[
            "glyph",
            "set-sidebearings",
            "l",
            "--left",
            "-400",
            "--right",
            "-400",
        ],
    );
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"]["details"]["glyph"], "l", "{v}");
    let hint = v["error"]["hint"].as_str().unwrap_or_default();
    assert!(hint.contains("glyph set-advance l"), "{v}");
}
