//! CLI blackbox test: a letter that a template copies from a Latin letter has
//! that letter's advance. A Cyrillic or Greek template names such a letter with
//! `same_as` and takes the Latin letter's strokes when loveletter reads the
//! template. The advance is a number of its own in the file. When `i` and `j`
//! were set looser, `і` and `ј` kept their old advance and stood 32 units
//! short on the right side.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use assert_cmd::Command;
use serde_json::Value;

/// The reply of a command that needs no font.
fn shown(args: &[&str]) -> Value {
    let config = tempfile::tempdir().expect("temp config dir");
    let out = Command::cargo_bin("loveletter")
        .expect("binary built by cargo test")
        .env("LOVELETTER_CONFIG_DIR", config.path())
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert!(v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

#[test]
fn a_look_alike_of_a_latin_letter_has_its_advance() {
    let latin = shown(&["template", "show", "latin-basic"]);
    let advance_of = |name: &str| {
        latin["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == name)
            .map(|g| g["advance"].as_f64().unwrap())
    };
    for template in ["cyrillic-basic", "greek-basic"] {
        let template_shown = shown(&["template", "show", template]);
        let mut compared = 0;
        for glyph in template_shown["glyphs"].as_array().unwrap() {
            let Some(source) = glyph["same_as"].as_str() else {
                continue;
            };
            // A look-alike that is scaled is a drawing of another width.
            if !glyph["scale"].is_null() {
                continue;
            }
            let Some(latin_advance) = advance_of(source) else {
                continue;
            };
            compared += 1;
            assert_eq!(
                glyph["advance"].as_f64().unwrap(),
                latin_advance,
                "{template}: {} copies {source}",
                glyph["name"]
            );
        }
        assert!(
            compared >= 15,
            "{template}: {compared} look-alikes compared"
        );
    }
}
