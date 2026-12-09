//! CLI blackbox test: `font add-ligatures --compose <letter>` builds a
//! doubled-letter ligature (a letter directly after itself, `b_b`, `l_l`,
//! `б_б`) from the font's own letter, and the ligature follows the letter
//! when the letter changes. Below the UI layer because the ligature's
//! composed strokes and its recomposition are not visible through the
//! accessibility tree.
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

fn glyph(font: &Path, name: &str) -> Value {
    ok(font, &["glyph", "show", name])["glyph"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(dir, &["--family", "Demo", "--template", template], &[])
}

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

/// Undo the latest change, named by its id from `history`.
fn undo_latest(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    let id = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()["id"]
        .to_string();
    ok(font, &["undo", "--id", &id])
}

#[test]
fn a_doubled_ligature_is_composed_from_its_letter_and_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");

    // The command builds the doubled letter and nothing else: the letter
    // composed after itself, not the set of joined ligatures that f gets.
    let composed = ok(&ds, &["font", "add-ligatures", "--compose", "b"]);
    assert_eq!(composed["composed"], json!(["b_b"]), "{composed}");
    assert_eq!(composed["skipped"], json!([]), "{composed}");

    let bb = glyph(&ds, "b_b");
    assert_eq!(bb["composed"], true, "{bb}");
    assert_eq!(bb["ligature_of"], json!(["b", "b"]), "{bb}");
    // Two whole b's set side by side. The first b's strokes keep the `b-`
    // prefix, and the second b's strokes have the `b2-` prefix.
    let ids: Vec<String> = bb["strokes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.iter().any(|id| id.starts_with("b-")), "{ids:?}");
    assert!(ids.iter().any(|id| id.starts_with("b2-")), "{ids:?}");
    // As wide as its two letters.
    let b_advance = glyph(&ds, "b")["advance"].as_f64().unwrap();
    assert_eq!(bb["advance"].as_f64().unwrap(), 2.0 * b_advance);

    // It follows the letter: widening b widens b_b in the same change.
    ok(&ds, &["glyph", "set-advance", "b", "--advance", "500"]);
    assert_eq!(glyph(&ds, "b_b")["advance"].as_f64().unwrap(), 1000.0);
    assert_eq!(glyph(&ds, "b_b")["composed"], true);

    // One undo step takes both back.
    undo_latest(&ds);
    assert_eq!(glyph(&ds, "b")["advance"].as_f64().unwrap(), b_advance);
    assert_eq!(
        glyph(&ds, "b_b")["advance"].as_f64().unwrap(),
        2.0 * b_advance
    );
}

#[test]
fn a_cyrillic_doubled_ligature_joins_in_and_out_like_its_letter() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "cyrillic-cursive");

    // `be-cy` is the Cyrillic б. Its doubled ligature is the one thing
    // `--compose` builds, and it joins in and out as one letter.
    let composed = ok(&ds, &["font", "add-ligatures", "--compose", "be-cy"]);
    assert_eq!(composed["composed"], json!(["be-cy_be-cy"]), "{composed}");
    assert_eq!(composed["skipped"], json!([]), "{composed}");

    let bb = glyph(&ds, "be-cy_be-cy");
    assert_eq!(bb["composed"], true, "{bb}");
    assert_eq!(bb["ligature_of"], json!(["be-cy", "be-cy"]), "{bb}");
    let anchors: Vec<String> = bb["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(anchors.contains(&"entry".to_owned()), "{anchors:?}");
    assert!(anchors.contains(&"exit".to_owned()), "{anchors:?}");
}
