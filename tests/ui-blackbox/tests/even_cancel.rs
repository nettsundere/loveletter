#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Blackbox UI scenario: Cancel in the Even the Colour sheet stops the work
//! and leaves the font as it was. The CLI has no cancel of its own (a
//! person interrupts `font even` with the terminal), so this scenario checks
//! the sheet against the font's history and score, which the CLI reports.

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Han font whose ideographs all stand at the whole pen, so that evening
/// has every one of them to work through.
fn han_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Han",
            "--template",
            "cjk-basic",
        ],
    );
    let ds = dir.join("Han.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let shown = cli_ok(
        Some(&ds),
        &["glyph", "show", "--all", "--fields", "pen_scale"],
    );
    let whole_pen: Vec<Value> = shown["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["glyph"])
        .filter(|g| g["pen_scale"].is_number())
        .map(|g| serde_json::json!({"op": "set_pen_scale", "glyph": g["name"], "scale": null}))
        .collect();
    let ops = Value::Array(whole_pen).to_string();
    // The ops go through a file: hundreds of them are longer than a
    // command line may be on Windows.
    let file = dir.join("ops.json");
    std::fs::write(&file, ops).unwrap();
    cli_ok(
        Some(&ds),
        &["batch", "--ops", &format!("@{}", file.display())],
    );
    ds
}

fn score_line(ds: &Path) -> String {
    cli_ok(Some(ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn history(ds: &Path) -> Value {
    cli_ok(Some(ds), &["history"])["entries"].clone()
}

fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn cancel_in_the_even_sheet_leaves_the_font_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    let fresh = score_line(&ds);
    let entries = history(&ds);

    let mut steps = vec![Step::AwaitValue(ids::SCORE_LABEL, fresh.clone())];
    let before = fresh.clone();
    steps.extend(open(ids::MENU_EVEN_COLOUR));
    // The sheet shows its progress while the work runs; Cancel ends it.
    steps.push(Step::ExpectPresent(ids::EVEN_COLOUR_PROGRESS));
    steps.push(Step::Press(ids::EVEN_COLOUR_CANCEL));
    steps.push(Step::ExpectGone(ids::EVEN_COLOUR_SHEET));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::even_colour_cancelled_line(),
    ));
    steps.push(Step::ExpectValue(ids::SCORE_LABEL, fresh));
    run(&Scenario {
        name: "even_cancel",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // Nothing was written: the history and the score are what the CLI
    // reported before the sheet opened.
    assert_eq!(history(&ds), entries);
    assert_eq!(score_line(&ds), before);
}
