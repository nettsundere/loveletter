//! Blackbox UI test: the Windows app's main window and the two things it can
//! do today. The window opens on a font with two styles, the style switcher
//! names the open one and opens another, and Settings is a page that the
//! File menu shows and Back closes. The other two apps have the same rows;
//! the views that the Windows app does not have yet are counted down in
//! `COMMANDS_ON_MACOS_AND_LINUX_ONLY`.
#![cfg(all(feature = "ui", target_os = "windows"))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_window_names_its_style_opens_another_and_shows_settings() {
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
    // A second style, so the style switcher is shown at all: a family of one
    // hides it.
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);

    let scenario = Scenario {
        name: "windows_app",
        font: Some(ds),
        steps: vec![
            Step::ExpectPresent(ids::WINDOW_MAIN),
            // The switcher names the open style.
            Step::ExpectValue(ids::STYLE_POPUP, "Regular".into()),
            // Choosing the other style opens it, and the switcher then names
            // it.
            Step::Set(ids::STYLE_POPUP, "Bold".into()),
            Step::ExpectValue(ids::STYLE_POPUP, "Bold".into()),
            // Settings is a page of the window on Windows, and Back closes
            // it again.
            Step::Press(ids::MENU_SETTINGS),
            Step::ExpectPresent(ids::SETTINGS_WINDOW),
            Step::ExpectPresent(ids::SETTINGS_LANGUAGE),
            Step::Press(ids::SETTINGS_BACK),
            Step::ExpectGone(ids::SETTINGS_WINDOW),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));
}
