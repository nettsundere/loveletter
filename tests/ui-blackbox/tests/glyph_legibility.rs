//! Blackbox UI test: the editor reports how the glyph reads, as `glyph review`
//! does. The test uses a recogniser that takes `s` for `3`. It stands in for
//! the recogniser of the platform, and reads each picture as the text that
//! its name shows, with `s` swapped for `3`. The Legibility line over the
//! review shows the verdict that `glyph review s` gives in `legibility.said`.
//! The remarks of the review include its misreadings (`misread_in_words`,
//! `misread_alone`), in the order that the CLI gives them. With no recogniser
//! on the machine, the line explains why nothing was read, as
//! `legibility.skipped` does, and the review keeps what it measured. The
//! reading runs off the main thread, and the editor keeps responding while it
//! runs.
//!
//! The stand-in recogniser is a program of the blackbox crate,
//! `reads-s-as-3`, so the scenario runs on every system.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// `glyph review` with the recogniser and the saved readings that the app gets.
fn review(font: &Path, glyph: &str, env: &[(&'static str, String)]) -> Value {
    let mut cmd = std::process::Command::new(loveletter_ui_blackbox::cli_binary().unwrap());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd
        .arg("--font")
        .arg(font)
        .args(["glyph", "review", glyph])
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).expect("one JSON document");
    assert_eq!(v["ok"], true, "{v}");
    v["result"].clone()
}

/// What the editor shows for a review: its Legibility line and its remarks.
fn shown(review: &Value) -> (String, String) {
    let l = &review["legibility"];
    let line = ids::legibility_line(l["said"].as_str().unwrap(), l["skipped"].as_str());
    let lines: Vec<String> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            ids::review_line(
                f["severity"].as_str().unwrap(),
                f["message"].as_str().unwrap(),
            )
        })
        .collect();
    (line, ids::review_value(&lines))
}

fn scenario(
    name: &'static str,
    ds: &Path,
    env: Vec<(&'static str, String)>,
    want: &(String, String),
) -> Scenario {
    Scenario {
        name,
        font: Some(ds.to_path_buf()),
        steps: vec![
            Step::Set(ids::EDITOR_GLYPH_FIELD, "s".into()),
            Step::Press(ids::EDITOR_OPEN),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::AwaitValue(ids::EDITOR_LEGIBILITY, want.0.clone()),
            Step::ExpectValue(ids::EDITOR_REVIEW, want.1.clone()),
        ],
        env,
    }
}

#[test]
fn the_editor_says_how_the_glyph_reads_as_glyph_review_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let env = vec![
        (
            "LOVELETTER_OCR",
            loveletter_ui_blackbox::helper_program(
                "reads-s-as-3",
                env!("CARGO_BIN_EXE_reads-s-as-3"),
            )
            .display()
            .to_string(),
        ),
        (
            "LOVELETTER_READINGS_DIR",
            dir.path().join("readings").display().to_string(),
        ),
    ];
    let before = review(&ds, "s", &env);
    let codes: Vec<&str> = before["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["code"].as_str())
        .collect();
    assert!(codes.contains(&"misread_in_words"), "{before}");
    let want = shown(&before);
    assert!(want.0.contains("s read as 3 in"), "{want:?}");
    run(&scenario("glyph_legibility", &ds, env.clone(), &want)).unwrap_or_else(|e| panic!("{e:#}"));
    // What the editor showed is what the CLI reports for the font that the editor left.
    assert_eq!(shown(&review(&ds, "s", &env)), want);

    // With no recogniser here, the line explains why, and the review shows what it measured.
    let none = vec![
        (
            "LOVELETTER_OCR",
            dir.path().join("no-reader").display().to_string(),
        ),
        ("LOVELETTER_READINGS_DIR", String::new()),
    ];
    let unread = review(&ds, "s", &none);
    assert!(unread["legibility"]["skipped"].is_string(), "{unread}");
    let want = shown(&unread);
    run(&scenario(
        "glyph_legibility_no_reader",
        &ds,
        none.clone(),
        &want,
    ))
    .unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(shown(&review(&ds, "s", &none)), want);
}
