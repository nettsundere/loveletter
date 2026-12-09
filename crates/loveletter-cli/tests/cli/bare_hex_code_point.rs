//! CLI blackbox test: a code point may be written as its hex digits alone,
//! `049B`, as a chart of code points prints it. Four to six hex digits are
//! never one character, so nothing else can be meant.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use assert_cmd::Command;
use serde_json::Value;

fn loveletter() -> Command {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let config = DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"));
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config.path());
    cmd
}

#[test]
fn hex_digits_alone_name_a_code_point() {
    let dir = tempfile::tempdir().unwrap();
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir.path())
        .args(["--family", "Hex"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let font = dir.path().join("Hex.designspace");
    let run = |args: &[&str]| -> Value {
        let out = loveletter()
            .arg("--font")
            .arg(&font)
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).expect("stdout is one JSON document")
    };
    let made = run(&["glyph", "new", "kadescender-cy", "--unicode", "049B"]);
    assert_eq!(made["ok"], true, "{made}");
    let shown = run(&["glyph", "show", "kadescender-cy"]);
    assert_eq!(shown["result"]["glyph"]["unicodes"][0], "қ", "{shown}");
    // One letter is still that letter, and three hex digits are no number.
    let made = run(&["glyph", "new", "letter-b", "--unicode", "ƀ"]);
    assert_eq!(made["ok"], true, "{made}");
    let refused = run(&["glyph", "new", "three", "--unicode", "49B"]);
    assert_eq!(refused["ok"], false, "{refused}");
}
