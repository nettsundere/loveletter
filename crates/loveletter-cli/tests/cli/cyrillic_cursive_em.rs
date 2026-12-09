//! CLI blackbox test: the capital М of the Cyrillic cursive template has a
//! drawing of its own. It used to borrow the Latin script M, three stems
//! under a curled entry, which is the shape of a Russian cursive Т: "Мы"
//! read as "Ты". The swash form is drawn from the same letter.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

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

#[test]
fn the_capital_em_is_not_the_latin_script_m() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Em", "--template", "cyrillic-cursive"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let font = dir.path().join("Em.designspace");
    for name in ["Em-cy", "Em-cy.swsh"] {
        let glyph = ok(&font, &["glyph", "show", name])["glyph"].clone();
        assert_eq!(
            glyph["components"].as_array().map(Vec::len),
            Some(0),
            "{name} is built from another glyph"
        );
        // One stroke that comes down to the line between two peaks: the
        // pointed middle that tells М from Т.
        let strokes = glyph["strokes"].as_array().unwrap();
        assert_eq!(strokes.len(), 1, "{name}: {strokes:?}");
        let skeleton = strokes[0]["skeleton"].as_str().unwrap();
        assert_eq!(skeleton.matches(" 690 ").count(), 2, "{name}: {skeleton}");
    }
}
