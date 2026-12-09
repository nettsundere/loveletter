//! CLI blackbox test: `font qualities` reports the measured terminal shapes
//! beside the declared terminals. The measured shapes are the fraction of
//! serif feet (`serif_share`) and the mean flare, both read off the outlines.
//! `font measure --against` reads the same numbers off a built font that
//! stores no terminals at all. Below the UI layer because the reply is a CLI
//! surface; the apps show the same numbers.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::{Value, json};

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

fn drawn_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn terminals_measured_tell_a_serif_from_a_grotesque_and_survive_the_build() {
    let (_dir, ds) = drawn_font();

    // The template's default is a round end, as in a calm grotesque. Every
    // measured foot is about the stem width, and none counts as a serif.
    let sans = ok(&ds, &["font", "qualities"]);
    let sans_measured = &sans["terminals_measured"];
    assert!(sans_measured["count"].as_u64().unwrap() >= 10, "{sans}");
    assert!(f(&sans_measured["serif_share"]) < 0.05, "{sans}");
    assert!(f(&sans_measured["flare_ratio_mean"]) < 1.2, "{sans}");
    assert_eq!(sans["terminals"]["default"], "round", "{sans}");

    // A slab serif default redraws the same skeletons with serif feet. Most
    // feet are now wider than the stem, so the serif fraction is high.
    ok(
        &ds,
        &[
            "font",
            "set-style",
            "--rules",
            &json!({
                "terminal_default": {"kind": "serif", "reach": 0.9, "depth": 0.35},
                "stem_scale": 1.0,
                "hairline_ratio": 1.0,
                "overshoot": 10.0,
                "join_thinning": 0.15,
            })
            .to_string(),
        ],
    );
    let serif = ok(&ds, &["font", "qualities"]);
    let serif_measured = &serif["terminals_measured"];
    assert!(serif_measured["count"].as_u64().unwrap() >= 10, "{serif}");
    assert!(f(&serif_measured["serif_share"]) > 0.7, "{serif}");
    assert!(f(&serif_measured["flare_ratio_mean"]) > 2.0, "{serif}");
    assert_eq!(serif["terminals"]["default"], "serif", "{serif}");

    // The plain measure reply carries the same measured numbers.
    let measured = ok(&ds, &["font", "measure"]);
    assert!(
        (f(&measured["terminals_measured"]["serif_share"]) - f(&serif_measured["serif_share"]))
            .abs()
            < 0.001,
        "{serif} {measured}"
    );

    // A built font stores no terminal declarations, but its outlines have
    // the same shapes, so `--against` reads the same serif fraction and flare.
    let out = _dir.path().join("serif.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let against = ok(
        &ds,
        &["font", "measure", "--against", out.to_str().unwrap()],
    );
    let theirs = &against["theirs"]["terminals_measured"];
    assert!(
        (f(&theirs["serif_share"]) - f(&serif_measured["serif_share"])).abs() < 0.05,
        "serif {serif}, against {against}"
    );
    // 0.15, not 0.1: a foot whose two reaches sit at the edge of what
    // counts as balanced (see the font crate's `SERIF_BALANCE`) can fall
    // either side of it once the outline is rounded to the built font's
    // units, and one such foot moves the mean by a tenth.
    assert!(
        (f(&theirs["flare_ratio_mean"]) - f(&serif_measured["flare_ratio_mean"])).abs() < 0.15,
        "serif {serif}, against {against}"
    );
    // The declared default is design-only and stays out of the built font.
    assert!(against["theirs"].get("terminals").is_none(), "{against}");
}
