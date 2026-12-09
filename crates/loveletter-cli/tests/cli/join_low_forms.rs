//! CLI blackbox test: a low-entry letter drawn to join gets two forms:
//! - the word-end form `join_in_low`, with an entry and no exit;
//! - the mid-word form `join_in_low_out`, with an entry and an exit.
//!
//! So a letter at the end of a word keeps no exit where nothing follows it.
//! A letter in the middle of a word still joins on both sides through the
//! base glyph. This test sits below the UI layer, because the anchors of the
//! forms, and the forms that the shaper picks, are not visible through the
//! accessibility tree.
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
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

fn glyph(ds: &Path, name: &str) -> Value {
    ok(ds, &["glyph", "show", name])["glyph"].clone()
}

fn anchors(ds: &Path, name: &str) -> Vec<String> {
    let mut a: Vec<String> = glyph(ds, name)["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_owned())
        .collect();
    a.sort();
    a
}

/// The form that each glyph of a shaped run takes, by glyph name.
fn shaped(ds: &Path, text: &str) -> Vec<String> {
    ok(ds, &["shape", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The end point of a glyph's last stroke: the last numbers of the
/// skeleton.
fn last_end(ds: &Path, name: &str) -> (f64, f64) {
    let shown = glyph(ds, name);
    let strokes = shown["strokes"].as_array().unwrap();
    let skeleton = strokes.last().unwrap()["skeleton"].as_str().unwrap();
    let numbers: Vec<f64> = skeleton
        .split(|c: char| c.is_whitespace() || c == ',' || c.is_ascii_alphabetic())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().unwrap())
        .collect();
    (numbers[numbers.len() - 2], numbers[numbers.len() - 1])
}

#[test]
fn a_low_entry_letter_drawn_to_join_gets_a_word_end_form_without_an_exit() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");

    // The base letter is the mid-word form: it has a low entry and an exit.
    assert_eq!(anchors(&ds, "n"), ["entry", "exit"]);
    // The word-end form has a low entry but no exit anchor. Its last stroke
    // ends at the letter's edge. It does not run past the edge, as the exit
    // of the mid-word form does.
    assert_eq!(anchors(&ds, "n.join_in_low"), ["entry"]);
    assert_eq!(anchors(&ds, "n.join_in_low_out"), ["entry", "exit"]);
    let advance = glyph(&ds, "n")["advance"].as_f64().unwrap();
    let (end_x, _) = last_end(&ds, "n.join_in_low");
    let (out_x, _) = last_end(&ds, "n.join_in_low_out");
    assert!(
        end_x <= advance,
        "the word-end form keeps no exit: it ends at {end_x}, not past the edge"
    );
    assert!(
        out_x > advance,
        "the mid-word form carries its exit past the edge: {out_x}"
    );

    // A word that ends with a low letter uses the word-end form, not the
    // base glyph, so the last letter keeps no exit. A letter in the middle of
    // a word still joins on both sides through the base glyph.
    assert_eq!(shaped(&ds, "as"), ["a.join_out", "s.join_in_low"]);
    assert_eq!(shaped(&ds, "is"), ["i.join_out", "s.join_in_low"]);
    assert_eq!(
        shaped(&ds, "laser"),
        ["l.join_out", "a", "s", "e", "r.join_in_low"]
    );
}
