//! CLI blackbox test: in a monospace font one side names the other. The two
//! sides of a glyph add up to what the cell leaves beside its ink, so `glyph
//! set-sidebearings --left` alone moves the glyph in its cell. It used to be
//! refused with a hint that already held the right side to type.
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

fn sides(font: &Path, glyph: &str) -> (f64, f64, f64) {
    let m = ok(font, &["glyph", "measure", glyph]);
    (
        m["left_sidebearing"].as_f64().unwrap(),
        m["right_sidebearing"].as_f64().unwrap(),
        ok(font, &["glyph", "show", glyph])["glyph"]["advance"]
            .as_f64()
            .unwrap(),
    )
}

#[test]
fn one_side_moves_a_glyph_in_its_cell() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Cell", "--monospace", "600"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.path().join("Cell.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    let (left, right, advance) = sides(&font, "o");
    assert_eq!(advance, 600.0);
    let beside = left + right;

    // The left side alone: the right side takes the rest of the cell.
    ok(&font, &["glyph", "set-sidebearings", "o", "--left", "40"]);
    let (l, r, a) = sides(&font, "o");
    assert_eq!(a, 600.0);
    assert!((l - 40.0).abs() < 0.6, "left {l}");
    assert!((l + r - beside).abs() < 0.6, "the sides add up: {l} + {r}");

    // The right side alone.
    ok(&font, &["glyph", "set-sidebearings", "o", "--right", "50"]);
    let (l, r, a) = sides(&font, "o");
    assert_eq!(a, 600.0);
    assert!((r - 50.0).abs() < 0.6, "right {r}");
    assert!((l + r - beside).abs() < 0.6, "the sides add up: {l} + {r}");

    // Two sides that do not fit the cell are still refused, with the pair
    // that does.
    let refused = run(
        &font,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            "40",
            "--right",
            "40",
        ],
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("left 40 goes with right"),
        "{refused}"
    );
    assert_eq!(sides(&font, "o").2, 600.0);
}

#[test]
fn outside_a_monospace_font_one_side_moves_the_advance() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Free"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.path().join("Free.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    let (left, right, advance) = sides(&font, "o");
    ok(
        &font,
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            &format!("{}", left + 20.0),
        ],
    );
    let (_, r, a) = sides(&font, "o");
    assert!((a - advance - 20.0).abs() < 0.6, "the advance grew: {a}");
    assert!((r - right).abs() < 0.6, "the right side stayed: {r}");
}
