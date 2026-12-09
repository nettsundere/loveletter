//! Blackbox UI test: **Fix** in the Check window runs the fixes that are
//! complete commands on one glyph, as `font review --fix` does, through the
//! loveletter command. The status line says how many ran and how many wait
//! for the designer, each fix is its own change recorded under the window's
//! actor, and the list follows the font. The CLI's dry run of the same
//! command says beforehand what the window will do.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn fix_in_the_check_window_runs_the_fixes_that_font_review_fix_runs() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    // A letter spaced far off its family: its fix is one complete command.
    cli_ok(
        Some(&ds),
        &[
            "glyph",
            "set-sidebearings",
            "o",
            "--left",
            "220",
            "--right",
            "220",
        ],
    );
    let dry = cli_ok(Some(&ds), &["--dry-run", "font", "review", "--fix"]);
    let applied = dry["fixes"]["applied"].as_array().unwrap().len();
    let skipped = dry["fixes"]["skipped"].as_array().unwrap().len();
    assert!(applied > 0, "{dry}");
    let o_fix = dry["fixes"]["applied"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["glyph"] == "o" && a["code"] == "sidebearings_off_family")
        .expect("o's spacing is among the fixes")["command"]
        .as_str()
        .unwrap()
        .to_owned();
    let entries_before = cli_ok(Some(&ds), &["history"])["entries"]
        .as_array()
        .unwrap()
        .len();

    let scenario = Scenario {
        name: "check_fix",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_CHECK),
            Step::ExpectPresent(ids::CHECK_SHEET),
            Step::AwaitValue(ids::CHECK_STATUS, String::new()),
            Step::Press(ids::CHECK_FIX),
            Step::AwaitValue(ids::STATUS_LABEL, ids::check_fixed_line(applied, skipped)),
            // The list follows the fixed font.
            Step::AwaitValue(ids::CHECK_STATUS, String::new()),
            Step::Press(ids::CHECK_CLOSE),
            Step::ExpectGone(ids::CHECK_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Each fix is one change of the window's own actor, and o is spaced as
    // the fix said.
    let history = cli_ok(Some(&ds), &["history", "--limit", "200"]);
    let entries = history["entries"].as_array().unwrap();
    assert_eq!(entries.len(), entries_before + applied, "{history}");
    assert!(
        entries
            .iter()
            .take(applied)
            .all(|e| e["actor"].as_str().is_some_and(|a| a.starts_with("gui-"))),
        "{history}"
    );
    let o = cli_ok(Some(&ds), &["glyph", "measure", "o"]);
    let wanted: Vec<f64> = o_fix
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    assert_eq!(
        (
            o["left_sidebearing"].as_f64(),
            o["right_sidebearing"].as_f64()
        ),
        (wanted.first().copied(), wanted.get(1).copied()),
        "o takes the sides that the fix named: {o_fix}"
    );
}
