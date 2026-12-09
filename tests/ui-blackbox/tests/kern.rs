//! Blackbox UI test: Kern > Set Pair… sets one pair the way `kern set` does.
//! Before anything changes, the sheet refuses a pair that does not name both
//! glyphs, and a value that is not a number.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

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

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_kern_sheet_sets_what_kern_set_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_KERN_SET));
    steps.push(Step::ExpectPresent(ids::KERN_SET_SHEET));
    steps.push(Step::Press(ids::KERN_SET_CANCEL));
    steps.extend(open(ids::MENU_KERN_SET));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "-40".into()));
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    steps.push(Step::ExpectValue(
        ids::KERN_SET_ERROR,
        "Name both glyphs of the pair.".into(),
    ));
    steps.push(Step::Set(ids::KERN_SET_LEFT, "a".into()));
    steps.push(Step::Set(ids::KERN_SET_RIGHT, "v".into()));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "tight".into()));
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::KERN_SET_ERROR,
        "as a number".into(),
    ));
    steps.push(Step::Set(ids::KERN_SET_VALUE, "-40".into()));
    steps.push(Step::Press(ids::KERN_SET_APPLY));
    steps.push(Step::Cli(&["kern", "get", "a", "v"]));
    let scenario = Scenario {
        name: "kern",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let kern = |ds: &Path| cli_ok(Some(ds), &["kern", "get", "a", "v"])["value"].clone();
    assert_eq!(kern(&ds), -40.0);
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert!(kern(&ds).is_null());
}
