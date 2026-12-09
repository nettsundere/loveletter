//! CLI blackbox tests: an undo gives back every glyph as it was before the
//! change, and a redo gives back every glyph as the change left it, in a
//! font with ligatures that follow their letters.
//!
//! A ligature of a word (`glyph new return.kw --ligature-of r,e,t,u,r,n
//! --whole-word`) is drawn again whenever one of its letters changes. An
//! undo puts the letters back and the ligature too, in the order of the
//! record. The ligature that the record holds is the one that the font had,
//! so the undo must not draw it again from letters that are only partly put
//! back.
//!
//! The tests compare the replies of `glyph show --all`, which hold every
//! field of every glyph.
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
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(out.status.success() && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

/// The two words of the tests, each with its letters.
const WORDS: [(&str, &str); 2] = [("return.kw", "r,e,t,u,r,n"), ("hill.kw", "h,i,l,l")];

/// A monospace font with two ligatures of words at a pen scale of 1.25, as
/// the keywords of a coding font are made.
fn font_with_words() -> (tempfile::TempDir, PathBuf) {
    let (dir, ds) = crate::fixtures::font(
        &[
            "--family",
            "Mono",
            "--template",
            "latin-basic",
            "--monospace",
            "600",
        ],
        &[&["glyph", "derive", "--all"]],
    );
    for (word, letters) in WORDS {
        ok(
            &ds,
            &[
                "glyph",
                "new",
                word,
                "--ligature-of",
                letters,
                "--whole-word",
            ],
        );
        ok(&ds, &["glyph", "set-pen-scale", word, "--scale", "1.25"]);
    }
    (dir, ds)
}

/// Every glyph by its name, as `glyph show --all` prints it.
fn every_glyph(ds: &Path) -> Vec<(String, Value)> {
    ok(ds, &["glyph", "show", "--all"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|shown| {
            (
                shown["glyph"]["name"].as_str().unwrap().to_owned(),
                shown.clone(),
            )
        })
        .collect()
}

/// The names of the glyphs that differ between two readings of a font.
fn differing(a: &[(String, Value)], b: &[(String, Value)]) -> Vec<String> {
    let mut names: Vec<String> = a
        .iter()
        .filter(|(name, shown)| b.iter().find(|(n, _)| n == name).map(|(_, s)| s) != Some(shown))
        .map(|(name, _)| name.clone())
        .collect();
    names.extend(
        b.iter()
            .filter(|(name, _)| !a.iter().any(|(n, _)| n == name))
            .map(|(name, _)| name.clone()),
    );
    names
}

/// Run `change`, undo it and redo it. The undo must give back every glyph
/// as it was, and the redo every glyph as the change left it. `moved` names
/// glyphs that the change must have moved, so the test does not pass on a
/// change that did nothing.
fn undo_and_redo_are_exact(ds: &Path, change: &[&str], moved: &[&str]) {
    let before = every_glyph(ds);
    ok(ds, change);
    let changed = every_glyph(ds);
    let by_the_change = differing(&before, &changed);
    for name in moved {
        assert!(
            by_the_change.iter().any(|n| n == name),
            "{change:?} left {name} as it was; it moved {by_the_change:?}"
        );
    }
    let id = ok(ds, &["history", "--limit", "1"])["entries"][0]["id"].to_string();
    ok(ds, &["undo", "--id", &id]);
    let undone = differing(&before, &every_glyph(ds));
    assert!(
        undone.is_empty(),
        "after the undo of {change:?}, {} glyphs are not as they were: {undone:?}",
        undone.len()
    );
    ok(ds, &["redo", "--id", &id]);
    let redone = differing(&changed, &every_glyph(ds));
    assert!(
        redone.is_empty(),
        "after the redo of {change:?}, {} glyphs are not as the change left them: {redone:?}",
        redone.len()
    );
}

/// The fault: the record of a new cell width puts every glyph back in the
/// order of the names, so `return.kw` comes back before `t` and `u`. Each
/// letter that was put back after the word drew the word again.
#[test]
fn undo_and_redo_of_a_new_cell_width_give_back_every_glyph() {
    let (_dir, ds) = font_with_words();
    undo_and_redo_are_exact(
        &ds,
        &["font", "set-monospace", "--advance", "640"],
        &["return.kw", "hill.kw", "n"],
    );
}

/// A change to one letter draws the words with that letter again, and its
/// undo gives the words back.
#[test]
fn undo_and_redo_of_a_scaled_letter_give_back_the_words_that_follow_it() {
    let (_dir, ds) = font_with_words();
    undo_and_redo_are_exact(
        &ds,
        &["glyph", "transform", "r", "--scale-x", "0.9"],
        &["r", "return.kw"],
    );
    // The word still follows its letter after the undo and the redo.
    let word = |ds: &Path| ok(ds, &["glyph", "show", "hill.kw"])["glyph"]["strokes"].clone();
    let was = word(&ds);
    ok(&ds, &["glyph", "transform", "h", "--scale-x", "0.8"]);
    assert_ne!(word(&ds), was, "a narrower h leaves hill.kw as it was");
}

#[test]
fn undo_and_redo_of_a_letters_pen_scale_give_back_the_words_that_follow_it() {
    let (_dir, ds) = font_with_words();
    undo_and_redo_are_exact(
        &ds,
        &["glyph", "set-pen-scale", "l", "--scale", "0.9"],
        &["l", "hill.kw"],
    );
}

/// One change that scales a letter and then draws one of its words by hand:
/// the undo gives back the letter, the word that still followed it and the
/// word that the change took into the person's hands.
#[test]
fn undo_and_redo_of_a_letter_and_its_word_changed_together_are_exact() {
    let (_dir, ds) = font_with_words();
    let commands = json!([
        ["glyph", "transform", "h", "--scale-x", "0.9"],
        ["glyph", "transform", "hill.kw", "--scale-x", "1.05"],
        ["glyph", "transform", "r", "--scale-x", "0.9"],
    ])
    .to_string();
    undo_and_redo_are_exact(
        &ds,
        &["batch", "--commands", &commands],
        &["h", "r", "hill.kw", "return.kw"],
    );
}
