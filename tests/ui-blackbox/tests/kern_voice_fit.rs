//! Blackbox UI test: Fit From Font… in the Kerning Voice sheet of the
//! Windows app. The button shows the file picker of Windows; the chosen
//! font's kerning sets the voice, as `kern voice fit --like` sets it, and
//! the sheet then shows the numbers that the voice took.
//!
//! The scenario types the reference font's whole path into the picker's
//! File name box, as a person may. The scenario is for Windows only: the other two
//! apps show pickers of their own, which their drivers do not reach yet.
#![cfg(all(feature = "ui", target_os = "windows"))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

/// The File name box of the Windows file picker.
const PICKER_FILE_NAME: &str = "1148";

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A font with five pairs kerned by hand, and the font built beside it as
/// `Reference.ttf`, whose kerning the voice is fitted to.
fn kerned_font(dir: &Path) -> PathBuf {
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
    for (l, r, v) in [
        ("A", "V", "-80"),
        ("T", "o", "-70"),
        ("L", "T", "-60"),
        ("r", "period", "-150"),
        ("A", "T", "-60"),
    ] {
        cli_ok(Some(&ds), &["kern", "set", l, r, v]);
    }
    let ttf = dir.join("Reference.ttf");
    cli_ok(
        Some(&ds),
        &["font", "build", "--out", ttf.to_str().unwrap()],
    );
    ds
}

#[test]
fn fit_from_font_sets_the_voice_that_kern_voice_fit_like_sets() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kerned_font(dir.path());
    // What the fit gives, worked out on a copy, so that the font open in
    // the app stays untouched.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kerned_font(twin_dir.path());
    let reference = twin_dir.path().join("Reference.ttf");
    let fitted = cli_ok(
        Some(&twin),
        &[
            "kern",
            "voice",
            "fit",
            "--like",
            reference.to_str().unwrap(),
        ],
    )["voice"]
        .clone();
    let number = |name: &str| format!("{}", fitted[name].as_f64().unwrap());
    // The picker opens where Windows last left it, so the scenario types
    // the whole path.
    let reference_here = dir.path().join("Reference.ttf").display().to_string();

    let steps = vec![
        Step::Press(ids::MENU_KERN_VOICE),
        Step::ExpectPresent(ids::VOICE_SHEET),
        Step::Press(ids::VOICE_FIT),
        Step::Focus(PICKER_FILE_NAME),
        Step::Set(PICKER_FILE_NAME, reference_here.clone()),
        Step::Key("return"),
        Step::ExpectGone(PICKER_FILE_NAME),
        // The fit runs off the main thread, then the fields show the voice.
        Step::AwaitValue(ids::VOICE_CAPITALS, number("capitals")),
        Step::ExpectValue(ids::VOICE_CAPITAL_LOWER, number("capital_lower")),
        Step::ExpectValue(ids::VOICE_PUNCTUATION, number("punctuation")),
        Step::ExpectValue(ids::VOICE_ERROR, String::new()),
        Step::ExpectCli(&["kern", "voice", "show"], "/source", Value::from("set")),
        Step::ExpectCli(
            &["kern", "voice", "show"],
            "/capitals",
            fitted["capitals"].clone(),
        ),
        Step::Press(ids::VOICE_CANCEL),
        Step::ExpectGone(ids::VOICE_SHEET),
    ];
    run(&Scenario {
        name: "kern_voice_fit",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
