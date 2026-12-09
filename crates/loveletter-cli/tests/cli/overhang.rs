//! CLI blackbox test for a capital whose ink passes its own advance by more
//! than a serif's width (Г's arm, Т's bar):
//!
//! - The review names the capital, with the sidebearing that puts its ink
//!   back.
//! - In a pair where the overhang faces the other glyph, `kern explain` says
//!   that the shape, not the kern, is the problem.
//! - `font space --from-words` never gives a capital such a sidebearing. A
//!   capital before a lowercase letter tucks over it through kerning, not
//!   through the advance.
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

fn new_font() -> (tempfile::TempDir, PathBuf) {
    crate::fixtures::font(
        &["--family", "Demo", "--template", "cyrillic-basic"],
        &[&["glyph", "derive", "--all"]],
    )
}

fn findings(ds: &Path, glyph: &str, code: &str) -> Vec<Value> {
    ok(ds, &["glyph", "review", glyph])["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == code)
        .cloned()
        .collect()
}

#[test]
fn a_capital_arm_past_its_advance_is_named_and_explained_and_never_spaced_so() {
    let (_dir, ds) = new_font();
    // The template's Г sits inside its advance, so the review reports
    // nothing.
    assert!(findings(&ds, "Ge-cy", "capital_overhang").is_empty());
    let explained = ok(&ds, &["kern", "explain", "Ge-cy", "Er-cy"]);
    assert_eq!(explained["overhang"], serde_json::json!([]), "{explained}");

    // Give its arm a sidebearing of −60, as a Space from Words pass once did
    // to Neftyanochka's Г. The review names the overhang and the fix.
    ok(
        &ds,
        &["glyph", "set-sidebearings", "Ge-cy", "--right", "-60"],
    );
    let found = findings(&ds, "Ge-cy", "capital_overhang");
    assert_eq!(found.len(), 1, "{found:?}");
    let finding = &found[0];
    assert_eq!(finding["severity"], "medium", "{finding}");
    let message = finding["message"].as_str().unwrap();
    // The message gives 60, to about a unit, because the ink of a round end
    // measures a hair inside its outline.
    let by_number = |text: &str, after: &str| -> f64 {
        text.split(after)
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("{text}"))
    };
    assert!(
        (by_number(message, "passes its advance by ") - 60.0).abs() < 2.0,
        "{message}"
    );
    assert!(message.contains("on the right"), "{message}");
    assert!(message.contains("serif"), "{message}");
    assert!(
        finding["fix"]
            .as_str()
            .unwrap()
            .starts_with("glyph set-sidebearings Ge-cy --right "),
        "{finding}"
    );

    // Before Р, the arm is the problem, not the kern. `kern explain` says so,
    // gives the same fix, and names the overhang.
    let explained = ok(&ds, &["kern", "explain", "Ge-cy", "Er-cy"]);
    let overhang = explained["overhang"].as_array().unwrap();
    assert_eq!(overhang.len(), 1, "{explained}");
    assert_eq!(overhang[0]["glyph"], "Ge-cy");
    assert_eq!(overhang[0]["side"], "right");
    assert!(
        (overhang[0]["by"].as_f64().unwrap() - 60.0).abs() < 2.0,
        "{explained}"
    );
    assert_eq!(overhang[0]["fix"], finding["fix"], "{explained}");
    let because = explained["because"].as_str().unwrap();
    assert!(
        (by_number(because, "`Ge-cy` overhangs its advance by ") - 60.0).abs() < 2.0
            && because.contains("on the right"),
        "{because}"
    );
    assert!(
        because.contains("a kern cannot fill a hole its arm makes"),
        "{because}"
    );
    // On Г's other side, or after another glyph, the arm faces nothing, so
    // `kern explain` reports nothing.
    let other = ok(&ds, &["kern", "explain", "Er-cy", "Ge-cy"]);
    assert_eq!(other["overhang"], serde_json::json!([]), "{other}");
    assert!(
        !other["because"].as_str().unwrap().contains("overhangs"),
        "{other}"
    );

    // The fix puts the arm back inside. After it, neither the review nor
    // `kern explain` reports an overhang.
    let fix: Vec<&str> = finding["fix"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect();
    ok(&ds, &fix);
    assert!(findings(&ds, "Ge-cy", "capital_overhang").is_empty());
    let explained = ok(&ds, &["kern", "explain", "Ge-cy", "Er-cy"]);
    assert_eq!(explained["overhang"], serde_json::json!([]), "{explained}");
}

/// Each glyph that the review reports as overhanging, with its largest
/// overhang.
fn overhangs(ds: &Path) -> Vec<(String, f64)> {
    let review = ok(ds, &["font", "review"]);
    review["glyphs"]
        .as_array()
        .expect("every glyph's review")
        .iter()
        .filter_map(|g| {
            let by = g["findings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["code"] == "capital_overhang")
                .filter_map(|f| {
                    let m = f["message"].as_str()?;
                    let rest = m.split("passes its advance by ").nth(1)?;
                    rest.split_whitespace().next()?.parse::<f64>().ok()
                })
                .fold(None, |most: Option<f64>, by| {
                    Some(most.map_or(by, |m| m.max(by)))
                })?;
            Some((g["glyph"].as_str()?.to_owned(), by))
        })
        .collect()
}

#[test]
fn space_from_words_never_moves_a_capital_further_past_its_advance() {
    let (dir, ds) = new_font();
    // The words have only Т before lowercase letters. These frequent pairs
    // pull Т's bar in over the letters, as far as a pass may move a side.
    let words = dir.path().join("words.txt");
    std::fs::write(&words, "То То То То Та Та Та Те Те Ту Ту\n".repeat(50)).unwrap();
    let before_pass = overhangs(&ds);
    let before = ok(&ds, &["glyph", "measure", "Te-cy"])["right_sidebearing"]
        .as_f64()
        .unwrap();
    let spaced = ok(
        &ds,
        &[
            "font",
            "space",
            "--from-words",
            "--words-file",
            words.to_str().unwrap(),
        ],
    );
    assert!(
        spaced["reply"].is_object() || spaced["reply"].is_string(),
        "{spaced}"
    );
    // Т moved in toward the lowercase letters and stayed inside its advance.
    // After the pass, the review reports no new overhang on a capital.
    let after = ok(&ds, &["glyph", "measure", "Te-cy"])["right_sidebearing"]
        .as_f64()
        .unwrap();
    assert!(
        after <= before,
        "Т's right side {after} should not have moved out from {before}: {spaced}"
    );
    // No capital passes its advance further than it did before the pass. A
    // capital inside its advance stays inside. A capital that the template
    // already draws past its advance (Ж's legs) is moved back, never out.
    let after_pass = overhangs(&ds);
    for (glyph, by) in &after_pass {
        let was = before_pass
            .iter()
            .find(|(g, _)| g == glyph)
            .map(|(_, b)| *b);
        assert!(
            was.is_some_and(|was| *by <= was),
            "{glyph} overhangs by {by} after the pass, {was:?} before: {after_pass:?}"
        );
    }
    assert!(
        !after_pass.iter().any(|(g, _)| g == "Te-cy"),
        "{after_pass:?}"
    );
}
