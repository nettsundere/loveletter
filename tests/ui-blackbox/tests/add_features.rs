//! Blackbox UI test: Font › Add Standard Features…. The sheet offers a
//! check box for each feature that it can make, and Add only while one is
//! ticked. Add makes the ticked features as `font features add` makes them,
//! and the sheet then says what it made, in the words of the CLI's reply.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

fn new_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &["font", "new", dir.to_str().unwrap(), "--family", "Demo"],
    );
    let ds = dir.join("Demo.designspace");
    cli_ok(Some(&ds), &["glyph", "derive", "--all"]);
    ds
}

#[test]
fn add_standard_features_makes_what_font_features_add_makes() {
    let dir = tempfile::tempdir().unwrap();
    let ds = new_font(dir.path());
    // What the sheet will say, worked out on a font of its own.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = new_font(twin_dir.path());
    let reply = cli_ok(Some(&twin), &["font", "features", "add", "zero"]);
    let added: Vec<loveletter_font::feature_forms::FeatureAdded> =
        serde_json::from_value(reply["added"].clone()).unwrap();
    let line = ids::features_added_line(&added);
    let zero: &'static str = ids::add_feature_check("zero").leak();

    let steps = vec![
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(ids::MENU_ADD_FEATURES),
        Step::ExpectPresent(ids::ADD_FEATURES_SHEET),
        // Nothing ticked, nothing to add.
        Step::ExpectEnabled(ids::ADD_FEATURES_APPLY, false),
        Step::Press(zero),
        Step::ExpectEnabled(ids::ADD_FEATURES_APPLY, true),
        Step::Press(ids::ADD_FEATURES_APPLY),
        Step::ExpectValue(ids::ADD_FEATURES_SUMMARY, line.clone()),
        Step::ExpectValue(ids::STATUS_LABEL, line),
        Step::ExpectCli(
            &["glyph", "show", "zero.zero"],
            "/glyph/name",
            "zero.zero".into(),
        ),
        Step::ExpectEnabled(ids::ADD_FEATURES_APPLY, false),
        Step::Press(ids::ADD_FEATURES_CANCEL),
        Step::ExpectGone(ids::ADD_FEATURES_SHEET),
    ];
    run(&Scenario {
        name: "add_features",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));
}
