//! CLI blackbox tests: the joined Cyrillic hand covers all of Kazakh. Қ қ
//! (к with a tail under its leg) and Ұ ұ (ү with a bar across its
//! descender) join their neighbours like the letters that they come from.
//! Every Kazakh letter (Ә Ғ Қ Ң Ө Ұ Ү Һ І, both cases) is one glyph of its
//! own. Below the UI layer because the accessibility tree does not show
//! which joined forms a text engine picks from the built font, or how well
//! each join meets.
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

fn names(glyphs: &Value) -> Vec<String> {
    glyphs
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

fn new_font(dir: &Path) -> PathBuf {
    crate::fixtures::font_into(
        dir,
        &["--family", "Demo", "--template", "cyrillic-cursive"],
        &[],
    )
}

#[test]
fn the_joined_cyrillic_hand_writes_every_kazakh_letter_joined() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());

    // Every letter that Kazakh adds to Russian, one glyph each.
    let kazakh = "ӘәҒғҚқҢңӨөҰұҮүҺһІі";
    let shaped = names(&ok(&ds, &["shape", kazakh])["glyphs"]);
    assert_eq!(shaped.len(), kazakh.chars().count(), "{shaped:?}");
    assert!(!shaped.iter().any(|g| g == ".notdef"), "{shaped:?}");
    let set = ok(&ds, &["layout", kazakh]);
    assert_eq!(set["missing"], Value::Array(vec![]), "{set}");

    // Inside a word, қ and ұ take the forms that к and ү take in the same
    // place: forms drawn to join, like theirs.
    let word = |text: &str| names(&ok(&ds, &["shape", text])["glyphs"]);
    for (new, old) in [("аққұл", "аккүл"), ("Құрақ", "Күрак"), ("ұқсас", "үксас")]
    {
        let as_old: Vec<String> = word(new)
            .iter()
            .map(|g| {
                g.replace("kadescender-cy", "ka-cy")
                    .replace("Kadescender-cy", "Ka-cy")
                    .replace("ustraightstroke-cy", "ustraight-cy")
                    .replace("Ustraightstroke-cy", "Ustraight-cy")
            })
            .collect();
        assert_eq!(as_old, word(old), "{new} against {old}");
    }
    // The capital Қ is К with a tail, and its components show that.
    let parts = ok(&ds, &["glyph", "show", "Kadescender-cy"])["glyph"]["components"].clone();
    assert_eq!(parts[0]["base"], "Ka-cy", "{parts}");

    // No join of the new letters is broken.
    let check = ok(&ds, &["font", "join", "check", "--no-legibility"]);
    let broken: Vec<String> = check["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["broken"] == true)
        .map(|p| format!("{} {}", p["left"], p["right"]))
        .filter(|p| p.contains("kadescender") || p.contains("ustraightstroke"))
        .collect();
    assert!(broken.is_empty(), "{broken:?}");
}
