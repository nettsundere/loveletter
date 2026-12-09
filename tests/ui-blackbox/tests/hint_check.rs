//! Blackbox UI test: the Hinting Check sheet reports what `font hint check`
//! reports. The app builds and hints the font off the main thread. Once that
//! is done:
//! - the summary counts the glyphs as the CLI does;
//! - the rows list every glyph that the CLI lists, with the glyphs that
//!   could not be hinted first;
//! - a row shows its glyph's pixels (the caption names the glyph) and opens
//!   the glyph in the editor.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The order in which a person reviews rows, with the states named as the
/// CLI names them.
const ORDER: [&str; 5] = ["unhinted", "partly", "hinted", "parts", "empty"];

/// One CLI row, in the words of the sheet.
fn line(row: &Value) -> String {
    let glyph = row["glyph"].as_str().unwrap();
    let count = |key: &str, hinted: bool| {
        row[key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| !hinted || e["hinted"] == true)
            .count()
    };
    match row["state"].as_str().unwrap() {
        "unhinted" => ids::hint_check_unhinted_line(glyph, row["note"].as_str()),
        "partly" => ids::hint_check_partly_line(
            glyph,
            count("zones", true),
            count("zones", false),
            count("stems", true),
            count("stems", false),
        ),
        "hinted" => {
            ids::hint_check_hinted_line(glyph, count("zones", false), count("stems", false))
        }
        "parts" => ids::hint_check_parts_line(glyph),
        _ => ids::hint_check_empty_line(glyph),
    }
}

#[test]
fn hint_check_shows_what_the_cli_reports() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);

    let report = cli_ok(Some(&ds), &["font", "hint", "check"]);
    let mut rows: Vec<&Value> = report["glyphs"].as_array().unwrap().iter().collect();
    rows.sort_by_key(|r| ORDER.iter().position(|s| r["state"] == *s).unwrap());
    let state_count = |state: &str| rows.iter().filter(|r| r["state"] == state).count();
    let drawn = rows
        .iter()
        .filter(|r| r["state"] != "parts" && r["state"] != "empty")
        .count();
    let summary = ids::hint_check_summary(
        usize::try_from(report["glyphs_hinted"].as_u64().unwrap()).unwrap(),
        drawn,
        state_count("unhinted"),
        state_count("partly"),
    );
    let table: Vec<String> = rows.iter().map(|r| line(r)).collect();
    let first = rows[0]["glyph"].as_str().unwrap().to_owned();

    let scenario = Scenario {
        name: "hint_check",
        font: Some(ds.clone()),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_HINT_CHECK),
            Step::ExpectPresent(ids::HINT_CHECK_SHEET),
            // The check runs off the main thread. The test reads the summary
            // again until it shows the counts that the CLI reports.
            Step::ExpectValue(ids::HINT_CHECK_SUMMARY, summary),
            Step::ExpectValue(ids::HINT_CHECK_TABLE, table.join("\n")),
            Step::ExpectValue(
                ids::HINT_CHECK_PREVIEW_CAPTION,
                ids::hint_check_preview_caption(None),
            ),
            // The first row (a glyph that could not be hinted, if any) shows
            // its glyph's pixels and opens the glyph in the editor.
            Step::Press(leak(ids::hint_check_row(0))),
            Step::ExpectValue(
                ids::HINT_CHECK_PREVIEW_CAPTION,
                ids::hint_check_preview_caption(Some(&first)),
            ),
            Step::ExpectPresent(ids::EDITOR_WINDOW),
            Step::ExpectValueContains(ids::EDITOR_VIEW, format!("editor:{first}:")),
            Step::Press(ids::HINT_CHECK_CLOSE),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
