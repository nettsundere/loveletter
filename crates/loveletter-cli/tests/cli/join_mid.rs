//! CLI blackbox test: a letter joins at the heights where its own drawing
//! starts and ends. It is never carried to a height that it is not drawn
//! to. A word of one letter has no connector. A stroke marked as a join is
//! removed at a word's edges.
//! Below the UI layer because the entry and exit anchors and the picked
//! forms are not visible through the accessibility tree.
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

/// The y of the `entry` or `exit` anchor that a glyph carries, as read back
/// from the built font.
fn anchor_y(ds: &Path, name: &str, anchor: &str) -> f64 {
    glyph(ds, name)["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == anchor)
        .unwrap_or_else(|| panic!("{name} has no {anchor} anchor"))["y"]
        .as_f64()
        .unwrap()
}

fn shaped(ds: &Path, text: &str) -> Vec<String> {
    ok(ds, &["shape", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_letter_joins_at_the_height_its_drawing_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-cursive");

    // л, м, я and р are drawn to the low plug, so they join there. Carried
    // to the middle, they met their neighbours as a dash (`мама` read as
    // `нана`).
    for name in ["el-cy", "em-cy", "ya-cy", "er-cy", "en-cy"] {
        assert_eq!(anchor_y(&ds, name, "entry"), 30.0, "{name}");
        assert_eq!(anchor_y(&ds, name, "exit"), 30.0, "{name}");
    }
    // A high letter is unchanged: о leaves at the high plug.
    assert_eq!(anchor_y(&ds, "o-cy", "exit"), 470.0);

    // No letter is drawn to the middle, so the font keeps no middle forms,
    // and no join is broken.
    let forms: Vec<String> = ok(&ds, &["glyph", "list"])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap().to_owned())
        .filter(|g| g.contains("join_in_mid"))
        .collect();
    assert!(forms.is_empty(), "{forms:?}");
    let check = ok(&ds, &["font", "join", "check", "--no-legibility"]);
    assert!(
        check["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["broken"] == false),
        "{check}"
    );
    assert!(shaped(&ds, "мама").iter().all(|g| !g.contains("mid")));
}

#[test]
fn latin_letters_join_where_their_drawing_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");

    // t and f leave from the foot and g from its loop, at the low plug. A
    // way out at the middle would run across t's stem as a second crossbar.
    // After g, it would meet the next letter as a dash.
    for name in ["t", "f", "g"] {
        assert_eq!(anchor_y(&ds, name, "entry"), 30.0, "{name}");
        assert_eq!(anchor_y(&ds, name, "exit"), 30.0, "{name}");
    }
    // A neighbour that already joins low is unchanged.
    assert_eq!(anchor_y(&ds, "n", "entry"), 30.0);
    assert_eq!(anchor_y(&ds, "n", "exit"), 30.0);
}

#[test]
fn a_word_of_one_letter_has_no_connector_on_either_side() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");

    // On its own, a letter takes its form without the lead-in and without
    // the way out. In a word it still joins.
    for letter in ["o", "s", "a"] {
        let alone = format!("{letter}.join_alone");
        assert_eq!(
            shaped(&ds, letter),
            std::slice::from_ref(&alone),
            "{letter}"
        );
        let form = glyph(&ds, &alone);
        let anchors: Vec<&str> = form["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["name"].as_str().unwrap())
            .collect();
        assert!(!anchors.contains(&"exit"), "{alone} leaves: {anchors:?}");
    }
    let word = shaped(&ds, "so");
    assert_eq!(word.len(), 2);
    assert!(word[0].ends_with("join_out"), "{word:?}");
    assert!(!word[1].ends_with("join_alone"), "{word:?}");
}

#[test]
fn a_stroke_said_to_join_goes_where_a_word_starts_or_ends() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-cursive");
    // s's tail along the baseline. From the drawing alone, loveletter cannot
    // tell the tail from the letter, so the designer marks it as a join.
    let ids: Vec<String> = glyph(&ds, "s")["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect();
    let last = ids.last().unwrap().clone();
    ok(
        &ds,
        &[
            "glyph", "set-role", "s", "--stroke", &last, "--role", "join",
        ],
    );
    let role = |name: &str| -> Vec<String> {
        glyph(&ds, name)["strokes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_owned())
            .collect()
    };
    // In a word the tail joins the next letter; at a word's end and on its
    // own it is gone.
    assert!(
        role("s.join_out").contains(&last),
        "{:?}",
        role("s.join_out")
    );
    let end = shaped(&ds, "as");
    assert!(
        !role(&end[1]).contains(&last),
        "{end:?}: {:?}",
        role(&end[1])
    );
    assert!(!role("s.join_alone").contains(&last));
}
