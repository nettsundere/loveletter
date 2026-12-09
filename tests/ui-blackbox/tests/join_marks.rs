//! Blackbox UI test: the thumb buttons in the Join Check sheet mark pairs
//! good or bad by eye, as `font join mark` does. Learn from My Marks fits the
//! scores to the marks, as `font join learn` does. The sheet then shows what
//! the CLI reports: the agreement, the features that matter most to the eye,
//! and the other pairs that are probably bad.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::join_marks::Learned;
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
fn join_check_thumbs_mark_pairs_and_learn_from_them() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(
        Some(&ds),
        &["font", "join", "check", "--top", "2", "--no-legibility"],
    );
    let pair = |i: usize| {
        let p = &check["pairs"][i];
        (
            p["left"].as_str().unwrap().to_owned(),
            p["right"].as_str().unwrap().to_owned(),
        )
    };
    let (worst, second) = (pair(0), pair(1));
    let line = |i: usize| {
        let p = &check["pairs"][i];
        ids::join_check_line(
            p["left"].as_str().unwrap(),
            p["right"].as_str().unwrap(),
            p["score"].as_f64().unwrap(),
            p["fix"].as_str().unwrap(),
        )
    };
    // By eye, the worst pair is marked good and the second bad. The CLI
    // learns from the same marks on a twin font, and the sheet must show
    // the same result once it learns.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = joined_font(twin_dir.path());
    cli_ok(
        Some(&twin),
        &["font", "join", "mark", &worst.0, &worst.1, "good"],
    );
    cli_ok(
        Some(&twin),
        &["font", "join", "mark", &second.0, &second.1, "bad"],
    );
    let learned: Learned =
        serde_json::from_value(cli_ok(Some(&twin), &["font", "join", "learn"])).unwrap();

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(ids::JOIN_CHECK_TABLE),
        Step::Press(leak(ids::join_check_good(0))),
        Step::ExpectValueContains(
            ids::JOIN_CHECK_TABLE,
            ids::join_check_marked_line(
                &line(0),
                Some(loveletter_font::join_marks::JoinVerdict::Good),
                false,
                loveletter_ui_blackbox::gui_actor(),
                "",
            ),
        ),
        Step::Press(leak(ids::join_check_bad(1))),
        Step::ExpectCli(&["font", "join", "marks"], "/bad", json!(1)),
        Step::ExpectCli(&["font", "join", "marks"], "/good", json!(1)),
        Step::Press(ids::JOIN_CHECK_LEARN),
        Step::ExpectValue(ids::JOIN_CHECK_LEARNED, ids::join_check_learned(&learned)),
        Step::ExpectCli(&["font", "join", "marks"], "/learned", json!(true)),
        Step::Press(ids::JOIN_CHECK_CLOSE),
    ];
    let scenario = Scenario {
        name: "join_marks",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The GUI wrote what the CLI writes: the same marks, the same weights.
    let marks = cli_ok(Some(&ds), &["font", "join", "marks"]);
    let twin_marks = cli_ok(Some(&twin), &["font", "join", "marks"]);
    assert_eq!(marks["marks"].as_array().unwrap().len(), 2, "{marks}");
    for (a, b) in marks["marks"]
        .as_array()
        .unwrap()
        .iter()
        .zip(twin_marks["marks"].as_array().unwrap())
    {
        assert_eq!(a["left"], b["left"]);
        assert_eq!(a["right"], b["right"]);
        assert_eq!(a["verdict"], b["verdict"]);
    }
    let scores = |font: &Path| -> Vec<Value> {
        cli_ok(Some(font), &["font", "join", "check", "--no-legibility"])["pairs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| json!([p["left"], p["right"], p["score"]]))
            .collect()
    };
    assert_eq!(scores(&ds), scores(&twin));
}

/// Clear Marks takes every mark away, as `font join marks --clear` does, in
/// one undo step, and is grey while no pair is marked.
#[test]
fn clear_marks_takes_every_mark_away() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(
        Some(&ds),
        &["font", "join", "check", "--top", "2", "--no-legibility"],
    );
    for (i, verdict) in [(0, "good"), (1, "bad")] {
        let p = &check["pairs"][i];
        cli_ok(
            Some(&ds),
            &[
                "font",
                "join",
                "mark",
                p["left"].as_str().unwrap(),
                p["right"].as_str().unwrap(),
                verdict,
            ],
        );
    }
    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(ids::JOIN_CHECK_TABLE),
        Step::ExpectEnabled(ids::JOIN_CHECK_CLEAR_MARKS, true),
        Step::Press(ids::JOIN_CHECK_CLEAR_MARKS),
        Step::ExpectCli(&["font", "join", "marks"], "/marks", json!([])),
        // Nothing is marked now, so there is nothing to clear.
        Step::ExpectEnabled(ids::JOIN_CHECK_CLEAR_MARKS, false),
        Step::Press(ids::JOIN_CHECK_CLOSE),
        // The main window names the clear as the last change. It is read
        // once the sheet is closed: on Windows the sheet is a dialog, and
        // UI Automation reaches nothing behind it while it is open.
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::join_marks_cleared_line(2)),
    ];
    run(&Scenario {
        name: "join_marks_clear",
        font: Some(ds),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}

/// On Windows the list of pairs is one stop of Tab, and a row's buttons
/// are no stops: the arrow keys move between the rows, and the row's
/// context menu (Shift+F10, or a right-click) connects the pair and marks
/// it. The menu marks the pair that it opened on, as the thumb does, and a
/// second press takes the mark away. Enter on a row opens its letter.
#[cfg(windows)]
#[test]
fn the_rows_menu_marks_the_pair_that_it_opened_on() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(
        Some(&ds),
        &["font", "join", "check", "--top", "2", "--no-legibility"],
    );
    let second = &check["pairs"][1];
    let steps = vec![
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(leak(ids::join_check_row(1))),
        // The sheet opens with the focus on Close; Tab goes into the list,
        // on its first row, and Down to the second.
        Step::Key("tab"),
        Step::Key("down"),
        Step::Key("shift+f10"),
        Step::Press(ids::JOIN_CHECK_MENU_BAD),
        Step::ExpectCli(&["font", "join", "marks"], "/bad", json!(1)),
        Step::ExpectCli(
            &["font", "join", "marks"],
            "/marks/0/left",
            second["left"].clone(),
        ),
        Step::ExpectCli(
            &["font", "join", "marks"],
            "/marks/0/right",
            second["right"].clone(),
        ),
        // The same item again, from a right-click, takes the mark away.
        Step::RightClick(leak(ids::join_check_row(1))),
        Step::Press(ids::JOIN_CHECK_MENU_BAD),
        Step::ExpectCli(&["font", "join", "marks"], "/marks", json!([])),
        // Enter on a row opens its letter, as a press on its line does.
        Step::Focus(ids::JOIN_CHECK_CLOSE),
        Step::Key("tab"),
        Step::Key("enter"),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
    ];
    run(&Scenario {
        name: "join_marks_menu",
        font: Some(ds),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
