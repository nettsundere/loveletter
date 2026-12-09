//! CLI blackbox test: `font measure --against` reads what a built font
//! stores: the measured overshoot and the kerning. The reply puts a shipping
//! font's numbers beside the source font's `font qualities` figures. Below
//! the UI layer because the reply is a CLI surface; the apps show the same
//! numbers.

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

#[test]
fn measure_against_reads_measured_overshoot_and_kerning() {
    let (dir, ds) = drawn_font();

    // A known overshoot rule sets the overshoot of the round letters. The
    // measured overshoot of the built font must match the source's.
    let mut rules = ok(&ds, &["font", "info"])["style"]["rules"].clone();
    rules["overshoot"] = json!(40.0);
    ok(&ds, &["font", "set-style", "--rules", &rules.to_string()]);

    // A hand kern pair, kept through the build.
    ok(&ds, &["kern", "set", "A", "V", "-60"]);

    let ours = ok(&ds, &["font", "qualities"]);
    let out = dir.path().join("ref.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let against = ok(
        &ds,
        &["font", "measure", "--against", out.to_str().unwrap()],
    );

    // The measured overshoot of the built outlines matches the source's,
    // within the rounding that the build applies to font units.
    let ours_overshoot = ours["overshoot"]["measured_mean"].as_f64().unwrap();
    let theirs_overshoot = against["theirs"]["overshoot"]["measured_mean"]
        .as_f64()
        .unwrap();
    assert!(
        (ours_overshoot - theirs_overshoot).abs() < 2.0,
        "overshoot: ours {ours_overshoot}, theirs {theirs_overshoot}"
    );
    assert!(theirs_overshoot > 30.0, "{against}");

    // The kern table round-trips: the same pairs and magnitudes.
    assert_eq!(
        against["theirs"]["kerning"]["pairs"].as_u64().unwrap(),
        ours["kerning"]["pairs"].as_u64().unwrap(),
        "ours {ours}, against {against}"
    );
    let tolerance = 1.0;
    assert!(
        (against["theirs"]["kerning"]["mean_magnitude"]
            .as_f64()
            .unwrap()
            - ours["kerning"]["mean_magnitude"].as_f64().unwrap())
        .abs()
            < tolerance,
        "ours {ours}, against {against}"
    );
    assert!(
        (against["theirs"]["kerning"]["max_magnitude"]
            .as_f64()
            .unwrap()
            - ours["kerning"]["max_magnitude"].as_f64().unwrap())
        .abs()
            < tolerance,
        "ours {ours}, against {against}"
    );
    assert!(
        against["theirs"]["kerning"]["max_magnitude"]
            .as_f64()
            .unwrap()
            >= 60.0,
        "{against}"
    );

    // A built font does not store the design intent: the overshoot rule, the
    // declared terminals, the pen angle, the join thinning. The reply leaves
    // them out rather than guessing. It reads the measured terminal shapes
    // off the outlines, under `terminals_measured`.
    assert!(
        against["theirs"]["overshoot"].get("rule").is_none(),
        "{against}"
    );
    assert!(against["theirs"].get("terminals").is_none(), "{against}");
}
