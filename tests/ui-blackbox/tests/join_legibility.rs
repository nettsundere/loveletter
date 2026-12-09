//! Blackbox UI test: the Join Check sheet reports how legible the joined
//! words are, as `font join check` reports it in `legibility`. The scores show
//! at once. The legibility line and the misread words fill in after the
//! platform's text recogniser has read the test words. Where no recogniser
//! runs, the sheet explains why, as the CLI does.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_font::legibility::Legibility;
use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with every glyph drawn, its letters joined.
fn joined_font(dir: &Path) -> PathBuf {
    loveletter_ui_blackbox::made_font(
        dir,
        "Demo",
        "latin-basic",
        &[
            &["glyph", "derive", "--all"],
            &["font", "join", "on", "--force"],
        ],
    )
    .unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn join_check_shows_how_the_joined_words_read() {
    let dir = tempfile::tempdir().unwrap();
    let ds = joined_font(dir.path());
    let check = cli_ok(Some(&ds), &["font", "join", "check", "--top", "1"]);
    let legibility = &check["legibility"];
    let (line, misread) = match legibility["unavailable"].as_str() {
        Some(why) => (ids::join_check_legibility_unavailable(why), None::<String>),
        None => {
            let l: Legibility = serde_json::from_value(legibility.clone()).unwrap();
            (
                ids::join_check_legibility(&l),
                Some(ids::join_check_misread(&l)),
            )
        }
    };

    let mut steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_JOIN_CHECK),
        Step::ExpectPresent(ids::JOIN_CHECK_TABLE),
        // The recogniser reads off the main thread, and the spinner shows
        // the work for as long as it takes. Then the line shows what the
        // CLI reports.
        Step::AwaitWork(ids::JOIN_CHECK_READING),
        Step::ExpectValue(ids::JOIN_CHECK_LEGIBILITY, line),
    ];
    if let Some(misread) = misread {
        steps.push(Step::ExpectValue(ids::JOIN_CHECK_MISREAD, misread));
    }
    steps.push(Step::Press(ids::JOIN_CHECK_CLOSE));
    let scenario = Scenario {
        name: "join_legibility",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
