//! Blackbox UI test: the preview strip draws the typed line exactly as the
//! CLI lays it out, and follows the text as it changes.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn layout_sha(ds: &Path, text: &str) -> String {
    cli_ok(Some(ds), &["layout", text])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn preview_draws_the_typed_line_as_the_cli_lays_it_out() {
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
    let default_sha = layout_sha(&ds, ids::PREVIEW_DEFAULT_TEXT);
    let av_sha = layout_sha(&ds, "AV.");
    assert_ne!(default_sha, av_sha);
    // The test makes the same edit on a twin font. The twin shows what the
    // preview must draw once an agent kerns the pair while the app is open.
    let twin = tempfile::tempdir().unwrap();
    cli_ok(
        None,
        &[
            "font",
            "new",
            twin.path().to_str().unwrap(),
            "--family",
            "Demo",
        ],
    );
    let twin_ds = twin.path().join("Demo.designspace");
    cli_ok(Some(&twin_ds), &["kern", "set", "A", "V", "-80"]);
    let kerned_sha = layout_sha(&twin_ds, "AV.");
    assert_ne!(av_sha, kerned_sha);
    let fit = cli_ok(Some(&twin_ds), &["layout", "fit"]);
    assert_eq!(fit["glyphs"][0]["glyph"], "f_i", "{fit}");
    assert_eq!(fit["glyphs"].as_array().unwrap().len(), 2);
    let fit_sha = fit["layout_sha"].as_str().unwrap().to_owned();

    let scenario = Scenario {
        name: "preview",
        font: Some(ds),
        steps: vec![
            Step::ExpectValue(ids::PREVIEW_TEXT, ids::PREVIEW_DEFAULT_TEXT.into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&default_sha)),
            Step::Set(ids::PREVIEW_TEXT, "AV.".into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&av_sha)),
            Step::Cli(&["kern", "set", "A", "V", "-80"]),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&kerned_sha)),
            // The template's fi ligature replaces f and i in the preview, as
            // the built font's `liga` feature would.
            Step::Set(ids::PREVIEW_TEXT, "fit".into()),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&fit_sha)),
            Step::ExpectValue(
                ids::LAST_CHANGE_LABEL,
                ids::last_change_line("cli", "kern A V = -80"),
            ),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
