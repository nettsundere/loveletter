//! Blackbox UI test: **Release Check** in the Check window reads the family
//! as a foundry's gate reads it, as `font release-check` does, through the
//! loveletter command. The status line says how many findings the gate
//! names in how many styles, each finding is a row of the list with its
//! fix, and once the font changes the rows of the old build go. The CLI's
//! own run of the gate says beforehand what the window will show.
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
fn release_check_in_the_check_window_lists_what_font_release_check_finds() {
    let dir = tempfile::tempdir().unwrap();
    let ds = loveletter_ui_blackbox::made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    // A fresh font states no licence, copyright or version: the gate names
    // each, with its fix.
    let before = cli_ok(Some(&ds), &["font", "release-check"]);
    let findings = before["findings"].as_array().unwrap();
    let styles = before["styles"].as_array().unwrap().len();
    assert!(!findings.is_empty(), "{before}");
    let first = &findings[0];
    let first_row = ids::check_line(
        ids::CHECK_RELEASE_KIND,
        first["style"].as_str().unwrap(),
        first["message"].as_str().unwrap(),
        first["fix"].as_str().unwrap(),
    );
    // `font release --license ofl` states all three in one step; the
    // window's list then follows the changed font.
    let out = dir.path().join("release");
    let out: &'static str = Box::leak(out.to_str().unwrap().to_owned().into_boxed_str());
    let release: &'static [&'static str] =
        Box::leak(vec!["font", "release", "--out", out, "--license", "ofl"].into_boxed_slice());

    let scenario = Scenario {
        name: "check_release",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_CHECK),
            Step::ExpectPresent(ids::CHECK_SHEET),
            Step::AwaitValue(ids::CHECK_STATUS, String::new()),
            Step::Press(ids::CHECK_RELEASE),
            Step::AwaitValue(
                ids::STATUS_LABEL,
                ids::release_check_line(findings.len(), styles),
            ),
            Step::ExpectValueContains(ids::CHECK_TABLE, first_row.clone()),
            Step::Cli(release),
            // The rows of the old build go with the change; the gate run
            // again passes.
            Step::AwaitValue(ids::CHECK_STATUS, String::new()),
            Step::Press(ids::CHECK_RELEASE),
            Step::AwaitValue(ids::STATUS_LABEL, ids::release_check_line(0, styles)),
            Step::Press(ids::CHECK_CLOSE),
            Step::ExpectGone(ids::CHECK_SHEET),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let after = cli_ok(Some(&ds), &["font", "release-check"]);
    assert_eq!(after["findings"], serde_json::json!([]), "{after}");
}
