//! CLI blackbox test: `font variants on --repeat-only` varies only a
//! doubled letter, that is, a letter directly after itself (`ll`, `mm`, `бб`).
//!
//! The second occurrence is drawn from a variant skeleton, so the two are
//! similar but not identical. A letter that does not follow itself keeps
//! its one form. The shaper (the built TrueType font) and `layout` pick the
//! same forms.
//!
//! This test sits below the UI layer because the accessibility tree does not
//! show the built font's substitutions or the variant's skeleton.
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

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The glyph names that the shaper picked for a word, left to right.
fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The letter that a shaped glyph draws: `m` for `m.v2`.
fn letter(name: &str) -> &str {
    name.split('.').next().unwrap()
}

#[test]
fn repeat_only_varies_a_doubled_letter_and_leaves_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    assert_eq!(ok(&ds, &["font", "info"])["natural_variation"], Value::Null);

    // Variation is on and limited to repeats, and the setting shows this.
    // Every lowercase letter still carries its variants, so the rotation can
    // pick one when a letter follows itself.
    let on = ok(&ds, &["font", "variants", "on", "--repeat-only"]);
    assert_eq!(
        on["natural_variation"],
        json!({"count": 3, "amount": 1.0, "repeat_only": true})
    );
    let variants = on["variants"].as_array().unwrap();
    for v in ["m.v2", "m.v3", "l.v2"] {
        assert!(variants.iter().any(|x| x == v), "{v}: {on}");
    }

    // A doubled letter takes its second occurrence from a variant skeleton.
    // The two glyphs differ, and the second is the letter's own variant.
    for pair in ["mm", "ll", "ee", "oo"] {
        let shaped = names(&ok(&ds, &["shape", pair])["glyphs"]);
        assert_eq!(shaped.len(), 2, "{shaped:?}");
        assert_ne!(shaped[0], shaped[1], "{pair}: {shaped:?}");
        assert_eq!(shaped[0], letter(&shaped[1]), "{pair}: {shaped:?}");
        assert_eq!(shaped[1], format!("{}.v2", shaped[0]), "{pair}: {shaped:?}");
        // The internal layout picks what the shaper picks.
        assert_eq!(
            shaped,
            names(&ok(&ds, &["layout", pair])["glyphs"]),
            "{pair}"
        );
    }

    // A letter that does not follow itself keeps its one form, alone or in
    // a word, and the layout picks the same.
    for word in ["m", "l", "em", "me", "an", "na", "mama", "man"] {
        let shaped = names(&ok(&ds, &["shape", word])["glyphs"]);
        assert_eq!(shaped, names(&ok(&ds, &["layout", word])["glyphs"]));
        assert!(
            shaped.iter().all(|g| !g.contains(".v")),
            "{word}: {shaped:?}"
        );
    }

    // In a word that doubles one letter, only that letter varies. The
    // letters around it keep their one form.
    let shaped = names(&ok(&ds, &["shape", "all"])["glyphs"]);
    assert_eq!(shaped, ["a", "l", "l.v2"]);
    let shaped = names(&ok(&ds, &["shape", "call"])["glyphs"]);
    assert_eq!(shaped, ["c", "a", "l", "l.v2"]);

    // The second form is drawn from the letter and is not a copy of it. It
    // keeps the letter's width, and the third form differs from both.
    let l = ok(&ds, &["glyph", "show", "l"])["glyph"].clone();
    let l2 = ok(&ds, &["glyph", "show", "l.v2"])["glyph"].clone();
    let l3 = ok(&ds, &["glyph", "show", "l.v3"])["glyph"].clone();
    assert_ne!(l["strokes"], l2["strokes"]);
    assert_ne!(l["strokes"], l3["strokes"]);
    assert_ne!(l2["strokes"], l3["strokes"]);
    assert_eq!(l["advance"], l2["advance"]);

    // The same word that kept one form under repeat-only varies once that
    // mode is off and full variation is on. So repeat-only is what kept it
    // the same.
    ok(&ds, &["font", "variants", "off"]);
    ok(&ds, &["font", "variants", "on"]);
    let shaped = names(&ok(&ds, &["shape", "mama"])["glyphs"]);
    assert!(shaped.iter().any(|g| g.contains(".v")), "{shaped:?}");

    // With variation off, a doubled letter repeats the same glyph again.
    let off = ok(&ds, &["font", "variants", "off"]);
    assert_eq!(off["natural_variation"], Value::Null);
    assert_eq!(names(&ok(&ds, &["shape", "mm"])["glyphs"]), ["m", "m"]);
}
