//! Blackbox UI test: Font > Monospace… sets one shared advance and makes the
//! font proportional again, the two things that `font set-monospace` does. A
//! width that is not a number stays in the sheet, with a plain reason.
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
    loveletter_ui_blackbox::made_font(dir, "Demo", "latin-basic", &[])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn the_monospace_sheet_sets_and_clears_the_shared_width() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let actor = loveletter_ui_blackbox::gui_actor();
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_MONOSPACE));
    steps.push(Step::ExpectPresent(ids::MONOSPACE_SHEET));
    steps.push(Step::Press(ids::MONOSPACE_CANCEL));
    steps.extend(open(ids::MENU_MONOSPACE));
    steps.push(Step::Set(ids::MONOSPACE_WIDTH, "wide".into()));
    steps.push(Step::Press(ids::MONOSPACE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::MONOSPACE_ERROR,
        "as a number".into(),
    ));
    steps.push(Step::Set(ids::MONOSPACE_WIDTH, "600".into()));
    steps.push(Step::Press(ids::MONOSPACE_APPLY));
    // The last-change line names the change that the sheet made, in the
    // words of `history`, as it names an agent's change.
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::last_change_line(actor, "make monospace at 600"),
    ));
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.push(Step::Cli(&["font", "info"]));
    steps.extend(open(ids::MENU_MONOSPACE));
    steps.push(Step::Press(ids::MONOSPACE_PROPORTIONAL));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::last_change_line(actor, "make proportional"),
    ));
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.push(Step::Cli(&["font", "info"]));
    // Undo and Redo leave a line that is true as well: the change taken
    // back reads `undo …`, and the change made again reads as it did.
    steps.extend(open(ids::MENU_UNDO));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::last_change_line(actor, "undo make proportional"),
    ));
    steps.push(Step::ExpectLastChangeFromHistory);
    steps.extend(open(ids::MENU_REDO));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::last_change_line(actor, "make proportional"),
    ));
    steps.push(Step::ExpectLastChangeFromHistory);
    let scenario = Scenario {
        name: "monospace",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // Two applies make two steps: the font is proportional now, monospace one
    // undo back, and proportional again two undos back.
    assert!(cli_ok(Some(&ds), &["font", "info"])["monospace"].is_null());
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    let mono = cli_ok(Some(&ds), &["font", "info"])["monospace"].clone();
    assert!(mono.to_string().contains("600"), "{mono}");
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert!(cli_ok(Some(&ds), &["font", "info"])["monospace"].is_null());
}
