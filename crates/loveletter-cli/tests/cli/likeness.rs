//! CLI blackbox tests: `font likeness` compares every character with the
//! same character in a built font. Compared with its own build, a font
//! matches everywhere. A letter redrawn as another letter comes first,
//! under the floor, with the command that shows it beside the reference.
//! These tests sit below the UI layer because the comparison is a number
//! that the apps do not show.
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

#[test]
fn a_letter_drawn_as_another_reads_unlike_the_reference() {
    let dir = tempfile::tempdir().unwrap();
    let ds = crate::fixtures::font_into(
        dir.path(),
        &["--family", "Demo", "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    );
    let built = dir.path().join("reference.ttf");
    ok(&ds, &["font", "build", "--out", built.to_str().unwrap()]);
    let against = built.to_str().unwrap();
    let same = ok(
        &ds,
        &[
            "font",
            "likeness",
            "--against",
            against,
            "--script",
            "latin",
        ],
    );
    assert!(same["compared"].as_u64().unwrap() > 50, "{same}");
    assert_eq!(same["below_floor"], 0, "{same}");
    assert!(same["median"].as_f64().unwrap() > 0.99, "{same}");
    // An o drawn as an x differs from the reference's o and is named first.
    let x = r#"[{"id":"a","role":"stem","skeleton":"M 90 0 L 510 500"},{"id":"b","role":"stem","skeleton":"M 90 500 L 510 0"}]"#;
    ok(&ds, &["glyph", "set-skeleton", "o", "--strokes", x]);
    let r = ok(
        &ds,
        &["font", "likeness", "--against", against, "--top", "3"],
    );
    assert_eq!(r["worst"][0]["glyph"], "o", "{r}");
    assert_eq!(r["worst"][0]["char"], "o");
    assert!(r["worst"][0]["likeness"].as_f64().unwrap() < r["floor"].as_f64().unwrap());
    // The letters built on o (ø ọ ó …) come after it in the list, and no
    // other letters do.
    assert!(r["below_floor"].as_u64().unwrap() >= 1, "{r}");
    for w in r["worst"].as_array().unwrap() {
        assert!(w["glyph"].as_str().unwrap().starts_with('o'), "{r}");
    }
    assert_eq!(r["worst"].as_array().unwrap().len(), 3);
    assert!(
        r["next_step"].as_str().unwrap().contains("--against"),
        "{r}"
    );
    // The command refuses a script that the font does not draw and says
    // where to look.
    let (success, v) = run(
        &ds,
        &["font", "likeness", "--against", against, "--script", "han"],
    );
    assert!(!success, "{v}");
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("font coverage"),
        "{v}"
    );
}
