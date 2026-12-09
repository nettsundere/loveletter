//! Blackbox UI test: File › Sample Page Phrases… keeps the font's own
//! phrases as `print phrases --set` does, and File › Print Sample Page…
//! (the platform's Print shortcut) opens the system's print dialog with the
//! pages that `print sample` sets.
//!
//! The print dialog's Sample Page part switches between lines and columns,
//! and between every style of the family and one. It says how many pages
//! each choice prints: the number of pages that `print sample` (with
//! `--styles` for one style) writes on the same paper. In columns, it also says that a Latin
//! font draws nothing that is read in columns. The dialog is always
//! cancelled, so no page reaches a printer, and the status line says so.
//! The sheet shows the built-in phrases while the font has none, and the
//! Print shortcut works again once the sheet has closed.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, made_font, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// How many pages `print sample` writes for the font on `paper`, in lines
/// or in columns, for every style or for the one that `style` names.
fn pages(ds: &Path, out: &Path, paper: &str, vertical: bool, style: Option<&str>) -> usize {
    let out = out.join(format!("{paper}-{vertical}-{}", style.unwrap_or("all")));
    let mut args = vec![
        "print",
        "sample",
        "--paper",
        paper,
        "--out",
        out.to_str().unwrap(),
    ];
    if vertical {
        args.push("--vertical");
    }
    if let Some(style) = style {
        args.extend(["--styles", style]);
    }
    cli_ok(Some(ds), &args)["pages"].as_array().unwrap().len()
}

/// What the dialog's summary may say for these pages: on A4 or on US
/// Letter, whichever paper the system's print settings start with.
fn summaries(ds: &Path, out: &Path, vertical: bool, style: Option<&str>) -> Vec<String> {
    vec![
        ids::print_sample_summary(pages(ds, out, "a4", vertical, style), "A4"),
        ids::print_sample_summary(pages(ds, out, "letter", vertical, style), "US Letter"),
    ]
}

#[test]
fn sample_page_phrases_and_the_print_dialog_match_print_sample() {
    let dir = tempfile::tempdir().unwrap();
    let ds = made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[
            &["glyph", "derive", "--all"],
            &["font", "add-style", "Bold"],
        ],
    )
    .unwrap();
    let out = dir.path().join("cli-pages");
    // The pages that the CLI sets with the built-in phrases, in lines and
    // in columns, on either paper, for both styles and for Bold alone.
    let lines = summaries(&ds, &out, false, None);
    let columns = summaries(&ds, &out, true, None);
    let bold_lines = summaries(&ds, &out, false, Some("Bold"));
    let bold_columns = summaries(&ds, &out, true, Some("Bold"));
    let phrases = ["Hamburgefonstiv", "Love letters, 1987"];

    let steps = vec![
        // The Print shortcut opens the system's print dialog with the pages.
        Step::Key("primary+p"),
        Step::ExpectPresent(ids::PRINT_SAMPLE_SUMMARY),
        Step::ExpectValueOneOf(ids::PRINT_SAMPLE_SUMMARY, lines),
        Step::ExpectValue(ids::PRINT_SAMPLE_NOTE, String::new()),
        // A popup on macOS, a drop-down on Windows; two linked buttons on
        // Linux.
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::Set(
                ids::PRINT_SAMPLE_SETTING,
                ids::print_sample_setting(true),
            )),
        ),
        Step::OnlyOn(
            Platform::Windows,
            Box::new(Step::Set(
                ids::PRINT_SAMPLE_SETTING,
                ids::print_sample_setting(true),
            )),
        ),
        Step::OnlyOn(
            Platform::Linux,
            Box::new(Step::Press(ids::PRINT_SAMPLE_COLUMNS)),
        ),
        Step::ExpectValueOneOf(ids::PRINT_SAMPLE_SUMMARY, columns),
        // A Latin font draws nothing that is read in columns, and the dialog
        // says so, as `print sample --vertical` does.
        Step::ExpectValueContains(ids::PRINT_SAMPLE_NOTE, "no Han, kana or Hangul".into()),
        // One style: the dialog prints Bold's pages alone, as `print sample
        // --styles Bold` does, in columns and in lines.
        // On macOS a popup, and on Windows a drop-down, reports its chosen
        // item as its value.
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::ExpectValue(
                ids::PRINT_SAMPLE_STYLE,
                ids::print_sample_every_style(2),
            )),
        ),
        Step::OnlyOn(
            Platform::Windows,
            Box::new(Step::ExpectValue(
                ids::PRINT_SAMPLE_STYLE,
                ids::print_sample_every_style(2),
            )),
        ),
        Step::ExpectEnabled(ids::PRINT_SAMPLE_STYLE, true),
        Step::Set(ids::PRINT_SAMPLE_STYLE, "Bold".into()),
        Step::ExpectValueOneOf(ids::PRINT_SAMPLE_SUMMARY, bold_columns),
        Step::OnlyOn(
            Platform::MacOs,
            Box::new(Step::Set(
                ids::PRINT_SAMPLE_SETTING,
                ids::print_sample_setting(false),
            )),
        ),
        Step::OnlyOn(
            Platform::Windows,
            Box::new(Step::Set(
                ids::PRINT_SAMPLE_SETTING,
                ids::print_sample_setting(false),
            )),
        ),
        Step::OnlyOn(
            Platform::Linux,
            Box::new(Step::Press(ids::PRINT_SAMPLE_LINES)),
        ),
        Step::ExpectValueOneOf(ids::PRINT_SAMPLE_SUMMARY, bold_lines),
        // Cancel: nothing is printed, and the status line says so.
        Step::Key("escape"),
        Step::ExpectGone(ids::PRINT_SAMPLE_SUMMARY),
        Step::ExpectValue(ids::STATUS_LABEL, "Printing was cancelled.".into()),
        // The sheet starts empty, and shows the built-in phrases that the
        // page sets meanwhile.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_SAMPLE_PHRASES),
        Step::ExpectPresent(ids::SAMPLE_PHRASES_SHEET),
        Step::ExpectValue(ids::SAMPLE_PHRASES_TEXT, String::new()),
        Step::ExpectValueContains(ids::SAMPLE_PHRASES_BUILT_IN, "The quick brown fox".into()),
        Step::Set(ids::SAMPLE_PHRASES_TEXT, phrases.join("\n")),
        Step::Press(ids::SAMPLE_PHRASES_SAVE),
        Step::ExpectGone(ids::SAMPLE_PHRASES_SHEET),
        // GUI == CLI: the font keeps the phrases, in order.
        Step::ExpectCli(&["print", "phrases"], "/own", serde_json::json!(phrases)),
        // The shortcut still works once the sheet has closed: the focus that
        // the sheet gave back to the hidden menu item is cleared.
        Step::Key("primary+p"),
        Step::ExpectPresent(ids::PRINT_SAMPLE_SUMMARY),
        Step::Key("escape"),
        Step::ExpectGone(ids::PRINT_SAMPLE_SUMMARY),
        // File › Print Sample Page… opens the same dialog as the shortcut.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_PRINT_SAMPLE),
        Step::ExpectPresent(ids::PRINT_SAMPLE_SUMMARY),
        Step::Key("escape"),
        Step::ExpectGone(ids::PRINT_SAMPLE_SUMMARY),
    ];
    let scenario = Scenario {
        name: "print_sample",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
