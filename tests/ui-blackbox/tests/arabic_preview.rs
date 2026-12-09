//! Blackbox UI test: the preview sets Arabic the way the CLI lays it out.
//! The text runs right to left, and each letter takes the form that its
//! neighbours call for. Lam-alef is one glyph with its vowel on top, and the
//! number runs left to right. The app draws the line typed into the preview
//! exactly as `layout` reports it for the same font. The preview also follows
//! an agent's change to a joining form while the app is open.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn arabic_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Demo",
            "--template",
            "arabic-basic",
        ],
    );
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    ds
}

/// A vowel on a lam-alef, a joined word and a number.
const LINE: &str = "لَا كتاب ١٢٣";

#[test]
fn the_preview_sets_arabic_right_to_left_as_the_cli_lays_it_out() {
    let dir = tempfile::tempdir().unwrap();
    let ds = arabic_font(dir.path());
    let laid = cli_ok(Some(&ds), &["layout", LINE]);
    let names: Vec<&str> = laid["glyphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["glyph"].as_str().unwrap())
        .collect();
    // What the preview must draw: the line right to left, the number left to
    // right at the left end, the joined forms and the ligature.
    assert_eq!(
        names,
        [
            "one-ar",
            "two-ar",
            "three-ar",
            "space",
            "beh",
            "alef.fina",
            "teh.medi",
            "kaf.init",
            "space",
            "fatha",
            "lam_alef"
        ]
    );
    let sha = laid["layout_sha"].as_str().unwrap().to_owned();
    // The test makes the same change on a twin; the preview must follow it.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = arabic_font(twin_dir.path());
    cli_ok(Some(&twin), &["glyph", "set-shaping", "teh.medi", "--none"]);
    let changed = cli_ok(Some(&twin), &["layout", LINE]);
    let changed_sha = changed["layout_sha"].as_str().unwrap().to_owned();
    assert_ne!(sha, changed_sha);

    let scenario = Scenario {
        name: "arabic_preview",
        font: Some(ds.clone()),
        steps: vec![
            Step::Set(ids::PREVIEW_TEXT, LINE.into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&sha)),
            // An agent takes the medial form of teh out of the joining. The
            // preview then sets the word again, as the CLI now lays it out.
            Step::Cli(&["glyph", "set-shaping", "teh.medi", "--none"]),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&changed_sha)),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The font in the GUI and the twin from the CLI are the same font: the
    // CLI lays out the line the same way from both.
    assert_eq!(
        cli_ok(Some(&ds), &["layout", LINE])["layout_sha"],
        changed["layout_sha"]
    );
}
