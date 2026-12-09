#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Blackbox UI scenario: Cancel in the Add Style sheet closes it and adds
//! nothing. The CLI has no sheet to cancel, so this scenario checks the
//! sheet against the styles that the CLI lists before and after.

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn open(item: &'static str) -> [Step; 2] {
    [
        Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
        Step::Press(item),
    ]
}

#[test]
fn cancel_in_the_add_style_sheet_adds_no_style() {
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
    let styles =
        loveletter_ui_blackbox::cli_ok(Some(&ds), &["font", "styles"]).unwrap()["styles"].clone();
    assert_eq!(styles.as_array().unwrap().len(), 1, "{styles}");

    let mut steps = Vec::new();
    steps.extend(open(ids::MENU_ADD_STYLE));
    steps.push(Step::ExpectPresent(ids::ADD_STYLE_SHEET));
    // A name typed and then given up on adds nothing.
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Bold".into()));
    steps.push(Step::Press(ids::ADD_STYLE_CANCEL));
    steps.push(Step::ExpectGone(ids::ADD_STYLE_SHEET));
    steps.push(Step::ExpectCli(&["font", "styles"], "/styles", styles));
    run(&Scenario {
        name: "add_style_cancel",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    })
    .unwrap_or_else(|e| panic!("{e:#}"));

    let after: Value = loveletter_ui_blackbox::cli_ok(Some(&ds), &["font", "styles"]).unwrap();
    assert_eq!(after["styles"].as_array().unwrap().len(), 1, "{after}");
    assert!(!dir.path().join("styles").join("Bold").exists());
}
