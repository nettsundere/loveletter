//! Blackbox UI test: File › Sample Page Phrases… keeps the font's own
//! phrases as `print phrases --set` does. The sheet starts empty and shows
//! the built-in phrases that the sample page sets meanwhile. The print
//! dialog that uses the phrases has a scenario of its own (`print_sample`).
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, made_font, run};
use loveletter_ui_ids as ids;

#[test]
fn sample_page_phrases_keeps_what_print_phrases_set_keeps() {
    let dir = tempfile::tempdir().unwrap();
    let ds = made_font(
        dir.path(),
        "Demo",
        "latin-basic",
        &[&["glyph", "derive", "--all"]],
    )
    .unwrap();
    let phrases = ["Hamburgefonstiv", "Love letters, 1987"];
    let steps = vec![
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
        // The sheet shows the font's phrases again, and Cancel keeps them.
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_SAMPLE_PHRASES),
        Step::ExpectPresent(ids::SAMPLE_PHRASES_SHEET),
        // Each phrase on its own: a text box ends its lines as its system
        // does (WinUI with \r).
        Step::ExpectValueContains(ids::SAMPLE_PHRASES_TEXT, phrases[0].into()),
        Step::ExpectValueContains(ids::SAMPLE_PHRASES_TEXT, phrases[1].into()),
        Step::Set(ids::SAMPLE_PHRASES_TEXT, "Not kept".into()),
        Step::Press(ids::SAMPLE_PHRASES_CANCEL),
        Step::ExpectGone(ids::SAMPLE_PHRASES_SHEET),
        Step::ExpectCli(&["print", "phrases"], "/own", serde_json::json!(phrases)),
    ];
    run(&Scenario {
        name: "sample_phrases",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
