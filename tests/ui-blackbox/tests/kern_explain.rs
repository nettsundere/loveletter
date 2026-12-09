//! Blackbox UI test: the Spacing & Kerning window explains why the pair
//! that it loaded is kerned as it is, in the sentences that `kern explain`
//! gives.
//!
//! A kern set in the window is a hand pair, just as `kern set` makes one.
//! The window then shows how to hand the pair back to the measure. The
//! window refuses a pair that it cannot read, in plain words.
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

/// Load the pair T·o in the window.
fn load_t_o() -> Vec<Step> {
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_SPACING));
    steps.push(Step::Set(ids::SPACING_PAIR_LEFT, "T".into()));
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "o".into()));
    steps.push(Step::Press(ids::SPACING_LOAD_KERN));
    steps
}

#[test]
fn the_spacing_window_says_why_a_pair_is_kerned_as_kern_explain_does() {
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
    let explained = cli_ok(Some(&ds), &["kern", "explain", "T", "o"]);
    assert_eq!(explained["agrees"], true, "{explained}");

    let explain: &[&str] = &["kern", "explain", "T", "o"];
    let mut steps = Vec::new();
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "T".into()));
    // A pair that the measure kerned. The window explains why, and shows
    // that the font holds the same value.
    steps.extend(load_t_o());
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN,
        &["kern", "get", "T", "o"],
        "/effective",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN_BECAUSE,
        explain,
        "/because",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN_IN_FONT,
        explain,
        "/in_font",
    ));
    // Set the kern by hand. The window closes on the change, as it always
    // has.
    steps.push(Step::Set(ids::SPACING_KERN, "-30".into()));
    steps.push(Step::Press(ids::SPACING_SET_KERN));
    steps.push(Step::ExpectCli(
        &["kern", "get", "T", "o"],
        "/by_hand",
        json!(true),
    ));
    // Load the pair again. The font holds the hand value, and the next step
    // that the window shows hands the pair back to the measure.
    steps.extend(load_t_o());
    steps.push(Step::ExpectValue(ids::SPACING_KERN, "-30".into()));
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN_BECAUSE,
        explain,
        "/because",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN_IN_FONT,
        explain,
        "/in_font",
    ));
    steps.push(Step::ExpectValueFromCli(
        ids::SPACING_KERN_NEXT,
        explain,
        "/next",
    ));
    steps.push(Step::ExpectValueContains(
        ids::SPACING_KERN_NEXT,
        "kern delete T o".into(),
    ));
    // The window refuses a glyph that the font does not have, in plain words.
    steps.push(Step::Set(ids::SPACING_PAIR_RIGHT, "nosuch".into()));
    steps.push(Step::Press(ids::SPACING_LOAD_KERN));
    steps.push(Step::ExpectValueContains(
        ids::SPACING_ERROR,
        "nosuch".into(),
    ));
    steps.push(Step::Press(ids::SPACING_CLOSE));
    let scenario = Scenario {
        name: "kern_explain",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The window set the same thing as `kern set T o -30` sets: one hand pair.
    let pair = cli_ok(Some(&ds), &["kern", "get", "T", "o"]);
    assert_eq!(pair["value"], -30.0, "{pair}");
    assert_eq!(pair["by_hand"], true, "{pair}");
    let after = cli_ok(Some(&ds), explain);
    assert_eq!(after["agrees"], false, "{after}");
    // One undo takes back the hand pair, together with any pairs that it
    // re-kerned.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(cli_ok(Some(&ds), explain), explained);
}
