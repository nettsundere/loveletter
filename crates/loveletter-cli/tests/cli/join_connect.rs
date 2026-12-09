//! CLI blackbox test: `font join connect <left> <right>` connects a pair of
//! joined letters that the measure reports as meeting weakly or only at a
//! tangent. The command lengthens the exit stroke of the left letter, so that
//! its ink overlaps the bowl of the next letter at mid-thickness. It rounds a
//! flat-cut exit terminal, so that the upstroke of a pointed pen keeps its
//! ink. Then it scores the pair again. The test sits below the UI layer
//! because it reads the touched-up form and the new score from the font
//! files, not from the accessibility tree.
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

fn run(font: &Path, args: &[&str]) -> (bool, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.success(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (success, v) = run(font, args);
    assert!(success && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

fn joined_font(template: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), template);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    (dir, ds)
}

/// The first scored pair that satisfies `wanted`, named `(left, right)`.
fn first_pair(ds: &Path, wanted: impl Fn(&Value) -> bool) -> (String, String) {
    let check = ok(ds, &["font", "join", "check", "--no-legibility"]);
    let pair = check["pairs"]
        .as_array()
        .expect("join check lists pairs")
        .iter()
        .find(|p| wanted(p))
        .expect("a pair of this kind exists in the joined hand");
    (
        pair["left"].as_str().unwrap().to_owned(),
        pair["right"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn connect_leaves_a_pair_that_already_overlaps_alone() {
    let (_dir, ds) = joined_font("latin-cursive");

    // A pair whose ink already overlaps (with no gap in it) is solid.
    // Connecting it changes nothing, instead of pushing a healthy exit
    // through the bowl of the neighbour.
    let (left, right) = first_pair(&ds, |p| {
        p["broken"] == false && p["gap"].as_f64().unwrap_or(0.0) <= 0.0
    });
    let r = ok(&ds, &["font", "join", "connect", &left, &right]);
    assert_eq!(r["left"], left.as_str(), "{r}");
    assert_eq!(r["right"], right.as_str(), "{r}");
    assert_eq!(r["changed"], false, "{r}");
    assert_eq!(r["extended_by"], 0.0, "{r}");
    assert_eq!(r["terminal_fixed"], false, "{r}");
    assert_eq!(r["before"], r["after"], "{r}");
    assert_eq!(r["check"]["left"], left.as_str(), "{r}");
    assert_eq!(r["check"]["right"], right.as_str(), "{r}");
    assert!(r["next_step"].as_str().unwrap().contains("already"), "{r}");
}

#[test]
fn connect_extends_a_weak_pair_and_keeps_its_shape() {
    let (_dir, ds) = joined_font("latin-cursive");

    // A pair that the measure reports as meeting weakly (a gap between the
    // ink, or no ink at the seam). The command lengthens the exit reach of the
    // left letter, rounds a flat-cut terminal, and scores the pair again to
    // confirm.
    let (left, right) = first_pair(&ds, |p| {
        p["broken"] == true || p["gap"].as_f64().unwrap_or(0.0) > 0.0
    });
    let r = ok(&ds, &["font", "join", "connect", &left, &right]);
    assert_eq!(r["left"], left.as_str(), "{r}");
    assert_eq!(r["right"], right.as_str(), "{r}");
    assert_eq!(r["changed"], true, "{r}");
    assert!(r["extended_by"].as_f64().unwrap() > 0.0, "{r}");
    assert!(r["before"].as_f64().unwrap().is_finite(), "{r}");
    assert!(r["after"].as_f64().unwrap().is_finite(), "{r}");
    assert_eq!(r["check"]["left"], left.as_str(), "{r}");
    assert_eq!(r["check"]["right"], right.as_str(), "{r}");
    assert!(
        r["next_step"].as_str().unwrap().contains("join check"),
        "{r}"
    );

    // The exit form is still a glyph with its `exit` anchor and its strokes:
    // the touch-up changed its reach, not the shape of its letter.
    let exit_form = r["exit_form"].as_str().unwrap().to_owned();
    let g = ok(&ds, &["glyph", "show", &exit_form])["glyph"].clone();
    assert!(
        g["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "exit"),
        "the exit form keeps its exit anchor: {g}"
    );
    assert!(!g["strokes"].as_array().unwrap().is_empty(), "{g}");
}

#[test]
fn connect_refuses_a_pair_that_does_not_join() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");

    // The letters of a print hand do not join: the command names the next
    // step instead of guessing.
    let (success, v) = run(&ds, &["font", "join", "connect", "a", "b"]);
    assert!(!success, "{v}");
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font join on"),
        "{v}"
    );
}

#[test]
fn connect_reach_is_put_on_once_however_often_the_font_is_joined_again() {
    let (_dir, ds) = joined_font("latin-cursive");
    let (left, right) = first_pair(&ds, |p| {
        p["broken"] == true || p["gap"].as_f64().unwrap_or(0.0) > 0.0
    });
    let r = ok(&ds, &["font", "join", "connect", &left, &right]);
    assert_eq!(r["changed"], true, "{r}");
    let exit_form = r["exit_form"].as_str().unwrap().to_owned();
    let strokes = |name: &str| ok(&ds, &["glyph", "show", name])["glyph"]["strokes"].clone();

    // The reach is a join parameter: a run applies it to the exit of the
    // letter while it draws the forms. The run after the touch-up draws the
    // left letter again, with its reach applied.
    let first = ok(&ds, &["font", "join", "on", "--no-legibility"]);
    assert!(
        first["redrawn"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l == left.as_str()),
        "the touched-up letter is drawn again: {first}"
    );
    let letter_once = strokes(&left);
    let exit_form_once = strokes(&exit_form);

    // A whole run after that draws every letter again from the current font,
    // with the reach already applied. The run applies the reach once, not a
    // second time. The skeleton of the letter and its exit form stay as the
    // first run left them, and the run changes nothing.
    let whole = ok(&ds, &["font", "join", "on", "--no-legibility", "--redraw"]);
    assert_eq!(
        whole["reply"],
        Value::Null,
        "a whole run on the joined font changes nothing: {whole}"
    );
    assert_eq!(
        strokes(&left),
        letter_once,
        "the letter's skeleton did not grow by its reach again"
    );
    assert_eq!(strokes(&exit_form), exit_form_once, "nor did its exit form");
}
