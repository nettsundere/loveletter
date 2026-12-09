//! CLI blackbox test: `font variants on|off` gives every lowercase letter
//! variants drawn from its own skeleton. The built font's `calt` rotates
//! them, so a letter that appears twice in a row or twice in a word never
//! repeats its form. The shaper (the built TrueType font) and `layout` pick
//! the same forms. The variants update when their letter is edited. In a
//! joined font, the plugs stay where they were and the joins score no
//! worse. Below the UI layer because the accessibility tree does not show
//! the built font's substitutions or the variants' skeletons.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use read_fonts::{FontRef, TableProvider};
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

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

/// The letter that a shaped glyph draws: `m` for `m.v2` or `m.join_out.v3`.
fn letter(name: &str) -> &str {
    name.split('.').next().unwrap()
}

/// Every letter that appears again within a word takes a different form
/// from the one that it took the time before.
fn assert_no_repeat_in_words(glyphs: &[String]) {
    let mut word: Vec<&String> = Vec::new();
    for g in glyphs {
        if g == "space" {
            word.clear();
            continue;
        }
        if let Some(last) = word.iter().rev().find(|w| letter(w) == letter(g)) {
            assert_ne!(*last, g, "{glyphs:?}");
        }
        word.push(g);
    }
}

fn latest_change(font: &Path) -> Value {
    let history = ok(font, &["history"]);
    history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["applied"] == true)
        .unwrap()
        .clone()
}

#[test]
fn variants_rotate_so_a_repeated_letter_changes_its_form() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    assert_eq!(ok(&ds, &["font", "info"])["natural_variation"], Value::Null);

    // On: every lowercase letter gets two variants, one undo step.
    let on = ok(&ds, &["font", "variants", "on"]);
    assert_eq!(on["natural_variation"], json!({"count": 3, "amount": 1.0}));
    for l in ["m", "l", "e", "o", "eacute"] {
        assert!(
            on["letters"].as_array().unwrap().iter().any(|x| x == l),
            "{l}: {on}"
        );
    }
    let variants = on["variants"].as_array().unwrap();
    for v in ["m.v2", "m.v3", "l.v2", "eacute.v3"] {
        assert!(variants.iter().any(|x| x == v), "{v}: {on}");
    }
    assert!(
        !variants.iter().any(|x| x == "A.v2"),
        "capitals keep one form"
    );
    assert_eq!(latest_change(&ds)["summary"], "vary letters naturally");
    assert_eq!(
        ok(&ds, &["font", "info"])["natural_variation"],
        json!({"count": 3, "amount": 1.0})
    );
    // A variant is drawn from its letter, not a copy of it, and keeps its
    // width.
    let m = ok(&ds, &["glyph", "show", "m"])["glyph"].clone();
    let m2 = ok(&ds, &["glyph", "show", "m.v2"])["glyph"].clone();
    assert_ne!(m["strokes"], m2["strokes"]);
    assert_eq!(m["advance"], m2["advance"]);
    assert!(m2["unicodes"].as_array().unwrap().is_empty());
    // An accented letter is built on its letter's variant.
    let e3 = ok(&ds, &["glyph", "show", "eacute.v3"])["glyph"].clone();
    assert!(e3.to_string().contains("\"e.v3\""), "{e3}");

    // The built font: "mm" and "ll" shape to two different glyphs, and the
    // layout picks what the shaper picks.
    let ttf = dir.path().join("Demo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    let bytes = std::fs::read(&ttf).unwrap();
    let built = FontRef::new(&bytes).unwrap();
    let calt = built
        .gsub()
        .unwrap()
        .feature_list()
        .unwrap()
        .feature_records()
        .iter()
        .any(|r| r.feature_tag() == "calt");
    assert!(calt, "the rotation ships in calt");
    for pair in ["mm", "ll", "ee", "oo"] {
        let shaped = names(&ok(&ds, &["shape", pair])["glyphs"]);
        assert_eq!(shaped.len(), 2, "{shaped:?}");
        assert_ne!(shaped[0], shaped[1], "{pair}: {shaped:?}");
        assert_eq!(letter(&shaped[0]), letter(&shaped[1]));
        assert_eq!(
            shaped,
            names(&ok(&ds, &["layout", pair])["glyphs"]),
            "{pair}"
        );
    }
    let line = "illumination minimum mm lll eee";
    let shaped = names(&ok(&ds, &["shape", line])["glyphs"]);
    assert_eq!(shaped, names(&ok(&ds, &["layout", line])["glyphs"]));
    assert_no_repeat_in_words(&shaped);
    // The rotation skips a mark between two letters.
    let marked = "mm\u{301}m";
    assert_eq!(
        names(&ok(&ds, &["shape", marked])["glyphs"]),
        names(&ok(&ds, &["layout", marked])["glyphs"])
    );

    // The variants update when their letter is edited, and undo restores
    // them.
    let before = ok(&ds, &["glyph", "show", "l.v2"])["glyph"]["strokes"].clone();
    let strokes = r#"[{"id":"stem","skeleton":"M 100 720 C 100 400 90 200 140 0"}]"#;
    ok(&ds, &["glyph", "set-skeleton", "l", "--strokes", strokes]);
    let after = ok(&ds, &["glyph", "show", "l.v2"])["glyph"].clone();
    assert_ne!(after["strokes"], before);
    // Drawn from the new skeleton: one curve, as the letter now is.
    let skeleton = after["strokes"][0]["skeleton"].as_str().unwrap().to_owned();
    assert_eq!(skeleton.matches('C').count(), 1, "{skeleton}");
    assert!(!skeleton.contains('L'), "{skeleton}");
    assert_ne!(after["outline"], json!([]), "the variant is drawn");
    let id = latest_change(&ds)["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    assert_eq!(
        ok(&ds, &["glyph", "show", "l.v2"])["glyph"]["strokes"],
        before
    );

    // Fewer forms: the third is removed, and "mm" still differs.
    ok(
        &ds,
        &["font", "variants", "on", "--count", "2", "--amount", "0.4"],
    );
    let (found, _) = run(&ds, &["glyph", "show", "m.v3"]);
    assert!(!found);
    let shaped = names(&ok(&ds, &["shape", "mmm"])["glyphs"]);
    assert_ne!(shaped[0], shaped[1]);
    assert_ne!(shaped[1], shaped[2]);

    // Off: one step takes every variant out; undo brings them back.
    let off = ok(&ds, &["font", "variants", "off"]);
    assert_eq!(off["natural_variation"], Value::Null);
    assert_eq!(off["variants"], json!([]));
    assert_eq!(names(&ok(&ds, &["shape", "mm"])["glyphs"]), ["m", "m"]);
    assert_eq!(latest_change(&ds)["summary"], "stop varying letters");
    // A second `off` has nothing left to do.
    assert_eq!(ok(&ds, &["font", "variants", "off"])["reply"], Value::Null);
    let id = latest_change(&ds)["id"].to_string();
    ok(&ds, &["undo", "--id", &id]);
    let (found, _) = run(&ds, &["glyph", "show", "m.v2"]);
    assert!(found, "undo brings the variants back");
}

#[test]
fn variants_refuse_what_they_cannot_do_in_plain_words() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let (success, v) = run(&ds, &["font", "variants", "on", "--count", "4"]);
    assert!(!success);
    assert_eq!(v["error"]["code"], "validation", "{v}");
    assert!(
        v["error"]["message"].as_str().unwrap().contains("2 or 3"),
        "{v}"
    );
    assert!(
        v["error"]["hint"].as_str().unwrap().contains("--count"),
        "{v}"
    );
    let (success, v) = run(&ds, &["font", "variants", "on", "--amount", "1.5"]);
    assert!(!success);
    assert_eq!(
        v["error"]["message"],
        "the variation amount must be between 0 and 1"
    );
    // Nothing to vary: for a font with no letters, the reply says what to do.
    let empty_dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(empty_dir.path())
        .args(["--family", "Empty", "--template", "none"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let empty = empty_dir.path().join("Empty.designspace");
    let (success, v) = run(&empty, &["font", "variants", "on"]);
    assert!(!success);
    assert_eq!(v["error"]["message"], "no letter of the font can vary");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("glyph derive --all")
    );
}

#[test]
fn in_a_joined_font_variants_keep_the_plugs_and_the_joins() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    ok(&ds, &["font", "join", "on", "--force", "--no-legibility"]);
    let check_before = ok(&ds, &["font", "join", "check"]);
    let on = ok(&ds, &["font", "variants", "on"]);

    // Every joined form varies, and each variant's plugs are where its
    // form's plugs are.
    let anchors = |g: &Value, name: &str| {
        g["anchors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .cloned()
    };
    let mut plugged = 0;
    for v in on["variants"].as_array().unwrap() {
        let v = v.as_str().unwrap();
        let base = v.rsplit_once('.').unwrap().0;
        // Every form of two letters: enough to see that the plugs stay put,
        // without reading every glyph of the font one command at a time.
        if !base.contains('.') || !["m", "n"].contains(&letter(base)) {
            continue;
        }
        let form = ok(&ds, &["glyph", "show", base])["glyph"].clone();
        let variant = ok(&ds, &["glyph", "show", v])["glyph"].clone();
        for plug in ["entry", "exit"] {
            assert_eq!(anchors(&form, plug), anchors(&variant, plug), "{v}");
        }
        assert_eq!(form["advance"], variant["advance"], "{v}");
        plugged += 1;
    }
    assert!(plugged > 0, "{on}");

    // The joins score no worse than before.
    let check_after = ok(&ds, &["font", "join", "check"]);
    assert!(
        check_after["worst"].as_f64().unwrap() <= check_before["worst"].as_f64().unwrap() + 1e-9,
        "{check_before} -> {check_after}"
    );
    assert_eq!(check_after["pairs_scored"], check_before["pairs_scored"]);

    // "mm" joins with two different forms, each attached where the shaper
    // puts the other's exit: no vertical jump. The layout agrees.
    let shaped = ok(&ds, &["shape", "mm"]);
    let picked = names(&shaped["glyphs"]);
    assert_ne!(picked[0], picked[1], "{picked:?}");
    assert!(picked.iter().all(|p| p.contains(".join")), "{picked:?}");
    for g in shaped["glyphs"].as_array().unwrap() {
        assert_eq!(g["y_offset"], 0, "{shaped}");
    }
    let line = "minimum illumination";
    let shaped = names(&ok(&ds, &["shape", line])["glyphs"]);
    assert_eq!(shaped, names(&ok(&ds, &["layout", line])["glyphs"]));
    assert_no_repeat_in_words(&shaped);
}
