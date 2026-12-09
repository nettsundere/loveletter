//! CLI blackbox test: `font join on` refuses a font whose letters are not
//! drawn to join. Upright print letters end on stems and serifs. A join
//! added to such an end runs through the letter, and the words stop reading.
//! The refusal comes before anything is drawn or saved. It gives the counts
//! and the next step, and `--force` joins the letters anyway.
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

fn run(font: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let out = loveletter()
        .arg("--font")
        .arg(font)
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("stdout is one JSON document");
    (out.status.code(), v)
}

fn ok(font: &Path, args: &[&str]) -> Value {
    let (code, v) = run(font, args);
    assert!(code == Some(0) && v["ok"] == true, "{args:?}: {v}");
    v["result"].clone()
}

fn new_font(dir: &Path, template: &str) -> PathBuf {
    let out = loveletter()
        .args(["font", "new"])
        .arg(dir)
        .args(["--family", "Demo", "--template", template])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    dir.join("Demo.designspace")
}

fn changes(font: &Path) -> usize {
    ok(font, &["history"])["entries"].as_array().unwrap().len()
}

/// The refusal that `args` gets: a validation error, with the counts that
/// justify it and the next step.
fn refused(font: &Path, args: &[&str]) -> Value {
    let (code, v) = run(font, args);
    assert_eq!(code, Some(3), "{args:?}: {v}");
    assert_eq!(v["ok"], false, "{args:?}: {v}");
    let error = v["error"].clone();
    assert_eq!(error["code"], "validation", "{error}");
    error
}

#[test]
fn print_letters_are_refused_before_anything_is_drawn_and_force_joins_them() {
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-basic");
    ok(&font, &["font", "add-template", "cyrillic-basic"]);
    let readiness = ok(&font, &["font", "join", "readiness"]);
    assert_eq!(readiness["prediction"]["quality"], "retrofit");
    let before = changes(&font);

    for args in [
        &["font", "join", "on"][..],
        &["font", "join", "on", "--no-legibility"],
        &["font", "join", "on", "--dry-run"],
        &["font", "join", "on", "--untuned", "--redraw"],
    ] {
        let error = refused(&font, args);
        let message = error["message"].as_str().unwrap();
        assert!(
            message.starts_with("the letters are not drawn to join: only "),
            "{message}"
        );
        // The counts are the ones that `font join readiness` reports.
        for count in ["letters", "ends", "ends_ready", "score"] {
            assert_eq!(error["details"][count], readiness[count], "{count}");
        }
        assert!(
            message.contains(&format!(
                "only {} of the {} ends of the {} lowercase letters",
                readiness["ends_ready"], readiness["ends"], readiness["letters"]
            )),
            "{message}"
        );
        let hint = error["hint"].as_str().unwrap();
        for step in [
            "`font join convert`",
            "`latin-cursive`",
            "`cyrillic-cursive`",
            "`font join on --force`",
        ] {
            assert!(hint.contains(step), "the hint names {step}: {hint}");
        }
    }
    assert_eq!(changes(&font), before, "a refusal records no change");
    assert_eq!(ok(&font, &["font", "info"])["joined"], false);

    // A dry run with --force reports the joins and keeps none of them.
    let tried = ok(
        &font,
        &[
            "font",
            "join",
            "on",
            "--force",
            "--no-legibility",
            "--dry-run",
        ],
    );
    assert!(tried["counts"]["forms"].as_u64().unwrap() > 0, "{tried}");
    assert_eq!(ok(&font, &["font", "info"])["joined"], false);

    let joined = ok(&font, &["font", "join", "on", "--force", "--no-legibility"]);
    assert!(
        joined["counts"]["letters"].as_u64().unwrap() > 0,
        "{joined}"
    );
    assert!(joined["counts"]["forms"].as_u64().unwrap() > 0, "{joined}");
    assert_eq!(ok(&font, &["font", "info"])["joined"], true);

    // The decision is made: a font that joins is not asked again.
    let again = ok(&font, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(again["counts"]["forms"], 0, "{again}");
    ok(
        &font,
        &["font", "join", "on", "--no-legibility", "--redraw"],
    );

    // Set apart again, the letters are print letters as before.
    ok(&font, &["font", "join", "off"]);
    refused(&font, &["font", "join", "on", "--no-legibility"]);
}

#[test]
fn letters_drawn_to_join_and_converted_letters_join_without_force() {
    for template in ["latin-cursive", "cyrillic-cursive"] {
        let dir = tempfile::tempdir().unwrap();
        let font = new_font(dir.path(), template);
        // A cursive template's font joins from the start. Set apart, its
        // letters are still drawn to join.
        ok(&font, &["font", "join", "off"]);
        assert_eq!(ok(&font, &["font", "info"])["joined"], false);
        let readiness = ok(&font, &["font", "join", "readiness"]);
        assert_eq!(readiness["prediction"]["quality"], "clean", "{template}");
        let joined = ok(&font, &["font", "join", "on", "--no-legibility"]);
        assert!(
            joined["counts"]["forms"].as_u64().unwrap() > 0,
            "{template}: {joined}"
        );
    }

    // The hint's first step works: a print font that was converted joins.
    let dir = tempfile::tempdir().unwrap();
    let font = new_font(dir.path(), "latin-basic");
    refused(&font, &["font", "join", "on", "--no-legibility"]);
    ok(&font, &["font", "join", "convert"]);
    ok(&font, &["font", "join", "on", "--no-legibility"]);
    assert_eq!(ok(&font, &["font", "info"])["joined"], true);
}

#[test]
fn the_hint_names_convert_only_where_convert_has_a_skeleton() {
    // A Greek print font: no cursive skeleton is drawn for Greek, so
    // `font join convert` would keep every letter, and the hint leaves it out.
    let dir = tempfile::tempdir().unwrap();
    let greek = new_font(dir.path(), "greek-basic");
    let hint = refused(&greek, &["font", "join", "on", "--no-legibility"])["hint"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        hint.starts_with("No cursive skeleton is drawn for this font's scripts"),
        "{hint}"
    );
    assert!(!hint.contains("Run `font join convert`"), "{hint}");
    assert!(hint.contains("font join on --force"), "{hint}");
    // And convert says the same of its letters.
    let converted = ok(&greek, &["font", "join", "convert", "--dry-run"]);
    assert!(
        converted
            .to_string()
            .contains("no cursive skeleton is drawn for its script"),
        "{converted}"
    );

    // A Latin print font keeps the hint that names convert.
    let dir = tempfile::tempdir().unwrap();
    let latin = new_font(dir.path(), "latin-basic");
    let hint = refused(&latin, &["font", "join", "on", "--no-legibility"])["hint"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(hint.starts_with("Run `font join convert`"), "{hint}");
}
