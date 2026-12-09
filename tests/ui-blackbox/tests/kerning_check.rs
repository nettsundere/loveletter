//! Blackbox UI test: Font > Kerning Check….
//!
//! - The sheet shows the look that `kern check` puts first, in the same words.
//! - Tighter and the arrow keys move the kern that is being tried.
//! - Accept sets the kern by hand on the sides that the look names, as
//!   `kern set` does, in one undo step. The next look is the same one that
//!   the CLI puts next.
//! - Skip moves on and records nothing.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

/// A number written the way that the sheet writes it.
fn written(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// CLI arguments that outlive the scenario. The test learns the pair only
/// once the font is kerned.
fn args(words: &[&str]) -> &'static [&'static str] {
    let owned: Vec<&'static str> = words
        .iter()
        .map(|w| &*Box::leak(w.to_string().into_boxed_str()))
        .collect();
    Box::leak(owned.into_boxed_slice())
}

#[test]
fn the_kerning_check_asks_what_kern_check_asks_and_an_answer_is_a_hand_pair() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(Some(&ds), &["kern", "auto"]);

    // The look that the CLI asks about first. The sheet must ask the same.
    let check = cli_ok(Some(&ds), &["kern", "check", "--top", "1"]);
    assert_eq!(check["checked"], 0, "{check}");
    let first = check["pairs"][0].clone();
    let (left, right) = (
        first["left"].as_str().unwrap().to_owned(),
        first["right"].as_str().unwrap().to_owned(),
    );
    let text = first["text"].as_str().unwrap().to_owned();
    let shown = first["kern"].as_f64().unwrap();
    let measured = first["measured"].as_f64().unwrap();
    let words: Vec<&str> = first["words"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!words.is_empty(), "{first}");
    // The other pairs that an answer on the look's sides also sets, in the
    // words that the sheet uses.
    let others = first["answer"]["pairs"].as_u64().unwrap() - 1;
    assert!(others > 0, "the first look's sides are no classes: {first}");
    let named: Vec<&str> = first["answer"]["alike"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["text"].as_str())
        .collect();
    let alike = if named.is_empty() {
        format!("Also sets {others} pairs that read alike")
    } else {
        format!(
            "Also sets {others} pairs that read alike: {}",
            named.join(" ")
        )
    };
    // The answer is three steps tighter, then one step back.
    let answer = shown - 2.0 * ids::KERNING_CHECK_STEP;

    let top: &[&str] = &["kern", "check", "--top", "1"];
    let pair = args(&["kern", "get", &left, &right]);
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERNING_CHECK));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_PAIR, text.clone()));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_WORDS, words.join(" ")));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_VALUE, written(shown)));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_MEASURED,
        if measured == 0.0 {
            "The measure leaves this pair alone".to_owned()
        } else {
            format!("The measure gives {}", written(measured))
        },
    ));
    steps.push(Step::ExpectValueContains(
        ids::KERNING_CHECK_PROGRESS,
        "Answered: 0.".into(),
    ));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_STATE,
        "Kerning follows the shapes".into(),
    ));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_VOICE,
        ids::voice_line(loveletter_font::VoiceSource::Plain),
    ));
    // The line about alike pairs matches the choice: the sides, or this pair
    // only.
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_ALIKE, alike.clone()));
    steps.push(Step::Press(ids::KERNING_CHECK_THIS_PAIR_ONLY));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_ALIKE,
        ids::kerning_check_this_pair_line(),
    ));
    steps.push(Step::Press(ids::KERNING_CHECK_THIS_PAIR_ONLY));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_ALIKE, alike));
    // Press Tighter twice, then go one step further and back with the arrow
    // keys.
    steps.push(Step::Press(ids::KERNING_CHECK_TIGHTER));
    steps.push(Step::Press(ids::KERNING_CHECK_TIGHTER));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_VALUE, written(answer)));
    steps.push(Step::Key("left"));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_VALUE,
        written(answer - ids::KERNING_CHECK_STEP),
    ));
    steps.push(Step::Key("right"));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_VALUE, written(answer)));
    // Nothing is recorded until Accept.
    steps.push(Step::ExpectCli(top, "/checked", json!(0)));
    steps.push(Step::Press(ids::KERNING_CHECK_ACCEPT));
    steps.push(Step::ExpectCli(pair, "/effective", json!(answer)));
    steps.push(Step::ExpectCli(top, "/checked", json!(1)));
    steps.push(Step::ExpectCli(
        &["kern", "voice", "show"],
        "/source",
        json!("fitted"),
    ));
    // The next look is the same one that the CLI puts next, and the sheet
    // shows the progress.
    steps.push(Step::ExpectValueFromCli(
        ids::KERNING_CHECK_PAIR,
        top,
        "/pairs/0/text",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::KERNING_CHECK_VALUE,
        top,
        "/pairs/0/kern",
    ));
    steps.push(Step::ExpectValueContains(
        ids::KERNING_CHECK_PROGRESS,
        "Answered: 1.".into(),
    ));
    steps.push(Step::ExpectValueContains(
        ids::KERNING_CHECK_VOICE,
        "Voice learned from hand pairs on".into(),
    ));
    // Skip shows the look after that and records nothing.
    steps.push(Step::Press(ids::KERNING_CHECK_SKIP));
    steps.push(Step::ExpectValueFromCli(
        ids::KERNING_CHECK_PAIR,
        &["kern", "check", "--top", "2"],
        "/pairs/1/text",
    ));
    steps.push(Step::ExpectCli(top, "/checked", json!(1)));
    steps.push(Step::Press(ids::KERNING_CHECK_DONE));
    let scenario = Scenario {
        name: "kerning_check",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The answer left the queue, so the CLI's first look is now a different
    // one.
    let next = cli_ok(Some(&ds), top);
    assert_ne!(next["pairs"][0]["answer"], first["answer"], "{next}");
    // The answer was one undo step. After undo, the pair has its old value,
    // nothing is checked, and the first look is first again.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(cli_ok(Some(&ds), pair)["effective"], json!(shown));
    let back = cli_ok(Some(&ds), top);
    assert_eq!(back["checked"], 0, "{back}");
    assert_eq!(back["pairs"][0], first, "{back}");
}

/// Before any automatic kerning, an answer sets only its own pair, and the
/// sheet explains what to do first.
#[test]
fn the_kerning_check_says_to_auto_kern_first_in_a_font_not_kerned_yet() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    let check = cli_ok(Some(&ds), &["kern", "check", "--top", "1"]);
    assert_eq!(check["kerned"], false, "{check}");

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERNING_CHECK));
    steps.push(Step::ExpectValueFromCli(
        ids::KERNING_CHECK_PAIR,
        &["kern", "check", "--top", "1"],
        "/pairs/0/text",
    ));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_STATE,
        "No automatic kerning yet".into(),
    ));
    steps.push(Step::ExpectValueContains(
        ids::KERNING_CHECK_ALIKE,
        "Auto Kern first".into(),
    ));
    steps.push(Step::ExpectEnabled(
        ids::KERNING_CHECK_THIS_PAIR_ONLY,
        false,
    ));
    steps.push(Step::Press(ids::KERNING_CHECK_DONE));
    let scenario = Scenario {
        name: "kerning_check_unkerned",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(
        cli_ok(Some(&ds), &["kern", "check", "--top", "1"])["checked"],
        0
    );
}
