//! Blackbox UI test: Font > Add Glyphs from Template… offers the joined
//! hands (`latin-cursive`, `cyrillic-cursive`) beside the print ones. Adding
//! one brings in what `font add-template` would, in one undo step.
//! Afterwards the GUI shows the same counts that the CLI reports.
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

fn counts(ds: &Path) -> [usize; 4] {
    let info = cli_ok(Some(ds), &["font", "info"]);
    let c = &info["counts"];
    let n = |k: &str| c[k].as_u64().unwrap() as usize;
    [n("total"), n("placeholder"), n("derived"), n("designed")]
}

#[test]
fn the_joined_hands_are_offered_and_add_what_the_cli_would() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    let before = counts(&ds);
    // The CLI decides what the sheet should offer: a dry run of the same
    // command names the glyphs that Cyrillic would add.
    let preview = cli_ok(
        Some(&ds),
        &["--dry-run", "font", "add-template", "cyrillic-cursive"],
    );
    let adding = preview["added"].as_array().unwrap().len();
    assert!(adding > 0, "{preview}");
    let after = ids::status_line(before[0] + adding, before[1] + adding, before[2], before[3]);

    let latin = leak(ids::add_template_choice("latin-basic"));
    let cyrillic = leak(ids::add_template_choice("cyrillic-cursive"));
    let joined_latin = leak(ids::add_template_choice("latin-cursive"));
    let mut steps = Vec::new();
    // Cancel changes nothing.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectPresent(ids::ADD_TEMPLATE_SHEET));
    // The font has every Latin glyph. There is nothing to add, so the sheet
    // does not let the person choose it.
    steps.push(Step::ExpectEnabled(latin, false));
    steps.push(Step::ExpectEnabled(cyrillic, true));
    // The sheet offers the joined Latin hand too. The font lacks letters of
    // the joined hand only where the print hand has none, so the joined hand
    // may or may not add any. The sheet lists it either way.
    steps.push(Step::ExpectPresent(joined_latin));
    steps.push(Step::Press(ids::ADD_TEMPLATE_CANCEL));
    steps.push(Step::ExpectValue(
        ids::STATUS_LABEL,
        ids::status_line(before[0], before[1], before[2], before[3]),
    ));
    // Add Cyrillic: the last-change line shows how many glyphs came in.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::Press(cyrillic));
    steps.push(Step::Press(ids::ADD_TEMPLATE_ADD));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::add_template_line(adding, "cyrillic", &[]),
    ));
    steps.push(Step::ExpectValue(ids::STATUS_LABEL, after.clone()));
    steps.push(Step::ExpectCli(
        &["font", "info"],
        "/counts/total",
        Value::from(before[0] + adding),
    ));
    // Now Cyrillic is in the font too, and cannot be chosen again.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectEnabled(cyrillic, false));
    steps.push(Step::Press(ids::ADD_TEMPLATE_CANCEL));
    let scenario = Scenario {
        name: "joined_hand_templates",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // What the GUI showed is what the CLI reports, glyph for glyph.
    let now = counts(&ds);
    assert_eq!(ids::status_line(now[0], now[1], now[2], now[3]), after);
    let font = cli_ok(Some(&ds), &["glyph", "list"]);
    let names = font.to_string();
    for name in preview["added"].as_array().unwrap() {
        assert!(names.contains(name.as_str().unwrap()), "{name} missing");
    }
    // One undo step takes every added glyph out again.
    loveletter_ui_blackbox::cli_undo_latest(&ds).unwrap();
    assert_eq!(counts(&ds), before);
}
