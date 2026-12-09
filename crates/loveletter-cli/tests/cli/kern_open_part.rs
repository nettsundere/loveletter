//! CLI blackbox test: the kerning measure scores a pair by how its white is
//! distributed over the height, not by one mean. The near point (the 10th
//! percentile) is a floor that prevents crowding. The open part (the
//! median-to-p75 white) is the objective that the kern optimises. This test
//! draws a pair whose near point is tight and whose open part is even. It
//! proves that the measure reads the two apart: the near point sits below
//! the floor and the open part above it. So the pair is left alone, rather
//! than kerned by a single mean that would trade the two against each other.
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

#[test]
fn a_tight_near_point_holds_a_pair_with_an_even_open_part_alone() {
    let (_dir, ds) = new_font("latin-basic");
    // The right side of the pair: a flat stem near its advance's left edge,
    // so the pair's white is the left glyph's right side plus a small
    // constant. H, I and N are left alone, so the measure still reads the
    // stems' own white (the objective's target) off them.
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
    // The left side: a stem whose right edge bulges out toward the other
    // glyph at the bottom (the near point, tight) and stands at an even
    // distance from it above (the open part, even: about the stems' white).
    ok(&ds, &["glyph", "set-advance", "O", "--advance", "400"]);
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "O",
            "--strokes",
            r#"[{"id":"even","role":"stem","skeleton":"M 275 700 L 275 120"},{"id":"bulge","role":"stem","skeleton":"M 275 120 L 360 0"}]"#,
        ],
    );
    let pair = ok(&ds, &["kern", "explain", "O", "S"]);
    let m = &pair["measure"];
    let (near, floor, open) = (
        number(&m["near"]),
        number(&m["near_floor"]),
        number(&m["open"]),
    );
    // The measure reads the distribution: the near point (p10) is below the
    // floor, so it is a constraint, not the objective.
    assert!(
        near < floor,
        "the near point {near} should sit below the floor {floor}: {pair}"
    );
    // The open part (median-to-p75) is above the floor and even — near the
    // stems' white, which the floor is NEAR_FLOOR (0.8) of, so about 1.25
    // of the floor — not gaping.
    assert!(
        open > floor,
        "the open part {open} should sit above the floor {floor}: {pair}"
    );
    assert!(
        open < floor * 1.5,
        "the open part {open} should be even, not gaping, beside the floor {floor}: {pair}"
    );
    // A single mean would trade the tight near point against the even open
    // part and ask to move the pair. The measure holds the near point as a
    // floor, and the even open part calls for no change. So the pair is left
    // alone: no kern is asked for, and none is written.
    assert!(
        number(&m["white"]) >= 0.0,
        "the white should not ask to close a pair whose near point already crowds: {pair}"
    );
    assert!(m["kern"].is_null(), "the pair should be left alone: {pair}");
}
