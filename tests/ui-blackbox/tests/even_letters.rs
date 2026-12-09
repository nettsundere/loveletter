//! Blackbox UI test: Font › Even the Letters does what `font even --letters`
//! does. Two letters are drawn off their set's weight, one heavier and one
//! lighter. The app levels them in one change, and its last-change line
//! counts the letters and the sets as the CLI's reply does for a twin font.
//! Afterwards the CLI finds nothing left to even, and each letter has the pen
//! scale that the CLI gave its twin.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A Latin font with `o` drawn heavier than its set and `n` lighter.
fn uneven(dir: &Path) -> PathBuf {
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
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    cli_ok(
        Some(&ds),
        &["glyph", "set-pen-scale", "o", "--scale", "1.25"],
    );
    cli_ok(
        Some(&ds),
        &["glyph", "set-pen-scale", "n", "--scale", "0.8"],
    );
    ds
}

fn pen_scale(ds: &Path, glyph: &str) -> f64 {
    cli_ok(Some(ds), &["glyph", "show", glyph])["glyph"]["pen_scale"]
        .as_f64()
        .unwrap_or(1.0)
}

#[test]
fn even_the_letters_is_what_the_cli_font_even_letters_does() {
    // The CLI evens a twin first, so the test knows what the app must say.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = uneven(twin_dir.path());
    let evening = cli_ok(Some(&twin), &["font", "even", "--letters"]);
    let letters = evening["evened"].as_array().unwrap().len();
    let sets = evening["sets"].as_array().unwrap().len();
    assert!(letters >= 2, "{evening}");

    let dir = tempfile::tempdir().unwrap();
    let ds = uneven(dir.path());
    let scenario = Scenario {
        name: "even_letters",
        font: Some(ds.clone()),
        steps: vec![
            Step::ExpectPresent(ids::WINDOW_MAIN),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EVEN_LETTERS),
            // The letters are measured and drawn off the main thread; the
            // line comes when the change is written.
            Step::AwaitValue(
                ids::LAST_CHANGE_LABEL,
                ids::evened_letters_line(letters, sets),
            ),
            // The CLI finds nothing left to do.
            Step::ExpectCli(
                &["--dry-run", "font", "even", "--letters"],
                "/reply",
                Value::from("unchanged"),
            ),
            // A second press says so too, and changes nothing.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_EVEN_LETTERS),
            Step::AwaitValue(ids::STATUS_LABEL, ids::letters_even_line()),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The app wrote the scales that the CLI wrote in the twin.
    for glyph in ["o", "n"] {
        let (app, cli) = (pen_scale(&ds, glyph), pen_scale(&twin, glyph));
        assert!(
            (app - cli).abs() < 1e-9,
            "{glyph}: the app {app}, the CLI {cli}"
        );
    }
}
