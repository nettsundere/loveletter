//! CLI blackbox test: `kern reference` builds the default kerning voice
//! from the reference fonts installed on the machine. It keeps only the
//! text faces that show their maker spaced the script by hand, and it
//! weights them by likeness. The test builds its own reference font, so it
//! runs where no system font is installed. That font is a latin font kerned
//! on the telltale pairs (`AV To Ta`), built to a TTF and read back through
//! `--fonts`. The real command reads the system's installed fonts; the test
//! only points it at a font that it built itself.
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
        .assert()
        .success();
    let v: Value =
        serde_json::from_slice(&out.get_output().stdout).expect("stdout is one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

fn new_font(family: &str) -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", family, "--template", "latin-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

/// A latin reference font, built to a TTF. It kerns all three telltale
/// pairs `AV`, `To` and `Ta`, which shows that its maker spaced Latin.
fn reference_font() -> (tempfile::TempDir, tempfile::TempDir, PathBuf) {
    let (_dir, ds) = new_font("RefDemo");
    ok(&ds, &["kern", "set", "A", "V", "-50"]);
    ok(&ds, &["kern", "set", "T", "o", "-30"]);
    ok(&ds, &["kern", "set", "T", "a", "-40"]);
    let out = tempfile::tempdir().unwrap();
    let ttf = out.path().join("RefDemo.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);
    (_dir, out, ttf)
}

#[test]
fn a_reference_that_kerns_the_telltale_pairs_votes_on_the_default_voice() {
    let (_ref_dir, _out, ttf) = reference_font();
    let (_dir, ds) = new_font("Judge");

    let reply = ok(
        &ds,
        &[
            "kern",
            "reference",
            "show",
            "--fonts",
            ttf.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["voting"], 1, "{reply}");
    assert_eq!(reply["scripts"], serde_json::json!(["latin"]), "{reply}");
    let references = reply["references"].as_array().unwrap();
    assert_eq!(references.len(), 1, "{reply}");
    let reference = &references[0];
    assert_eq!(reference["votes"], true, "{reply}");
    assert!(reference["excluded"].is_null(), "{reply}");
    assert_eq!(reference["text_face"], true, "{reply}");
    assert_eq!(reference["proven"], serde_json::json!(["latin"]), "{reply}");
    // One reference votes, so the default voice is that reference's own
    // fitted voice.
    assert!(reply["voice"].is_object(), "{reply}");
    let voice = &reply["voice"];
    for number in [
        "capitals",
        "capital_lower",
        "lowercase",
        "lower_capital",
        "punctuation",
    ] {
        assert!(voice[number].is_number(), "{reply}");
    }
}

#[test]
fn kern_reference_set_keeps_the_median_voice_on_the_font() {
    let (_ref_dir, _out, ttf) = reference_font();
    let (_dir, ds) = new_font("Judge");

    let reply = ok(
        &ds,
        &[
            "kern",
            "reference",
            "show",
            "--set",
            "--fonts",
            ttf.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["set"], true, "{reply}");
    // The voice is now the font's own, as `kern voice fit` would keep it.
    let voice = ok(&ds, &["kern", "voice", "show"]);
    assert_eq!(voice["source"], "set", "{voice}");
}

#[test]
fn a_mark_tunes_which_references_vote() {
    let (_ref_dir, _out, ttf) = reference_font();
    let (_dir, ds) = new_font("Judge");

    // Bad: the reference stops voting and the default voice disappears.
    let marked = ok(
        &ds,
        &["kern", "reference", "mark", ttf.to_str().unwrap(), "bad"],
    );
    assert_eq!(marked["marks"][0]["verdict"], "bad", "{marked}");
    let reply = ok(
        &ds,
        &[
            "kern",
            "reference",
            "show",
            "--fonts",
            ttf.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["voting"], 0, "{reply}");
    assert!(reply["voice"].is_null(), "{reply}");
    assert_eq!(reply["references"][0]["excluded"], "marked bad", "{reply}");

    // Good: it votes again.
    ok(
        &ds,
        &["kern", "reference", "mark", ttf.to_str().unwrap(), "good"],
    );
    let reply = ok(
        &ds,
        &[
            "kern",
            "reference",
            "show",
            "--fonts",
            ttf.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["voting"], 1, "{reply}");

    // `--clear` removes every mark.
    let cleared = ok(&ds, &["kern", "reference", "marks", "--clear"]);
    assert_eq!(cleared["marks"].as_array().unwrap().len(), 0, "{cleared}");
}

#[test]
fn a_reference_that_does_not_kern_the_telltale_pairs_does_not_vote() {
    // A reference that kerns a pair, but none of the script's telltale
    // pairs. It is a text face with a voice, but nothing shows that its maker
    // spaced Latin by hand, so it must not vote.
    let (_dir, ds) = new_font("PlainRef");
    ok(&ds, &["kern", "set", "n", "o", "-20"]);
    let out = tempfile::tempdir().unwrap();
    let ttf = out.path().join("PlainRef.ttf");
    ok(&ds, &["font", "build", "--out", ttf.to_str().unwrap()]);

    let (_dir, judge) = new_font("Judge");
    let reply = ok(
        &judge,
        &[
            "kern",
            "reference",
            "show",
            "--fonts",
            ttf.to_str().unwrap(),
        ],
    );
    assert_eq!(reply["voting"], 0, "{reply}");
    assert!(!reply["references"][0]["voice"].is_null(), "{reply}");
    assert_eq!(
        reply["references"][0]["excluded"], "kerns none of the scripts' telltale pairs",
        "{reply}"
    );
}

#[test]
fn a_reference_once_read_is_kept_for_the_next_run() {
    let (_ref_dir, _out, ttf) = reference_font();
    let (dir, ds) = new_font("Judge");
    let args = [
        "kern",
        "reference",
        "show",
        "--fonts",
        ttf.to_str().unwrap(),
    ];
    let first = ok(&ds, &args);
    // The readings are kept under the key of the font being kerned, so the
    // next run reuses them instead of fitting each reference again.
    let kept: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join(".loveletter").join("kern-reference.json")).unwrap(),
    )
    .unwrap();
    assert_ne!(kept["font"], 0, "{kept}");
    assert_eq!(kept["references"].as_object().unwrap().len(), 1, "{kept}");
    assert_eq!(ok(&ds, &args), first);
}

#[test]
fn the_installed_fonts_setting_names_the_references_too() {
    let (_ref_dir, out, _ttf) = reference_font();
    let (_dir, ds) = new_font("Judge");
    let mut cmd = loveletter();
    let reply: Value = serde_json::from_slice(
        &cmd.env("LOVELETTER_INSTALLED_FONTS", out.path())
            .args(["--font", ds.to_str().unwrap(), "kern", "reference", "show"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let references = reply["result"]["references"].as_array().unwrap();
    assert_eq!(references.len(), 1, "{reply}");
    assert_eq!(references[0]["family"], "RefDemo", "{reply}");
}
