//! Blackbox UI test: in Settings, a person chooses the language of the app,
//! and the choice is the one that `loveletter settings` reads and writes. A
//! language set from the CLI reaches the open app, menus and Settings window
//! alike, without a restart.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;
use serde_json::Value;

fn cli_ok(font: Option<&Path>, args: &[&str]) -> Value {
    loveletter_ui_blackbox::cli_ok(font, args).unwrap_or_else(|e| panic!("{e:#}"))
}

#[test]
fn settings_choose_the_language_the_app_and_the_cli_share() {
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
    // A second style, so the edit-scope checkbox is shown: a family of one
    // hides the style controls.
    cli_ok(Some(&ds), &["font", "add-style", "Bold"]);
    // The status line that the app shows in Russian, computed the way the app
    // computes it. The harness itself stays in English.
    loveletter_ui_text::set_language(loveletter_ui_text::Language::Ru);
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;
    let russian_status = ids::status_line(n, n, 0, 0);
    loveletter_ui_text::set_language(loveletter_ui_text::Language::En);
    assert!(
        russian_status.starts_with(&format!("Глифов: {n}")),
        "{russian_status}"
    );
    // The harness starts every app in English.
    assert_eq!(cli_ok(None, &["settings", "show"])["language"], "en");

    let scenario = Scenario {
        name: "settings",
        font: Some(ds),
        steps: vec![
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_SETTINGS),
            Step::ExpectPresent(ids::SETTINGS_WINDOW),
            // Chosen in the window: the menus switch to Russian at once.
            Step::Set(ids::SETTINGS_LANGUAGE, "Русский".into()),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::MENU_FILE, "Файл".into())),
            ),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::EDITOR_OPEN, "Правка".into())),
            ),
            // The edit-scope checkbox is captioned once at build time on
            // both platforms; it follows the language like the rest.
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(
                    ids::STYLE_ONLY,
                    "Только это начертание".into(),
                )),
            ),
            // Status lines follow too, not only captions.
            Step::ExpectValue(ids::STATUS_LABEL, russian_status),
            // Chosen from the CLI while the app is open: the app follows, and
            // the window shows the new choice.
            Step::ExpectCli(&["settings", "show"], "/language", Value::from("ru")),
            Step::Cli(&["settings", "set", "language", "zh-Hans"]),
            Step::OnlyOn(
                Platform::MacOs,
                Box::new(Step::ExpectValue(ids::EDITOR_OPEN, "编辑".into())),
            ),
            // On Linux the app rebuilds the dialog in the new language; on
            // macOS it captions the window again. Either way the window shows
            // the choice.
            Step::ExpectValue(ids::SETTINGS_LANGUAGE, "简体中文".into()),
            // Choosing System hands the choice back to the system. The picker
            // names that option in the app's current language.
            Step::Set(ids::SETTINGS_LANGUAGE, "跟随系统".into()),
            Step::ExpectCli(&["settings", "show"], "/language", Value::Null),
        ],
        env: Vec::new(),
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    // The app wrote what the CLI reads: nothing is chosen, so the system
    // decides.
    let shown = cli_ok(None, &["settings", "show"]);
    assert_eq!(shown["language"], Value::Null, "{shown}");
    assert_ne!(shown["source"], "settings", "{shown}");
    cli_ok(None, &["settings", "set", "language", "en"]);
}
