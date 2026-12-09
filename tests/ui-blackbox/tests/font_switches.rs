//! Blackbox UI test: the two switches of the Font menu that are states of
//! the font. Font › Vertical Text runs `font vertical on`, and Font ›
//! Proportional Advances runs `font proportional on`; each is one undo
//! step, and choosing it again switches it off. At every step the font
//! equals a twin that the CLI walked through the same steps.
//!
//! `vertical_kerning` covers the same switches inside the whole story of a
//! column (the preview's pane, Auto Kern Vertical). This file holds the
//! switches alone, so that an app that has them and not yet the rest can
//! prove them.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::{Value, json};

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A kana font, as `font new` seeds it.
fn kana_font(dir: &Path) -> PathBuf {
    cli_ok(
        None,
        &[
            "font",
            "new",
            dir.to_str().unwrap(),
            "--family",
            "Kana",
            "--template",
            "kana-basic",
        ],
    );
    dir.join("Kana.designspace")
}

/// GNOME keeps the font's commands in the primary menu's popover.
fn open_menu_on_linux() -> Step {
    Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY)))
}

#[test]
fn the_font_menu_switches_vertical_text_and_proportional_advances() {
    let dir = tempfile::tempdir().unwrap();
    let ds = kana_font(dir.path());
    // The CLI walks a twin through the same steps first.
    let twin_dir = tempfile::tempdir().unwrap();
    let twin = kana_font(twin_dir.path());
    let forms = cli_ok(Some(&twin), &["font", "vertical", "on"])["forms"]
        .as_array()
        .unwrap()
        .len();
    let advances = cli_ok(Some(&twin), &["font", "proportional", "on"])["advances"]
        .as_object()
        .unwrap()
        .len();
    assert!(forms > 0 && advances > 0);

    const INFO: &[&str] = &["font", "info"];
    let steps = vec![
        // Vertical Text: `font vertical on`.
        open_menu_on_linux(),
        Step::Press(ids::MENU_VERTICAL_TEXT),
        Step::ExpectValue(ids::LAST_CHANGE_LABEL, ids::vertical_text_line(true, forms)),
        Step::ExpectCli(INFO, "/vertical", json!(true)),
        // Proportional Advances: `font proportional on`.
        open_menu_on_linux(),
        Step::Press(ids::MENU_PROPORTIONAL),
        Step::ExpectValue(
            ids::LAST_CHANGE_LABEL,
            ids::proportional_line(true, advances),
        ),
        Step::ExpectCli(INFO, "/proportional", json!(advances)),
        // Each is one undo step.
        open_menu_on_linux(),
        Step::Press(ids::MENU_UNDO),
        Step::ExpectCli(INFO, "/proportional", json!(0)),
        Step::ExpectCli(INFO, "/vertical", json!(true)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_REDO),
        Step::ExpectCli(INFO, "/proportional", json!(advances)),
        // Choosing each again switches it off.
        open_menu_on_linux(),
        Step::Press(ids::MENU_PROPORTIONAL),
        Step::ExpectCli(INFO, "/proportional", json!(0)),
        open_menu_on_linux(),
        Step::Press(ids::MENU_VERTICAL_TEXT),
        Step::ExpectCli(INFO, "/vertical", json!(false)),
    ];
    let scenario = Scenario {
        name: "font_switches",
        font: Some(ds),
        steps,
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
