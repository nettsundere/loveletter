//! Blackbox UI test: a correction made in the app counts as a judgement on
//! the pair that it corrects. Kern > Set Pair… on a joined pair records a
//! bad mark from that correction, made by the app (`gui-macos`, `gui-gtk`).
//! The Join Check sheet shows the mark on the row and counts it among the
//! marks, as `font join marks` reports it. Edit > Undo removes the mark
//! together with the kern, and Redo restores both. Apart from who made it,
//! the GUI's mark is the one that the CLI records for the same correction.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::join_marks::{JoinMarks, JoinVerdict};
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font seeded from the joined-hand template, so that its letters join from
/// the start.
fn joined_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-cursive", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// CLI arguments that a step keeps for the whole run.
fn args(v: Vec<String>) -> &'static [&'static str] {
    let leaked: Vec<&'static str> = v
        .into_iter()
        .map(|s| &*Box::leak(s.into_boxed_str()))
        .collect();
    Box::leak(leaked.into_boxed_slice())
}

#[test]
fn a_kern_set_in_the_app_marks_the_pair_and_undo_withdraws_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(Some(&ds), &["font", "join", "check", "--no-legibility"]);
    // A joined pair of basic letters that the check scores, and its row as
    // the sheet writes it.
    let pair = check["pairs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| {
            let one = |s: &str| s.len() == 1 && s.chars().all(|c| c.is_ascii_lowercase());
            p["broken"] == false
                && one(p["left"].as_str().unwrap())
                && one(p["right"].as_str().unwrap())
        })
        .expect("a joined pair of basic letters");
    let (left, right) = (
        pair["left"].as_str().unwrap().to_owned(),
        pair["right"].as_str().unwrap().to_owned(),
    );
    let line = ids::join_check_line(
        &left,
        &right,
        pair["score"].as_f64().unwrap(),
        pair["fix"].as_str().unwrap(),
    );
    let implied_by = format!("kern {left} {right} = -40");
    let marked_line = ids::join_check_marked_line(
        &line,
        Some(JoinVerdict::Bad),
        false,
        loveletter_ui_blackbox::gui_actor(),
        &implied_by,
    );
    // The text of the sheet's marks line with one mark from a correction,
    // and with none. The CLI reports the same text on a twin font.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = joined_font(twin_dir.path());
    let none: JoinMarks =
        serde_json::from_value(cli_ok(Some(&twin), &["font", "join", "marks"])).unwrap();
    cli_ok(Some(&twin), &["kern", "set", &left, &right, "-40"]);
    let one: JoinMarks =
        serde_json::from_value(cli_ok(Some(&twin), &["font", "join", "marks"])).unwrap();

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_SET));
    steps.push(Step::Set(ids::KERN_SET_LEFT, left.clone()));
    steps.push(Step::Set(ids::KERN_SET_RIGHT, right.clone()));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "-40".into()));
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    steps.push(Step::ExpectCli(
        &["font", "join", "marks"],
        "/implied",
        json!(1),
    ));
    steps.push(Step::ExpectCli(
        &["font", "join", "marks"],
        "/marks/0/actor",
        json!(loveletter_ui_blackbox::gui_actor()),
    ));
    steps.push(Step::ExpectCli(
        &["font", "join", "marks"],
        "/marks/0/implied_by",
        json!(implied_by.clone()),
    ));
    // The sheet shows the mark on the row, with who made it and where it
    // came from, and counts it among the marks.
    steps.extend(open(ids::MENU_JOIN_CHECK));
    steps.push(Step::ExpectPresent(ids::JOIN_CHECK_TABLE));
    steps.push(Step::ExpectValueContains(
        ids::JOIN_CHECK_TABLE,
        marked_line.clone(),
    ));
    steps.push(Step::ExpectValue(
        ids::JOIN_CHECK_LEARNED,
        ids::join_check_marks(&one),
    ));
    steps.push(Step::Press(ids::JOIN_CHECK_CLOSE));
    // Undo removes the kern and its mark together, and Redo restores both.
    steps.extend(open(ids::MENU_UNDO));
    steps.push(Step::ExpectCli(
        &["font", "join", "marks"],
        "/implied",
        json!(0),
    ));
    steps.push(Step::ExpectCli(
        args(vec![
            "kern".into(),
            "get".into(),
            left.clone(),
            right.clone(),
        ]),
        "/value",
        Value::Null,
    ));
    steps.extend(open(ids::MENU_JOIN_CHECK));
    steps.push(Step::ExpectValue(
        ids::JOIN_CHECK_LEARNED,
        ids::join_check_marks(&none),
    ));
    steps.push(Step::Press(ids::JOIN_CHECK_CLOSE));
    steps.extend(open(ids::MENU_REDO));
    steps.push(Step::ExpectCli(
        &["font", "join", "marks"],
        "/implied",
        json!(1),
    ));
    let scenario = Scenario {
        name: "join_implied_marks",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The GUI recorded what the CLI records for the same correction: the
    // same mark (apart from who made it) and the same check.
    let marks = cli_ok(Some(&ds), &["font", "join", "marks"]);
    let twin_marks = cli_ok(Some(&twin), &["font", "join", "marks"]);
    assert_eq!(marks["marks"].as_array().unwrap().len(), 1, "{marks}");
    let (a, b) = (&marks["marks"][0], &twin_marks["marks"][0]);
    for field in ["left", "right", "verdict", "implied_by", "teaches", "stale"] {
        assert_eq!(a[field], b[field], "{field}: {marks} vs {twin_marks}");
    }
    assert_eq!(a["actor"], loveletter_ui_blackbox::gui_actor(), "{marks}");
    assert_eq!(b["actor"], "cli", "{twin_marks}");
    let scores = |font: &Path| -> Vec<Value> {
        cli_ok(Some(font), &["font", "join", "check", "--no-legibility"])["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                json!([
                    p["left"],
                    p["right"],
                    p["score"],
                    p["marked"],
                    p["mark_implied_by"]
                ])
            })
            .collect()
    };
    assert_eq!(scores(&ds), scores(&twin));
}
