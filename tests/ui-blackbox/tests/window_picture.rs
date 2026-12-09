//! Blackbox UI test: the driver takes a picture of the app's main window
//! with a font open, on every platform. `cargo xtask picture` runs this
//! scenario on each platform and collects the three pictures, which is how
//! the pictures in the README are made.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// The size of the window in the picture. Three pictures of this width fit
/// side by side in a README on GitHub, whose text column is about 830
/// pixels wide, and each stays wide enough to show four letters of the grid.
const PICTURE_WIDTH: f64 = 720.0;
const PICTURE_HEIGHT: f64 = 500.0;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_main_window_with_a_font_open_gives_a_picture() {
    let dir = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let ds = dir.path().join("Demo.designspace");
    // A second style, so that the picture shows the style switcher.
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);
    // Every letter is accepted, in both styles at once, so the grid shows
    // the letters in ink. A fresh font's letters are placeholders, which
    // the grid draws in grey.
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);

    // The status line settles on the score, as the CLI words it. The picture
    // is taken after that, so it never shows work in progress.
    let score = cli_ok(Some(&ds), &["font", "score"])["line"]
        .as_str()
        .unwrap()
        .to_owned();

    // On the Mac a test run keeps the app's window transparent, so that it
    // never shows over a person's work, and a picture of it would be empty.
    // A `cargo xtask picture` run, which is in the test VM, asks the app to
    // draw the window. Any other run on the Mac stops before the picture.
    let collecting = std::env::var_os("LOVELETTER_PICTURE_DIR").is_some();
    let mut steps = vec![
        Step::ExpectPresent(ids::WINDOW_MAIN),
        Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
        Step::AwaitValue(ids::SCORE_LABEL, score),
    ];
    if collecting || Platform::current() != Platform::MacOs {
        // The same size on every platform, so that the three pictures stand
        // in one row of the README. The status line is read again after the
        // resize, so the picture shows a window that has laid itself out.
        steps.push(Step::Resize(
            ids::WINDOW_MAIN,
            PICTURE_WIDTH,
            PICTURE_HEIGHT,
        ));
        // Each platform's picture sets words of its own in the preview. The
        // README shows the pictures in the order macOS, Linux, Windows, and
        // the three read as one line: "Fonts are about love".
        let words = match Platform::current() {
            Platform::MacOs => "Fonts are",
            Platform::Linux => "about",
            Platform::Windows => "love",
        };
        steps.push(Step::Set(ids::PREVIEW_TEXT, words.into()));
        steps.push(Step::ExpectValue(ids::PREVIEW_TEXT, words.into()));
        // The app lays the words out after the field takes them. The
        // picture waits until the preview shows them, as the CLI lays them
        // out: a picture of 2026-11-14 had "Fonts are" in the field over a
        // preview that still read "Hamburgefonstiv".
        let laid_out = cli_ok(Some(&ds), &["layout", words])["layout_sha"]
            .as_str()
            .unwrap()
            .to_owned();
        steps.push(Step::ExpectValue(
            ids::PREVIEW_VIEW,
            ids::preview_value(&laid_out),
        ));
        steps.push(Step::ExpectPresent(ids::SCORE_LABEL));
        steps.push(Step::Picture);
    }
    let scenario = Scenario {
        name: "window_picture",
        font: Some(ds),
        steps,
        env: if collecting {
            vec![("LOVELETTER_UI_PICTURE", "1".to_owned())]
        } else {
            Vec::new()
        },
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
