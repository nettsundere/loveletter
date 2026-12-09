//! CLI blackbox tests for the two kinds of contextual ligature that share the
//! `calt` feature but apply in different places:
//!
//! - An emoticon (`:)`) becomes a ligature only where it starts a token. No
//!   word character may come before it, so `34:)` keeps its digits.
//! - An arrow (`->`) becomes a ligature everywhere, `a->b` included.
//!
//! Both are requested with `--calt`. loveletter tells the two kinds apart by
//! what the ligature is made of, so one shared flag no longer ties the two
//! behaviours together.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("temp config dir"))
        .path()
}

fn loveletter() -> Command {
    let mut cmd = Command::cargo_bin("loveletter").expect("binary built by cargo test");
    cmd.env("LOVELETTER_CONFIG_DIR", config_dir());
    cmd
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn new_templated_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &[
            "--family",
            "Demo",
            "--style",
            "Regular",
            "--template",
            "latin-basic",
        ],
        &[&["glyph", "derive", "--all"]],
    )
}

/// The names of the glyphs that the built font shapes `text` into, as a text
/// engine reports them. `shape` compiles the font and shapes the line with
/// it, so this tests the generated feature code, not the editor's own layout.
fn shaped(ds: &Path, text: &str) -> Vec<String> {
    ok(ds, &["shape", "--", text])["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn an_emoticon_ligates_only_at_a_token_start_but_an_arrow_ligates_everywhere() {
    let (_dir, ds) = new_templated_font();
    // The test asks for both the emoticon `:)` and the arrow `->` in `calt`.
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "colon_parenright",
            "--ligature-of",
            "colon,parenright",
            "--calt",
        ],
    );
    ok(
        &ds,
        &[
            "glyph",
            "new",
            "hyphen_greater",
            "--ligature-of",
            "hyphen,greater",
            "--calt",
        ],
    );

    // `:)` starts a token, so it becomes a ligature.
    assert_eq!(shaped(&ds, ":)"), vec!["colon_parenright"]);
    // `34:)` keeps its digits: a word character comes before the face, so the
    // face does not start a token.
    assert_eq!(
        shaped(&ds, "34:)"),
        vec!["three", "four", "colon", "parenright"]
    );
    // In `a->b`, the arrow still becomes a ligature between word characters.
    assert_eq!(shaped(&ds, "a->b"), vec!["a", "hyphen_greater", "b"]);
}
