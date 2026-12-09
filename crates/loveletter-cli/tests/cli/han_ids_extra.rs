//! CLI blackbox tests: the hand-encoded supplement `han_ids_extra.txt`
//! decomposes the characters that the shipped sequences left whole. The
//! seven characters that the owner typed first (澘 澚 濲 炿 烉 烪 焏)
//! decompose into parts that the cjk-basic template already draws. So a new
//! font composes them, shows each glyph, and shapes the string with no
//! missing glyphs.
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

/// The pen that draws the characters, the same as in the other Han tests.
const PEN: f64 = 80.0;

/// A new Han font from the cjk-basic template, drawn with a round pen.
fn han_font() -> (tempfile::TempDir, PathBuf) {
    let pen = json!({ "shape": "round", "width": PEN, "contrast": 0.0 }).to_string();
    crate::fixtures::font(
        &["--family", "Han", "--template", "cjk-basic"],
        &[&["font", "set-style", "--pen", &pen]],
    )
}

/// The seven characters that the owner typed, their glyphs, and the structure
/// that each row of the hand-encoded supplement gives them.
const SEVEN: [(&str, &str, &str); 7] = [
    ("澘", "uni6F98", "⿰氵替"),
    ("澚", "uni6F9A", "⿰氵奥"),
    ("濲", "uni6FF2", "⿰氵穀"),
    ("炿", "uni70BF", "⿰火⿴⿻⿱丿冂一丶"),
    ("烉", "uni70C9", "⿱⿱刀⿵冂人火"),
    ("烪", "uni70EA", "⿰火关"),
    ("焏", "uni710F", "⿱⿲口了又灬"),
];

/// The seven characters compose from the shipped supplement. Each glyph is
/// found and keeps its structure, and the string shapes with no missing glyphs.
#[test]
fn the_seven_compose_and_shape_without_a_missing_glyph() {
    let (_dir, ds) = han_font();
    let text: String = SEVEN.iter().map(|(c, _, _)| *c).collect();
    let r = ok(&ds, &["font", "compose", "--han", &text]);
    assert_eq!(r["missing_parts"], 0, "{r}");
    assert_eq!(r["atomic"], 0, "{r}");
    // The template lacks some parts of the seven (替 穀 …). Those parts
    // compose first, and then the seven compose from them. So at least seven
    // characters are composed, and none lacks a part.
    assert!(r["composed"].as_u64().unwrap() >= 7, "{r}");

    // Each of the seven is composed and keeps the structure that the
    // supplement names.
    let rows = r["characters"].as_array().unwrap();
    for (ch, _, ids) in SEVEN {
        let row = rows
            .iter()
            .find(|row| row["char"] == ch)
            .unwrap_or_else(|| {
                panic!("{ch} is among the rows: {r}");
            });
        assert_eq!(row["status"], "composed", "{ch}: {row}");
        assert_eq!(
            row["structure"],
            Value::String(ids.to_owned()),
            "{ch}: {row}"
        );
    }

    // Each glyph is found and holds the structure that the supplement names.
    for (ch, name, ids) in SEVEN {
        let g = ok(&ds, &["glyph", "show", name])["glyph"].clone();
        assert_eq!(g["structure"], Value::String(ids.to_owned()), "{ch}: {g}");
        assert_eq!(g["unicodes"], json!([ch]), "{ch}: {g}");
    }

    // The string shapes: every glyph is one of the seven, not `.notdef`.
    let shaped = ok(&ds, &["shape", &text]);
    let names: Vec<&str> = SEVEN.iter().map(|(_, n, _)| *n).collect();
    assert_eq!(shaped["glyphs"].as_array().unwrap().len(), 7, "{shaped}");
    for g in shaped["glyphs"].as_array().unwrap() {
        assert_ne!(g["glyph"], ".notdef", "{shaped}");
        assert!(names.contains(&g["glyph"].as_str().unwrap()), "{shaped}");
    }
}
