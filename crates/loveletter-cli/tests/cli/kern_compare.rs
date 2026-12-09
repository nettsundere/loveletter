//! CLI blackbox test: `kern compare` measures the pairs of a text against
//! reference fonts, the way that the owner compares them.
//!
//! For each pair, the command measures the white space at four percentiles
//! of the height, as a ratio to the white space between stems. It does this
//! in this font and at the median of the references. It then names the kern
//! that would meet that median without closing the near point past its
//! floor. The references are built from templates, so the test runs
//! anywhere. They are filtered the same way that `kern reference` filters
//! them.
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

fn fails(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .failure();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], false, "{v}");
    v["error"].clone()
}

fn new_font(family: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", family, "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// A reference font, built to a TTF, that shows it has spaced Latin (it
/// kerns `AV`, `To` and `Ta`). Its `To` gets the kern that the caller asks for.
fn reference_font(family: &str, to: &str) -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let (dir, ds) = new_font(family);
    ok(&ds, &["kern", "set", "A", "V", "-50"]);
    ok(&ds, &["kern", "set", "T", "o", to]);
    ok(&ds, &["kern", "set", "T", "a", "-40"]);
    let out = tempfile::tempdir().unwrap();
    let ttf = out.path().join(format!("{family}.ttf"));
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    (dir, out, ttf)
}

#[test]
fn kern_compare_reads_each_pair_over_the_stems_against_the_references_median() {
    // Two references kern To at −30 and −90, so their median lies between.
    let (_a_dir, _a_out, a) = reference_font("RefA", "-30");
    let (_b_dir, _b_out, b) = reference_font("RefB", "-90");
    let (_dir, ds) = new_font("Judge");
    let before = ok(&ds, &["kern", "list"])["pairs"].clone();
    let reply = ok(
        &ds,
        &[
            "kern",
            "compare",
            "--pairs",
            "To AV",
            "--with",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
        ],
    );
    // Both references count towards the median, as `kern reference` would
    // choose them.
    assert_eq!(reply["read"], 2, "{reply}");
    let references = reply["references"].as_array().unwrap();
    assert_eq!(references.len(), 2, "{reply}");
    for reference in references {
        assert!(reference["file"].as_str().unwrap().ends_with(".ttf"));
        assert!(reference["weight"].as_f64().unwrap() > 0.0);
    }
    let pairs = reply["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(), 2, "{reply}");
    let to = &pairs[0];
    assert_eq!(to["left"], "T");
    assert_eq!(to["right"], "o");
    assert_eq!(to["text"], "To");
    assert_eq!(to["voting"], 2, "{reply}");
    // Our unkerned pair and the references' median are both given at the four
    // percentiles, as ratios to the stems' white space. Each percentile is no
    // less than the one before.
    for side in ["ours", "references"] {
        let numbers: Vec<f64> = ["p10", "p25", "p50", "p75"]
            .iter()
            .map(|p| {
                to[side][p]
                    .as_f64()
                    .unwrap_or_else(|| panic!("{side}.{p}: {reply}"))
            })
            .collect();
        assert!(
            numbers.windows(2).all(|w| w[0] <= w[1]),
            "{side}: {numbers:?}"
        );
        assert!(numbers[0] > 0.0, "{side}: {numbers:?}");
    }
    assert_eq!(to["ours"]["kern"], 0.0, "{reply}");
    // The references kern T·o, and this font does not. Our pair is looser
    // than their median, so the kern that meets the median is negative.
    assert!(
        to["ours"]["p50"].as_f64().unwrap() > to["references"]["p50"].as_f64().unwrap(),
        "{reply}"
    );
    let meets = to["meets_median"]
        .as_f64()
        .expect("the kern that meets the median");
    assert!(meets < 0.0, "{reply}");
    assert!(to["held_by_floor"].is_boolean(), "{reply}");
    assert!(to["measure_gives"].is_number() || to["measure_gives"].is_null());
    // With T·o kerned at `meets_median`, the same shapes measure at the
    // median. This font then stands where the references stand.
    let kerned = ok(
        &ds,
        &["--dry-run", "kern", "set", "T", "o", &format!("{meets}")],
    );
    assert!(kerned["dry_run"].as_bool().unwrap_or(false), "{kerned}");
    // Nothing was written.
    assert_eq!(ok(&ds, &["kern", "list"])["pairs"], before);
    assert!(reply["unit"].as_str().unwrap().contains("stems"));
    // Without references, the command explains what to pass.
    let error = fails(&ds, &["kern", "compare", "--pairs", "To"]);
    assert_eq!(error["code"], "usage", "{error}");
    assert!(
        error["hint"].as_str().unwrap().contains("--with"),
        "{error}"
    );
    // The command refuses a text that has no pair that the font draws.
    let error = fails(
        &ds,
        &[
            "kern",
            "compare",
            "--pairs",
            "T",
            "--with",
            a.to_str().unwrap(),
        ],
    );
    assert_eq!(error["code"], "validation", "{error}");
}

#[test]
fn a_font_compared_with_itself_meets_its_own_kern() {
    // This reference is built from the font under test. Its median is the
    // font's own pair, so the kern that meets the median is the font's own
    // kern.
    let (_dir, ds) = new_font("Same");
    ok(&ds, &["kern", "set", "A", "V", "-50"]);
    ok(&ds, &["kern", "set", "T", "o", "-60"]);
    ok(&ds, &["kern", "set", "T", "a", "-40"]);
    let out = tempfile::tempdir().unwrap();
    let ttf = out.path().join("Same.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let reply = ok(
        &ds,
        &[
            "kern",
            "compare",
            "--pairs",
            "To",
            "--with",
            ttf.to_str().unwrap(),
        ],
    );
    let to = &reply["pairs"][0];
    assert_eq!(to["voting"], 1, "{reply}");
    assert_eq!(to["ours"]["kern"], -60.0, "{reply}");
    // Two stems measure 1.0 at every percentile, in the font and in the
    // reference, because the ratio divides their gap by the stems' own gap.
    let stems = ok(
        &ds,
        &[
            "kern",
            "compare",
            "--pairs",
            "HH",
            "--with",
            ttf.to_str().unwrap(),
        ],
    );
    for side in ["ours", "references"] {
        for p in ["p10", "p25", "p50", "p75"] {
            let v = stems["pairs"][0][side][p].as_f64().unwrap();
            assert!((v - 1.0).abs() <= 0.05, "{side}.{p} = {v}: {stems}");
        }
    }
    let meets = to["meets_median"].as_f64().unwrap();
    // The built font's outlines are rounded to its units, so the test allows
    // a unit or two of slack.
    assert!(
        (meets - -60.0).abs() <= 3.0,
        "the kern that meets the font's own median should be its own kern: {reply}"
    );
}

#[test]
fn kern_compare_reads_no_more_references_than_asked() {
    // Two references would count. With `--max 1`, only one of them counts.
    // The likeness measure reads a built font's stems separately from its
    // drawn source, so neither reference is fully alike. Both are read to
    // choose from. (A reference of full likeness ends the search, and one of
    // half likeness does not.)
    let (_a_dir, _a_out, a) = reference_font("RefA", "-30");
    let (_b_dir, _b_out, b) = reference_font("RefB", "-90");
    let (_dir, ds) = new_font("Judge");
    let (a, b) = (a.to_str().unwrap(), b.to_str().unwrap());
    let compare = |max: &'static str| {
        [
            "kern", "compare", "--pairs", "To", "--with", a, b, "--max", max,
        ]
    };
    let one = ok(&ds, &compare("1"));
    assert_eq!(one["max"], 1, "{one}");
    assert_eq!(one["references"].as_array().unwrap().len(), 1, "{one}");
    assert_eq!(one["looked_at"], 2, "{one}");
    assert_eq!(one["read"], 2, "{one}");
    assert_eq!(one["pairs"][0]["voting"], 1, "{one}");
    assert_eq!(one["references"][0]["weight"], 0.5, "{one}");
    // By default the command reads both, because two is fewer than 24.
    let both = ok(&ds, &["kern", "compare", "--pairs", "To", "--with", a, b]);
    assert_eq!(both["max"], 24, "{both}");
    assert_eq!(both["looked_at"], 2, "{both}");
    assert_eq!(both["references"].as_array().unwrap().len(), 2, "{both}");
    // With no references at all, there is nothing to compare.
    let error = fails(&ds, &compare("0"));
    assert_eq!(error["code"], "validation", "{error}");
    assert!(error["hint"].as_str().unwrap().contains("--max"), "{error}");
}
