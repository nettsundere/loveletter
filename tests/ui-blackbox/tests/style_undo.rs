//! Blackbox UI test: Font > Add Style… with no position gives the style a
//! position of its own, and Font > Remove Style… takes the shown style out.
//! Each is one change in the history of the family, as `font add-style` and
//! `font remove-style` make it. Edit > Undo, which names the change, takes it
//! back together with the axis and the files of the style, and Redo makes it
//! again. When an agent takes out the style that the window shows, the window
//! switches to the first style. The family in the app equals what the CLI
//! reports at every step.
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
fn adding_and_removing_a_style_are_undone_from_the_edit_menu() {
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
    // Add a Bold as well, so that the style switcher stays on screen
    // throughout (a family of one style shows none).
    loveletter_ui_blackbox::cli_ok(
        Some(&ds),
        &["font", "add-style", "Bold", "--weight", "keep"],
    )
    .unwrap();
    let ufo = dir.path().join("styles/Mono/Demo-Mono.ufo");
    let waiting = dir.path().join(".loveletter/removed-styles/Mono");

    // Add Style with no position: a name that implies no position gets the
    // defaults and an axis of its own, as the CLI gives it.
    let mut steps = open(ids::MENU_ADD_STYLE).to_vec();
    steps.push(Step::ExpectPresent(ids::ADD_STYLE_SHEET));
    steps.push(Step::Set(ids::ADD_STYLE_NAME, "Mono".into()));
    steps.push(Step::Press(ids::ADD_STYLE_APPLY));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/location",
        json!({"Weight": 400.0, "Mono": 1.0}),
    ));
    // Adding is a change of the family, so the Undo item of the first style names it.
    steps.push(Step::Set(ids::STYLE_POPUP, "Regular".into()));
    steps.push(Step::OnlyOn(
        Platform::MacOs,
        Box::new(Step::ExpectValue(
            ids::MENU_UNDO,
            ids::undo_caption_in(Some("add style Mono"), "Regular"),
        )),
    ));
    steps.extend(open(ids::MENU_UNDO));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2",
        Value::Null,
    ));
    steps.extend(open(ids::MENU_REDO));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/name",
        json!("Mono"),
    ));
    steps.push(Step::Set(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Mono".into()));
    // Remove Style asks first, and the test chooses the Remove button itself.
    steps.extend(open(ids::MENU_REMOVE_STYLE));
    steps.push(Step::ExpectPresent(ids::REMOVE_STYLE_ALERT));
    steps.push(Step::Press(ids::REMOVE_STYLE_CONFIRM));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2",
        Value::Null,
    ));
    // The Undo item names the removal, because the history of the first style holds it.
    steps.push(Step::OnlyOn(
        Platform::MacOs,
        Box::new(Step::ExpectValue(
            ids::MENU_UNDO,
            ids::undo_caption_in(Some("remove style Mono"), "Regular"),
        )),
    ));
    steps.extend(open(ids::MENU_UNDO));
    // The style is back in the switcher and in the family, as the CLI reports it.
    steps.push(Step::Set(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/name",
        json!("Mono"),
    ));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2/location",
        json!({"Weight": 400.0, "Mono": 1.0}),
    ));
    // Redo from the first style takes it out again.
    steps.push(Step::Set(ids::STYLE_POPUP, "Regular".into()));
    steps.extend(open(ids::MENU_REDO));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2",
        Value::Null,
    ));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()));
    // An agent takes the style out while the window shows it. The window
    // switches to the first style, whose Undo would put it back.
    steps.extend(open(ids::MENU_UNDO));
    steps.push(Step::Set(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::ExpectValue(ids::STYLE_POPUP, "Mono".into()));
    steps.push(Step::Cli(&["font", "remove-style", "Mono"]));
    steps.push(Step::AwaitValue(ids::STYLE_POPUP, "Regular".into()));
    steps.push(Step::ExpectValueContains(
        ids::LAST_CHANGE_LABEL,
        "Mono".into(),
    ));
    steps.push(Step::ExpectCli(
        &["font", "styles"],
        "/styles/2",
        Value::Null,
    ));

    let scenario = Scenario {
        name: "style_undo",
        font: Some(ds.clone()),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The files are kept in the history folder of the family, and the
    // designspace no longer declares the axis that only Mono used.
    assert!(waiting.join("Demo-Mono.ufo").is_dir());
    assert!(!ufo.exists());
    let text = std::fs::read_to_string(&ds).unwrap();
    assert!(!text.contains("Mono"), "{text}");
}
