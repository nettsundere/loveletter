//! Blackbox UI test: Font > Overshoot and Ink Traps… sets the baseline's
//! overshoot, and switches on ink traps and the narrowing of strokes where
//! they crowd. These are the rules that `font set-style --rules` sets. A negative zone keeps the sheet open with
//! a plain reason. When the sheet opens again, it shows what the CLI reports.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    dir.join("Demo.designspace")
}

/// Open a menu item. On Linux the item is in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_overshoot_sheet_sets_a_zone_ink_traps_and_narrowing() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_OVERSHOOT));
    steps.push(Step::ExpectPresent(ids::OVERSHOOT_SHEET));
    // The single overshoot number, filled in from the font.
    steps.push(Step::ExpectValueFromCli(
        ids::OVERSHOOT_ALL,
        &["font", "info"],
        "/style/rules/overshoot",
    ));
    steps.push(Step::Set(ids::OVERSHOOT_BASELINE, "-3".into()));
    steps.push(Step::Press(ids::OVERSHOOT_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::OVERSHOOT_ERROR,
        "0 or more".into(),
    ));
    steps.push(Step::Set(ids::OVERSHOOT_BASELINE, "14".into()));
    steps.push(Step::Press(ids::INK_TRAPS));
    steps.push(Step::Press(ids::NARROW_WHERE_CROWDED));
    steps.push(Step::Press(ids::OVERSHOOT_APPLY));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/style/rules/overshoot_zones/baseline",
        json!(14.0),
    ));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/style/rules/ink_traps",
        json!(true),
    ));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/style/rules/narrow_where_crowded",
        json!(true),
    ));
    // When opened again, the sheet shows what the CLI reports.
    steps.extend(open(ids::MENU_OVERSHOOT));
    steps.push(Step::ExpectValueFromCli(
        ids::OVERSHOOT_BASELINE,
        &["font", "info"],
        "/style/rules/overshoot_zones/baseline",
    ));
    steps.push(Step::Press(ids::OVERSHOOT_CANCEL));
    let scenario = Scenario {
        name: "overshoot-and-ink-traps",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // One apply is one undo step. After one undo, the rules are as they were.
    let rules = cli_ok(Some(&ds), &["font", "info"])["style"]["rules"].clone();
    assert_eq!(rules["overshoot_zones"]["baseline"], json!(14.0));
    assert_eq!(rules["ink_traps"], json!(true));
    assert_eq!(rules["narrow_where_crowded"], json!(true));
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let rules = cli_ok(Some(&ds), &["font", "info"])["style"]["rules"].clone();
    assert!(rules["overshoot_zones"]["baseline"].is_null(), "{rules}");
    assert!(rules["ink_traps"].is_null(), "{rules}");
    assert!(rules["narrow_where_crowded"].is_null(), "{rules}");
}
