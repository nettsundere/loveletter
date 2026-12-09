//! Blackbox UI test: a Han font is set solid on the em, and the window
//! reports this where the CLI does. Add Glyphs from Template… with Latin
//! leaves out the quotes that the font already has at full width. It names
//! them on the last-change line (`font add-template`'s `skipped`). Auto Kern
//! kerns the Latin and reports how many ideographs and marks of Han text it
//! left out (`kern auto`'s `left_out`). The score row shows what `font score`
//! reports. Every number in the window comes from the CLI, run first on a
//! twin font that went through the same steps.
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

/// A Han font. Its template has its own full-width quotes, ellipsis and
/// dash.
fn han_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(dir, "Han", "cjk-basic", &[])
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
fn a_han_font_says_what_it_left_out_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = han_font(dir.path());
    let fresh = cli_ok(Some(&ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();

    // The test runs the steps on the twin first, so it knows the lines that
    // the window must show.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = han_font(twin_dir.path());
    let added = cli_ok(Some(&twin), &["font", "add-template", "latin-basic"]);
    let adding = added["added"].as_array().unwrap().len();
    let skipped: Vec<char> = added["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["character"].as_str().unwrap().chars().next().unwrap())
        .collect();
    assert_eq!(
        skipped,
        ['\u{2026}', '\u{2014}', '\u{201C}', '\u{201D}'],
        "{added}"
    );
    let kerned = cli_ok(Some(&twin), &["kern", "auto"]);
    let pairs = kerned["pairs"].as_u64().unwrap() as usize;
    let left_out = kerned["left_out"]["glyphs"].as_u64().unwrap() as usize;
    assert!(pairs > 0 && left_out > 300, "{kerned}");
    let after = cli_ok(Some(&twin), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();

    let latin = leak(ids::add_template_choice("latin-basic"));
    let mut steps = vec![Step::ExpectValue(ids::SCORE_LABEL, fresh)];
    // The Latin glyphs are added without a second “ or ”, and the line
    // reports this.
    steps.extend(open(ids::MENU_ADD_TEMPLATE));
    steps.push(Step::ExpectEnabled(latin, true));
    steps.push(Step::Press(latin));
    steps.push(Step::Press(ids::ADD_TEMPLATE_ADD));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::add_template_line(adding, "latin", &skipped),
    ));
    steps.push(Step::ExpectCli(
        &["glyph", "show", "uni201C"],
        "/glyph/advance",
        Value::from(1000.0),
    ));
    // Auto Kern kerns the Latin, leaves the Han out and reports how much it
    // left out. The sheet shows the work, and the window stays responsive.
    steps.extend(open(ids::MENU_AUTO_KERN));
    steps.push(Step::AwaitWork(ids::AUTO_KERN_PROGRESS));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        ids::kern_line(pairs, 0, left_out),
    ));
    steps.push(Step::ExpectValue(ids::SCORE_LABEL, after));
    let scenario = Scenario {
        name: "han_text",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The window made the same kerning that the CLI made in the twin, pair
    // for pair.
    let mine = cli_ok(Some(&ds), &["kern", "list"]);
    let theirs = cli_ok(Some(&twin), &["kern", "list"]);
    assert_eq!(mine["pairs"], theirs["pairs"], "{mine}");
    let font = cli_ok(Some(&ds), &["glyph", "list"]).to_string();
    assert!(!font.contains("\"quotedblleft\""), "a second “ came in");
}
