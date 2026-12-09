//! Blackbox UI test: a font that the CLI put on the recent list is one click
//! away in the app, and opening it shows what the CLI reports for it.
#![cfg(feature = "ui")]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use loveletter_ui_blackbox::{Platform, Scenario, Step, run};
use loveletter_ui_ids as ids;

/// This scenario reads the recent list, so it gets a config dir of its own.
/// Every scenario that runs at the same time writes to the shared one.
fn config_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().unwrap()).path()
}

fn cli_ok(font: Option<&Path>, args: &[&str]) -> serde_json::Value {
    loveletter_ui_blackbox::cli_ok_with_config(config_dir(), font, args)
        .unwrap_or_else(|e| panic!("{e:#}"))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[test]
fn a_recent_font_opens_from_the_menu() {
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
    let n = loveletter_ui_blackbox::glyph_counts(&ds).unwrap().total;
    let listed = cli_ok(None, &["recent", "add", ds.to_str().unwrap()]);
    assert_eq!(listed["fonts"][0], ds.to_str().unwrap());
    let preview_sha = cli_ok(Some(&ds), &["layout", ids::PREVIEW_DEFAULT_TEXT])["layout_sha"]
        .as_str()
        .unwrap()
        .to_owned();

    let scenario = Scenario {
        name: "open_recent",
        font: None,
        steps: vec![
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_no_font().into()),
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(leak(ids::recent_item(0))),
            Step::ExpectValue(ids::STATUS_LABEL, ids::status_line(n, n, 0, 0)),
            Step::ExpectValue(ids::PREVIEW_VIEW, ids::preview_value(&preview_sha)),
            // Clear Menu empties the list for every surface.
            Step::OnlyOn(Platform::Linux, Box::new(Step::Press(ids::MENU_PRIMARY))),
            Step::Press(ids::MENU_CLEAR_RECENT),
        ],
        env: vec![(
            loveletter_font::recent::CONFIG_DIR_ENV,
            config_dir().display().to_string(),
        )],
    };
    run(&scenario).unwrap_or_else(|e| panic!("{e:#}"));

    let listed = cli_ok(None, &["recent", "list"]);
    assert_eq!(
        listed["fonts"],
        serde_json::json!([]),
        "cleared from the app"
    );
}
