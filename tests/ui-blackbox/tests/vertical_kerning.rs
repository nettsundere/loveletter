//! Blackbox UI test: Font › Vertical Text runs `font vertical on`, and Font ›
//! Proportional Advances runs `font proportional on`. Each is one undo step,
//! and the test checks the font after each one. Font › Auto Kern Vertical runs
//! `kern auto --vertical` off the main thread, in the Auto Kern sheet. The
//! menu offers it only while the font is set vertically.
//!
//! The preview's Vertical box shows the column with the vertical kerns that
//! it sets. The box names the column the way `render text --vertical` names
//! it, and a caption says how many pairs the kerns moved. The column stands
//! in a pane at the window's right edge, as tall as the window. Unticked, the
//! preview is the strip above the glyphs again. At every step the window
//! equals what the CLI reports for a twin font that the CLI walked through
//! the same steps.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Place, Platform, Scenario, Step, run};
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

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

/// Kana that get vertical kerns when set in a column, and a full stop beside
/// them.
const TEXT: &str = "ノぴソ。";

/// The column of `TEXT` as `render text --vertical` names it, and how many
/// of its pairs the vertical kerning moved.
fn column(ds: &Path, png: &Path) -> (String, usize) {
    let v = cli_ok(
        Some(ds),
        &[
            "render",
            "text",
            TEXT,
            "--vertical",
            "--out",
            png.to_str().unwrap(),
        ],
    );
    (
        v["layout_sha"].as_str().unwrap().to_owned(),
        v["vertical_pairs"].as_u64().unwrap() as usize,
    )
}

#[test]
fn the_font_menu_sets_and_kerns_a_column_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kana_font(dir.path());
    let png = dir.path().join("column.png");
    let (plain, none) = column(&ds, &png);
    assert_eq!(none, 0);
    let line = cli_ok(Some(&ds), &["layout", TEXT])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();

    // The CLI walks the twin through the agent's steps first, so the test
    // knows every state that the window must show before the window shows it.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kana_font(twin_dir.path());
    let twin_png = twin_dir.path().join("column.png");
    let on = cli_ok(Some(&twin), &["font", "vertical", "on"]);
    let forms = on["forms"].as_array().unwrap().len();
    let (with_forms, _) = column(&twin, &twin_png);
    let proportional = cli_ok(Some(&twin), &["font", "proportional", "on"]);
    let advances = proportional["advances"].as_object().unwrap().len();
    let kerned = cli_ok(Some(&twin), &["kern", "auto", "--vertical"]);
    let pairs = kerned["kerned"].as_u64().unwrap() as usize;
    let table = cli_ok(Some(&twin), &["kern", "list", "--vertical"])["pairs"].clone();
    let (kerned_column, column_pairs) = column(&twin, &twin_png);
    assert!(column_pairs > 0, "the text sets kerned pairs");
    assert_ne!(kerned_column, with_forms);

    let mut steps = vec![
        Step::Set(ids::PREVIEW_TEXT, TEXT.into()),
        // The line is the strip above the glyphs.
        Step::ExpectPlace(
            ids::WINDOW_MAIN,
            ids::PREVIEW_VIEW,
            Place::StripAbove(ids::GLYPH_LIST),
        ),
        Step::Press(ids::PREVIEW_VERTICAL),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&plain)),
        Step::ExpectValue(ids::PREVIEW_VERTICAL_PAIRS, ids::column_pairs_caption(0)),
        // The column stands in a pane at the window's right edge, as tall as
        // the window. A screen reader reads the pane by its name.
        Step::ExpectPlace(ids::WINDOW_MAIN, ids::PREVIEW_VIEW, Place::RightPane),
        Step::ExpectPresent(ids::PREVIEW_PANE),
        Step::ExpectNotHeard(ids::PREVIEW_PANE),
        // The font is not set vertically yet: the column has no kerns, and
        // the menu does not offer Auto Kern Vertical.
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_AUTO_KERN_VERTICAL, false),
        // Vertical Text: `font vertical on`, one undo step.
        Step::Press(ids::MENU_VERTICAL_TEXT),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::vertical_text_line(true, forms)),
        Step::ExpectCli(&["font", "info"], "/vertical", json!(true)),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&with_forms)),
        // Proportional Advances: `font proportional on`, one undo step.
        // Undo takes it back and Redo applies it again.
        open_menu_on_linux(),
        Step::Press(ids::MENU_PROPORTIONAL),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::proportional_line(true, advances),
        ),
        Step::ExpectCli(&["font", "info"], "/proportional", json!(advances)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(&["font", "info"], "/proportional", json!(0)),
        Step::ExpectCli(&["font", "info"], "/vertical", json!(true)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_REDO),
        Step::ExpectCli(&["font", "info"], "/proportional", json!(advances)),
        // The menu offers Auto Kern Vertical now. The sheet shows the same
        // table that the CLI reports.
        open_menu_on_linux(),
        Step::ExpectEnabled(ids::MENU_AUTO_KERN_VERTICAL, true),
        Step::Press(ids::MENU_AUTO_KERN_VERTICAL),
        Step::AwaitWork(ids::AUTO_KERN_PROGRESS),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::vertical_kern_line(pairs, 0)),
        Step::ExpectCli(&["kern", "list", "--vertical"], "/pairs", table),
        // The preview sets the column with the kerns, and names it as the CLI
        // names it.
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&kerned_column)),
        Step::ExpectValue(
            ids::PREVIEW_VERTICAL_PAIRS,
            ids::column_pairs_caption(column_pairs),
        ),
        // Undo takes the whole run back in one step.
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(&["kern", "list", "--vertical"], "/pairs", json!([])),
        Step::ExpectValue(ids::PREVIEW_VERTICAL_PAIRS, ids::column_pairs_caption(0)),
    ];
    // Pressing Vertical Text again runs `font vertical off`. That removes the
    // vertical forms, and the line looks as it did before.
    steps.extend([
        open_menu_on_linux(),
        Step::Press(ids::MENU_VERTICAL_TEXT),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::vertical_text_line(false, 0)),
        Step::ExpectCli(&["font", "info"], "/vertical", json!(false)),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_column_value(&plain)),
        // With the box unticked, the preview sets the text as a line again,
        // in the strip above the glyphs, and the pane is gone.
        Step::Press(ids::PREVIEW_VERTICAL),
        Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&line)),
        Step::ExpectPlace(
            ids::WINDOW_MAIN,
            ids::PREVIEW_VIEW,
            Place::StripAbove(ids::GLYPH_LIST),
        ),
        Step::ExpectGone(ids::PREVIEW_PANE),
    ]);
    let scenario = Scenario {
        name: "vertical_kerning",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The history holds one change per press, with the names that the CLI
    // gives them.
    let history = cli_ok(Some(&ds), &["history"]);
    let summaries: Vec<&str> = history["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["applied"] == true)
        .filter_map(|e| e["summary"].as_str())
        .collect();
    assert_eq!(
        summaries,
        [
            "vertical text off",
            "proportional advances on",
            "vertical text on"
        ],
        "{history}"
    );
}
