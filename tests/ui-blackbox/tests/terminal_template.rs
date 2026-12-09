//! Blackbox UI test: Font > Add Glyphs from Template… offers the terminal
//! symbols beside the drawn templates. The symbols are generated for the
//! font's own cell and pen. Choosing them adds what `font add-template
//! terminal` adds, in one undo step. The counts that the GUI shows
//! afterwards are the ones that the CLI reports.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn new_monospace_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Term",
            "--monospace",
            "600",
        ],
    );
    dir.join("Term.designspace")
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

fn counts(ds: &Path) -> [usize; 4] {
    let info = cli_ok(Some(ds), &["font", "info"]);
    let c = &info["counts"];
    let n = |k: &str| c[k].as_u64().unwrap() as usize;
    [n("total"), n("placeholder"), n("derived"), n("designed")]
}

#[test]
fn terminal_symbols_are_added_from_the_template_sheet_as_the_cli_adds_them() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_monospace_font(dir.path());
    let before = counts(&ds);
    // The CLI gives the expected result: a dry run names every symbol that
    // the sheet adds.
    let preview = cli_ok(
        Some(&ds),
        &["--dry-run", "font", "add-template", "terminal"],
    );
    let adding = preview["added"].as_array().unwrap().len();
    assert!(adding > 0, "{preview}");
    // Generated symbols follow the font's pen, so they count as derived.
    let after = ids::status_line(before[0] + adding, before[1], before[2] + adding, before[3]);

    let terminal = leak(ids::add_template_choice("terminal"));
    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectPresent(ids::ADD_TEMPLATE_SHEET));
    steps.push(Step::ExpectEnabled(terminal, true));
    steps.push(Step::Press(terminal));
    steps.push(Step::Press(ids::ADD_TEMPLATE_ADD));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::add_template_line(adding, "terminal", &[]),
    ));
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, after.clone()));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/counts/total",
        Value::from(before[0] + adding),
    ));
    // Every symbol is in the font now, so the choice is disabled.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectEnabled(terminal, false));
    steps.push(Step::Press(ids::ADD_TEMPLATE_CANCEL));
    let scenario = Scenario {
        name: "terminal_template",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the GUI showed is what the CLI reports, glyph for glyph.
    let now = counts(&ds);
    assert_eq!(ids::status_line(now[0], now[1], now[2], now[3]), after);
    let listed = cli_ok(Some(&ds), &["glyph", "list"]).to_string();
    for name in preview["added"].as_array().unwrap() {
        assert!(listed.contains(name.as_str().unwrap()), "{name} missing");
    }
    // One undo step takes every symbol out again.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(counts(&ds), before);
}
