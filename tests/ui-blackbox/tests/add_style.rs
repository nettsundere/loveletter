//! Blackbox UI test: Font > Add Style… adds a style as `font add-style`
//! does. When the place is left empty, the app reads it from the name;
//! otherwise the person writes it as axis=value. A style at an italic place
//! leans. The switcher shows the new style. Font > Remove Style… asks first
//! (Escape keeps the style), then removes the style as `font remove-style`
//! does. The first style cannot be removed.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

/// Open a menu item. On Linux the item is in the popover of the primary menu.
fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn add_style_and_remove_style_do_what_the_cli_does() {
    let dir = tempfile::tempdir().unwrap();
    loveletter_ui_blackbox::cli_ok(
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
    )
    .unwrap();
    let ds = dir.path().join("Demo.designspace");

    let mut steps = Vec::new();
    // The first style cannot be removed; the status line explains why.
    steps.extend(open(ids::MENU_REMOVE_STYLE));
    steps.push(Step::ExpectValueContains(
        ids::STATUS_LABEL,
        "The first style cannot be removed".into(),
    ));
    // Bold with an empty place: the app reads the place from the name, as
    // the CLI does.
    steps.extend(open(ids::MENU_ADD_STYLE));
    steps.push(Step::ExpectPresent(ids::ADD_STYLE_SHEET));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Bold".into()));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/1/location",
        json!({"Weight": 700.0}),
    ));
    // A place that is not axis=value is refused in the sheet.
    steps.extend(open(ids::MENU_ADD_STYLE));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Wide".into()));
    steps.push(Step::Set(ids::ADD_STYLE_LOCATION, "Width=wide".into()));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValueContains(
        ids::ADD_STYLE_ERROR,
        "not an axis and a number".into(),
    ));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Italic".into()));
    steps.push(Step::Set(ids::ADD_STYLE_LOCATION, "Italic=1".into()));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Italic".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/name",
        Value::from("Italic"),
    ));
    // At an italic place the style leans, as `font add-style Italic` makes it.
    steps.push(Step::ExpectCli(
        &["--in-style", "Italic", "font", "info"],
        "/metrics/italic_angle",
        json!(-10.0),
    ));
    // Remove Style asks first. Escape keeps the style, though Return
    // presses Cancel here too (a destructive answer is never the default).
    steps.extend(open(ids::MENU_REMOVE_STYLE));
    steps.push(Step::ExpectPresent(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::Key("escape"));
    steps.push(Step::ExpectGone(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/name",
        Value::from("Italic"),
    ));
    // Its Cancel button keeps the style as well.
    steps.extend(open(ids::MENU_REMOVE_STYLE));
    steps.push(Step::ExpectPresent(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::Press(ids::REMOVE_STYLE_CANCEL));
    steps.push(Step::ExpectGone(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/name",
        Value::from("Italic"),
    ));
    // When the sheet asks again, the test chooses the Remove button itself.
    steps.extend(open(ids::MENU_REMOVE_STYLE));
    steps.push(Step::ExpectPresent(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::Press(ids::REMOVE_STYLE_CONFIRM));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2",
        Value::Null,
    ));

    let scenario = Scenario {
        name: "add_style",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
