//! Blackbox UI test: Font > Join Letters joins the letters as `font join on`
//! does. It writes the same forms, and the shaper picks them. Pressing it
//! again is `font join off`, and undo brings the joins back.
//!
//! The work takes seconds and runs off the main thread. A sheet shows what
//! the app is doing, and the window keeps responding. Cancel leaves the font
//! as it was, and an edit that an agent makes in the meantime is kept.
//!
//! A capital whose join makes a word misread stays apart, and the
//! last-change line names it, as `font join on` does in `skipped`.
//! The sheet's readiness is in `join_readiness`, and a family's join and
//! its undo are in `join_family`.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn, so that its letters have strokes to join.
/// It is built once per CLI build and then copied. Many join scenarios start
/// from this same font, some twice, and drawing every glyph takes seconds.
fn new_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[&["glyph", "derive", "--all"]])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// The last-change line that Join Letters shows for the reply of
/// `font join on`. The line gives how many letters join, the capitals
/// that were kept apart because a word was misread, and the number of
/// forms kept as drawn by hand. The CLI and the app read the same words,
/// and the second one reuses the readings of the first.
fn joined_line_of(joined: &Value) -> String {
    let letters = joined["letters"].as_array().unwrap().len();
    let misread: Vec<&str> = joined["capitals"]["words"]
        .as_array()
        .map(|words| {
            words
                .iter()
                .filter(|w| w["verdict"] == "misread_joined")
                .filter_map(|w| w["capital"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let apart: Vec<(String, String)> = joined["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| misread.contains(&s["glyph"].as_str().unwrap_or_default()))
        .map(|s| {
            (
                s["glyph"].as_str().unwrap().to_owned(),
                s["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let kept_by_hand = joined["kept_by_hand"].as_array().map_or(0, Vec::len);
    ids::joined_apart_line(true, letters, &apart, kept_by_hand)
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn join_letters_is_font_join_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // The same font joined by the CLI: what the menu must write.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let joined = cli_ok(Some(&twin), &["font", "join", "on", "--force"]);
    let letters = joined["letters"].as_array().unwrap().len();
    let shaped = cli_ok(Some(&twin), &["shape", "anon"])["glyphs"].clone();

    let steps = vec![
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
        // Join Letters writes the CLI's forms, and the shaper joins with them.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, joined_line_of(&joined)),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(&["shape", "anon"], "/glyphs", shaped),
        // Pressed again, it sets the letters apart.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::joined_line(false, letters)),
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
        // Undo takes back the stop, so the letters join again.
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
    ];
    let scenario = Scenario {
        name: "join_letters",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Each press was one change of its own in the history.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert!(summaries.contains(&"join letters"), "{history}");
    assert!(summaries.contains(&"stop joining letters"), "{history}");
}

/// Fix a joined form by hand, as an agent or the editor would. The new
/// strokes mark the form as drawn by a person. Returns the strokes as
/// `glyph show` then reports them.
fn edit_form_by_hand(ds: &Path, form: &str) -> Value {
    cli_ok(
        Some(ds),
        &[
            "glyph",
            "set-skeleton",
            form,
            "--strokes",
            r#"[{"id":"tail","role":"stem","skeleton":"M 60 0 L 300 420"}]"#,
        ],
    );
    cli_ok(Some(ds), &["glyph", "show", form])["glyph"]["strokes"].clone()
}

/// Make the font look like one that an older Loveletter joined: it has no
/// record of the engine that drew its forms. Only a file edit can remove
/// that record.
fn forget_join_engine(dir: &Path) {
    let lib_path = dir.join("Demo-Regular.ufo").join("lib.plist");
    let mut lib = plist::Value::from_file(&lib_path).expect("read lib.plist");
    let font_lib = lib
        .as_dictionary_mut()
        .expect("lib is a dict")
        .get_mut("com.loveletter.font")
        .expect("font lib present")
        .as_dictionary_mut()
        .expect("font lib is a dict");
    assert!(
        font_lib.remove("join_engine").is_some(),
        "a joined font records its engine"
    );
    lib.to_file_xml(&lib_path).expect("write lib.plist");
}

/// When an older Loveletter drew a font's joined forms, the app shows this
/// next to the glyph counts, as `font info` reports `joins.stale`. Nothing
/// is drawn again on open. Join Letters then asks first, instead of setting
/// the letters apart. Draw Again is `font join on`: the app draws the forms
/// again with its own engine. It keeps the form that a person edited by
/// hand, as the CLI keeps it, and the last-change line says how many forms
/// were kept.
#[test]
fn join_letters_on_stale_joins_asks_and_keeps_a_form_drawn_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["font", "join", "on", "--force"]);
    let by_hand = edit_form_by_hand(&ds, "s.join_out");
    forget_join_engine(dir.path());
    // The twin is made the same way and joined again by the CLI. It shows
    // what the app must write and say.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    cli_ok(Some(&twin), &["font", "join", "on", "--force"]);
    edit_form_by_hand(&twin, "s.join_out");
    forget_join_engine(twin_dir.path());
    let joined = cli_ok(Some(&twin), &["font", "join", "on", "--force"]);
    assert_eq!(joined["kept_by_hand"], json!(["s.join_out"]), "{joined}");

    let steps = vec![
        Step::ExpectValueContains(ids::STATUS_LABEL, ids::joins_stale_line()),
        Step::ExpectCli(&["font", "info"], "/joins/stale", json!(true)),
        // Join Letters asks first. Cancel leaves the forms stale.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectPresent(ids::JOIN_STALE_ALERT),
        Step::Press(ids::JOIN_STALE_CANCEL),
        Step::ExpectGone(ids::JOIN_STALE_ALERT),
        Step::ExpectCli(&["font", "info"], "/joins/stale", json!(true)),
        // Draw Again draws the forms again.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::ExpectPresent(ids::JOIN_STALE_ALERT),
        Step::Press(ids::JOIN_STALE_DRAW_AGAIN),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, joined_line_of(&joined)),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(&["font", "info"], "/joins/stale", json!(false)),
        Step::ExpectCli(
            &["glyph", "show", "s.join_out"],
            "/glyph/strokes",
            by_hand.clone(),
        ),
    ];
    let scenario = Scenario {
        name: "join_letters_stale",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Once the joins are current, the status line no longer calls them stale.
    assert_eq!(
        cli_ok(Some(&ds), &["font", "info"])["joins"]["state"],
        json!("current")
    );
}

/// How long an agent holds the font while the app joins. The app works the
/// join out at once, since a read never waits for a hold, and then waits to
/// write it until the hold ends. Cancel comes well inside the hold, so it
/// always arrives before the write, however fast the machine works the join
/// out. The hold is shorter than the app's own wait for a write
/// (`APP_EDIT_WAIT`), so the app never gives the join up for having waited.
const HELD_WHILE_JOINING: Duration = Duration::from_secs(3);

#[test]
fn join_letters_cancelled_leaves_the_font_and_keeps_an_agent_edit_made_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let brief = "Handwriting for letters home";

    let steps = vec![
        // Cancel before the join is written: nothing is written. An agent
        // holds the font in the middle of a save, so the app's write waits,
        // and the press always comes before it.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::HoldFontFor(HELD_WHILE_JOINING),
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::ExpectPresent(ids::JOIN_LETTERS_PROGRESS),
        Step::Press(ids::JOIN_LETTERS_CANCEL),
        Step::ExpectValue(ids::STATUS_LABEL, ids::joining_cancelled_line()),
        Step::ExpectCli(&["font", "info"], "/joined", json!(false)),
        // Join again while an agent edits the font. Whichever change is
        // written first, both are kept: a join that finds the font changed
        // under it is worked out again from the agent's font.
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_LETTERS),
        Step::Press(ids::JOIN_READINESS_JOIN),
        Step::Cli(&["font", "set-brief", "Handwriting for letters home"]),
        Step::AwaitWork(ids::JOIN_LETTERS_PROGRESS),
        Step::ExpectCli(&["font", "info"], "/joined", json!(true)),
        Step::ExpectCli(&["font", "info"], "/brief", json!(brief)),
    ];
    let scenario = Scenario {
        name: "join_letters_cancel",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The cancelled press left no change behind: the history holds one
    // join, and the agent's brief beside it.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["summary"].as_str())
        .collect();
    let joins = summaries.iter().filter(|s| **s == "join letters").count();
    assert_eq!(joins, 1, "{history}");
}

#[test]
fn join_check_lists_every_pair_as_the_cli_scores_it() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    cli_ok(Some(&ds), &["font", "join", "on", "--force"]);
    let check = cli_ok(Some(&ds), &["font", "join", "check", "--top", "1"]);
    let pairs = check["pairs_scored"].as_u64().unwrap() as usize;
    let worst = check["worst"].as_f64().unwrap();
    let median = check["median"].as_f64().unwrap();
    let first = &check["pairs"][0];
    let at_fault = first["at_fault"].as_str().unwrap().to_owned();
    let line = ids::join_check_line(
        first["left"].as_str().unwrap(),
        first["right"].as_str().unwrap(),
        first["score"].as_f64().unwrap(),
        first["fix"].as_str().unwrap(),
    );

    let steps = vec![
        open_menu_on_linux(),
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(ids::JOIN_CHECK_TABLE),
        // The same scores the CLI reports, worst first.
        Step::ExpectValue(
            ids::JOIN_CHECK_SUMMARY,
            ids::join_check_summary(pairs, worst, median),
        ),
        Step::ExpectValueContains(ids::JOIN_CHECK_TABLE, line),
        // The worst row opens the letter at fault in the editor.
        Step::Press(Box::leak(ids::join_check_row(0).into_boxed_str())),
        Step::ExpectPresent(ids::EDITOR_WINDOW),
        Step::ExpectValueContains(ids::EDITOR_VIEW, format!("editor:{at_fault}:")),
    ];
    let scenario = Scenario {
        name: "join_check",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
