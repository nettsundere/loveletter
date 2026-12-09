//! Blackbox UI test: the Linux app shows what its keys do on one page, as
//! the GNOME Human Interface Guidelines ask every app to. The page opens
//! from the primary menu and from Ctrl+?, and Escape closes it again. A
//! screen reader reads its title, and never the identifier that the test
//! finds it by.
#![cfg(all(feature = "ui", target_os = "linux"))]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn the_linux_app_shows_every_shortcut_on_one_page() {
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

    let scenario = Scenario {
        name: "shortcuts",
        font: Some(ds),
        steps: vec![
            // The primary menu opens it.
            Step::Press(ids::MENU_PRIMARY),
            Step::Press(ids::MENU_SHORTCUTS),
            Step::ExpectPresent(ids::SHORTCUTS_WINDOW),
            Step::ExpectHeard(ids::SHORTCUTS_WINDOW, "Keyboard Shortcuts".into()),
            Step::ExpectNotHeard(ids::SHORTCUTS_WINDOW),
            Step::Key("escape"),
            Step::ExpectGone(ids::SHORTCUTS_WINDOW),
            // Ctrl+? opens it without the menu, as GNOME's own apps do.
            Step::Key("primary+question"),
            Step::ExpectPresent(ids::SHORTCUTS_WINDOW),
            Step::ExpectHeard(ids::SHORTCUTS_WINDOW, "Keyboard Shortcuts".into()),
            Step::ExpectNotHeard(ids::SHORTCUTS_WINDOW),
            Step::Key("escape"),
            Step::ExpectGone(ids::SHORTCUTS_WINDOW),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap();
}
