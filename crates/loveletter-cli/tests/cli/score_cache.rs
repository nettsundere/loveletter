//! CLI blackbox tests: the review of the whole font is remembered glyph by
//! glyph. `font score` and `font review` review every glyph in the same way
//! until the glyph, or what it is compared with, changes. So a second run on
//! an unchanged font reads each glyph's findings from
//! `.loveletter/review-cache.json` instead of reviewing it again. After an
//! edit, only the glyphs that the edit moved are reviewed again, and the
//! reply is the reply of a review of every glyph. This test sits below the
//! UI layer because the timing lines that prove the skip come only from the
//! CLI's own blocks. The apps show the same review and score that the CLI
//! computes.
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

fn run(font: &Path, args: &[&str]) -> (bool, Value, String) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (out.status.success(), v, stderr)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v, _) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The same as [`run`], with the timing lines on, so that the skip is visible.
fn timed(font: &Path, args: &[&str]) -> (bool, Value, String) {
    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    (out.status.success(), v, stderr)
}

/// A new font from the Latin template, with its letters drawn.
fn font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(&["--family", "Demo", "--template", "latin-basic"], &[])
}

/// The review cache file beside a font made in `dir`.
fn cache_file(dir: &Path) -> PathBuf {
    dir.join(".loveletter").join("review-cache.json")
}

#[test]
fn a_repeat_score_on_an_unchanged_font_reports_the_remembered_review() {
    let (dir, ds) = font();
    let first = ok(&ds, &["font", "score"]);
    // The first run wrote the cache beside the font.
    let cache = cache_file(dir.path());
    assert!(
        cache.is_file(),
        "the review cache is written: {}",
        cache.display()
    );

    // A second run reports the same verdict and does not review again: it
    // reads the cache, and the review block never runs.
    let (success, second, stderr) = timed(&ds, &["font", "score"]);
    assert!(success && second["ok"] == true, "{second}");
    assert_eq!(second["result"], first, "an unchanged font scores the same");
    assert!(
        stderr.contains("review: cache"),
        "the cache is asked: {stderr}"
    );
    assert_eq!(
        reviewed_again(&stderr).0,
        0,
        "no glyph was reviewed again: {stderr}"
    );

    // A change to the font moves the stamps of the glyphs that it changed,
    // so they are reviewed again, and the verdict follows the change.
    ok(&ds, &["glyph", "delete", "o", "--with-dependents"]);
    let third = ok(&ds, &["font", "score"]);
    assert_ne!(third, first, "a changed font scores afresh");
}

#[test]
fn a_repeat_review_on_an_unchanged_font_reports_the_remembered_review() {
    let (_dir, ds) = font();
    let first = ok(&ds, &["font", "review"]);
    let (success, second, stderr) = timed(&ds, &["font", "review"]);
    assert!(success && second["ok"] == true, "{second}");
    assert_eq!(
        second["result"], first,
        "an unchanged font reviews the same"
    );
    assert!(
        stderr.contains("review: cache"),
        "the cache is asked: {stderr}"
    );
    assert_eq!(
        reviewed_again(&stderr).0,
        0,
        "no glyph was reviewed again: {stderr}"
    );
}

/// How many glyphs a timed review reviewed again, of how many, from its
/// timing line `review: glyphs reviewed again (3 of 1657)`.
fn reviewed_again(stderr: &str) -> (usize, usize) {
    let line = stderr
        .lines()
        .find_map(|l| l.strip_prefix("timing: review: glyphs reviewed again ("))
        .unwrap_or_else(|| panic!("no count of the glyphs reviewed again: {stderr}"));
    let (again, of) = line
        .trim_end_matches(')')
        .split_once(" of ")
        .unwrap_or_else(|| panic!("{line}"));
    (again.parse().unwrap(), of.parse().unwrap())
}

/// The reply of `font review` as the CLI prints it, with the cache on or
/// off, and the timing lines.
fn review_bytes(font: &Path, cache: bool) -> (Vec<u8>, String) {
    let mut cmd = loveletter();
    cmd.env("LOVELETTER_TIMING", "1");
    if !cache {
        cmd.env("LOVELETTER_NO_REVIEW_CACHE", "1");
    }
    let out = cmd
        .arg("--font")
        .arg(font)
        .args(["font", "review"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    (
        out.stdout,
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// After an edit to one ideograph, to a part that others are built from, or
/// to one letter, the next review reviews only the glyphs that the edit
/// moved and the glyphs compared with them. Its reply is byte for byte the
/// reply of a review of every glyph with nothing remembered.
#[test]
fn after_an_edit_only_the_moved_glyphs_are_reviewed_and_the_reply_is_unchanged() {
    let pen = serde_json::json!({ "shape": "round", "width": 80.0, "contrast": 0.0 }).to_string();
    let (_dir, ds) = crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[
            &["font", "set-style", "--pen", &pen],
            &["font", "add-template", "latin-basic"],
            &["glyph", "derive", "--all"],
        ],
    );
    // The first review keeps every glyph's findings.
    let (first, stderr) = review_bytes(&ds, true);
    let (again, total) = reviewed_again(&stderr);
    assert_eq!(again, total, "nothing was kept yet: {stderr}");
    assert_eq!(
        first,
        review_bytes(&ds, false).0,
        "the first review is a full one"
    );

    let edits: [&[&str]; 3] = [
        // An ideograph drawn lighter: its colour, and nothing else, moves.
        &["glyph", "set-pen-scale", "uni4E2D", "--scale", "0.9"],
        // A part that other characters are built from: they are drawn
        // again, and they and the part are reviewed again.
        &["glyph", "transform", "uni53E3", "--scale-x", "0.96"],
        // A letter: every letter is compared with the others.
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            "2",
            "--right",
            "2",
        ],
    ];
    for edit in edits {
        ok(&ds, edit);
        let (remembered, stderr) = review_bytes(&ds, true);
        // The edited glyphs are reviewed again, and the rest keep their
        // findings. An edit to a letter reviews every letter, which is
        // still far from every glyph of a Han font.
        let (again, total) = reviewed_again(&stderr);
        assert!(
            again > 0 && again < total,
            "{edit:?} reviewed {again} of {total} glyphs again: {stderr}"
        );
        let (fresh, _) = review_bytes(&ds, false);
        assert!(
            remembered == fresh,
            "{edit:?}: the remembered review differs from a full one:\n{}\n{}",
            String::from_utf8_lossy(&remembered),
            String::from_utf8_lossy(&fresh)
        );
    }
}

#[test]
fn the_cache_can_be_turned_off() {
    let (dir, ds) = font();
    // With the cache off, the score still runs, only without remembering.
    let out = loveletter()
        .env("LOVELETTER_NO_REVIEW_CACHE", "1")
        .arg("--font")
        .arg(&ds)
        .args(["font", "score"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        !cache_file(dir.path()).exists(),
        "no cache is written while the memory is off"
    );
}
