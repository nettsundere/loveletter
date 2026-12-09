//! CLI blackbox test: a heavier pen takes no glyph past the descender line
//! where each of its letters stays on it. The expander draws a glyph back
//! inside its lines by as much as a first drawing passed them. A stroke that
//! ends on the line is cut flat there and is not what passed it. Moved with
//! the others, it lost its flat end: a ligature of `p` and `g` drawn with a
//! pen scale of 1.25 ended 35 units under the line.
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

fn bottom(font: &Path, glyph: &str) -> f64 {
    ok(font, &["glyph", "measure", glyph])["bbox"][1]
        .as_f64()
        .unwrap()
}

#[test]
fn a_heavy_ligature_ends_where_its_letters_end() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Fit"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.path().join("Fit.designspace");
    ok(&font, &["glyph", "derive", "--all"]);
    // A stem that ends on the descender line beside a tail that ends above
    // it: the two letters of this test.
    let descender = ok(&font, &["font", "info"])["metrics"]["descender"]
        .as_f64()
        .unwrap();
    let stem = format!(
        r#"[{{"id":"stem","role":"stem","skeleton":"M100,500 L100,{descender}"}},{{"id":"bowl","role":"bowl","skeleton":"M100,400 C140,450 220,462 300,462 C420,462 500,370 500,250 C500,130 420,40 300,40 C220,40 150,60 100,120"}}]"#
    );
    ok(&font, &["glyph", "set-skeleton", "p", "--strokes", &stem]);
    ok(&font, &["glyph", "new", "p_g", "--ligature-of", "p,g"]);

    let alone = bottom(&font, "p").min(bottom(&font, "g"));
    for scale in ["1.1", "1.25", "1.4"] {
        for glyph in ["p", "g", "p_g"] {
            ok(&font, &["glyph", "set-pen-scale", glyph, "--scale", scale]);
        }
        let letters = bottom(&font, "p").min(bottom(&font, "g"));
        let ligature = bottom(&font, "p_g");
        assert!(
            ligature >= letters - 1.5,
            "at a pen scale of {scale} the ligature ends at {ligature}, its letters at {letters}"
        );
        // And the letters themselves stay where the whole pen left them.
        assert!(
            letters >= alone - 1.5,
            "at a pen scale of {scale} the letters end at {letters}, at the whole pen at {alone}"
        );
    }
}
