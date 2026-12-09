//! CLI blackbox tests: latin-basic has the Latin Extended-A letters that it
//! lacked (Maltese Ħ, Dutch Ĳ, Catalan Ŀ, Sami Ŋ Ŧ) and the Latin-1 signs
//! (¢ £ ¥ © ® ± × ÷ ¹ ² ³ ¼ ½ ¾ µ ¶ § ¤ ¦ ¬ ª º).
//!
//! - HarfBuzz sets each of them as one glyph of its own.
//! - Each letter is built on the letter that it extends, so a redrawn H
//!   redraws Ħ.
//! - The fractions and superiors are built on the figures.
//! - The math signs sit at the middle height of the figures.
//!
//! These tests sit below the UI layer because the accessibility tree does not
//! show what a text engine makes of the built font, or where a sign's ink
//! sits.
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

/// [`new_font`] with every placeholder derived.
fn derived_font(dir: &Path, template: &str) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", template],
        &[&["glyph", "derive", "--all"]],
    )
}

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The names of the parts that a glyph is built from.
fn parts(ds: &Path, glyph: &str) -> Vec<String> {
    ok(ds, &["glyph", "show", glyph])["glyph"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["base"].as_str().unwrap().to_owned())
        .collect()
}

/// The ink box of the first glyph that `layout` sets for `text`.
fn ink(ds: &Path, text: &str) -> Vec<f64> {
    ok(ds, &["layout", text])["glyphs"][0]["bbox"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect()
}

#[test]
fn latin_basic_sets_the_rest_of_extended_a_and_the_latin_1_signs() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path(), "latin-basic");
    let letters = "ĦħĲĳĿŀŊŋŦŧ";
    let signs = "¢£¥©®±×÷¹²³¼½¾µ¶§¤¦¬ªº";
    for text in [letters, signs] {
        let set = ok(&ds, &["layout", text]);
        assert_eq!(set["missing"], Value::Array(vec![]), "{set}");
        let shaped = names(&ok(&ds, &["shape", text])["glyphs"]);
        assert_eq!(shaped.len(), text.chars().count(), "{text}: {shaped:?}");
        assert!(!shaped.iter().any(|g| g == ".notdef"), "{shaped:?}");
        assert_eq!(names(&set["glyphs"]), shaped, "layout and shape agree");
    }
    assert_eq!(
        names(&ok(&ds, &["shape", "Ħħ½µ"])["glyphs"]),
        ["Hbar", "hbar", "onehalf", "micro"]
    );

    // The new letters are built from the whole letters that they extend.
    assert_eq!(parts(&ds, "Hbar"), ["H"]);
    assert_eq!(parts(&ds, "IJ"), ["I", "J"]);
    assert_eq!(parts(&ds, "ij"), ["i", "j"]);
    assert_eq!(parts(&ds, "Tbar"), ["T"]);
    // ħ and ŧ cross their stem with the hyphen, Ŀ and ŀ take the middle
    // dot: built from parts with no stroke of their own, so a joined font
    // reads h, t and l in them.
    assert_eq!(parts(&ds, "hbar"), ["h", "hyphen"]);
    assert_eq!(parts(&ds, "tbar"), ["t", "hyphen"]);
    assert_eq!(parts(&ds, "ldot"), ["l", "middledot"]);
    // ½ is a raised one over a two, and both are the figure glyphs
    // themselves.
    assert_eq!(parts(&ds, "onehalf"), ["one", "two"]);
    let half = ok(&ds, &["glyph", "show", "onehalf"])["glyph"]["components"].clone();
    let raised = half[0]["transform"][5].as_f64().unwrap();
    assert!(raised > 250.0, "the numerator is raised: {half}");
    assert_eq!(half[1]["transform"][5].as_f64().unwrap(), 0.0, "{half}");

    // A redrawn H redraws Ħ.
    let before = ink(&ds, "Ħ");
    ok(
        &ds,
        &[
            "glyph",
            "set-skeleton",
            "H",
            "--strokes",
            r#"[{"id":"left","role":"stem","skeleton":"M 90 760 L 90 0"},{"id":"right","role":"stem","skeleton":"M 510 760 L 510 0"},{"id":"bar","role":"crossbar","skeleton":"M 90 350 L 510 350"}]"#,
        ],
    );
    assert_ne!(ink(&ds, "Ħ"), before, "Ħ follows H");

    // The math signs sit at the middle height of the figures, as + does.
    let plus = ink(&ds, "+");
    let middle = (plus[1] + plus[3]) / 2.0;
    for sign in ["×", "÷", "±"] {
        let b = ink(&ds, sign);
        let centre = (b[1] + b[3]) / 2.0;
        assert!(
            (centre - middle).abs() < 30.0,
            "{sign} centred at {centre}, + at {middle}"
        );
    }
}

/// A fresh latin-basic font with every glyph accepted. The review reports no
/// high or medium finding on the letters and signs that were added for
/// Extended-A and Latin-1.
#[test]
fn the_new_latin_letters_and_signs_draw_without_review_findings() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    let added = [
        "Hbar",
        "hbar",
        "IJ",
        "ij",
        "Ldot",
        "ldot",
        "Eng",
        "eng",
        "Tbar",
        "tbar",
        "cent",
        "sterling",
        "yen",
        "copyright",
        "registered",
        "plusminus",
        "multiply",
        "divide",
        "onesuperior",
        "twosuperior",
        "threesuperior",
        "onequarter",
        "onehalf",
        "threequarters",
        "micro",
        "paragraph",
        "section",
        "currency",
        "brokenbar",
        "logicalnot",
        "ordfeminine",
        "ordmasculine",
    ];
    let review = ok(&ds, &["font", "review"]);
    let serious: Vec<String> = review["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| added.contains(&g["glyph"].as_str().unwrap()))
        .flat_map(|g| {
            g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["severity"] == "high" || f["severity"] == "medium")
                .map(|f| format!("{}: {}", g["glyph"], f["message"]))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(serious.is_empty(), "{serious:#?}");
}

#[test]
fn dots_are_heavier_than_the_pen_and_brackets_keep_apart() {
    let dir = tempfile::tempdir().unwrap();
    let ds = derived_font(dir.path(), "latin-basic");
    ok(&ds, &["font", "space"]);
    let measure = |name: &str| ok(&ds, &["glyph", "measure", name]);
    // The full stop and the dot of `!` are a third wider than the pen that
    // draws them, so they do not look lighter than the stems.
    for (name, text) in [("period", "."), ("exclam", "!"), ("colon", ":")] {
        let m = measure(name);
        let pen = m["pen_width"].as_f64().unwrap();
        let ink = ink(&ds, text);
        let dot = ink[2] - ink[0];
        assert!(dot >= pen * 1.25, "{name}: {dot} wide at a {pen} pen");
    }
    // Two brackets that face each other keep a white space of half a pen
    // width each. Their arms are the bracket's own height, not a hook that
    // hangs over the next glyph.
    let pen = measure("bracketleft")["pen_width"].as_f64().unwrap();
    let left = measure("bracketleft")["right_sidebearing"]
        .as_f64()
        .unwrap();
    let right = measure("bracketright")["left_sidebearing"]
        .as_f64()
        .unwrap();
    assert!(
        left >= pen * 0.45 && right >= pen * 0.45,
        "{left} {right} at {pen}"
    );
}
