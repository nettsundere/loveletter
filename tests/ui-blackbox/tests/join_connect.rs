//! Blackbox UI test: Connect on a row of Join Check connects the pair as
//! `font join connect` does: the leaving letter's exit stroke grows until
//! the ink meets, in one undo step. The status line gives the pair's score
//! before and after, and the CLI on a twin font gives the same numbers and
//! records the same change.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font seeded from the joined-hand template: its letters join from the
/// start.
fn joined_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-cursive", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn connect_on_a_row_connects_the_pair_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(
        Some(&ds),
        &["font", "join", "check", "--top", "1", "--no-legibility"],
    );
    let left = check["pairs"][0]["left"].as_str().unwrap().to_owned();
    let right = check["pairs"][0]["right"].as_str().unwrap().to_owned();
    // The CLI connects the same pair on a twin font: the app must reach
    // the same scores and record the same change.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = joined_font(twin_dir.path());
    let connected = cli_ok(Some(&twin), &["font", "join", "connect", &left, &right]);
    assert_eq!(connected["changed"], true, "{connected}");
    let line = ids::join_connected_line(
        &left,
        &right,
        connected["before"].as_f64().unwrap(),
        connected["after"].as_f64().unwrap(),
    );
    let summary =
        cli_ok(Some(&twin), &["history", "--limit", "1"])["entries"][0]["summary"].clone();

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(ids::JOIN_CHECK_TABLE),
        Step::Press(leak(ids::join_check_connect(0))),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, line),
        Step::Press(ids::JOIN_CHECK_CLOSE),
    ];
    let scenario = Scenario {
        name: "join_connect",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    let latest = cli_ok(Some(&ds), &["history", "--limit", "1"]);
    assert_eq!(latest["entries"][0]["summary"], summary, "{latest}");
    assert_eq!(
        latest["entries"][0]["actor"],
        json!(loveletter_ui_blackbox::gui_actor())
    );
}
