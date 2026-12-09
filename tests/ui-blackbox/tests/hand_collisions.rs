//! Blackbox UI test: hand pairs that collide, in the Kerning Check.
//!
//! A pair is set by hand tighter than the style's ink allows. (A style that
//! is copied from another keeps such pairs.) The Kerning Check names it, as
//! `kern check` lists it under `collisions`. Hand Back Colliding Pairs hands
//! it back to the measure in one undo step, as `kern delete --colliding`
//! does. An undo brings the pair back to the sheet.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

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

/// The collisions that `kern check` lists, as the font crate names them.
fn collisions(ds: &Path) -> Vec<loveletter_font::HandCollision> {
    let check = cli_ok(Some(ds), &["kern", "check", "--top", "0"]);
    check["collisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let text = |key: &str| c[key].as_str().unwrap().to_owned();
            loveletter_font::HandCollision {
                left: text("left"),
                right: text("right"),
                value: c["value"].as_f64().unwrap(),
                glyphs: [
                    c["glyphs"][0].as_str().unwrap().to_owned(),
                    c["glyphs"][1].as_str().unwrap().to_owned(),
                ],
                allows: c["allows"].as_f64().unwrap(),
                fix: text("fix"),
            }
        })
        .collect()
}

#[test]
fn a_colliding_hand_pair_is_named_in_the_kerning_check_and_handed_back_in_one_step() {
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
    // Kern two stems by hand, far past the point where they touch.
    cli_ok(Some(&ds), &["kern", "set", "n", "n", "-300"]);
    let listed = collisions(&ds);
    assert_eq!(listed.len(), 1, "{listed:?}");
    let line = ids::kerning_check_collisions_line(&listed);
    assert!(!line.is_empty());

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERNING_CHECK));
    // The sheet names the pairs that the CLI lists.
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_COLLISIONS,
        line.clone(),
    ));
    // One press hands the pair back, so it is no longer set by hand.
    steps.push(Step::Press(ids::KERNING_CHECK_HAND_BACK));
    steps.push(Step::ExpectCli(
        &["kern", "get", "n", "n"],
        "/by_hand",
        Value::from(false),
    ));
    steps.push(Step::ExpectValue(
        ids::KERNING_CHECK_COLLISIONS,
        String::new(),
    ));
    // One undo reverses the whole hand-back, and the sheet names the pair
    // again.
    steps.push(Step::CliUndoLatest);
    steps.push(Step::ExpectCli(
        &["kern", "get", "n", "n"],
        "/value",
        Value::from(-300.0),
    ));
    steps.push(Step::ExpectValue(ids::KERNING_CHECK_COLLISIONS, line));
    steps.push(Step::Press(ids::KERNING_CHECK_DONE));

    let scenario = Scenario {
        name: "hand_collisions",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
