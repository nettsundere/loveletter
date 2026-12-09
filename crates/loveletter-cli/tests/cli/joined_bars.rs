//! CLI blackbox test: a letter built from another letter and a part that is
//! not a mark keeps that part when it joins. ħ and ŧ are h and t with a bar
//! (the hyphen placed across the stem). ŀ is l with a middle dot beside it.
//! Their joined forms are drawn from the h, t and l. Those forms once carried
//! only the marks placed on them, so in a joined word ħ looked like h and ŀ
//! like l. The test checks the joined Latin hand with the Latin template
//! added, and the Latin template joined. It sits below the UI layer because
//! the accessibility tree does not show which glyph the shaper picks or which
//! parts that glyph carries.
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
    crate::fixtures::font_into(dir, &["--family", "Hand", "--template", template], &[])
}

/// The names of the components that `glyph` places, and the number of
/// contours in its outline.
fn drawn(ds: &Path, glyph: &str) -> (Vec<String>, usize) {
    let g = ok(ds, &["glyph", "show", glyph])["glyph"].clone();
    let parts = g["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap().to_owned())
        .collect();
    (parts, g["outline"].as_array().map_or(0, Vec::len))
}

/// Every ħ, ŧ or ŀ in `word` is set in a joined form that places its bar or
/// dot. That form draws more than the joined form of the letter that it is
/// built on.
fn joined_letters_keep_their_parts(ds: &Path) {
    let shaped: Vec<String> = ok(ds, &["shape", "aħaŧaŀa"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect();
    for (letter, base, part) in [
        ("hbar", "h", "hyphen"),
        ("tbar", "t", "hyphen"),
        ("ldot", "l", "middledot"),
    ] {
        let form = shaped
            .iter()
            .find(|g| g.starts_with(&format!("{letter}.join")))
            .unwrap_or_else(|| panic!("{letter} joins inside the word: {shaped:?}"));
        let (parts, contours) = drawn(ds, form);
        assert!(
            parts.iter().any(|p| p == part),
            "{form} places its {part}: {parts:?}"
        );
        let suffix = form.split_once('.').unwrap().1;
        let (_, plain) = drawn(ds, &format!("{base}.{suffix}"));
        assert!(
            contours > plain,
            "{form} draws its {part} beside the {base}: {contours} contours, {base}.{suffix} {plain}"
        );
    }
}

#[test]
fn the_joined_hand_keeps_the_bar_of_h_and_t_and_the_dot_of_l() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    ok(&ds, &["font", "add-template", "latin-basic"]);
    ok(&ds, &["font", "join", "on", "--no-legibility"]);
    joined_letters_keep_their_parts(&ds);
}

#[test]
fn the_latin_template_joined_keeps_the_bar_of_h_and_t_and_the_dot_of_l() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    joined_letters_keep_their_parts(&ds);
}
