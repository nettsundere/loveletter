//! CLI blackbox test: `font qualities` reports the median and p10/p90 of
//! each measured quality, beside the mean and stddev. `--detailed` adds the
//! fan, the full set of percentiles p5/10/25/50/75/90/95. The reply also
//! gives the mass-centre of the ink. `font measure --against` reports the
//! same for a built font. This test sits below the UI layer because the
//! reply is a CLI surface; the apps show the same numbers.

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

fn close(a: f64, b: f64, tolerance: f64) {
    assert!(
        (a - b).abs() <= tolerance,
        "{a} is not within {tolerance} of {b}"
    );
}

/// One glyph drawn as a square, for the mass-centre tests. It spans
/// `left`..`right`, centred on the baseline band where `o` would sit.
fn square_outline(left: f64, right: f64) -> String {
    serde_json::json!([{ "path": format!("M {left} 50 L {right} 50 L {right} 450 L {left} 450 Z") }])
        .to_string()
}

/// A single-glyph font whose `o` is the given outline. The mass-centre of
/// the font then equals that glyph's bias.
fn one_o_font(outline: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args([
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "none",
        ])
        .assert()
        .success();
    let ds = dir.path().join("Demo.designspace");
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "o",
            "--advance",
            "500",
            "--unicode",
            "U+006F",
        ],
    );
    ok(&ds, &["glyph", "bake", "o"]);
    ok(&ds, &["glyph", "set-outline", "o", "--outline", outline]);
    (dir, ds)
}

#[test]
fn qualities_report_percentiles_and_the_detailed_fan() {
    let (_dir, ds) = drawn_font();

    // A known skew: nineteen pairs kerned 20, and one outlier kerned 200 by
    // hand. Magnitudes have a lower bound and a long upper tail. So the
    // mean sits above the median, and the outlier shows only past p90.
    let right = 'V';
    for left in 'B'..='T' {
        ok(
            &ds,
            &["kern", "set", &left.to_string(), &right.to_string(), "20"],
        );
    }
    ok(&ds, &["kern", "set", "U", "V", "200"]);

    let q = ok(&ds, &["font", "qualities"]);
    let kerning = &q["kerning"];
    assert_eq!(kerning["pairs"].as_u64().unwrap(), 20, "{q}");
    close(f(&kerning["median_magnitude"]), 20.0, 0.001);
    close(f(&kerning["p10_magnitude"]), 20.0, 0.001);
    close(f(&kerning["p90_magnitude"]), 20.0, 0.001);
    // The right tail moves the mean past the median, as the skew predicts.
    close(f(&kerning["mean_magnitude"]), 29.0, 0.001);
    assert!(
        f(&kerning["mean_magnitude"]) > f(&kerning["median_magnitude"]),
        "{q}"
    );
    // The fan appears only with --detailed, not in the headline.
    assert!(kerning.get("fan").is_none(), "{q}");

    // The other measured qualities have the headline numbers too.
    assert!(q["stem_weight"]["count"].as_u64().unwrap() >= 10, "{q}");
    assert!(q["set_width"]["count"].as_u64().unwrap() >= 10, "{q}");
    assert!(q["set_width"]["median_advance_to_upm"].is_f64(), "{q}");
    assert!(q["sidebearings"]["left_median"].is_f64(), "{q}");

    let d = ok(&ds, &["font", "qualities", "--detailed"]);
    let fan = &d["kerning"]["fan"];
    // p5/10/25/50/75/90 all fall in the 20-unit cluster; p95 reaches toward
    // the outlier.
    for p in ["p5", "p10", "p25", "p50", "p75", "p90"] {
        close(f(&fan[p]), 20.0, 0.001);
    }
    close(f(&fan["p95"]), 29.0, 0.01);
    // The fan rises from one tail to the other and never goes back down.
    let order = ["p5", "p10", "p25", "p50", "p75", "p90", "p95"];
    for pair in order.windows(2) {
        assert!(f(&fan[pair[0]]) <= f(&fan[pair[1]]), "{fan}");
    }
    // The other qualities have their fans too.
    assert!(d["stem_weight"]["fan"]["p50"].is_f64(), "{d}");
    assert!(d["set_width"]["fan"]["p50"].is_f64(), "{d}");
    assert!(d["sidebearings"]["left_fan"]["p50"].is_f64(), "{d}");
    assert!(d["sidebearings"]["right_fan"]["p50"].is_f64(), "{d}");
    assert!(d["mass_center"]["distance_fan"]["p50"].is_f64(), "{d}");
}

#[test]
fn tail_percentiles_are_omitted_below_the_minimum() {
    let (_dir, ds) = drawn_font();
    ok(&ds, &["kern", "set", "A", "V", "20"]);
    ok(&ds, &["kern", "set", "A", "W", "40"]);
    ok(&ds, &["kern", "set", "A", "X", "60"]);

    let q = ok(&ds, &["font", "qualities"]);
    let kerning = &q["kerning"];
    assert_eq!(kerning["pairs"].as_u64().unwrap(), 3, "{q}");
    // The median needs only three samples; the tails are not reported yet.
    close(f(&kerning["median_magnitude"]), 40.0, 0.001);
    assert!(kerning.get("p10_magnitude").is_none(), "{q}");
    assert!(kerning.get("p90_magnitude").is_none(), "{q}");

    let d = ok(&ds, &["font", "qualities", "--detailed"]);
    let fan = &d["kerning"]["fan"];
    close(f(&fan["p50"]), 40.0, 0.001);
    for p in ["p5", "p10", "p25", "p75", "p90", "p95"] {
        assert!(fan.get(p).is_none(), "{d}");
    }
}

#[test]
fn measure_against_reports_the_source_percentiles() {
    let (dir, ds) = drawn_font();
    ok(&ds, &["kern", "set", "A", "V", "-60"]);

    let ours = ok(&ds, &["font", "qualities"]);
    let out = dir.path().join("ref.ttf");
    ok(&ds, &["font", "build", "--out", out.to_str().unwrap()]);
    let against = ok(
        &ds,
        &["font", "measure", "--against", out.to_str().unwrap()],
    );

    // The built font is measured over the characters that this font draws.
    // So its percentiles describe the same set of glyphs, and match within
    // the rounding that a build applies to font units.
    let set_width = &against["theirs"]["set_width"];
    for key in [
        "median_advance_to_upm",
        "p10_advance_to_upm",
        "p90_advance_to_upm",
    ] {
        close(f(&set_width[key]), f(&ours["set_width"][key]), 0.001);
    }
    for key in ["median", "p10", "p90"] {
        close(
            f(&against["theirs_stems"][key]),
            f(&ours["stem_weight"][key]),
            1.0,
        );
    }
    for side in ["left", "right"] {
        for key in ["median", "p10", "p90"] {
            close(
                f(&against["theirs_sidebearings"][side][key]),
                f(&ours["sidebearings"][format!("{side}_{key}")]),
                1.0,
            );
        }
    }
    let mass = &against["theirs"]["mass_center"];
    for key in ["mean_x_bias", "mean_y_bias", "distance_median"] {
        close(f(&mass[key]), f(&ours["mass_center"][key]), 1.0);
    }
    // The kern table round-trips exactly.
    assert_eq!(
        against["theirs"]["kerning"]["pairs"].as_u64().unwrap(),
        ours["kerning"]["pairs"].as_u64().unwrap(),
        "{ours} {against}"
    );
}

#[test]
fn mass_center_is_zero_for_a_symmetric_glyph_and_shifts_with_it() {
    let (_dir, ds) = one_o_font(&square_outline(50.0, 450.0));
    let q = ok(&ds, &["font", "qualities"]);
    close(f(&q["mass_center"]["mean_x_bias"]), 0.0, 0.01);
    close(f(&q["mass_center"]["mean_y_bias"]), 0.0, 0.01);
    close(f(&q["mass_center"]["distance_median"]), 0.0, 0.01);

    // The same square, moved 75 units right of its cell centre.
    let (_dir, ds) = one_o_font(&square_outline(200.0, 450.0));
    let q = ok(&ds, &["font", "qualities"]);
    close(f(&q["mass_center"]["mean_x_bias"]), 75.0, 0.01);
    close(f(&q["mass_center"]["mean_y_bias"]), 0.0, 0.01);
    close(f(&q["mass_center"]["distance_median"]), 75.0, 0.01);
}
