//! CLI blackbox test: the kerning measure weights white by how enclosed it
//! is. White open to the top or the bottom — the hole under Г's arm or T's
//! bar — counts less than white enclosed above and below by ink (a notch, a
//! counter). So the measure does not count a long arm as a gap, which the kern
//! would then try to close into a collision.
//!
//! Two left glyphs face the same right stem, and differ only in whether the
//! white is closed below. One is an arm over a long stem (Г): the white under
//! the arm runs open to the bottom, so the measure discounts it. The other
//! closes the same white with a second arm below (a notch): the white is
//! enclosed, so it counts in full. The measure finds the same near point for
//! both pairs, because the tight rows are the same arm. Both pairs also have
//! the same target white, so only the open part differs. The open side has
//! *more* geometric white, because the measure finds an open slope deeper than
//! a closed notch. Yet the measure's open part comes out nearly alike for the
//! two: the open white is discounted, so its extra white does not count in full.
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

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn new_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number: {v}"))
}

/// The measure of `O`·`S` with O's right side set by `strokes`, returned as
/// the near point and the open part (median-to-p75 white).
fn read(ds: &Path, strokes: &str) -> (f64, f64) {
    ok(ds, &["glyph", "set-skeleton", "O", "--strokes", strokes]);
    let m = &ok(ds, &["kern", "explain", "O", "S"])["measure"];
    (number(&m["near"]), number(&m["open"]))
}

#[test]
fn open_white_counts_less_than_enclosed_white() {
    let (_dir, ds) = new_font("latin-basic");
    // Square ends at a pen of 80, the style that the measure's weights were
    // fitted on. The arms below then end where they are drawn, so the open
    // and the enclosed side reach the same near point.
    let mut rules = ok(&ds, &["font", "info"])["style"]["rules"].clone();
    rules["terminal_default"] = serde_json::json!({ "kind": "butt" });
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--pen",
            r#"{"shape":"ellipse","width":80,"contrast":0.1}"#,
            "--rules",
            &rules.to_string(),
        ],
    );
    // Space the stems as close as they were then. The white that the stems
    // keep is the target that the measure compares both sides against.
    ok(&ds, &["font", "space", "--tightness", "0.6"]);
    // The right side of the pair: a flat stem near its advance's left edge,
    // so the pair's white is the left glyph's right side plus a small
    // constant. H, I and N are left alone, so the measure still reads the
    // stems' own white (its target) off them.
    ok(&ds, &["glyph", "set-advance", "S", "--advance", "400"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "S",
            "--strokes",
            r#"[{"id":"stem","role":"stem","skeleton":"M 60 700 L 60 0"}]"#,
        ],
    );
    ok(&ds, &["glyph", "set-advance", "O", "--advance", "400"]);
    // The open side: an arm at the top over a long stem. The white under the
    // arm runs open to the bottom, so the measure discounts it.
    let (near_open, open) = read(
        &ds,
        r#"[{"id":"stem","role":"stem","skeleton":"M 140 700 L 140 0"},{"id":"arm","role":"stem","skeleton":"M 140 660 L 340 660"}]"#,
    );
    // The enclosed side: the same arm and stem, closed below by a second
    // arm, so the white between the arms is enclosed and counts in full.
    let (near_enclosed, enclosed) = read(
        &ds,
        r#"[{"id":"stem","role":"stem","skeleton":"M 140 620 L 140 80"},{"id":"arm","role":"stem","skeleton":"M 140 660 L 340 660"},{"id":"bottom","role":"stem","skeleton":"M 140 60 L 340 60"}]"#,
    );
    // The two differ only in enclosure. Their tight rows are the same arm, so
    // the measure finds the same near point for both.
    assert!(
        (near_open - near_enclosed).abs() < 0.1,
        "the near point is the same arm: open {near_open}, enclosed {near_enclosed}"
    );
    // The open side has more geometric white, because the measure finds an
    // open slope deeper than a closed notch. But its white is discounted, so
    // the measure's open part does not count that extra white in full, and
    // the two stay close.
    assert!(
        open > enclosed,
        "the open side still reads a little more: open {open}, enclosed {enclosed}"
    );
    assert!(
        open < enclosed * 1.05,
        "the open white is discounted, so its extra white does not count in full: open {open}, enclosed {enclosed}"
    );
}
