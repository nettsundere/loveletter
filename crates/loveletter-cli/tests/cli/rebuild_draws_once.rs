//! CLI blackbox test: `font rebuild` replays a change that only accepts
//! drawings (`glyph derive --all`) as the one batch that it was.
//!
//! In a hand whose letters join and vary, accepting a letter draws its
//! joined forms and its variants again. The batch draws them together, a
//! few times for the whole font. A replay of its steps one by one drew them
//! after every step, one glyph after another, and took three times as long
//! for the same outlines.
//!
//! The test reads the lines that `LOVELETTER_TIMING` prints, and counts
//! runs and outlines in them, never milliseconds. These counts are not in
//! the accessibility tree, so the test sits below the UI layer.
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

/// The number that follows `before` in `line`: `12` for `over ` in
/// `… 3.5 ms over 12 runs`.
fn number_after(line: &str, before: &str) -> Option<usize> {
    let rest = &line[line.find(before)? + before.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// A rebuild of a joined hand replays `glyph derive --all` as one batch:
///
/// - the joined forms follow no more than once for every hundred glyphs
///   that the change accepted (step by step, they followed once for each);
/// - the replay of the change draws no more than two outlines for each
///   glyph that it accepted.
#[test]
fn a_rebuild_follows_the_forms_of_accepted_letters_together() {
    let dir = tempfile::tempdir().unwrap();
    let font = crate::fixtures::font_into(
        dir.path(),
        &["--family", "Demo", "--template", "latin-cursive"],
        &[&["font", "variants", "on"]],
    );
    let accepted = ok(&font, &["glyph", "derive", "--all"])["glyphs"]
        .as_array()
        .map(Vec::len)
        .unwrap();
    assert!(accepted > 3000, "{accepted} glyphs accepted");

    let out = loveletter()
        .env("LOVELETTER_TIMING", "1")
        .arg("--font")
        .arg(&font)
        .args(["font", "rebuild", "--onto", "latin-cursive", "--dry-run"])
        .output()
        .unwrap();
    let reply: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    assert_eq!(reply["ok"], true, "{reply}");
    let log = String::from_utf8_lossy(&out.stderr);
    // The lines of the replayed change: from the line of its batch to the
    // line that ends its replay.
    let replayed: Vec<&str> = log
        .lines()
        .skip_while(|l| !l.starts_with("timing: apply batch derive "))
        .take_while(|l| !l.starts_with("timing: rebuild: replay #"))
        .collect();
    assert!(
        !replayed.is_empty(),
        "the rebuild applies the change as one batch:\n{log}"
    );
    let followed = replayed
        .iter()
        .find(|l| l.trim_start().starts_with("timing:   joined forms follow "))
        .and_then(|l| number_after(l, " over "))
        .unwrap_or(0);
    assert!(
        followed * 100 <= accepted,
        "the joined forms followed {followed} times for {accepted} accepted glyphs"
    );
    let drawn = log
        .lines()
        .find(|l| l.starts_with("timing: rebuild: replay #") && l.contains(" derive "))
        .and_then(|l| number_after(l, " ms ("))
        .unwrap_or_else(|| panic!("the replay says how many outlines it drew:\n{log}"));
    assert!(
        drawn <= 2 * accepted,
        "the replay drew {drawn} outlines for {accepted} accepted glyphs"
    );
}
