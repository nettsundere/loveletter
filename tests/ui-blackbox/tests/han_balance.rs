//! Blackbox UI test: Font > Balance the Set places each Han character in its
//! em cell the way `font balance` does. The app works out the result off the
//! main thread, in a sheet that shows the progress. It then applies the
//! result as one undo step. The last-change line reports how many characters
//! were set, and how many were off centre before and after. Stroke for
//! stroke, the font that the app leaves matches what the CLI set on a twin.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A new cjk-basic font, with every character accepted.
fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Han", "cjk-basic", &[&["glyph", "derive", "--all"]])
        .unwrap_or_else(|e| panic!("{e:#}"))
}

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn balance_the_set_is_what_the_cli_font_balance_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());

    // The CLI balances the twin first, so the expected text of the window's
    // line is known.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let balanced = cli_ok(Some(&twin), &["font", "balance"]);
    let rows = balanced["balanced"].as_array().unwrap();
    assert!(rows.len() > 300, "{}", rows.len());
    let line = ids::balanced_line(
        rows.len(),
        balanced["off_centre_before"].as_u64().unwrap() as usize,
        balanced["off_centre_after"].as_u64().unwrap() as usize,
        balanced["held"].as_array().unwrap().len(),
    );

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_BALANCE));
    // The sheet shows the progress, and the window stays responsive meanwhile.
    steps.push(Step::AwaitWork(ids::BALANCE_PROGRESS));
    steps.push(Step::ExpectValue(ids::LAST_CHANGE_LABEL, line));
    run(&Scenario {
        name: "han_balance",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    // The app left what the CLI left on the twin. The characters that moved
    // most match stroke for stroke. The change is one undo step, named for
    // what it did.
    let mut most: Vec<&Value> = rows.iter().collect();
    most.sort_by(|a, b| {
        let far = |r: &Value| r["moved"][1].as_f64().unwrap().abs();
        far(b).total_cmp(&far(a))
    });
    for row in most.iter().take(3) {
        let name = row["glyph"].as_str().unwrap();
        let mine = cli_ok(Some(&ds), &["glyph", "show", name])["glyph"]["strokes"].clone();
        let twins = cli_ok(Some(&twin), &["glyph", "show", name])["glyph"]["strokes"].clone();
        assert_eq!(mine, twins, "{name}");
    }
    let newest = cli_ok(Some(&ds), &["history"])["entries"][0].clone();
    assert_eq!(
        newest["summary"],
        format!("balance {} ideographs", rows.len()),
        "{newest}"
    );
    let again = cli_ok(Some(&ds), &["--dry-run", "font", "balance"]);
    assert!(again["balanced"].as_array().unwrap().is_empty(), "{again}");
}
