//! Blackbox UI test: Font > Add Style… draws the new style at the weight that
//! its place on the axis gives, as `font add-style` does. The app draws Bold
//! at 700 in one step of its own history. The n keeps the style's pen. The m,
//! whose counters are narrower, follows the pen at a smaller fraction of its
//! width. The editor shows the m drawn at that fraction, and updates when an
//! agent makes Bold's pen heavier. With "Draw at its weight" off, the app
//! copies the drawing as it is, as `--weight keep` does.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

/// Open a menu item: on Linux it sits in the primary menu's popover.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn add_style_draws_the_style_at_its_weight_as_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    loveletter_ui_blackbox::cli_ok(
        None,
        &[
            "font",
            "new",
            path,
            "--family",
            "Demo",
            "--template",
            "latin-basic",
        ],
    )
    .unwrap();
    let ds = dir.path().join("Demo.designspace");
    loveletter_ui_blackbox::cli_ok(Some(&ds), &["glyph", "derive", "--all"]).unwrap();

    let mut steps = Vec::new();
    // Bold, drawn at its weight (the check box starts on).
    steps.extend(open(ids::MENU_ADD_STYLE));
    steps.push(Step::ExpectPresent(ids::ADD_STYLE_AT_WEIGHT));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Bold".into()));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()));
    steps.push(Step::ExpectCli(
        &["--in-style", "Bold", "history"],
        "/entries/0/summary",
        Value::from("draw at weight 700"),
    ));
    steps.push(Step::ExpectCli(
        &["--in-style", "Bold", "glyph", "show", "n"],
        "/glyph/pen",
        Value::Null,
    ));
    // The m follows Bold's pen at a fraction of its width, with no pen of its own.
    steps.push(Step::ExpectCli(
        &["--in-style", "Bold", "glyph", "show", "m"],
        "/glyph/pen",
        Value::Null,
    ));
    steps.push(Step::Set(ids::EDITOR_GLYPH_FIELD, "m".into()));
    steps.push(Step::Press(ids::EDITOR_OPEN));
    steps.push(Step::ExpectPresent(ids::EDITOR_WINDOW));
    steps.push(Step::ExpectValueFromCli(
        ids::EDITOR_PEN_WIDTH,
        &["--in-style", "Bold", "glyph", "show", "m"],
        "/glyph/effective_pen/width",
    ));
    // An agent makes Bold's pen heavier, and the open m follows at its fraction.
    steps.push(Step::Cli(&[
        "--in-style",
        "Bold",
        "font",
        "set-style",
        "--pen",
        r#"{"shape":"ellipse","width":160,"contrast":0.1}"#,
    ]));
    steps.push(Step::ExpectValueFromCli(
        ids::EDITOR_PEN_WIDTH,
        &["--in-style", "Bold", "glyph", "show", "m"],
        "/glyph/effective_pen/width",
    ));
    // Semibold with the check box off: a plain copy at Weight=600.
    steps.extend(open(ids::MENU_ADD_STYLE));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Semibold".into()));
    steps.push(Step::Press(ids::ADD_STYLE_AT_WEIGHT));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Semibold".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/location",
        json!({"Weight": 600.0}),
    ));
    steps.push(Step::ExpectCli(
        &["--in-style", "Semibold", "history"],
        "/entries",
        json!([]),
    ));

    let scenario = Scenario {
        name: "add_style_weight",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
