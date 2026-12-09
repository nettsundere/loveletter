//! Blackbox UI test: the Vertical box of the Set Kern Pair sheet sets a
//! column pair the way `kern set --vertical` does. The change is one undo
//! step, and `kern get --vertical` reads it back. Auto Kern Vertical keeps it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A kana font, as `font new` seeds it.
fn kana_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Kana",
            "--template",
            "kana-basic",
        ],
    );
    dir.join("Kana.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_kern_sheet_vertical_mode_sets_what_kern_set_vertical_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kana_font(dir.path());
    // A column pair needs a column. The table must also follow the drawings,
    // so that Auto Kern Vertical has a measured pair to keep.
    cli_ok(Some(&ds), &["font", "vertical", "on"]);
    cli_ok(Some(&ds), &["kern", "auto", "--vertical"]);
    let measured = cli_ok(Some(&ds), &["kern", "get", "ア", "イ", "--vertical"])["value"].clone();

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_SET));
    steps.push(Step::ExpectPresent(ids::KERN_SET_SHEET));
    // Tick Vertical: the pair is kerned in a column, upper over lower.
    steps.push(Step::Press(ids::KERN_SET_VERTICAL));
    steps.push(Step::Set(ids::KERN_SET_LEFT, "ア".into()));
    steps.push(Step::Set(ids::KERN_SET_RIGHT, "イ".into()));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "-70".into()));
    // The preview draws the column, not the line.
    steps.push(Step::ExpectValueContains(
        ids::KERN_SET_PREVIEW,
        "column:".into(),
    ));
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    // Nothing is kerned again in a column, so the sheet closes. The sheet in
    // the horizontal flow also closes when nothing else moved.
    steps.push(Step::ExpectGone(ids::KERN_SET_SHEET));
    // `kern get --vertical` reads the pair that the sheet set by hand.
    steps.push(Step::ExpectCli(
        &["kern", "get", "ア", "イ", "--vertical"],
        "/value",
        json!(-70.0),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "get", "ア", "イ", "--vertical"],
        "/by_hand",
        json!(true),
    ));
    // Auto Kern Vertical keeps the pair that was set by hand.
    steps.extend(open(ids::MENU_AUTO_KERN_VERTICAL));
    steps.push(Step::AwaitWork(ids::AUTO_KERN_PROGRESS));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::nothing_to_kern_vertically_line(),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "get", "ア", "イ", "--vertical"],
        "/value",
        json!(-70.0),
    ));
    steps.push(Step::ExpectCli(
        &["kern", "get", "ア", "イ", "--vertical"],
        "/by_hand",
        json!(true),
    ));
    let scenario = Scenario {
        name: "kern_vertical",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The font holds the pair that the GUI set, and one undo removes it.
    let got = cli_ok(Some(&ds), &["kern", "get", "ア", "イ", "--vertical"]);
    assert_eq!(got["value"], -70.0, "{got}");
    assert_eq!(got["by_hand"], true, "{got}");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let back = cli_ok(Some(&ds), &["kern", "get", "ア", "イ", "--vertical"]);
    assert_eq!(back["value"], measured, "{back}");
    assert_eq!(back["by_hand"], false, "{back}");
}
